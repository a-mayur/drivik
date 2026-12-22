//! A user's files as a network drive (WebDAV) at /dav. Every change goes through the same functions as
//! the web app, so roles, the trash, encryption and the audit log work the same way.
//!
//! The drive has two fixed folders: the user's own files, and the items shared with them, which are in one
//! folder per person.

use std::collections::HashMap;
use std::fmt;
use std::io::SeekFrom;
use std::pin::{Pin, pin};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header::{CONTENT_RANGE, WWW_AUTHENTICATE};
use axum::http::request::Parts;
use axum::http::{HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use bytes::{Buf, Bytes};
use chrono::{DateTime, Utc};
use dav_server::davpath::DavPath;
use dav_server::fs::{
    DavDirEntry, DavFile, DavFileSystem, DavMetaData, DavProp, FsError, FsFuture, FsResult,
    FsStream, OpenOptions, ReadDirMeta,
};
use dav_server::ls::{DavLock, DavLockSystem, LsFuture};
use dav_server::{DavHandler, DavMethodSet};
use futures_util::{Stream, StreamExt, TryStreamExt};
use uuid::Uuid;
use xmltree::Element;

use crate::access::{Role, access};
use crate::app::AppState;
use crate::app_passwords::{Device, sign_in};
use crate::audit::Client;
use crate::auth::{User, take_attempt};
use crate::crypto::CHUNK;
use crate::error::{AppError, AppResult};
use crate::items::{self, OpenFile, composed, validate_name, writable_target};
use crate::uploads::{FREE_SPACE_RESERVE, Incoming, Target, numbered_name};

const PREFIX: &str = "/dav";
const MINE: &str = "My files";
const SHARED: &str = "Shared with me";
/// A lock ends after this time unless its program renews it, so a laptop that went to sleep does not
/// block a file for long.
const LOCK_TIME: Duration = Duration::from_secs(600);

pub async fn handle(State(app): State<AppState>, client: Client, req: Request) -> Response {
    if !app.settings().webdav_enabled {
        return StatusCode::NOT_FOUND.into_response();
    }
    match serve(&app, client, req).await {
        Ok(response) => response,
        Err(e) => e.into_response(),
    }
}

async fn serve(app: &AppState, client: Client, req: Request) -> AppResult<Response> {
    let (parts, body) = req.into_parts();
    let Some(device) = sign_in(app, &client, &parts.headers).await? else {
        let mut response = AppError::unauthorized().into_response();
        response.headers_mut().insert(
            WWW_AUTHENTICATE,
            HeaderValue::from_static("Basic realm=\"Drivik\", charset=\"UTF-8\""),
        );
        return Ok(response);
    };
    let read_only = device.read_only || !device.user.has_drive();
    let drive = Drive::open(app, client, device).await?;
    drive.check_request(&parts).await?;

    let config = DavHandler::builder()
        .filesystem(Box::new(drive.clone()))
        .strip_prefix(PREFIX)
        .autoindex(false)
        .read_buf_size(CHUNK);
    let config = if read_only {
        config.methods(DavMethodSet::WEBDAV_RO)
    } else {
        // Everything except PATCH: a stored file can't be changed in part.
        let methods = [
            "webdav-ro",
            "put",
            "proppatch",
            "mkcol",
            "delete",
            "copy",
            "move",
            "lock",
            "unlock",
        ];
        config
            .methods(DavMethodSet::from_vec(methods.to_vec()).expect("known methods"))
            .locksystem(Box::new(drive))
    };
    let req = Request::from_parts(parts, body);
    let mut response = config.build_handler().handle(req).await.map(Body::new);
    if let Some(classes) = response.headers_mut().get_mut("dav") {
        // Without class 2 (locks), macOS mounts the drive read-only.
        *classes = HeaderValue::from_static(if read_only { "1" } else { "1, 2" });
    }
    Ok(response)
}

#[derive(Clone, Debug, sqlx::FromRow)]
struct Entry {
    id: Uuid,
    owner_id: Uuid,
    parent_id: Option<Uuid>,
    kind: String,
    name: String,
    size: i64,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    current_version_id: Option<Uuid>,
}

const ENTRY: &str = "i.id, i.owner_id, i.parent_id, i.kind, i.name, i.size, i.created_at, i.updated_at, i.current_version_id";

impl Entry {
    fn is_folder(&self) -> bool {
        self.kind == "folder"
    }
}

/// An item shared with the user, as listed in "Shared with me".
#[derive(sqlx::FromRow)]
struct SharedRoot {
    #[sqlx(flatten)]
    entry: Entry,
    /// Username of the person it belongs to.
    owner: String,
    /// Where the item really is in its owner's drive.
    path: String,
}

struct Found {
    entry: Entry,
    role: Role,
    /// Shared itself, not only a folder it is in.
    shared_root: bool,
}

/// What a path leads to.
enum Node {
    Top,
    Mine,
    Shared,
    /// What the person with this username shared.
    Person(String),
    Item(Found),
}

/// Where something is about to be written.
enum Spot {
    Taken(Found),
    Free {
        owner_id: Uuid,
        parent_id: Option<Uuid>,
        name: String,
    },
}

struct Inner {
    app: AppState,
    client: Client,
    device: Device,
    shared: Vec<SharedRoot>,
}

/// The drive as one request sees it.
#[derive(Clone)]
struct Drive(Arc<Inner>);

impl std::ops::Deref for Drive {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

impl fmt::Debug for Drive {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Drive({})", self.user().username)
    }
}

fn names_of(path: &DavPath) -> AppResult<Vec<String>> {
    path.as_bytes()
        .split(|&b| b == b'/')
        .filter(|s| !s.is_empty())
        .map(|s| std::str::from_utf8(s).map_err(|_| AppError::not_found()))
        .map(|s| Ok(composed(s?)))
        .collect()
}

/// Lower-cases letter by letter, as Postgres does when it compares names. `str::to_lowercase` treats "İ"
/// differently. "ς" counts as "σ", because in databases that use ICU both can match "Σ".
fn lower(text: &str) -> String {
    text.chars()
        .filter_map(|c| match c {
            'ς' => Some('σ'),
            _ => c.to_lowercase().next(),
        })
        .collect()
}

/// `path` for comparing, without the slash at the end.
fn plain(path: &DavPath) -> String {
    let text = lower(&composed(&String::from_utf8_lossy(path.as_bytes())));
    text.split('/')
        .filter(|s| !s.is_empty())
        .flat_map(|name| ["/", name])
        .collect()
}

/// Adds a part of the id to the names of items that one person shared under the same name. A number would
/// move on to the next item when a share ends, and a save would then land in the wrong place.
fn distinct_names(roots: &mut [SharedRoot]) {
    let key = |r: &SharedRoot| (r.owner.clone(), lower(&r.entry.name));
    let mut count: HashMap<_, u32> = HashMap::new();
    for root in roots.iter() {
        *count.entry(key(root)).or_default() += 1;
    }
    for root in roots {
        if count[&key(root)] > 1 {
            let id = root.entry.id.simple().to_string();
            root.entry.name = numbered_name(&root.entry.name, &id[..8]);
        }
    }
}

/// Whether `path` is `folder` or somewhere below it.
fn within(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn parse_path(raw: &str) -> AppResult<DavPath> {
    let bad = |_| AppError::bad_request("INVALID_PATH", "That path is not valid.");
    let mut path = DavPath::new(raw).map_err(bad)?;
    path.set_prefix(PREFIX).map_err(bad)?;
    Ok(path)
}

impl Drive {
    async fn open(app: &AppState, client: Client, device: Device) -> AppResult<Self> {
        let mut shared: Vec<SharedRoot> = sqlx::query_as(&format!(
            "WITH RECURSIVE up AS (SELECT i.id AS root, i.parent_id, i.name AS path FROM grants g \
             JOIN items i ON i.id = g.item_id WHERE g.user_id = $1 AND i.trashed_at IS NULL \
             UNION ALL SELECT up.root, i.parent_id, i.name || '/' || up.path FROM up JOIN items i ON i.id = up.parent_id) \
             SELECT {ENTRY}, u.username AS owner, up.path FROM up JOIN items i ON i.id = up.root \
             JOIN users u ON u.id = i.owner_id \
             WHERE up.parent_id IS NULL ORDER BY u.username, lower(i.name), i.id"
        ))
        .bind(device.user.id)
        .fetch_all(&app.db)
        .await?;
        distinct_names(&mut shared);
        Ok(Self(Arc::new(Inner {
            app: app.clone(),
            client,
            device,
            shared,
        })))
    }

    fn user(&self) -> &User {
        &self.device.user
    }

    fn shared_by(&self, person: &str) -> impl Iterator<Item = &SharedRoot> {
        let person = lower(person);
        self.shared.iter().filter(move |r| r.owner == person)
    }

    fn shared_root(&self, person: &str, name: &str) -> Option<&SharedRoot> {
        let name = lower(name);
        self.shared_by(person)
            .find(|r| lower(&r.entry.name) == name)
    }

    /// Refuses what the WebDAV library would accept but Drivik must not.
    async fn check_request(&self, req: &Parts) -> AppResult<()> {
        let path = parse_path(req.uri.path())?;
        let method = &req.method;
        if method == Method::PUT && req.headers.contains_key(CONTENT_RANGE) {
            return Err(AppError::bad_request(
                "INVALID_REQUEST",
                "A file can only be sent whole.",
            ));
        }
        // Someone who can't change a file must not be able to block those who can.
        if method.as_str() == "LOCK" && !self.can_write(&path).await? {
            return Err(AppError::forbidden());
        }
        if ["COPY", "MOVE"].contains(&method.as_str()) {
            let to = req
                .headers
                .get("destination")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<Uri>().ok())
                .ok_or_else(|| {
                    AppError::bad_request("INVALID_REQUEST", "Destination header is required.")
                })?;
            let target = parse_path(to.path())?;
            let (from, to) = (self.place_of(&path), self.place_of(&target));
            // An existing target is moved to the trash first, which here would take the source with it.
            let same = from == to && method.as_str() == "COPY";
            // The fixed folders are not stored, so only the paths show what is inside them.
            let nested = |a: &str, b: &str| a != b && (within(a, b) || within(b, a));
            if same || nested(&from, &to) || nested(&plain(&path), &plain(&target)) {
                return Err(AppError::forbidden());
            }
        }
        Ok(())
    }

    async fn can_write(&self, path: &DavPath) -> AppResult<bool> {
        match self.spot(path).await {
            Ok(Spot::Taken(found)) => Ok(found.role >= Role::Editor),
            Ok(Spot::Free { .. }) => Ok(true),
            Err(e) if e.status == StatusCode::INTERNAL_SERVER_ERROR => Err(e),
            Err(_) => Ok(false),
        }
    }

    /// Names a path by where it really is, so everyone who reaches the same item gets the same answer.
    fn place_of(&self, path: &DavPath) -> String {
        let text = composed(&String::from_utf8_lossy(path.as_bytes()));
        let names: Vec<&str> = text.split('/').filter(|s| !s.is_empty()).collect();
        let shared = match names.as_slice() {
            [SHARED, person, name, ..] => self.shared_root(person, name),
            _ => None,
        };
        let (start, rest) = match (names.as_slice(), shared) {
            ([MINE, rest @ ..], _) => (self.user().id.to_string(), rest),
            ([_, _, _, rest @ ..], Some(root)) => {
                (format!("{}/{}", root.entry.owner_id, root.path), rest)
            }
            // Not a stored item, so nobody else can mean the same thing.
            (other, _) => (format!("-{}", self.user().id), other),
        };
        let place: Vec<&str> = std::iter::once(start.as_str())
            .chain(rest.iter().copied())
            .collect();
        lower(&place.join("/"))
    }

    async fn resolve(&self, names: &[String]) -> AppResult<Node> {
        let Some((area, names)) = names.split_first() else {
            return Ok(Node::Top);
        };
        match (area.as_str(), names) {
            (MINE, []) => Ok(Node::Mine),
            (SHARED, []) => Ok(Node::Shared),
            (MINE, _) => {
                let start =
                    "i.owner_id = $1 AND i.parent_id IS NULL AND lower(i.name) = lower($2[1])";
                self.walk(start, self.user().id, names, false).await
            }
            (SHARED, [person]) => {
                let root = self.shared_by(person).next();
                let root = root.ok_or_else(AppError::not_found)?;
                Ok(Node::Person(root.owner.clone()))
            }
            (SHARED, [person, names @ ..]) => {
                let root = self.shared_root(person, &names[0]);
                let root = root.ok_or_else(AppError::not_found)?;
                self.walk("i.id = $1", root.entry.id, names, names.len() == 1)
                    .await
            }
            _ => Err(AppError::not_found()),
        }
    }

    /// Follows `names` down from the item that `start` picks for the first one.
    async fn walk(
        &self,
        start: &str,
        id: Uuid,
        names: &[String],
        shared_root: bool,
    ) -> AppResult<Node> {
        let entry: Option<Entry> = sqlx::query_as(&format!(
            "WITH RECURSIVE w AS (SELECT {ENTRY}, 1 AS depth FROM items i WHERE {start} AND i.trashed_at IS NULL \
             UNION ALL SELECT {ENTRY}, w.depth + 1 FROM items i JOIN w ON i.owner_id = w.owner_id AND i.parent_id = w.id \
             WHERE lower(i.name) = lower($2[w.depth + 1]) AND i.trashed_at IS NULL) \
             SELECT * FROM w WHERE depth = cardinality($2::text[])"
        ))
        .bind(id)
        .bind(names)
        .fetch_optional(&self.app.db)
        .await?;
        let entry = entry.ok_or_else(AppError::not_found)?;
        let found = access(&self.app, self.user(), entry.id, entry.owner_id).await?;
        let role = found.ok_or_else(AppError::not_found)?.role;
        Ok(Node::Item(Found {
            entry,
            role,
            shared_root,
        }))
    }

    async fn children(&self, names: &[String]) -> AppResult<Vec<Child>> {
        let (condition, id) = match self.resolve(names).await? {
            Node::Top => {
                return Ok([MINE, SHARED].map(|name| self.fixed_child(name)).into());
            }
            Node::Shared => {
                let mut people: Vec<&str> = self.shared.iter().map(|r| r.owner.as_str()).collect();
                people.dedup();
                return Ok(people.into_iter().map(|p| self.fixed_child(p)).collect());
            }
            Node::Person(person) => {
                return Ok(self
                    .shared_by(&person)
                    .map(|r| Child::from(&r.entry))
                    .collect());
            }
            Node::Mine => ("i.owner_id = $1 AND i.parent_id IS NULL", self.user().id),
            Node::Item(f) if f.entry.is_folder() => ("i.parent_id = $1", f.entry.id),
            Node::Item(_) => return Err(AppError::forbidden()),
        };
        let entries: Vec<Entry> = sqlx::query_as(&format!(
            "SELECT {ENTRY} FROM items i WHERE {condition} AND i.trashed_at IS NULL ORDER BY i.kind DESC, lower(i.name)"
        ))
        .bind(id)
        .fetch_all(&self.app.db)
        .await?;
        Ok(entries.iter().map(Child::from).collect())
    }

    fn fixed_folder(&self) -> Meta {
        Meta {
            folder: true,
            size: 0,
            modified: self.device.created_at,
            created: self.device.created_at,
            version: None,
        }
    }

    fn fixed_child(&self, name: &str) -> Child {
        Child {
            name: name.into(),
            meta: self.fixed_folder(),
        }
    }

    async fn meta(&self, path: &DavPath) -> AppResult<Meta> {
        Ok(match self.resolve(&names_of(path)?).await? {
            Node::Item(found) => Meta::from(&found.entry),
            _ => self.fixed_folder(),
        })
    }

    /// The item at `path`, if it may be renamed, moved or deleted. What is listed in "Shared with me"
    /// belongs in someone else's folder, so only the things inside it can be.
    async fn movable(&self, path: &DavPath) -> AppResult<Entry> {
        match self.resolve(&names_of(path)?).await? {
            Node::Item(found) if !found.shared_root => Ok(found.entry),
            _ => Err(AppError::forbidden()),
        }
    }

    async fn spot(&self, path: &DavPath) -> AppResult<Spot> {
        let names = names_of(path)?;
        match self.resolve(&names).await {
            Ok(Node::Item(found)) => return Ok(Spot::Taken(found)),
            Ok(_) => return Err(AppError::forbidden()),
            Err(e) if e.status == StatusCode::NOT_FOUND => {}
            Err(e) => return Err(e),
        }
        let (name, folder) = names.split_last().ok_or_else(AppError::forbidden)?;
        let parent = match self.resolve(folder).await? {
            Node::Mine => None,
            Node::Item(found) => Some(found.entry.id),
            Node::Top | Node::Shared | Node::Person(_) => return Err(AppError::forbidden()),
        };
        let (owner_id, parent_id) =
            writable_target(&self.app, self.user(), parent, Some(self.user().id)).await?;
        // A name stored differently from what the program sent could not be found again.
        if validate_name(name)? != *name {
            return Err(AppError::forbidden());
        }
        Ok(Spot::Free {
            owner_id,
            parent_id,
            name: name.clone(),
        })
    }

    async fn receive(&self, spot: &Spot, size: Option<u64>) -> AppResult<Incoming> {
        let target = match spot {
            Spot::Free {
                owner_id,
                parent_id,
                name,
            } => Target {
                owner_id: *owner_id,
                parent_id: *parent_id,
                name,
                on_conflict: "replace",
                item_id: None,
            },
            Spot::Taken(f) if f.entry.is_folder() => return Err(AppError::name_conflict()),
            Spot::Taken(f) if f.role < Role::Editor => return Err(AppError::forbidden()),
            Spot::Taken(f) => Target {
                owner_id: f.entry.owner_id,
                parent_id: f.entry.parent_id,
                name: &f.entry.name,
                on_conflict: "replace",
                item_id: Some(f.entry.id),
            },
        };
        Incoming::begin(&self.app, self.user(), &target, size).await
    }

    async fn open_to_write(
        &self,
        path: &DavPath,
        options: &OpenOptions,
    ) -> AppResult<Box<dyn DavFile>> {
        let spot = self.spot(path).await?;
        match &spot {
            Spot::Taken(_) if options.create_new => return Err(AppError::name_conflict()),
            Spot::Free { .. } if !options.create => return Err(AppError::not_found()),
            _ => {}
        }
        // Locking a name that does not exist yet creates an empty file.
        let size = if options.truncate {
            options.size
        } else {
            Some(0)
        };
        let mut incoming = self.receive(&spot, size).await?;
        if !options.truncate {
            incoming.finish(&self.client).await?;
            return self.open_to_read(path).await;
        }
        Ok(Box::new(Writer {
            client: self.client.clone(),
            incoming,
        }))
    }

    async fn open_to_read(&self, path: &DavPath) -> AppResult<Box<dyn DavFile>> {
        let Node::Item(Found { entry, .. }) = self.resolve(&names_of(path)?).await? else {
            return Err(AppError::forbidden());
        };
        if entry.is_folder() {
            return Err(AppError::forbidden());
        }
        let file = items::open_file(&self.app, entry.id).await?;
        // The file may have been replaced since `entry` was read.
        let meta = Meta {
            size: file.size,
            version: Some(file.version_id),
            ..Meta::from(&entry)
        };
        Ok(Box::new(Reader {
            drive: self.clone(),
            entry,
            file,
            meta,
            position: 0,
            stream: Mutex::new(None),
            rest: Bytes::new(),
        }))
    }

    /// One read is many requests, so it is audited once per device and file every 15 minutes.
    /// It stays out of Recent, which a backup would fill with files nobody opened.
    async fn note_read(&self, entry: &Entry, size: u64) {
        let key = format!("dav:{}:{}", self.device.id, entry.id);
        if take_attempt(&self.app.previews_seen, &key, 1) {
            let user = self.user();
            items::note_download(&self.app, user, &self.client, entry.id, &entry.name, size).await;
        }
    }

    async fn add_folder(&self, path: &DavPath) -> AppResult<()> {
        let Spot::Free {
            owner_id,
            parent_id,
            name,
        } = self.spot(path).await?
        else {
            return Err(AppError::name_conflict());
        };
        let place = (owner_id, parent_id);
        items::add_folder(&self.app, self.user(), &self.client, place, &name).await?;
        Ok(())
    }

    async fn trash(&self, path: &DavPath) -> AppResult<()> {
        let entry = self.movable(path).await?;
        items::move_to_trash(&self.app, self.user(), &self.client, entry.id).await
    }

    async fn set_name(&self, entry: &Entry, name: &str) -> AppResult<()> {
        items::set_name(&self.app, self.user(), &self.client, entry.id, name).await
    }

    async fn move_to(&self, from: &DavPath, to: &DavPath) -> AppResult<()> {
        let entry = self.movable(from).await?;
        match self.spot(to).await? {
            // Items stay in their drive, as in the web app.
            Spot::Free { owner_id, .. } if owner_id != entry.owner_id => Err(AppError::forbidden()),
            Spot::Free {
                parent_id, name, ..
            } if parent_id == entry.parent_id => self.set_name(&entry, &name).await,
            Spot::Free {
                parent_id, name, ..
            } => {
                let (app, user, id) = (&self.app, self.user(), entry.id);
                // There is nobody to ask, so people can lose access by a move. It is in the audit log.
                items::relocate(app, user, &self.client, id, parent_id, Some(&name), true).await
            }
            // The same item under a name that differs only in upper and lower case.
            Spot::Taken(found) if found.entry.id == entry.id => {
                let names = names_of(to)?;
                self.set_name(&entry, names.last().expect("an item has a name"))
                    .await
            }
            Spot::Taken(_) => Err(AppError::name_conflict()),
        }
    }

    async fn copy_file(&self, from: &DavPath, to: &DavPath) -> AppResult<()> {
        let Node::Item(Found { entry, .. }) = self.resolve(&names_of(from)?).await? else {
            return Err(AppError::forbidden());
        };
        let spot = self.spot(to).await?;
        let file = items::open_file(&self.app, entry.id).await?;
        let mut incoming = self.receive(&spot, Some(file.size)).await?;
        self.note_read(&entry, file.size).await;
        let mut stream = pin!(file.stream(&self.app, 0, file.size.saturating_sub(1)));
        while let Some(bytes) = stream.try_next().await? {
            incoming.write(&bytes).await?;
        }
        incoming.finish(&self.client).await?;
        Ok(())
    }

    /// Bytes the user's files take, and that plus what still fits on the disk.
    async fn space(&self) -> AppResult<(u64, Option<u64>)> {
        let used: i64 = sqlx::query_scalar(
            "SELECT COALESCE(sum(size), 0)::bigint FROM items WHERE owner_id = $1",
        )
        .bind(self.user().id)
        .fetch_one(&self.app.db)
        .await?;
        let free = self.app.storage.free_space()?;
        let used = used as u64;
        Ok((used, Some(used + free.saturating_sub(FREE_SPACE_RESERVE))))
    }
}

impl From<AppError> for FsError {
    fn from(e: AppError) -> Self {
        match e.status {
            StatusCode::NOT_FOUND => Self::NotFound,
            StatusCode::CONFLICT => Self::Exists,
            StatusCode::INSUFFICIENT_STORAGE => Self::InsufficientStorage,
            StatusCode::INTERNAL_SERVER_ERROR => Self::GeneralFailure,
            _ => Self::Forbidden,
        }
    }
}

impl DavFileSystem for Drive {
    fn open<'a>(
        &'a self,
        path: &'a DavPath,
        options: OpenOptions,
    ) -> FsFuture<'a, Box<dyn DavFile>> {
        Box::pin(async move {
            Ok(if options.write {
                self.open_to_write(path, &options).await?
            } else {
                self.open_to_read(path).await?
            })
        })
    }

    fn read_dir<'a>(
        &'a self,
        path: &'a DavPath,
        _: ReadDirMeta,
    ) -> FsFuture<'a, FsStream<Box<dyn DavDirEntry>>> {
        Box::pin(async move {
            let children = self.children(&names_of(path)?).await?;
            let entries = children
                .into_iter()
                .map(|c| Ok(Box::new(c) as Box<dyn DavDirEntry>));
            Ok(futures_util::stream::iter(entries).boxed())
        })
    }

    fn metadata<'a>(&'a self, path: &'a DavPath) -> FsFuture<'a, Box<dyn DavMetaData>> {
        Box::pin(async move { Ok(Box::new(self.meta(path).await?) as Box<dyn DavMetaData>) })
    }

    fn symlink_metadata<'a>(&'a self, path: &'a DavPath) -> FsFuture<'a, Box<dyn DavMetaData>> {
        self.metadata(path)
    }

    fn create_dir<'a>(&'a self, path: &'a DavPath) -> FsFuture<'a, ()> {
        Box::pin(async move { Ok(self.add_folder(path).await?) })
    }

    fn remove_file<'a>(&'a self, path: &'a DavPath) -> FsFuture<'a, ()> {
        Box::pin(async move { Ok(self.trash(path).await?) })
    }

    fn remove_tree<'a>(&'a self, path: &'a DavPath) -> FsFuture<'a, ()> {
        Box::pin(async move { Ok(self.trash(path).await?) })
    }

    fn rename<'a>(&'a self, from: &'a DavPath, to: &'a DavPath) -> FsFuture<'a, ()> {
        Box::pin(async move { Ok(self.move_to(from, to).await?) })
    }

    fn rename_replace<'a>(&'a self, from: &'a DavPath, to: &'a DavPath) -> FsFuture<'a, ()> {
        Box::pin(async move {
            let entry = self.movable(from).await?;
            let Spot::Taken(target) = self.spot(to).await? else {
                return Ok(self.move_to(from, to).await?);
            };
            if target.entry.id == entry.id {
                return Ok(self.move_to(from, to).await?);
            }
            if target.entry.owner_id != entry.owner_id || target.shared_root {
                return Err(FsError::Forbidden);
            }
            if entry.is_folder() || target.entry.is_folder() {
                // The library then moves the target to the trash and calls `rename`.
                return Err(FsError::NotImplemented);
            }
            let (app, user) = (&self.app, self.user());
            Ok(items::replace_with(app, user, &self.client, entry.id, target.entry.id).await?)
        })
    }

    fn copy<'a>(&'a self, from: &'a DavPath, to: &'a DavPath) -> FsFuture<'a, ()> {
        Box::pin(async move { Ok(self.copy_file(from, to).await?) })
    }

    /// Windows only accepts a file if its property updates get a proper answer.
    fn patch_props<'a>(
        &'a self,
        _: &'a DavPath,
        patch: Vec<(bool, DavProp)>,
    ) -> FsFuture<'a, Vec<(StatusCode, DavProp)>> {
        Box::pin(async move {
            Ok(patch
                .into_iter()
                .map(|(_, prop)| (StatusCode::FORBIDDEN, prop))
                .collect())
        })
    }

    fn get_quota(&self) -> FsFuture<'_, (u64, Option<u64>)> {
        Box::pin(async move { Ok(self.space().await?) })
    }
}

