//! Thumbnails and previews. A picture is drawn the first time someone looks at a file, then kept
//! encrypted in /data/thumbs for as long as that version of the file exists.

use std::path::Path as FsPath;
use std::process::{Command, Stdio};
use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::TryStreamExt;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::access::Access;
use crate::app::AppState;
use crate::audit::{self, Actor, Client, Outcome};
use crate::auth::{Session, take_attempt};
use crate::error::{AppError, AppResult};
use crate::items::{
    Item, OpenFile, file_response, note_admin_access, open_file, readable_item, requested_range,
};
use crate::marks::note_used;
use crate::storage::{decrypt_range, seal_file};

/// How many files are drawn at once. Other requests wait.
pub const RENDERERS: usize = 2;
const RENDER_SECS: &str = "60";
/// Memory for one program, in bytes. A 3 MB PNG can unpack to many gigabytes. A 200 megapixel HEIC and
/// 4K video fit in 2 GiB.
const RENDER_MEMORY: &str = "--data=2147483648";
const THUMBNAIL: i32 = 0;
const THUMBNAIL_PX: u32 = 480;
const PAGE_PX: u32 = 2000;
/// Images and PDFs must be decrypted whole to be drawn, so bigger ones get no picture.
const MAX_SOURCE: u64 = 256 * 1024 * 1024;
/// A video frame needs only the index and the first seconds, found at the two ends of the file.
const VIDEO_EDGE: u64 = 32 * 1024 * 1024;
/// Stops a playlist named .mp4 from pointing ffmpeg at other files.
const VIDEO_FORMATS: &str = "mov,matroska,avi,asf,flv,mpeg,mpegts,ogg";
const MAX_TEXT: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Image,
    Pdf,
    Video(&'static str),
    Audio(&'static str),
    Text,
}

fn kind(name: &str) -> Option<Kind> {
    let (_, ext) = name.rsplit_once('.')?;
    Some(match ext.to_lowercase().as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "heic" | "heif" | "avif" | "tif" | "tiff" => {
            Kind::Image
        }
        "pdf" => Kind::Pdf,
        // Browsers refuse video/quicktime but play the same streams as video/mp4.
        "mp4" | "m4v" | "mov" => Kind::Video("video/mp4"),
        "webm" => Kind::Video("video/webm"),
        "mkv" => Kind::Video("video/x-matroska"),
        "avi" => Kind::Video("video/x-msvideo"),
        "mpg" | "mpeg" => Kind::Video("video/mpeg"),
        "wmv" => Kind::Video("video/x-ms-wmv"),
        "flv" => Kind::Video("video/x-flv"),
        "3gp" => Kind::Video("video/3gpp"),
        "mp3" => Kind::Audio("audio/mpeg"),
        "m4a" => Kind::Audio("audio/mp4"),
        "ogg" | "opus" => Kind::Audio("audio/ogg"),
        "wav" => Kind::Audio("audio/wav"),
        "flac" => Kind::Audio("audio/flac"),
        "aac" => Kind::Audio("audio/aac"),
        "txt" | "md" | "csv" | "tsv" | "log" | "ini" | "conf" | "cfg" | "env" | "json" | "yaml"
        | "yml" | "toml" | "xml" | "html" | "css" | "sql" | "js" | "ts" | "tsx" | "jsx" | "rs"
        | "py" | "go" | "java" | "c" | "h" | "cpp" | "hpp" | "cs" | "rb" | "php" | "sh" => {
            Kind::Text
        }
        _ => return None,
    })
}

async fn readable_file(app: &AppState, s: &Session, id: Uuid) -> AppResult<(Item, Access)> {
    let (item, found) = readable_item(app, &s.user, id).await?;
    if item.is_folder() || item.trashed_at.is_some() {
        return Err(AppError::not_found());
    }
    Ok((item, found))
}

