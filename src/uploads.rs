use axum::Extension;
use axum::Json;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::{AsyncWriteExt, BufWriter};
use uuid::Uuid;

use crate::app::AppState;
use crate::audit::{self, Actor, Client, Outcome};
use crate::auth::{Session, User};
use crate::crypto::{CHUNK, FileKey, SEALED_CHUNK, chunk_count, sealed_size};
use crate::error::{AppError, AppResult};
use crate::history::{prune, retire};
use crate::items::{Item, get_item, validate_name, writable_item, writable_target};
use crate::links::{self, LinkCtx};
use crate::marks::note_used;

pub const FREE_SPACE_RESERVE: u64 = 256 * 1024 * 1024;

#[derive(Clone, sqlx::FromRow)]
pub struct UploadRow {
    id: Uuid,
    user_id: Option<Uuid>,
    link_id: Option<Uuid>,
    owner_id: Uuid,
    pub parent_id: Option<Uuid>,
    name: String,
    size: i64,
    on_conflict: String,
    received: i64,
    dek_wrapped: Vec<u8>,
    nonce_prefix: Vec<u8>,
    item_id: Option<Uuid>,
}

/// Where an upload goes. `item_id` is the file it replaces, when that was chosen by id and not by name.
pub struct Target<'a> {
    pub owner_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: &'a str,
    pub on_conflict: &'a str,
    pub item_id: Option<Uuid>,
}

/// Who is sending an upload: a signed-in user, or a visitor on a share link.
#[derive(Clone, Copy)]
pub enum Uploader<'a> {
    User(&'a User),
    Link(&'a LinkCtx),
}

impl Uploader<'_> {
    fn actor(&self) -> Actor<'_> {
        match self {
            Self::User(u) => Actor::User(u),
            Self::Link(l) => Actor::Link(l.id),
        }
    }
}

#[derive(Serialize)]
pub struct UploadState {
    id: Uuid,
    size: i64,
    received: i64,
    chunk_size: usize,
}

#[derive(Deserialize)]
pub struct NewUpload {
    parent_id: Option<Uuid>,
    owner_id: Option<Uuid>,
    name: String,
    size: i64,
    #[serde(default = "default_conflict")]
    on_conflict: String,
}

fn default_conflict() -> String {
    "fail".into()
}

async fn name_taken(
    app: &AppState,
    owner_id: Uuid,
    parent_id: Option<Uuid>,
    name: &str,
) -> AppResult<Option<(Uuid, String)>> {
    Ok(sqlx::query_as(
        "SELECT id, kind FROM items WHERE owner_id = $1 AND parent_id IS NOT DISTINCT FROM $2 AND lower(name) = lower($3) AND trashed_at IS NULL",
    )
    .bind(owner_id)
    .bind(parent_id)
    .bind(name)
    .fetch_optional(&app.db)
    .await?)
}

/// Adds `n` to a name, before the file extension if there is one.
pub fn numbered_name(name: &str, n: impl std::fmt::Display) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({n}).{ext}"),
        _ => format!("{name} ({n})"),
    }
}

pub async fn free_name(
    app: &AppState,
    owner_id: Uuid,
    parent_id: Option<Uuid>,
    name: &str,
) -> AppResult<String> {
    if name_taken(app, owner_id, parent_id, name).await?.is_none() {
        return Ok(name.to_string());
    }
    for n in 1..10_000 {
        let candidate = numbered_name(name, n);
        if name_taken(app, owner_id, parent_id, &candidate)
            .await?
            .is_none()
        {
            return Ok(candidate);
        }
    }
    Err(AppError::name_conflict())
}

pub async fn create(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
    Json(body): Json<NewUpload>,
) -> AppResult<(StatusCode, Json<UploadState>)> {
    let (owner_id, parent_id) =
        writable_target(&app, &s.user, body.parent_id, body.owner_id).await?;
    let state = begin(
        &app,
        Uploader::User(&s.user),
        owner_id,
        parent_id,
        &body.name,
        body.size,
        &body.on_conflict,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(state)))
}