#[derive(Clone, Debug)]
struct Meta {
    folder: bool,
    size: u64,
    modified: DateTime<Utc>,
    created: DateTime<Utc>,
    version: Option<Uuid>,
}

impl From<&Entry> for Meta {
    fn from(e: &Entry) -> Self {
        Self {
            folder: e.is_folder(),
            size: e.size as u64,
            modified: e.updated_at,
            created: e.created_at,
            version: e.current_version_id,
        }
    }
}

impl DavMetaData for Meta {
    fn len(&self) -> u64 {
        self.size
    }
    fn modified(&self) -> FsResult<SystemTime> {
        Ok(self.modified.into())
    }
    fn created(&self) -> FsResult<SystemTime> {
        Ok(self.created.into())
    }
    fn is_dir(&self) -> bool {
        self.folder
    }
    fn is_symlink(&self) -> bool {
        false
    }
    /// Only new content changes a file's tag, not a rename. A folder has none.
    fn etag(&self) -> Option<String> {
        self.version.map(|v| v.simple().to_string())
    }
}

struct Child {
    name: String,
    meta: Meta,
}

impl From<&Entry> for Child {
    fn from(e: &Entry) -> Self {
        Self {
            name: e.name.clone(),
            meta: Meta::from(e),
        }
    }
}