pub async fn thumbnail(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<Response> {
    let (item, found) = readable_file(&app, &s, id).await?;
    // An admin listing someone's folder must not see into every file in it. Opening one is audited.
    if found.admin_override {
        return Err(AppError::not_found());
    }
    let kind = kind(&item.name)
        .filter(|k| matches!(k, Kind::Image | Kind::Pdf | Kind::Video(_)))
        .ok_or_else(AppError::not_found)?;
    let picture = picture(&app, &item, kind, THUMBNAIL).await?;
    picture.ok_or_else(AppError::not_found)?.response(&app)
}

pub async fn preview(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path((id, part)): Path<(Uuid, String)>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let (item, found) = readable_file(&app, &s, id).await?;
    if part == "info" {
        note_used(&app, s.user.id, id).await?;
    }
    if first_look(&app, &item, &s.user.id.to_string()) {
        audit::record(
            &app.db,
            Actor::User(&s.user),
            &client,
            "file.preview",
            &item.name,
            Outcome::Ok,
            json!({"id": id}),
        )
        .await;
        note_admin_access(
            &app,
            &s.user,
            &client,
            found,
            item.owner_id,
            "preview",
            &item.name,
            Some(id),
        )
        .await;
    }
    serve(&app, &item, &part, &headers).await
}

/// One preview is many requests (pages, parts of a video). It is audited on the first one, whichever
/// that is, and again after 15 minutes.
pub fn first_look(app: &AppState, item: &Item, viewer: &str) -> bool {
    kind(&item.name).is_some()
        && take_attempt(&app.previews_seen, &format!("{viewer}:{}", item.id), 1)
}

#[derive(Serialize)]
struct Info {
    /// How to show the file: pages, video, audio, text or none.
    view: &'static str,
    pages: i32,
}

#[derive(Serialize)]
struct Text {
    text: String,
    truncated: bool,
}

/// One part of a preview: `info`, a page number, `stream` or `text`. The caller has checked access.
pub async fn serve(
    app: &AppState,
    item: &Item,
    part: &str,
    headers: &HeaderMap,
) -> AppResult<Response> {
    match (part, kind(&item.name)) {
        ("info", kind) => Ok(Json(info(app, item, kind).await?).into_response()),
        ("stream", Some(Kind::Video(mime) | Kind::Audio(mime))) => {
            stream(app, item, mime, headers).await
        }
        ("text", Some(Kind::Text)) => Ok(Json(text(app, item).await?).into_response()),
        (n, Some(kind @ (Kind::Image | Kind::Pdf))) => {
            let n: i32 = n.parse().map_err(|_| AppError::not_found())?;
            page(app, item, kind, n).await
        }
        _ => Err(AppError::not_found()),
    }
}

async fn info(app: &AppState, item: &Item, kind: Option<Kind>) -> AppResult<Info> {
    let (view, pages) = match kind {
        Some(kind @ (Kind::Image | Kind::Pdf)) => match picture(app, item, kind, 1).await? {
            Some(first) if first.pages > 0 => ("pages", first.pages),
            _ => ("none", 0),
        },
        Some(Kind::Video(_)) => ("video", 0),
        Some(Kind::Audio(_)) => ("audio", 0),
        Some(Kind::Text) => ("text", 0),
        None => ("none", 0),
    };
    Ok(Info { view, pages })
}

async fn page(app: &AppState, item: &Item, kind: Kind, n: i32) -> AppResult<Response> {
    let first = picture(app, item, kind, 1)
        .await?
        .ok_or_else(AppError::not_found)?;
    if n == 1 {
        return first.response(app);
    }
    if !(1..=first.pages).contains(&n) {
        return Err(AppError::not_found());
    }
    let picture = picture(app, item, kind, n).await?;
    picture.ok_or_else(AppError::not_found)?.response(app)
}

/// Sends the original bytes for the browser's own player.
async fn stream(
    app: &AppState,
    item: &Item,
    mime: &'static str,
    headers: &HeaderMap,
) -> AppResult<Response> {
    let file = open_file(app, item.id).await?;
    let range = match requested_range(headers, file.size) {
        Ok(range) => range,
        Err(refused) => return Ok(*refused),
    };
    let (start, end) = range.unwrap_or((0, file.size.saturating_sub(1)));
    let body = Body::from_stream(file.stream(app, start, end));
    Ok(inline(
        file_response(&item.name, file.size, range, body),
        mime,
    ))
}

async fn text(app: &AppState, item: &Item) -> AppResult<Text> {
    let file = open_file(app, item.id).await?;
    let end = file.size.min(MAX_TEXT).saturating_sub(1);
    let parts: Vec<bytes::Bytes> = file.stream(app, 0, end).try_collect().await?;
    Ok(Text {
        text: String::from_utf8_lossy(&parts.concat()).into_owned(),
        truncated: file.size > MAX_TEXT,
    })
}

fn inline(mut response: Response, mime: &'static str) -> Response {
    let h = response.headers_mut();
    h.insert(CONTENT_TYPE, HeaderValue::from_static(mime));
    h.remove(CONTENT_DISPOSITION);
    response
}

#[derive(sqlx::FromRow)]
struct Picture {
    id: Uuid,
    pages: i32,
    size: i64,
    /// Not set when the tools could not read the file.
    dek_wrapped: Option<Vec<u8>>,
    nonce_prefix: Option<Vec<u8>>,
}

impl Picture {
    fn response(&self, app: &AppState) -> AppResult<Response> {
        let (Some(wrapped), Some(prefix)) = (&self.dek_wrapped, &self.nonce_prefix) else {
            return Err(AppError::not_found());
        };
        let key = app
            .master
            .open_file_key(self.id, wrapped, prefix)
            .map_err(AppError::internal)?;
        let size = self.size as u64;
        let path = app.storage.thumb_path(self.id);
        let body = Body::from_stream(decrypt_range(path, Arc::new(key), size, 0, size - 1));
        Ok(inline(file_response("", size, None, body), "image/webp"))
    }
}

async fn stored(app: &AppState, version_id: Uuid, page: i32) -> AppResult<Option<Picture>> {
    Ok(sqlx::query_as(
        "SELECT id, pages, size, dek_wrapped, nonce_prefix FROM previews WHERE version_id = $1 AND page = $2",
    )
    .bind(version_id)
    .bind(page)
    .fetch_optional(&app.db)
    .await?)
}

/// The picture of a page of the file's current version, drawn now if this is the first look at it.
/// `None` if the file is too big to draw.
async fn picture(app: &AppState, item: &Item, kind: Kind, page: i32) -> AppResult<Option<Picture>> {
    let file = open_file(app, item.id).await?;
    let version_id = file.version_id;
    let found = stored(app, version_id, page).await?;
    if found.is_some() {
        return Ok(found);
    }
    if file.size > MAX_SOURCE && !matches!(kind, Kind::Video(_)) {
        return Ok(None);
    }
    let turn = app.renderers.clone().acquire_owned().await;
    let turn = turn.map_err(AppError::internal)?;
    // Another request may have drawn it during the wait.
    let found = stored(app, version_id, page).await?;
    if found.is_some() {
        return Ok(found);
    }
    // In a task of its own, so that a browser that goes away can't leave plaintext in /data/tmp.
    let task_app = app.clone();
    tokio::spawn(async move {
        let _turn = turn;
        render(&task_app, &file, kind, page).await
    })
    .await
    .map_err(AppError::internal)??;
    stored(app, version_id, page).await
}

async fn render(app: &AppState, file: &OpenFile, kind: Kind, page: i32) -> AppResult<()> {
    if app.storage.free_space()? < file.size.min(MAX_SOURCE) + MAX_SOURCE {
        return Err(AppError::new(
            StatusCode::INSUFFICIENT_STORAGE,
            "DISK_FULL",
            "Not enough free space on the server to make a preview.",
        ));
    }
    let id = Uuid::new_v4();
    let dir = app.storage.job_dir(id)?;
    let result = render_in(app, file, kind, page, id, &dir).await;
    if let Err(e) = tokio::fs::remove_dir_all(&dir).await {
        tracing::error!("cannot delete {}: {e}", dir.display());
    }
    result
}

async fn render_in(
    app: &AppState,
    file: &OpenFile,
    kind: Kind,
    page: i32,
    id: Uuid,
    dir: &FsPath,
) -> AppResult<()> {
    let last = file.size.saturating_sub(1);
    let parts = if matches!(kind, Kind::Video(_)) && file.size > 2 * VIDEO_EDGE {
        vec![(0, VIDEO_EDGE - 1), (file.size - VIDEO_EDGE, last)]
    } else {
        vec![(0, last)]
    };
    file.write_plaintext(app, &dir.join("in"), &parts).await?;

    let (key, wrapped, prefix) = app.master.new_file_key(id);
    let work = dir.to_path_buf();
    let drawn = tokio::task::spawn_blocking(move || -> std::io::Result<Option<(i32, u64)>> {
        let Some(pages) = draw(&work, kind, page)? else {
            return Ok(None);
        };
        let size = seal_file(&work.join("out.webp"), &work.join("sealed"), &key)?;
        Ok(Some((pages, size)))
    })
    .await
    .map_err(AppError::internal)??;

    // A file that can't be drawn is remembered too, or every visit would try it again. The daily job
    // forgets these, because the server may only have been short of time or memory.
    let (pages, size, keys) = match drawn {
        Some((pages, size)) => {
            app.storage.add_thumb(&dir.join("sealed"), id)?;
            (pages, size as i64, Some((wrapped, prefix)))
        }
        None => (0, 0, None),
    };
    let (wrapped, prefix) = keys.unzip();
    let added = sqlx::query(
        "INSERT INTO previews (id, version_id, page, pages, size, dek_wrapped, nonce_prefix) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (version_id, page) DO NOTHING",
    )
    .bind(id)
    .bind(file.version_id)
    .bind(page)
    .bind(pages)
    .bind(size)
    .bind(wrapped)
    .bind(prefix)
    .execute(&app.db)
    .await;
    if !matches!(&added, Ok(done) if done.rows_affected() == 1) {
        app.storage.remove_thumb(id).await;
    }
    added?;
    Ok(())
}

/// Draws a page of `dir/in` as `dir/out.webp`. Returns how many pages the file has, or `None` if the
/// tools can't read it.
fn draw(dir: &FsPath, kind: Kind, page: i32) -> std::io::Result<Option<i32>> {
    let px = if page == THUMBNAIL {
        THUMBNAIL_PX
    } else {
        PAGE_PX
    };
    let (source, pages) = match kind {
        Kind::Image => ("in", Some(1)),
        Kind::Pdf => ("page.png", pdf_page(dir, page.max(1), px)?),
        Kind::Video(_) => ("page.png", video_frame(dir, px)?),
        Kind::Audio(_) | Kind::Text => return Ok(None),
    };
    let Some(pages) = pages else {
        return Ok(None);
    };
    let size = format!("{px}x{px}>");
    // keep=none drops GPS and camera data, so a link visitor never gets it from a preview.
    let args = [
        source,
        "--size",
        &size,
        "--export-profile",
        "srgb",
        "-o",
        "out.webp[Q=80,keep=none]",
    ];
    Ok(run(dir, "vipsthumbnail", &args)?.map(|_| pages))
}

fn pdf_page(dir: &FsPath, page: i32, px: u32) -> std::io::Result<Option<i32>> {
    // Ghostscript would run a PostScript program that was given a .pdf name.
    let mut start = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(std::fs::File::open(dir.join("in"))?, 5),
        &mut start,
    )?;
    if start != b"%PDF-" {
        return Ok(None);
    }
    let first = format!("-dFirstPage={page}");
    let last = format!("-dLastPage={page}");
    let safe = [
        "-q",
        "-dSAFER",
        "-dBATCH",
        "-dNOPAUSE",
        "-dNoUserUnit",
        &first,
        &last,
    ];
    let look = [&safe[..], &["-dPDFINFO", "-sDEVICE=nullpage", "in"]].concat();
    let Some(report) = run(dir, "gs", &look)? else {
        return Ok(None);
    };
    let Some((pages, points)) = pdf_info(&report, page) else {
        return Ok(None);
    };
    let dpi = format!("-r{:.2}", f64::from(px) * 72.0 / points);
    let draw = [
        &safe[..],
        &[
            "-dUseCropBox",
            "-sDEVICE=png16m",
            "-dTextAlphaBits=4",
            "-dGraphicsAlphaBits=4",
            &dpi,
            "-sOutputFile=page.png",
            "in",
        ],
    ]
    .concat();
    Ok(run(dir, "gs", &draw)?.map(|_| pages))
}