/// Starts an upload into a folder the caller has already been checked against.
pub async fn begin(
    app: &AppState,
    who: Uploader<'_>,
    owner_id: Uuid,
    parent_id: Option<Uuid>,
    name: &str,
    size: i64,
    on_conflict: &str,
) -> AppResult<UploadState> {
    let name = validate_name(name)?;
    if !["fail", "rename", "replace"].contains(&on_conflict) {
        return Err(AppError::bad_request(
            "INVALID_REQUEST",
            "on_conflict must be fail, rename or replace.",
        ));
    }
    if size < 0 {
        return Err(AppError::bad_request(
            "INVALID_REQUEST",
            "size can't be negative.",
        ));
    }
    if let Some((_, kind)) = name_taken(app, owner_id, parent_id, &name).await? {
        let replace_folder = on_conflict == "replace" && kind == "folder";
        if on_conflict == "fail" || replace_folder {
            return Err(AppError::name_conflict());
        }
    }
    let target = Target {
        owner_id,
        parent_id,
        name: &name,
        on_conflict,
        item_id: None,
    };
    let (id, _) = reserve(app, who, &target, size).await?;
    Ok(UploadState {
        id,
        size,
        received: 0,
        chunk_size: CHUNK,
    })
}

/// Checks the free space and creates the upload's row, key and file.
async fn reserve(
    app: &AppState,
    who: Uploader<'_>,
    target: &Target<'_>,
    size: i64,
) -> AppResult<(Uuid, FileKey)> {
    // Space other uploads still need is already promised to them.
    let promised: i64 =
        sqlx::query_scalar("SELECT COALESCE(sum(size - received), 0)::bigint FROM uploads")
            .fetch_one(&app.db)
            .await?;
    let needed = sealed_size(size as u64) + promised as u64 + FREE_SPACE_RESERVE;
    check_space(app, needed)?;
    let id = Uuid::new_v4();
    let (key, wrapped, prefix) = app.master.new_file_key(id);
    let (user_id, link_id) = match who {
        Uploader::User(u) => (Some(u.id), None),
        Uploader::Link(l) => (None, Some(l.id)),
    };
    sqlx::query(
        "INSERT INTO uploads (id, user_id, link_id, owner_id, parent_id, name, size, on_conflict, dek_wrapped, nonce_prefix, item_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
    )
    .bind(id)
    .bind(user_id)
    .bind(link_id)
    .bind(target.owner_id)
    .bind(target.parent_id)
    .bind(target.name)
    .bind(size)
    .bind(target.on_conflict)
    .bind(&wrapped)
    .bind(&prefix)
    .bind(target.item_id)
    .execute(&app.db)
    .await?;
    tokio::fs::File::create(app.storage.upload_path(id)).await?;
    Ok((id, key))
}

fn check_space(app: &AppState, needed: u64) -> AppResult<()> {
    if app.storage.free_space()? < needed {
        return Err(AppError::new(
            StatusCode::INSUFFICIENT_STORAGE,
            "DISK_FULL",
            "Not enough free space on the server for this file.",
        ));
    }
    Ok(())
}

pub async fn own_upload(app: &AppState, who: Uploader<'_>, id: Uuid) -> AppResult<UploadRow> {
    let row: UploadRow = sqlx::query_as(
        "SELECT id, user_id, link_id, owner_id, parent_id, name, size, on_conflict, received, dek_wrapped, nonce_prefix, item_id \
         FROM uploads WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&app.db)
    .await?
    .ok_or_else(AppError::not_found)?;
    let mine = match who {
        Uploader::User(u) => row.user_id == Some(u.id),
        Uploader::Link(l) => row.link_id == Some(l.id),
    };
    if !mine {
        return Err(AppError::not_found());
    }
    Ok(row)
}

pub async fn status(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<UploadState>> {
    Ok(Json(state(&app, Uploader::User(&s.user), id).await?))
}

pub async fn state(app: &AppState, who: Uploader<'_>, id: Uuid) -> AppResult<UploadState> {
    let row = own_upload(app, who, id).await?;
    Ok(UploadState {
        id,
        size: row.size,
        received: row.received,
        chunk_size: CHUNK,
    })
}

struct Busy<'a> {
    app: &'a AppState,
    id: Uuid,
}

impl<'a> Busy<'a> {
    fn take(app: &'a AppState, id: Uuid) -> AppResult<Self> {
        if !app
            .busy_uploads
            .lock()
            .expect("uploads lock poisoned")
            .insert(id)
        {
            return Err(AppError::conflict(
                "UPLOAD_BUSY",
                "This upload is already receiving data.",
            ));
        }
        Ok(Self { app, id })
    }
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.app
            .busy_uploads
            .lock()
            .expect("uploads lock poisoned")
            .remove(&self.id);
    }
}

/// Appends sealed chunks to the upload file. Only whole chunks (or the final, shorter one) are kept,
/// so `received` is always a chunk boundary and the client resumes from there.
pub async fn append(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    body: Body,
) -> AppResult<Json<UploadState>> {
    Ok(Json(
        receive(&app, Uploader::User(&s.user), id, &headers, body).await?,
    ))
}