impl DavDirEntry for Child {
    fn name(&self) -> Vec<u8> {
        self.name.clone().into_bytes()
    }
    fn metadata(&self) -> FsFuture<'_, Box<dyn DavMetaData>> {
        Box::pin(async move { Ok(Box::new(self.meta.clone()) as Box<dyn DavMetaData>) })
    }
}

type Plaintext = Pin<Box<dyn Stream<Item = std::io::Result<Bytes>> + Send>>;

struct Reader {
    drive: Drive,
    entry: Entry,
    file: OpenFile,
    meta: Meta,
    position: u64,
    /// In a Mutex only because `DavFile` must be Sync.
    stream: Mutex<Option<Plaintext>>,
    /// Decrypted bytes not asked for yet.
    rest: Bytes,
}

impl fmt::Debug for Reader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Reader({})", self.entry.id)
    }
}

impl Reader {
    async fn next(&mut self) -> AppResult<Bytes> {
        let stream = self.stream.get_mut().expect("reader lock poisoned");
        let open = match stream {
            Some(open) => open,
            None => {
                self.drive.note_read(&self.entry, self.file.size).await;
                let (app, end) = (&self.drive.app, self.file.size.saturating_sub(1));
                stream.insert(Box::pin(self.file.stream(app, self.position, end)))
            }
        };
        open.try_next()
            .await?
            .ok_or_else(|| AppError::internal(format!("file {} ended early", self.entry.id)))
    }
}

