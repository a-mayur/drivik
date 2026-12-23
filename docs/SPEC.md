# Drivik — self-hosted private drive (design spec)

Status: v0.1 (Core), v0.2 (Sharing), v0.3 (Shrink), v0.4 (Browse), v0.5 (WebDAV) and v0.6 (History) are implemented. Later sections describe the planned versions in [section 13](#13-versions).

Decisions made while building v0.2:

- `view` links (preview only) move to v0.4, which adds previews. v0.2 has `download`, `edit` and `file_drop` links.
- New shares show as a count badge on **Shared with me**, not as a notification list.
- People are picked by exact username; there is no user directory for regular users.
- Folder links download one file at a time; there is no "download all" zip.
- An item added to a shared folder belongs to the folder's owner, not to whoever uploaded it, so a folder's contents
  always live in one drive. `versions.created_by` records who uploaded it.
- Link downloads always send the whole file (no `Range`). A download counts when it starts, even if the visitor stops
  it early, so stopping just before the end cannot get around the limit.
- Links stop working while their owner's account is disabled.
- When a user is moved to Read-only, nobody can change the files in their drive (they stay readable and shared).
- Link pages have no "branding" setting.

Decisions made while building v0.3:

- Shrinking is per file. The upload option is a **Shrink after upload** level in the **+** menu, remembered per
  browser and **Off** by default, instead of a dialog on every upload. Files already stored are shrunk from their menu.
- Minifold v0.3.1 adds the `lib` target, moves `HwAccel` into `engines`, and adds `engines::has_engine`. With
  `shrink_generic_zstd` off, a file without an engine ends as `no_gain` ("Kept") without running zstd.
- A shrunk file cannot be shrunk again (`ALREADY_SHRUNK`) until its original is restored, so originals never chain.
- A job runs only if its file is not in the trash, still has the version it was queued for, and its owner is not
  Read-only. Otherwise it fails with a note and nothing changes. Free space is checked against this job and the
  others running.
- Owners and editors can download and restore a kept original. If the original's name is taken by then, it gets a
  numbered name. Since v0.6 this is part of the version list.
- Kept originals are purged by the cleanup job once `keep_until` passes. `versions.shrunk_from` is set to NULL when the
  original goes.
- Job statuses are `queued`, `running`, `done`, `no_gain`, `failed` and `cancelled`. Jobs left `running` at shutdown
  are queued again at the next start.
- The runtime image is `debian:trixie-slim` with minifold's apt packages: about 270 MB to download, 1 GB on disk.

Decisions made while building v0.4:

- Thumbnails and preview pages are drawn the first time someone looks, not after upload, so there is no thumbnail
  queue. They are kept encrypted in `/data/thumbs` under a key of their own, for as long as that version of the file
  exists. Files the tools can't read are remembered and tried again after a day. Missing picture files, as after a
  restore without `/data/thumbs`, are drawn again.
- They are WebP, 480 pixels for thumbnails and 2000 for pages, without the original's metadata. Pictures and PDFs over
  256 MiB have none. For a video thumbnail only the first and last 32 MiB of the file are decrypted.
- Two files are drawn at once, each with a limit of 60 seconds and 2 GiB of memory per program.
- Video and audio play from the original file. Nothing is converted; if the browser can't play it, the preview says so.
- **Recent** lists files the user opened, downloaded or uploaded. **Recent** and **Starred** cover the user's own and
  shared items.
- Activity comes from the audit log. Owners, editors and admins see it, viewers do not, and it has no IP addresses.
- Opening a file is audited as `file.preview` (`link.preview` for link visitors), once per viewer and file every 15
  minutes. An admin opening a file they were not given also writes `admin.access`. Admins see no thumbnails in another
  user's drive, because listing a folder would otherwise show them every picture in it.
- `view`, `download` and `edit` links have previews, but a link with a download limit has none, because a video or text
  preview sends the content without counting. For the same reason a `view` link can't have a download limit.
- Search results, Recent and Starred name an item's parent folder only if the user can open that folder.

Decisions made while building v0.5:

- The drive has two fixed folders, **My files** and **Shared with me**. **Shared with me** has one folder per person,
  named after their username, so a path can't start to lead to another person's file when a share ends. Items that one
  person shared under the same name get a part of their id added. Admins do not see other drives over WebDAV.
- Names are stored in Unicode form NFC, and paths and searches are converted to it, because macOS can send an accented
  letter as two characters. The update converts existing names; one that is then taken gets a number.
- Files that a device only reads are audited but not added to **Recent**, which a backup would fill.
- WebDAV is off after an install or upgrade. `/dav` then answers 404.
- Changing the account password, an admin reset, **Sign out everywhere** and disabling the account revoke all app
  passwords of that user.
- Refused WebDAV sign-ins don't count toward the sign-in limit per address, because a device that keeps sending a
  revoked password would lock out everyone behind it. App passwords have 120 random bits. At most 20 refusals per
  address are audited every 15 minutes.
- Read-only users and read-only app passwords only get the reading methods.
- Every change uses the web app's functions: DELETE moves to the trash, PUT replaces a file's content, and MOVE of a
  file over a file keeps the target's id, shares and links. Moves between two drives are refused.
- Locks are kept in memory for at most 10 minutes unless renewed, and belong to the item, not the path, so two people
  who reach a shared file by different paths see each other's lock. The web app does not check them.
- Custom WebDAV properties and changed file dates are refused. PATCH and partial PUT are refused too: a stored file
  can't be changed in part.
- Helper files that macOS and Windows write are stored like any other file.
- Files opened from `/dav` get a `sandbox` Content Security Policy, so a shared HTML file can't run scripts.
- HTTP/2 receive windows are 4 MiB instead of 1 MiB. Uploads from browsers and WebDAV programs were held back by them.

Decisions made while building v0.6:

- Every replacement keeps the old content as a version: web uploads, WebDAV saves, and a file moved over another. Each
  version is stored whole. Differences would save little on compressed files, and one damaged piece could break several
  versions.
- `version_keep_days` (0 to 365, default 30) counts from the moment a version was replaced, and `version_keep_count` (1
  to 100, default 20) limits the versions per file, because a program that saves often would otherwise fill the disk.
  Both apply at every save and in the cleanup job. 0 days turns history off and deletes the old versions.
- Empty versions are not kept, since many programs save an empty file first. This replaces the trash copy from v0.5.
- Restoring makes the old version current and turns the current one into an old version. The version being restored is
  made current before the limits apply, so a full list can't delete it.
- `versions.name` holds the name a file had. A restore uses it only when the file's ending differs, which happens after a
  shrink.
- An original keeps its own time limit (`keep_until`). One without a limit becomes an ordinary old version when its file
  is replaced. When its shrunk copy is restored, `original_policy` applies to it again.
- Only owners, editors and admins see, download and restore versions. Until v0.5, viewers could also download a shrunk
  file's original.
- Not included: comparing versions, naming them, or deleting a single one.

---

## 1. Goal

A lightweight, self-hosted file drive for about 10 users and several TB of data. Users can store, browse, share and shrink files. It runs as one Docker container next to a Postgres container on Unraid (x86_64) and on ARM64 hosts.

Privacy is the first priority:

- No data reaches anyone outside the server's authenticated users without admin approval.
- The app makes **no outbound network connections**. That means no telemetry, no update checks, no CDN, no web fonts, no ACME and no email.
- File contents are encrypted at rest.

## 2. Inputs and decisions

| # | Topic | Decision |
|---|---|---|
| 1–3 | Shrinking | Uses minifold's engines (see section 8). The admin chooses what happens to originals. |
| 4 | Scale | About 10 users. TBs of data. |
| 5 | Hardware | Target: Ryzen 5 4600G (6c/12t, Vega iGPU), 16 GB RAM, 8 TB. Images for `linux/amd64` and `linux/arm64`. |
| 6 | Storage | A plain host path, e.g. `/mnt/user/drive`, mapped to `/data`. |
| 7 | Database | Postgres only. Either a new Postgres container next to the app, or an existing Postgres the user already runs (section 14). |
| 8 | Stack | Rust backend + TypeScript/Lit frontend (see the correction in section 3). |
| 9 | Clients | Web only in v1. |
| 10 | WebDAV | Yes, from v0.5. |
| 11 | Share-link options | All of them: expiry, password, view / download / edit, upload-only file drop, download limit. |
| 12 | Public links | Every link needs admin approval. |
| 13 | Internal sharing | User to user, with no approval. |
| 14 | Permissions | Roles Admin / User / Read-only, plus per-item ACL roles owner / editor / viewer. No groups. |
| 15 | Quotas | None. |
| 16 | Auth | Local username + password. **No 2FA for now** (decided; TOTP moves to a later version). No SSO, no passkeys. |
| 17 | Audit log | Yes. |
| 18 | Encryption | At rest, server-side key. |
| 19 | Egress | No outbound connections of any kind. Covers share links too. |
| 20 | TLS | The app serves TLS itself. |
| 21 | Features | Delivered in versions (section 13). |

### Definition: "data leaves the platform"

Data leaves the platform when file content, file names or metadata reach anyone who is **not a signed-in user of this server**. Some actions do not count as data leaving:

- A signed-in user downloads or previews something they have access to.
- A signed-in user shares something with another user.

Decided: only public links need approval. Signed-in users download freely.

## 3. Design constraints

1. **Material 3 Expressive on the web.** Google's `@material/web` (Lit) library is in maintenance mode. It does not implement the M3 Expressive components, which exist only for Android (Compose and Views). Option (a) therefore becomes:
   - Lit for components.
   - Hand-written Material 3 Expressive CSS: tokens, shapes, spring motion, button groups and the wavy progress indicator.
   - Color schemes from `material-color-utilities`, the way minifold already does it (`tools/gen-palettes.mjs` writes `web/palettes.json`).
   
   We do **not** depend on `@material/web`. The web app is built this way.
2. **"Lightweight" vs. minifold.** The Rust binary and its idle memory stay small: under 100 MB RSS is the target. Shrinking uses ffmpeg, Ghostscript, libvips, qpdf, pngquant and gifsicle as external programs, so the runtime image is several hundred MB, like minifold's. That is the cost of in-format compression.
3. **TLS without outbound access.** Let's Encrypt (ACME) needs outbound access and is not allowed. The app either uses a cert and key you provide, or generates a self-signed cert on first start. Browsers warn about self-signed certs until you install the cert or use your own CA.
4. **WebDAV passwords.** WebDAV clients save the password on the device. WebDAV uses per-user **app passwords** instead of the account password, so a lost laptop or phone can be cut off alone. They can be revoked one by one and limited to read-only.
5. **"View-only" links.** A browser has to receive the bytes to show a preview. Turning download off removes the download button and the original-file endpoint, and previews are served as rendered images or streams. A determined viewer can still capture what they see. This is a limit of the web, not a bug.
6. **Server-side encryption limits.** The key is on the same server as the data. Encryption at rest protects against:
   - a stolen or discarded data disk
   - leaked backups of `/data`
   - someone browsing `/mnt/user/drive` on the host
   
   It does **not** protect against someone who controls the running server. Decided: the key is a file in `/config`.

## 4. Architecture

```
 Browser (LAN / VPN)                    Anonymous link visitor
        │ HTTPS :8443                            │ HTTPS :8443 /s/<token>
        ▼                                        ▼
┌──────────────────────── drivik container ────────────────────────┐
│ axum + rustls                                                        │
│  ├─ /            embedded web UI (Lit bundle, fonts, icons)           │
│  ├─ /api/v1      JSON API (session cookie + CSRF header)              │
│  ├─ /dav         WebDAV (app passwords)                               │
│  └─ /s/<token>   public link pages (approved links only)              │
│ services: auth · items/ACL · blobs (encrypt/decrypt) · shares ·      │
│           approvals · audit · previews · jobs (shrink, purge)         │
│ minifold engines (library) ── ffmpeg, gs, vips, qpdf … (processes)    │
└───────────┬───────────────────────────────┬──────────────────────────┘
            │ sqlx (internal Docker network)│ files
            ▼                               ▼
     postgres:18 container          /data  (= /mnt/user/drive)
     (no outbound network)          /config (= appdata: key, TLS, setup)
```

- One Rust binary. The UI is built into it with `include_bytes!`, as in minifold.
- Postgres runs as its own container on a Docker network with `internal: true`, so the database has no route outside.
- Background jobs run in the app process, with a Postgres-backed queue (`SELECT … FOR UPDATE SKIP LOCKED`). There is no Redis and no worker container.

### Crates (backend)

| Need | Crate |
|---|---|
| HTTP | `axum 0.8`, `tokio`, `tower-http` |
| TLS | `axum-server` with `rustls`, `rcgen` (self-signed cert) |
| DB | `sqlx` (postgres, migrations, offline query check) |
| Passwords | `argon2` (argon2id) |
| Encryption | `chacha20poly1305` (XChaCha20-Poly1305) |
| WebDAV | `dav-server` (custom `DavFileSystem` over our encrypted store) |
| Shrinking | `minifold` (git dependency, lib target; see section 8) |
| Misc | `uuid`, `serde`, `tracing`, `infer`, `rand` |

### Frontend

- TypeScript and Lit, bundled with `esbuild` at build time only. There are no runtime CDN calls.
- Roboto woff2 files and Material Symbols are inlined as SVG paths. Minifold's `web/icons.js` approach is reused.
- Strict CSP: `default-src 'self'; img-src 'self' blob:; media-src 'self' blob:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'`.

## 5. Storage and encryption

### Layout on disk (`/data`)

```
/data/blobs/<aa>/<bb>/<blob-uuid>     encrypted file content (no user names on disk)
/data/thumbs/<aa>/<bb>/<blob-uuid>    encrypted thumbnails/previews, by preview id
/data/uploads/<upload-uuid>           encrypted chunks of in-progress uploads
/data/tmp/                            0700, plaintext only while a shrink job runs or a preview is drawn; wiped on start
/config/master.key                    0600, 32 bytes
/config/tls/{cert.pem,key.pem}        provided or self-signed
```

### Encryption scheme

- **Master key (KEK):** 32 random bytes. It is created on first start in `/config/master.key`, or set by the admin.
- **Per-version data key (DEK):** 32 random bytes. It is wrapped with the KEK using XChaCha20-Poly1305 and stored in Postgres (`versions.dek_wrapped`).
- **Content:** The plaintext is split into 1 MiB chunks. Each chunk is sealed with XChaCha20-Poly1305:
  - nonce = 16-byte random prefix + 8-byte chunk counter
  - AAD = blob id + chunk index + last-chunk flag
  
  This stops chunks from being reordered or truncated. It also lets the server decrypt only the chunks it needs for HTTP Range requests, such as video seeking and resumed downloads.
- **Overhead:** 16 bytes per MiB.
- **Encrypted at rest:** file content, thumbnails and previews, and uploads in progress.
- **Plaintext in Postgres:** file names, folder tree, sizes, MIME types, ACLs and the audit log. Decided: names stay plaintext. They are needed for search, sorting and WebDAV listings. See Q4.
- **Key rotation (v1.0):** A new KEK rewraps all DEKs, which takes seconds. File content is not re-encrypted.

> **Warning.** Losing `master.key` means losing every file, with no recovery. A backup needs **all three parts**: Postgres, `/data` and `master.key`. Store `master.key` somewhere other than the data disk.

### Uploads

- The upload API is resumable and chunked:
  - `POST /api/v1/uploads` creates an upload with its name, size and parent folder.
  - `PUT /api/v1/uploads/{id}` sends a chunk, with `Upload-Offset`.
  - `POST /api/v1/uploads/{id}/complete` finishes it.
- Chunks are encrypted as they arrive. Plaintext never touches the disk.
- Stalled uploads are purged after 24 h.
- The server checks free space before accepting an upload, and fails fast with `DISK_FULL`.
- Names must be unique within a folder. A conflict returns `NAME_CONFLICT`, and the UI offers "Keep both" (`name (1).ext`) or "Replace" (adds a new version).

## 6. Users, roles and permissions

### Roles (one per user)

| Role | Own drive | Upload / edit | Share internally | Request public links | Admin portal |
|---|---|---|---|---|---|
| Admin | yes, and **every user's files** | yes | yes | yes, needs approval (same queue) | yes |
| User | yes | yes | yes | yes, needs approval | no |
| Read-only | no | no | no | no | no |

A Read-only user only sees items shared with them as **viewer**, and can download them. If a Read-only user is given editor on an item, the role caps it to viewer.

### Item ACL

- Grants are rows of (item, user, role), where the role is `editor` or `viewer`.
- Every item has exactly one owner: its creator, or a new owner set by an admin.
- Grants on a folder apply to everything inside it.
- Effective role = the highest of: owner, a direct grant, or a grant on any ancestor folder.

| Action | viewer | editor | owner |
|---|---|---|---|
| List, preview, download | ✓ | ✓ | ✓ |
| Upload, rename, move inside, new version, shrink | | ✓ | ✓ |
| Trash / restore | | ✓ | ✓ |
| Share internally, request links | | ✓ | ✓ |
| Change owner, delete forever | | | ✓ (or admin) |

- **Admin-managed shared folders:** an admin creates a top-level folder in the admin portal and grants users roles on it. The admin owns it. It is an ordinary folder with no special type.
- **Access view (admin):** a folder tree showing who has which role on each item, where the role comes from (direct or inherited), and every active link. Admins can add or remove grants from this view.
- **Moving items:** moving an item outside a shared folder drops the inherited grants. The UI warns before the move.

**Admins can open everything.** Decided: an admin can browse, preview and download every user's files, including private ones, without a grant. The admin portal's Access page opens any folder. Every admin access to a file the admin has no grant on is written to the audit log as `admin.access`, so users can be told it is visible.

> **Warning.** This means every admin account can read every file. With no 2FA in v1, an admin password is the key to everything. Use a long unique password for admin accounts, and give the Admin role to as few people as possible.

## 7. Sharing

### Internal sharing (no approval)

- Owners and editors share with users by username, as viewer or editor.
- The recipient sees the item in **Shared with me** and gets an in-app notification. There is no email, because email would mean outbound access.
- Every grant and every revoke is written to the audit log.

### Share links (every link needs admin approval)

A link points to one file or one folder.

| Option | Values |
|---|---|
| Access | `view` (preview only; no download limit), `download`, `edit` (folder: upload, rename, delete inside), `file_drop` (folder: upload only; visitors cannot list it) |
| Expiry | date and time, required. The admin sets a maximum (default 30 days). |
| Password | optional. The admin can make it required. Stored as argon2id. |
| Download limit | optional N. Each download counts once when it starts. |

Lifecycle:

```
draft ─request─▶ pending ─approve─▶ active ─▶ expired | exhausted | revoked
                     └──reject (reason)──▶ rejected
```

- The approval covers the exact settings that were approved. Any change to access, expiry, password or limit returns the link to `pending`.
- The owner, an editor of the item, or an admin can revoke a link at any time.
- The link token is 32 random bytes in base64url. It is stored encrypted with the KEK so the owner can copy it again later. Lookup uses a SHA-256 index of the token.
- The URL is `https://<host>/s/<token>`.
- The public page sends:
  - `X-Robots-Tag: noindex`
  - `Referrer-Policy: no-referrer`
  - `Cache-Control: no-store`
- Each link and each IP gets 10 wrong passwords per 15 min, then a lockout.
- Every view, download, upload and failed password is audited, with IP and user agent.
- The admin approval queue shows:
  - the item and its path
  - who asked and their reason (a required note)
  - the requested settings
  - a preview of what will be exposed (for a folder: item count and total size)

Decided: links requested by an admin go through the same queue. An admin may approve their own request. It is recorded as self-approved in the audit log and the approvals history.

## 8. Shrinking with minifold

### Facts from the minifold repo (v0.3.0)

- `engines::process(input, output, Options { level, strip_metadata, fast }, hw, &Control)` compresses one file. It blocks, and returns an `Outcome` with `output_size`, `no_gain`, `rename` and `note`.
- Supported formats, each kept in its own format:
  - JPEG, PNG, WebP, GIF, HEIC, AVIF, TIFF
  - BMP, which becomes PNG
  - PDF
  - MP4, MOV, MKV, WebM
- Any other file becomes zstd output named `.zst`.
- Levels are `low`, `medium`, `high` and `extra`. Most formats are **lossy from `medium` up**. PNG stays lossless through `medium`. TIFF and the lossless WebP path are always lossless.
- Metadata stripping (GPS, camera, PDF author) is on by default.
- Hardware video encoding: NVENC, QSV or VA-API. VA-API covers your 4600G's Vega iGPU through `/dev/dri`.
- Minifold had no lib target up to v0.3.0. v0.3.1 adds it.

### Integration (one way)

1. **Minifold change:** add a `lib` target that exposes `engines`, `level`, `error` and the `storage::remove_if_exists` helper the engines use. `main.rs` then uses the lib. This changes no behavior. I will not touch your repo until you say so.
2. Drivik depends on it as `minifold = { git = "https://github.com/a-mayur/minifold", tag = "vX.Y.Z" }`. The build fetches it, then pins it in `Cargo.lock`. The runtime makes no network calls.
3. The Drivik runtime image installs the same apt packages as minifold's Dockerfile. `engines::check_tools()` runs at startup, and the app fails fast if a tool is missing.

There is no sidecar container: that would mean a second Unraid template and plaintext files crossing a network.

### Flow

1. A user picks **Shrink** when uploading, or later from a file's menu. They choose a level, and the default comes from the admin settings.
2. A job is queued. With `N` = `shrink_workers`, `N` jobs run at a time.
3. The worker decrypts the current version to `/data/tmp/<job>`, mode 0600.
4. The worker calls `engines::process` and encrypts the output as a new blob.
5. The worker wipes the tmp files, on success and on failure.
6. If the result is `no_gain` or `Unchanged`, the original stays and the user sees the note.
7. Otherwise the output becomes the current version. `rename` is applied, e.g. `scan.bmp` becomes `scan.png`.
8. The original is handled by the admin's `original_policy`.

### Admin settings for shrinking

| Setting | Values | Default |
|---|---|---|
| `shrink_enabled` | on / off | on |
| `shrink_default_level` | low / medium / high / extra | low (lossless or near-lossless for most types) |
| `original_policy` | `keep` (original stays as the previous version) · `replace` (original deleted when the job succeeds) · `keep_days` (original kept N days, then purged) | `keep_days` |
| `original_keep_days` | 1–365 | 30 |
| `strip_metadata` | on / off | on |
| `shrink_generic_zstd` | on / off: shrink unsupported types into `.zst` files, which users must decompress to open | **off** |
| `shrink_workers` | 1–6 | 1 |
| `hw_accel` | off / vaapi / qsv / nvenc (only the ones detected at startup) | off |

- The upload dialog says when a level is lossy for the selected files.
- The file details panel shows original size, new size, the percentage saved and minifold's note.

## 9. Authentication and sessions

- **First start:** if no admin exists, the server prints a one-time **setup code** in the container log. `/setup` asks for that code, then creates the first admin with a password. No credentials go in the Unraid template.
- **Passwords:** argon2id (m=64 MiB, t=3, p=1). Minimum 12 characters. No other complexity rules. The admin sets a temporary password for a new user, who must change it at first sign-in.
- **2FA:** none in v1 (decided). The `users` table keeps no TOTP columns until 2FA is added; adding it later is a migration, not a redesign.
- **Sessions:**
  - Stored in Postgres. The cookie is a random 32 bytes, flagged `HttpOnly; Secure; SameSite=Strict`.
  - Idle timeout: 12 h, set by the admin. Absolute timeout: 7 d.
  - Users can see and revoke their own sessions. Admins can revoke anyone's.
- **CSRF:** `SameSite=Strict`, plus every write call must send the `X-Drivik: 1` header and an `Origin` check.
- **Brute force:** 5 failures per account in 15 min locks the account for 15 min. A per-IP limit also applies. Lockouts are audited.
- **App passwords (WebDAV):** 24 random characters, shown once, stored hashed. Each has a name, a last-used time and an optional read-only flag.

> **Warning.** With password-only sign-in, one guessed or reused password exposes that user's files, and for an admin, every file. Keep the server reachable only on your LAN or over a VPN. Do not forward port 8443 to the internet until 2FA is added. Public share links are the exception: they are meant to be reached from outside, and are gated by approval, expiry and optional password.

## 10. Audit log

- Append-only table. A trigger rejects every `UPDATE` and `DELETE` on it, so app bugs cannot change history. This works the same on a new or an existing Postgres. It does not stop a Postgres superuser, who can drop the trigger.
- Each row records: time, actor (user, link or system), IP, user agent, action, target item or user, result (ok / denied / failed) and details as JSON.
- Recorded actions:
  - sign in (ok and failed), sessions, lockouts
  - `admin.access`: an admin opens a file they have no grant on
  - user create / update / disable, role changes
  - upload, download, preview, rename, move, trash, restore, delete forever
  - ACL grant / revoke, link request / approve / reject / revoke / access
  - settings changes, shrink jobs, key rotation
- The admin view has filters (user, action, date, item) and CSV export.
- Retention is set by the admin (default 365 days). A daily job purges old rows. Purging is the one delete allowed: the purge job sets a transaction-local flag that the trigger checks.

## 11. Admin portal

| Page | Contents |
|---|---|
| Overview | Storage used and free, file count, users, pending approvals, running jobs, warnings (self-signed cert, key backup reminder, a missing tool or GPU) |
| Users | List, add, edit, disable, reset password, revoke sessions. Fields: username, display name, role, status. |
| Access | Every user's drive and folder tree, effective access per user, admin-managed shared folders. Admins can open any folder from here. |
| Link approvals | Pending queue (approve / reject with a reason), active links, history |
| Audit log | Filterable table, CSV export |
| Jobs | Shrink queue, retry or cancel |
| Settings | Shrinking (section 8), sharing (max expiry, password required, link page branding off/on), security (session timeouts, WebDAV on/off), trash retention (default 30 d), version limits (30 d, 20 per file), audit retention, TLS (cert info, regenerate self-signed) |
| Privacy | Read-only status: "No outbound connections made by this app", egress self-test result, active public links count |

## 12. API outline (`/api/v1`, JSON)

```
POST   /auth/login            {username,password}
POST   /auth/logout
GET    /me                    profile, role
GET    /items/{id}/children   ?sort=&view=   (root = "root")
GET    /items/{id}            details, versions, effective role
PATCH  /items/{id}            rename / move
PUT    /items/{id}/star · DELETE /items/{id}/star
POST   /folders               {parent_id,name}
POST   /uploads · PUT /uploads/{id} · POST /uploads/{id}/complete
GET    /items/{id}/content    Range supported
GET    /items/{id}/thumbnail           WebP
GET    /items/{id}/preview/{part}      info | page number | stream | text (also under /s/{token})
GET    /items/{id}/activity
POST   /items/{id}/trash · POST /items/{id}/restore · DELETE /items/{id}  (forever)
GET    /items/{id}/acl · PUT /items/{id}/acl/{user_id} · DELETE …
GET    /shared-with-me · /recent · /starred · /trash · /search?q=
POST   /items/{id}/links      request link (settings + reason)
GET    /links · PATCH /links/{id} · DELETE /links/{id}
POST   /items/{id}/shrink     {level}
GET    /items/{id}/shrink              latest job and shrunk-version details
GET    /items/{id}/versions · GET …/versions/{version}/content · POST …/versions/{version}/restore
GET    /shrink/options
/admin/users · /admin/access · /admin/links (approve/reject) · /admin/audit
/admin/jobs · /admin/settings · /admin/overview
/s/{token} (public page) · /api/v1/s/{token}/… (public, link-scoped)
/dav/…  WebDAV (Basic auth with app password, TLS only)
GET    /healthz
```

Errors use minifold's shape: `{"code": "NAME_CONFLICT", "message": "…"}`.

## 13. Versions

Each version can be used on its own and ships as a tagged multi-arch image.

| Version | Scope |
|---|---|
| **v0.1 Core** | setup flow, login (password only), Admin/User/Read-only, admin Users page, folders, resumable upload, download (Range), encryption at rest, trash (30 d), filename search (`pg_trgm`), audit log + admin view, TLS (own or self-signed), Docker image, compose, Unraid template |
| **v0.2 Sharing** | ACL grants, Shared with me, admin Access page, admin shared folders, share links with every option, approval queue, public link pages, file drop |
| **v0.3 Shrink** | minifold lib integration, shrink on upload and on demand, versions (original/shrunk), admin shrink settings, `original_policy`, Jobs page, VA-API option |
| **v0.4 Browse** | thumbnails, previews (images, PDF pages as images, video streaming, text), starred, recent, details panel activity, keyboard shortcuts |
| **v0.5 WebDAV** | `/dav`, app passwords, read-only app passwords, admin on/off |
| **v0.6 History** | version history for every upload (not only shrink), restore version, version retention |
| **v1.0 Hardening** | KEK rotation, backup/restore guide plus `drivik backup` CLI (pg_dump + key + blob check), integrity scan (decrypt-verify all blobs), external security review checklist, load test (10 users, 2 TB, 50k files), docs |

Later (after v1.0, when you ask): TOTP 2FA.

Not planned unless you ask: sync clients, mobile apps, groups, quotas, SSO/passkeys, end-to-end encryption, full-text search of file contents, office document editing, dedup.

## 14. Deployment

### Dockerfile (outline)

```dockerfile
FROM node:24-slim AS web            # build-time only: Lit bundle
WORKDIR /web
COPY web/package*.json ./
RUN npm ci
COPY web ./
RUN npm run build                   # → /web/dist

FROM rust:1.97-slim-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends nasm git && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY migrations ./migrations
COPY src ./src
COPY --from=web /web/dist ./web/dist
ENV SQLX_OFFLINE=true
RUN cargo build --release --locked

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates pngquant gifsicle libvips-tools qpdf ghostscript ffmpeg mesa-va-drivers \
      $([ "$(dpkg --print-architecture)" = amd64 ] && echo intel-media-va-driver) \
      libheif-plugin-x265 libheif-plugin-libde265 libheif-plugin-aomenc libheif-plugin-dav1d \
    && rm -rf /var/lib/apt/lists/*
RUN useradd --system --uid 10001 --no-create-home --shell /usr/sbin/nologin drivik \
    && mkdir /data /config && chown drivik /data /config
COPY --from=build /src/target/release/drivik /usr/local/bin/drivik
USER drivik
ENV DRIVIK_DATA_DIR=/data DRIVIK_CONFIG_DIR=/config DRIVIK_BIND=0.0.0.0:8443
VOLUME ["/data", "/config"]
EXPOSE 8443
HEALTHCHECK CMD ["drivik", "healthcheck"]
CMD ["drivik"]
```

The amd64 and arm64 images are built natively on CI runners, as minifold does. CI also runs an offline end-to-end test: the container runs on a network with **no route outside**, and the full upload / share / shrink flow must pass.

### Database: two ways

The app needs one Postgres database. Pick one way when installing. The app code is the same for both: it only reads `DRIVIK_DATABASE_URL`.

| | A. New Postgres container (default) | B. Your existing Postgres container |
|---|---|---|
| What runs | `postgres:18`, set up for Drivik only | Nothing new. Drivik uses a database in your container. |
| Compose | `docker compose --profile db up -d` | `docker compose up -d`, with the URL pointing to your server |
| Unraid | Install `drivik-postgres.xml`, then `drivik.xml` | Install `drivik.xml` only |
| Network | Private Docker network with no route outside | Whatever your container uses; the app must reach it |

**Requirements for an existing Postgres (way B).** Startup checks each one and stops with a message naming the failed check:

- Postgres 15 or newer.
- A database and user for Drivik, with the user owning the database. Run this once in your container (`psql -U postgres`), with your own password:

  ```sql
  CREATE USER drivik WITH PASSWORD 'choose-a-long-password';
  CREATE DATABASE drivik OWNER drivik;
  ```
- The `pg_trgm` extension available. It ships with the official Postgres images. It is a trusted extension, so the database owner can enable it without superuser; migrations run `CREATE EXTENSION IF NOT EXISTS pg_trgm`.
- If your Postgres is on another machine, add `?sslmode=require` (or `verify-full` with a CA) to the URL. Traffic between the app and the database then stays encrypted.

The app never creates, drops or touches any other database or role.

### docker-compose.yml (outline)

```yaml
services:
  drivik:
    image: ghcr.io/a-mayur/drivik:latest
    restart: unless-stopped
    ports: ["8443:8443"]
    environment:
      # Way A: postgres://drivik:${DB_PASSWORD}@db/drivik
      # Way B: postgres://drivik:<password>@<your-postgres-host>:5432/drivik
      DRIVIK_DATABASE_URL: ${DRIVIK_DATABASE_URL}
    volumes:
      - /mnt/user/drive:/data
      - /mnt/user/appdata/drivik:/config
    networks: [lan, db]
    depends_on:
      db: { condition: service_healthy, required: false }   # ignored when the db profile is off (way B)
  db:
    profiles: [db]                                          # only started with --profile db (way A)
    image: postgres:18
    restart: unless-stopped
    environment:
      POSTGRES_USER: drivik
      POSTGRES_PASSWORD: ${DB_PASSWORD}
      POSTGRES_DB: drivik
    volumes: [/mnt/user/appdata/drivik-db:/var/lib/postgresql]
    networks: [db]
    healthcheck: { test: ["CMD", "pg_isready", "-U", "drivik"], interval: 10s }
networks:
  lan: {}
  db: { internal: true }   # way A: no route outside for the database
```

- `.env` holds `DRIVIK_DATABASE_URL` (and `DB_PASSWORD` for way A). It is never committed.
- Way B with a Postgres container on the same Docker host: add the app to that container's network, by listing it under `networks:` as `external: true`. Then use the container name as the host in the URL.
- `required: false` needs Docker Compose 2.20 or newer.

### Unraid templates

**`unraid/drivik.xml`** (always installed)

- Repository: `ghcr.io/a-mayur/drivik:latest`. An offline `docker load` tarball comes with each release, like minifold's.
- Network: a custom Docker network, e.g. `drivik`, created once with `docker network create drivik`. With way B, use the network your Postgres container is on.
- Extra parameters: `--restart=unless-stopped --user=99:100`. For VA-API also add `--device=/dev/dri --group-add=<GID>`.
- Settings:

| Setting | Target | Default |
|---|---|---|
| WebUI port | 8443 | `https://[IP]:[PORT:8443]/` |
| Data | `/data` | `/mnt/user/drive` |
| Config | `/config` | `/mnt/user/appdata/drivik` |
| Database URL | `DRIVIK_DATABASE_URL` | masked, required. The description shows both forms: `postgres://drivik:PASSWORD@drivik-postgres:5432/drivik` for the bundled container, or your own host for an existing one. |
| TLS cert / key | `DRIVIK_TLS_CERT`, `DRIVIK_TLS_KEY` | optional, paths under `/config` |

**`unraid/drivik-postgres.xml`** (way A only)

- Repository: `postgres:18`. Container name `drivik-postgres`, on the same custom network. No port is published, so only containers on that network can reach it.
- Settings: `POSTGRES_USER` = `drivik`, `POSTGRES_DB` = `drivik`, `POSTGRES_PASSWORD` (masked, required), data path `/mnt/user/appdata/drivik-postgres`.
- Install it first. Then put the same password into Drivik's Database URL.

Storage notes:

- The `drive` share should use "Use cache: no" or "yes + mover".
- Shrink temp files go in `/data/tmp`, so the share needs free space of about 2.5 times the largest file you shrink. This is minifold's rule.

### Resource budget (4600G, 16 GB)

| Part | Target |
|---|---|
| Drivik idle | < 100 MB RSS, ~0% CPU |
| Postgres (10 users) | 100–300 MB |
| Upload/download throughput | Limited by disk and network. Encryption is about 1 GB/s per core. |
| Shrink | 1 worker by default. ffmpeg can use all 12 threads, and VA-API takes video load off the CPU. |

## 15. Name

**Drivik.**

## 16. Decisions

| # | Question | Decision |
|---|---|---|
| Q1 | What counts as data leaving the platform? | Only public links |
| Q2 | Can admins open other users' private files? | Yes, everything. Audited as `admin.access`. |
| Q3 | Master key storage | File in `/config` |
| Q4 | Encrypt names in Postgres? | No |
| Q5 | 2FA | Removed for now. TOTP comes after v1.0. |
| Q6 | Do admins' own links need approval? | Yes, same queue. Self-approval is recorded. |
| Q7 | Can editors share and request links? | Yes |
| Q8 | Postgres | Separate container by default, or the user's existing Postgres (section 14) |
| Q9 | Add a `lib` target to minifold? | Yes, at v0.3, as a separate change you review |
| Q10 | Name | Drivik |
| Q11 | WebDAV passwords | Per-device app passwords, revocable, optional read-only |

## 17. Open questions

None.