pub async fn receive(
    app: &AppState,
    who: Uploader<'_>,
    id: Uuid,
    headers: &HeaderMap,
    body: Body,
) -> AppResult<UploadState> {
    let _busy = Busy::take(app, id)?;
    let row = own_upload(app, who, id).await?;
    let offset: i64 = headers
        .get("upload-offset")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| {
            AppError::bad_request("INVALID_REQUEST", "Upload-Offset header is required.")
        })?;
    if offset != row.received {
        return Err(AppError::conflict(
            "OFFSET_MISMATCH",
            format!(
                "The server has {} bytes; continue from there.",
                row.received
            ),
        ));
    }
    if row.received == row.size {
        return Ok(UploadState {
            id,
            size: row.size,
            received: row.received,
            chunk_size: CHUNK,
        });
    }
    let key = app
        .master
        .open_file_key(id, &row.dek_wrapped, &row.nonce_prefix)
        .map_err(AppError::internal)?;
    let size = row.size as u64;
    let last_index = chunk_count(size) - 1;
    let path = app.storage.upload_path(id);
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .await?;
    let mut index = row.received as u64 / CHUNK as u64;
    file.set_len(index * SEALED_CHUNK as u64).await?;
    let mut file = BufWriter::with_capacity(4 * SEALED_CHUNK, {
        use tokio::io::AsyncSeekExt;
        file.seek(std::io::SeekFrom::End(0)).await?;
        file
    });

    let mut received = row.received as u64;
    let mut buffer: Vec<u8> = Vec::with_capacity(CHUNK);
    let mut stream = body.into_data_stream();
    let mut failure: Option<AppError> = None;
    'read: while let Some(part) = stream.next().await {
        let part = match part {
            Ok(p) => p,
            Err(_) => {
                failure = Some(AppError::bad_request(
                    "UPLOAD_INTERRUPTED",
                    "The connection dropped. Resume the upload.",
                ));
                break;
            }
        };
        let mut part = &part[..];
        while !part.is_empty() {
            let take = (CHUNK - buffer.len()).min(part.len());
            buffer.extend_from_slice(&part[..take]);
            part = &part[take..];
            if received + buffer.len() as u64 > size {
                failure = Some(AppError::bad_request(
                    "TOO_MUCH_DATA",
                    "More data was sent than the upload's size.",
                ));
                break 'read;
            }
            if buffer.len() == CHUNK {
                if let Err(e) =
                    write_chunk(&mut file, &key, index, index == last_index, &buffer).await
                {
                    failure = Some(e.into());
                    break 'read;
                }
                received += CHUNK as u64;
                index += 1;
                buffer.clear();
            }
        }
    }
    let is_tail = !buffer.is_empty() && received + buffer.len() as u64 == size;
    if failure.is_none() && is_tail {
        match write_chunk(&mut file, &key, index, true, &buffer).await {
            Ok(()) => received += buffer.len() as u64,
            Err(e) => failure = Some(e.into()),
        }
    }
    let flushed = async {
        file.flush().await?;
        file.get_mut().sync_data().await
    }
    .await;
    if let Err(e) = flushed {
        failure.get_or_insert(e.into());
        received = row.received as u64;
        let f = tokio::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .await?;
        f.set_len((received / CHUNK as u64) * SEALED_CHUNK as u64)
            .await?;
    }
    sqlx::query("UPDATE uploads SET received = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(received as i64)
        .execute(&app.db)
        .await?;
    if let Some(e) = failure {
        return Err(e);
    }
    Ok(UploadState {
        id,
        size: row.size,
        received: received as i64,
        chunk_size: CHUNK,
    })
}

async fn write_chunk(
    file: &mut BufWriter<tokio::fs::File>,
    key: &FileKey,
    index: u64,
    last: bool,
    plain: &[u8],
) -> std::io::Result<()> {
    file.write_all(&key.seal(index, last, plain)).await
}