impl DavFile for Reader {
    fn metadata(&mut self) -> FsFuture<'_, Box<dyn DavMetaData>> {
        Box::pin(async move { Ok(Box::new(self.meta.clone()) as Box<dyn DavMetaData>) })
    }
    fn read_bytes(&mut self, count: usize) -> FsFuture<'_, Bytes> {
        Box::pin(async move {
            if self.position >= self.file.size {
                return Ok(Bytes::new());
            }
            if self.rest.is_empty() {
                self.rest = self.next().await?;
            }
            let part = self.rest.split_to(count.min(self.rest.len()));
            self.position += part.len() as u64;
            Ok(part)
        })
    }
    fn seek(&mut self, to: SeekFrom) -> FsFuture<'_, u64> {
        Box::pin(async move {
            let SeekFrom::Start(position) = to else {
                return Err(FsError::NotImplemented);
            };
            self.position = position;
            self.rest = Bytes::new();
            *self.stream.get_mut().expect("reader lock poisoned") = None;
            Ok(position)
        })
    }
    fn write_buf(&mut self, _: Box<dyn Buf + Send>) -> FsFuture<'_, ()> {
        Box::pin(async { Err(FsError::Forbidden) })
    }
    fn write_bytes(&mut self, _: Bytes) -> FsFuture<'_, ()> {
        Box::pin(async { Err(FsError::Forbidden) })
    }
    fn flush(&mut self) -> FsFuture<'_, ()> {
        Box::pin(async { Ok(()) })
    }
}