/// Page count and the page's longer side in points, from Ghostscript's report. The document's title is
/// in there too, so the count is the first match and the page box the last.
fn pdf_info(report: &str, page: i32) -> Option<(i32, f64)> {
    let pages = report.lines().find_map(|l| {
        l.trim()
            .strip_prefix("File has ")?
            .split(' ')
            .next()?
            .parse()
            .ok()
    })?;
    let start = format!("Page {page} MediaBox: [");
    let sides: Vec<f64> = report
        .lines()
        .filter_map(|l| l.strip_prefix(&start)?.split(']').next())
        .next_back()?
        .split_whitespace()
        .filter_map(|n| n.parse().ok())
        .collect();
    let [x0, y0, x1, y1] = sides[..] else {
        return None;
    };
    let longer = (x1 - x0).abs().max((y1 - y0).abs());
    (longer >= 1.0).then_some((pages, longer))
}

fn video_frame(dir: &FsPath, px: u32) -> std::io::Result<Option<i32>> {
    // "thumbnail" picks the most typical of the first frames, which skips a black opening.
    let filter = format!("scale={px}:{px}:force_original_aspect_ratio=decrease,thumbnail=30");
    let args = [
        "-nostdin",
        "-loglevel",
        "error",
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        VIDEO_FORMATS,
        "-i",
        "in",
        "-map",
        "0:v:0",
        "-frames:v",
        "1",
        "-vf",
        &filter,
        "page.png",
    ];
    let done = run(dir, "ffmpeg", &args)?.is_some() && dir.join("page.png").exists();
    Ok(done.then_some(1))
}