pub async fn complete(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Item>> {
    Ok(Json(
        finish_upload(&app, Uploader::User(&s.user), &client, id).await?,
    ))
}

pub async fn finish_upload(
    app: &AppState,
    who: Uploader<'_>,
    client: &Client,
    id: Uuid,
) -> AppResult<Item> {
    let app = app.clone();
    let _busy = Busy::take(&app, id)?;
    let row = own_upload(&app, who, id).await?;
    if row.size == 0 && row.received == 0 {
        let key = app
            .master
            .open_file_key(id, &row.dek_wrapped, &row.nonce_prefix)
            .map_err(AppError::internal)?;
        let mut f = tokio::fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(app.storage.upload_path(id))
            .await?;
        f.write_all(&key.seal(0, true, &[])).await?;
        f.sync_data().await?;
    } else if row.received != row.size {
        return Err(AppError::conflict(
            "UPLOAD_INCOMPLETE",
            format!("Only {} of {} bytes have arrived.", row.received, row.size),
        ));
    }
    let (owner_id, parent_id, name, replace) = match (who, row.item_id) {
        (Uploader::User(u), Some(item_id)) => {
            let item = writable_item(&app, u, item_id).await?;
            if item.trashed_at.is_some() {
                return Err(AppError::not_found());
            }
            (item.owner_id, item.parent_id, item.name, Some(item_id))
        }
        _ => named_target(&app, who, &row).await?,
    };

    app.storage.commit_upload(id).await?;
    let created_by = match who {
        Uploader::User(u) => Some(u.id),
        Uploader::Link(_) => None,
    };
    let result = finish(&app, created_by, &row, owner_id, parent_id, &name, replace).await;
    let (item_id, old_versions) = match result {
        Ok(v) => v,
        Err(e) => {
            if let Err(io) =
                tokio::fs::rename(app.storage.blob_path(id), app.storage.upload_path(id)).await
            {
                tracing::error!("cannot move blob {id} back after a failed commit: {io}");
            }
            return Err(e);
        }
    };
    for old in old_versions {
        app.storage.remove_blob(old).await;
    }
    let action = if replace.is_some() {
        "file.replace"
    } else {
        "file.upload"
    };
    audit::record(
        &app.db,
        who.actor(),
        client,
        action,
        &name,
        Outcome::Ok,
        json!({"id": item_id, "size": row.size, "link": row.link_id}),
    )
    .await;
    if let Uploader::User(u) = who {
        note_used(&app, u.id, item_id).await?;
    }
    get_item(&app, item_id).await
}

type Named = (Uuid, Option<Uuid>, String, Option<Uuid>);

/// The owner, folder and name an upload ends up with, and the file it replaces if that name is taken.
async fn named_target(app: &AppState, who: Uploader<'_>, row: &UploadRow) -> AppResult<Named> {
    let (owner_id, parent_id) = match who {
        Uploader::User(u) => writable_target(app, u, row.parent_id, Some(row.owner_id)).await?,
        Uploader::Link(l) => links::upload_target(app, l, row.parent_id).await?,
    };
    if owner_id != row.owner_id {
        return Err(AppError::forbidden());
    }
    let existing = name_taken(app, owner_id, parent_id, &row.name).await?;
    let (name, replace) = match (existing, row.on_conflict.as_str()) {
        (None, _) => (row.name.clone(), None),
        (Some((item_id, kind)), "replace") if kind == "file" => (row.name.clone(), Some(item_id)),
        (Some(_), "rename") => (free_name(app, owner_id, parent_id, &row.name).await?, None),
        _ => return Err(AppError::name_conflict()),
    };
    Ok((owner_id, parent_id, name, replace))
}

async fn finish(
    app: &AppState,
    created_by: Option<Uuid>,
    row: &UploadRow,
    owner_id: Uuid,
    parent_id: Option<Uuid>,
    name: &str,
    replace: Option<Uuid>,
) -> AppResult<(Uuid, Vec<Uuid>)> {
    let mut tx = app.db.begin().await?;
    let item_id = match replace {
        Some(item_id) => {
            retire(&mut tx, item_id).await?;
            item_id
        }
        None => {
            let item_id = Uuid::new_v4();
            sqlx::query("INSERT INTO items (id, owner_id, parent_id, kind, name) VALUES ($1, $2, $3, 'file', $4)")
                .bind(item_id)
                .bind(owner_id)
                .bind(parent_id)
                .bind(name)
                .execute(&mut *tx)
                .await?;
            item_id
        }
    };
    sqlx::query("INSERT INTO versions (id, item_id, size, dek_wrapped, nonce_prefix, created_by) VALUES ($1, $2, $3, $4, $5, $6)")
        .bind(row.id)
        .bind(item_id)
        .bind(row.size)
        .bind(&row.dek_wrapped)
        .bind(&row.nonce_prefix)
        .bind(created_by)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE items SET current_version_id = $2, size = $3, updated_at = now() WHERE id = $1",
    )
    .bind(item_id)
    .bind(row.id)
    .bind(row.size)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM uploads WHERE id = $1")
        .bind(row.id)
        .execute(&mut *tx)
        .await?;
    let old_versions = prune(&mut tx, &app.settings(), Some(item_id)).await?;
    tx.commit().await?;
    Ok((item_id, old_versions))
}