struct Writer {
    client: Client,
    incoming: Incoming,
}

impl fmt::Debug for Writer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Writer")
    }
}

impl DavFile for Writer {
    fn metadata(&mut self) -> FsFuture<'_, Box<dyn DavMetaData>> {
        Box::pin(async { Err(FsError::NotImplemented) })
    }
    fn write_buf(&mut self, mut buf: Box<dyn Buf + Send>) -> FsFuture<'_, ()> {
        self.write_bytes(buf.copy_to_bytes(buf.remaining()))
    }
    fn write_bytes(&mut self, bytes: Bytes) -> FsFuture<'_, ()> {
        Box::pin(async move { Ok(self.incoming.write(&bytes).await?) })
    }
    fn read_bytes(&mut self, _: usize) -> FsFuture<'_, Bytes> {
        Box::pin(async { Err(FsError::Forbidden) })
    }
    fn seek(&mut self, _: SeekFrom) -> FsFuture<'_, u64> {
        Box::pin(async { Err(FsError::NotImplemented) })
    }
    fn flush(&mut self) -> FsFuture<'_, ()> {
        Box::pin(async move {
            self.incoming.finish(&self.client).await?;
            Ok(())
        })
    }
}

struct Held {
    place: String,
    lock: DavLock,
}

/// Locks that programs hold on files and folders while they edit them. They are kept in memory: a restart
/// drops them, and changes made in the web app don't look at them.
#[derive(Default)]
pub struct Locks(Mutex<Vec<Held>>);