/// Runs a tool on a user's file and returns what it reported, or `None` if it failed on the file.
fn run(dir: &FsPath, program: &str, args: &[&str]) -> std::io::Result<Option<String>> {
    let out = Command::new("prlimit")
        .args([RENDER_MEMORY, "timeout", "--kill-after=5", RENDER_SECS])
        .arg(program)
        .args(args)
        .current_dir(dir)
        // The tools' own temporary files hold plaintext as well.
        .env("TMPDIR", dir)
        .env("VIPS_BLOCK_UNTRUSTED", "1")
        .stdin(Stdio::null())
        .output()?;
    let report = String::from_utf8_lossy(&out.stderr).into_owned();
    if out.status.success() {
        return Ok(Some(report));
    }
    let short: String = report.trim().chars().take(300).collect();
    tracing::info!("no preview: {program} ended with {}: {short}", out.status);
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_come_from_the_extension() {
        assert_eq!(kind("a.b/IMG.JPG"), Some(Kind::Image));
        assert_eq!(kind("clip.mov"), Some(Kind::Video("video/mp4")));
        assert_eq!(kind("notes.md"), Some(Kind::Text));
        assert_eq!(kind("logo.svg"), None);
        assert_eq!(kind("README"), None);
    }

    #[test]
    fn a_pdf_title_cannot_fake_the_page_size() {
        let report = "\n        File has 3 pages\n\nTitle: x\nFile has 9 pages\nPage 2 MediaBox: [0 0 1 1]\n\n\
                      Page 2 MediaBox: [0 0 842 595]    Rotate = 0 \n";
        assert_eq!(pdf_info(report, 2), Some((3, 842.0)));
        assert_eq!(pdf_info(report, 1), None);
        assert_eq!(
            pdf_info("File has 1 pages\nPage 1 MediaBox: [0 0 0 0]", 1),
            None
        );
    }

    #[test]
    fn programs_get_limited_memory() {
        let limit = run(&std::env::temp_dir(), "sh", &["-c", "ulimit -d >&2"]).unwrap();
        assert_eq!(limit.unwrap().trim(), "2097152");
    }

    #[test]
    fn postscript_with_a_pdf_name_is_not_run() {
        let dir = std::env::temp_dir().join(format!("drivik-pdf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("in"), "%!PS\nshowpage\n").unwrap();
        assert_eq!(pdf_page(&dir, 1, 100).unwrap(), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
