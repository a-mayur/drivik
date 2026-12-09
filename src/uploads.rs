use axum::Extension;
use axum::Json;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use crate::app::AppState;
use crate::audit::{self, Actor, Client, Outcome};
use crate::auth::Session;
use crate::crypto::{CHUNK, FileKey, SEALED_CHUNK, chunk_count, sealed_size};
use crate::error::{AppError, AppResult};
use crate::items::{Item, get_item, validate_name, writable_target};

const FREE_SPACE_RESERVE: u64 = 256 * 1024 * 1024;

#[derive(Clone, sqlx::FromRow)]
struct UploadRow {
    id: Uuid,
    user_id: Uuid,
    owner_id: Uuid,
    parent_id: Option<Uuid>,
    name: String,
    size: i64,
    on_conflict: String,
    received: i64,
    dek_wrapped: Vec<u8>,
    nonce_prefix: Vec<u8>,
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

pub fn numbered_name(name: &str, n: u32) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({n}).{ext}"),
        _ => format!("{name} ({n})"),
    }
}

async fn free_name(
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
    let name = validate_name(&body.name)?;
    if !["fail", "rename", "replace"].contains(&body.on_conflict.as_str()) {
        return Err(AppError::bad_request(
            "INVALID_REQUEST",
            "on_conflict must be fail, rename or replace.",
        ));
    }
    if body.size < 0 {
        return Err(AppError::bad_request(
            "INVALID_REQUEST",
            "size can't be negative.",
        ));
    }
    let (owner_id, parent_id) =
        writable_target(&app, &s.user, body.parent_id, body.owner_id).await?;
    if let Some((_, kind)) = name_taken(&app, owner_id, parent_id, &name).await? {
        let replace_folder = body.on_conflict == "replace" && kind == "folder";
        if body.on_conflict == "fail" || replace_folder {
            return Err(AppError::name_conflict());
        }
    }
    let needed = sealed_size(body.size as u64) + FREE_SPACE_RESERVE;
    let free = app.storage.free_space()?;
    if free < needed {
        return Err(AppError::new(
            StatusCode::INSUFFICIENT_STORAGE,
            "DISK_FULL",
            "Not enough free space on the server for this file.",
        ));
    }
    let id = Uuid::new_v4();
    let (_, wrapped, prefix) = app.master.new_file_key(id);
    sqlx::query(
        "INSERT INTO uploads (id, user_id, owner_id, parent_id, name, size, on_conflict, dek_wrapped, nonce_prefix) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(id)
    .bind(s.user.id)
    .bind(owner_id)
    .bind(parent_id)
    .bind(&name)
    .bind(body.size)
    .bind(&body.on_conflict)
    .bind(&wrapped)
    .bind(&prefix)
    .execute(&app.db)
    .await?;
    tokio::fs::File::create(app.storage.upload_path(id)).await?;
    Ok((
        StatusCode::CREATED,
        Json(UploadState {
            id,
            size: body.size,
            received: 0,
            chunk_size: CHUNK,
        }),
    ))
}

async fn own_upload(app: &AppState, s: &Session, id: Uuid) -> AppResult<UploadRow> {
    let row: UploadRow = sqlx::query_as(
        "SELECT id, user_id, owner_id, parent_id, name, size, on_conflict, received, dek_wrapped, nonce_prefix FROM uploads WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&app.db)
    .await?
    .ok_or_else(AppError::not_found)?;
    if row.user_id != s.user.id {
        return Err(AppError::not_found());
    }
    Ok(row)
}

pub async fn status(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<UploadState>> {
    let row = own_upload(&app, &s, id).await?;
    Ok(Json(UploadState {
        id,
        size: row.size,
        received: row.received,
        chunk_size: CHUNK,
    }))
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
    let _busy = Busy::take(&app, id)?;
    let row = own_upload(&app, &s, id).await?;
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
        return Ok(Json(UploadState {
            id,
            size: row.size,
            received: row.received,
            chunk_size: CHUNK,
        }));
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
    let mut file = tokio::io::BufWriter::with_capacity(4 * SEALED_CHUNK, {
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
    Ok(Json(UploadState {
        id,
        size: row.size,
        received: received as i64,
        chunk_size: CHUNK,
    }))
}

async fn write_chunk(
    file: &mut tokio::io::BufWriter<tokio::fs::File>,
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
    let _busy = Busy::take(&app, id)?;
    let row = own_upload(&app, &s, id).await?;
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
    let (owner_id, parent_id) =
        writable_target(&app, &s.user, row.parent_id, Some(row.owner_id)).await?;
    if owner_id != row.owner_id {
        return Err(AppError::forbidden());
    }

    let existing = name_taken(&app, owner_id, parent_id, &row.name).await?;
    let (name, replace) = match (existing, row.on_conflict.as_str()) {
        (None, _) => (row.name.clone(), None),
        (Some((item_id, kind)), "replace") if kind == "file" => (row.name.clone(), Some(item_id)),
        (Some(_), "rename") => (free_name(&app, owner_id, parent_id, &row.name).await?, None),
        _ => return Err(AppError::name_conflict()),
    };

    app.storage.commit_upload(id).await?;
    let result = finish(&app, &s, &row, owner_id, parent_id, &name, replace).await;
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
        Actor::User(&s.user),
        &client,
        action,
        &name,
        Outcome::Ok,
        json!({"id": item_id, "size": row.size}),
    )
    .await;
    Ok(Json(get_item(&app, item_id).await?))
}

async fn finish(
    app: &AppState,
    s: &Session,
    row: &UploadRow,
    owner_id: Uuid,
    parent_id: Option<Uuid>,
    name: &str,
    replace: Option<Uuid>,
) -> AppResult<(Uuid, Vec<Uuid>)> {
    let mut tx = app.db.begin().await?;
    let item_id = match replace {
        Some(item_id) => item_id,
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
    let old_versions: Vec<Uuid> =
        sqlx::query_scalar("DELETE FROM versions WHERE item_id = $1 RETURNING id")
            .bind(item_id)
            .fetch_all(&mut *tx)
            .await?;
    sqlx::query("INSERT INTO versions (id, item_id, size, dek_wrapped, nonce_prefix, created_by) VALUES ($1, $2, $3, $4, $5, $6)")
        .bind(row.id)
        .bind(item_id)
        .bind(row.size)
        .bind(&row.dek_wrapped)
        .bind(&row.nonce_prefix)
        .bind(s.user.id)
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
    tx.commit().await?;
    Ok((item_id, old_versions))
}

pub async fn cancel(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let _busy = Busy::take(&app, id)?;
    own_upload(&app, &s, id).await?;
    sqlx::query("DELETE FROM uploads WHERE id = $1")
        .bind(id)
        .execute(&app.db)
        .await?;
    app.storage.remove_upload(id).await;
    Ok(StatusCode::NO_CONTENT)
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