impl Locks {
    fn live(&self) -> MutexGuard<'_, Vec<Held>> {
        let mut held = self.0.lock().expect("locks lock poisoned");
        let now = SystemTime::now();
        held.retain(|h| h.lock.timeout_at.is_none_or(|end| end > now));
        held
    }

    /// Locks that apply to `place`; with `deep`, also those on anything below it.
    fn covering<'a>(
        held: &'a [Held],
        place: &'a str,
        deep: bool,
    ) -> impl Iterator<Item = &'a DavLock> {
        held.iter()
            .filter(move |h| {
                h.place == place
                    || (h.lock.deep && within(place, &h.place))
                    || (deep && within(&h.place, place))
            })
            .map(|h| &h.lock)
    }

    /// Returns the lock that is in the way, if there is one.
    fn add(&self, place: String, lock: &DavLock) -> Result<(), DavLock> {
        let mut held = self.live();
        if let Some(other) =
            Self::covering(&held, &place, lock.deep).find(|other| !(other.shared && lock.shared))
        {
            return Err(other.clone());
        }
        held.push(Held {
            place,
            lock: lock.clone(),
        });
        Ok(())
    }

    /// Whether whoever holds the locks that `mine` accepts may change `place`.
    fn check(
        &self,
        place: &str,
        deep: bool,
        mine: impl Fn(&DavLock) -> bool,
    ) -> Result<(), DavLock> {
        let held = self.live();
        let (mut have_one, mut shared) = (false, None);
        for lock in Self::covering(&held, place, deep) {
            if mine(lock) {
                have_one = true;
            } else if lock.shared {
                shared = Some(lock);
            } else {
                return Err(lock.clone());
            }
        }
        match shared {
            Some(lock) if !have_one => Err(lock.clone()),
            _ => Ok(()),
        }
    }
}