pub async fn cancel(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    discard(&app, Uploader::User(&s.user), id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn discard(app: &AppState, who: Uploader<'_>, id: Uuid) -> AppResult<()> {
    let _busy = Busy::take(app, id)?;
    own_upload(app, who, id).await?;
    sqlx::query("DELETE FROM uploads WHERE id = $1")
        .bind(id)
        .execute(&app.db)
        .await?;
    app.storage.remove_upload(id).await;
    Ok(())
}

/// How many chunks arrive between two updates of an incoming file's row.
const PROGRESS_CHUNKS: u64 = 64;

/// A file sent in one go, encrypted as it arrives. Dropped before `finish`, it leaves nothing behind.
pub struct Incoming {
    app: AppState,
    user: User,
    id: Uuid,
    key: FileKey,
    file: BufWriter<tokio::fs::File>,
    buffer: Vec<u8>,
    index: u64,
    received: u64,
    expected: Option<u64>,
    finished: bool,
}

impl Incoming {
    /// `size` is None when the sender does not say how much is coming. The caller has checked that `user`
    /// may write to `target` and that its name is valid.
    pub async fn begin(
        app: &AppState,
        user: &User,
        target: &Target<'_>,
        size: Option<u64>,
    ) -> AppResult<Self> {
        let known = i64::try_from(size.unwrap_or(0))
            .map_err(|_| AppError::bad_request("INVALID_REQUEST", "The file is too large."))?;
        let (id, key) = reserve(app, Uploader::User(user), target, known).await?;
        let file = tokio::fs::OpenOptions::new()
            .write(true)
            .open(app.storage.upload_path(id))
            .await?;
        Ok(Self {
            app: app.clone(),
            user: user.clone(),
            id,
            key,
            file: BufWriter::with_capacity(4 * SEALED_CHUNK, file),
            buffer: Vec::with_capacity(CHUNK),
            index: 0,
            received: 0,
            expected: size,
            finished: false,
        })
    }

    pub async fn write(&mut self, mut data: &[u8]) -> AppResult<()> {
        self.received += data.len() as u64;
        if self.expected.is_some_and(|n| self.received > n) {
            return Err(AppError::bad_request(
                "TOO_MUCH_DATA",
                "More data was sent than the upload's size.",
            ));
        }
        while !data.is_empty() {
            // The last chunk is sealed differently, so a full one waits until more data follows.
            if self.buffer.len() == CHUNK {
                self.seal(false).await?;
                if self.index.is_multiple_of(PROGRESS_CHUNKS) {
                    self.save_progress().await?;
                }
            }
            let take = (CHUNK - self.buffer.len()).min(data.len());
            self.buffer.extend_from_slice(&data[..take]);
            data = &data[take..];
        }
        Ok(())
    }

    async fn seal(&mut self, last: bool) -> AppResult<()> {
        write_chunk(&mut self.file, &self.key, self.index, last, &self.buffer).await?;
        self.index += 1;
        self.buffer.clear();
        Ok(())
    }

    /// Keeps the row fresh for the cleanup job and for the free-space check of other uploads.
    async fn save_progress(&self) -> AppResult<()> {
        if self.expected.is_none() {
            check_space(&self.app, FREE_SPACE_RESERVE)?;
        }
        sqlx::query(
            "UPDATE uploads SET received = $2, size = GREATEST(size, $2), updated_at = now() WHERE id = $1",
        )
        .bind(self.id)
        .bind(self.received as i64)
        .execute(&self.app.db)
        .await?;
        Ok(())
    }

    pub async fn finish(&mut self, client: &Client) -> AppResult<Item> {
        if self.expected.is_some_and(|n| self.received != n) {
            return Err(AppError::bad_request(
                "UPLOAD_INTERRUPTED",
                "The file did not arrive completely.",
            ));
        }
        self.seal(true).await?;
        self.file.flush().await?;
        self.file.get_mut().sync_data().await?;
        self.save_progress().await?;
        let item = finish_upload(&self.app, Uploader::User(&self.user), client, self.id).await?;
        self.finished = true;
        Ok(item)
    }
}

impl Drop for Incoming {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let (app, user, id) = (self.app.clone(), self.user.clone(), self.id);
        tokio::spawn(async move {
            if let Err(e) = discard(&app, Uploader::User(&user), id).await {
                tracing::error!("cannot remove the unfinished upload {id}: {}", e.message);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::numbered_name;

    #[test]
    fn numbering_keeps_extension() {
        assert_eq!(numbered_name("photo.jpg", 1), "photo (1).jpg");
        assert_eq!(numbered_name("archive.tar.gz", 2), "archive.tar (2).gz");
        assert_eq!(numbered_name("README", 3), "README (3)");
        assert_eq!(numbered_name(".env", 1), ".env (1)");
    }
}