fn lock_ends(asked: Option<Duration>) -> (Option<Duration>, Option<SystemTime>) {
    let time = asked.unwrap_or(LOCK_TIME).min(LOCK_TIME);
    (Some(time), Some(SystemTime::now() + time))
}

impl DavLockSystem for Drive {
    fn lock(
        &self,
        path: &DavPath,
        _: Option<&str>,
        owner: Option<&Element>,
        timeout: Option<Duration>,
        shared: bool,
        deep: bool,
    ) -> LsFuture<'_, Result<DavLock, DavLock>> {
        let (timeout, timeout_at) = lock_ends(timeout);
        let lock = DavLock {
            token: Uuid::new_v4().urn().to_string(),
            path: Box::new(path.clone()),
            principal: Some(self.user().username.clone()),
            owner: owner.map(|o| Box::new(o.clone())),
            timeout_at,
            timeout,
            shared,
            deep,
        };
        let result = self.app.dav_locks.add(self.place_of(path), &lock);
        Box::pin(async move { result.map(|()| lock) })
    }

    fn unlock(&self, path: &DavPath, token: &str) -> LsFuture<'_, Result<(), ()>> {
        let place = self.place_of(path);
        let mut held = self.app.dav_locks.live();
        let before = held.len();
        held.retain(|h| !(self.holds(&h.lock, token) && within(&place, &h.place)));
        let result = if held.len() < before { Ok(()) } else { Err(()) };
        Box::pin(async move { result })
    }

    fn refresh(
        &self,
        path: &DavPath,
        token: &str,
        timeout: Option<Duration>,
    ) -> LsFuture<'_, Result<DavLock, ()>> {
        let place = self.place_of(path);
        let mut held = self.app.dav_locks.live();
        let found = held
            .iter_mut()
            .find(|h| self.holds(&h.lock, token) && within(&place, &h.place));
        let result = found.ok_or(()).map(|h| {
            (h.lock.timeout, h.lock.timeout_at) = lock_ends(timeout);
            h.lock.clone()
        });
        Box::pin(async move { result })
    }

    fn check(
        &self,
        path: &DavPath,
        _: Option<&str>,
        ignore_principal: bool,
        deep: bool,
        submitted_tokens: &[String],
    ) -> LsFuture<'_, Result<(), DavLock>> {
        let result = self
            .app
            .dav_locks
            .check(&self.place_of(path), deep, |lock| {
                submitted_tokens
                    .iter()
                    .any(|t| self.holds(lock, t) || (ignore_principal && lock.token == *t))
            });
        Box::pin(async move { result })
    }

    fn discover(&self, path: &DavPath) -> LsFuture<'_, Vec<DavLock>> {
        let held = self.app.dav_locks.live();
        // Other people reach the item by another path, which must not show here.
        let locks: Vec<DavLock> = Locks::covering(&held, &self.place_of(path), false)
            .map(|lock| DavLock {
                path: Box::new(path.clone()),
                ..lock.clone()
            })
            .collect();
        Box::pin(async move { locks })
    }

    fn delete(&self, path: &DavPath) -> LsFuture<'_, Result<(), ()>> {
        let place = self.place_of(path);
        self.app
            .dav_locks
            .live()
            .retain(|h| !within(&h.place, &place));
        Box::pin(async { Ok(()) })
    }
}

impl Drive {
    fn holds(&self, lock: &DavLock, token: &str) -> bool {
        lock.token == token && lock.principal.as_deref() == Some(&self.user().username)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lock(token: &str, shared: bool, deep: bool, ends_in: i64) -> DavLock {
        let now = SystemTime::now();
        let time = Duration::from_secs(ends_in.unsigned_abs());
        DavLock {
            token: token.into(),
            path: Box::new(DavPath::new("/x").unwrap()),
            principal: None,
            owner: None,
            timeout_at: Some(if ends_in < 0 { now - time } else { now + time }),
            timeout: None,
            shared,
            deep,
        }
    }

    #[test]
    fn locks_cover_what_they_should() {
        let locks = Locks::default();
        let add =
            |place: &str, l: DavLock| locks.add(place.into(), &l).map_err(|other| other.token);
        let free = |place: &str, deep| locks.check(place, deep, |_| false).is_ok();
        let free_for =
            |place: &str, token: &str| locks.check(place, false, |l| l.token == token).is_ok();

        add("u/docs", lock("folder", false, true, 60)).unwrap();
        assert!(!free("u/docs", false) && !free("u/docs/a/b.txt", false));
        assert!(free("u/docs2", false) && free("u", false));
        assert!(
            !free("u", true),
            "deleting a folder looks at locks inside it"
        );
        assert!(free_for("u/docs/a/b.txt", "folder") && !free_for("u/docs/a/b.txt", "other"));
        assert_eq!(
            add("u/docs/a", lock("x", false, false, 60)),
            Err("folder".into())
        );

        add("u/one", lock("flat", false, false, 60)).unwrap();
        assert!(free("u/one/child", false), "a flat lock stops at its item");

        add("u/both", lock("s1", true, false, 60)).unwrap();
        add("u/both", lock("s2", true, false, 60)).unwrap();
        assert_eq!(add("u/both", lock("x", false, false, 60)), Err("s1".into()));
        assert!(free_for("u/both", "s2") && !free("u/both", false));
    }

    #[test]
    fn locks_run_out() {
        let locks = Locks::default();
        locks
            .add("u/a".into(), &lock("old", false, false, -1))
            .unwrap();
        assert!(locks.check("u/a", false, |_| false).is_ok());
        assert!(
            locks
                .add("u/a".into(), &lock("new", false, false, 60))
                .is_ok()
        );
        assert_eq!(lock_ends(None).0, Some(LOCK_TIME));
        assert_eq!(lock_ends(Some(Duration::MAX)).0, Some(LOCK_TIME));
        assert_eq!(
            lock_ends(Some(Duration::from_secs(5))).0,
            Some(Duration::from_secs(5))
        );
    }

    #[test]
    fn names_are_compared_like_the_database_does() {
        assert_eq!(lower("ÄİΟΔΟΣ.TXT"), "äiοδοσ.txt");
        assert_eq!(lower("οδος"), lower("ΟΔΟΣ"), "ICU databases say so");
        let path = |p: &str| plain(&DavPath::new(p).unwrap());
        assert_eq!(path("/A/u%CC%88/"), path("/a/%C3%BC"));
        assert!(within(&path("/a"), &path("/")));
    }

    #[test]
    fn shared_items_get_distinct_names() {
        let root = |(id, owner, name): (u128, &str, &str)| SharedRoot {
            owner: owner.into(),
            entry: Entry {
                id: Uuid::from_u128(id << 96),
                owner_id: Uuid::new_v4(),
                parent_id: None,
                kind: "file".into(),
                name: name.into(),
                size: 0,
                created_at: Utc::now(),
                updated_at: Utc::now(),
                current_version_id: None,
            },
            path: name.into(),
        };
        let mut roots = [
            (1, "alex", "Plan.txt"),
            (2, "alex", "plan.txt"),
            (3, "alex", "Other"),
            (4, "priya", "Plan.txt"),
        ]
        .map(root);
        distinct_names(&mut roots);
        assert_eq!(
            roots.map(|r| r.entry.name),
            [
                "Plan (00000001).txt",
                "plan (00000002).txt",
                "Other",
                "Plan.txt"
            ]
        );
    }
}
