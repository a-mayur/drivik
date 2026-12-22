<p align="center">
  <img src="unraid/drivik.png" width="96" height="96" alt="Drivik logo">
</p>

<h1 align="center">Drivik</h1>

<p align="center">
  <b>A private, self-hosted file drive.</b><br>
  Encrypted at rest. Audited. No outbound connections. One small Rust binary.
</p>

<p align="center">
  <a href="https://github.com/a-mayur/drivik/releases"><img alt="Release" src="https://img.shields.io/github/v/release/a-mayur/drivik?sort=semver"></a>
  <a href="LICENSE"><img alt="License: AGPL-3.0-or-later" src="https://img.shields.io/badge/license-AGPL--3.0--or--later-blue"></a>
  <a href="https://github.com/a-mayur/drivik/pkgs/container/drivik"><img alt="Container image" src="https://img.shields.io/badge/image-ghcr.io%2Fa--mayur%2Fdrivik-6650a4"></a>
  <img alt="Platforms" src="https://img.shields.io/badge/platforms-linux%2Famd64%20%7C%20linux%2Farm64-555">
</p>

![My Drive with the details panel](docs/screenshots/08-my-drive.png)

Drivik keeps your family's or team's files on your own server, in your own house. You get a clean drive in the
browser (folders, uploads, downloads, search, trash), and an admin portal that decides who can sign in, what they can
do, and records everything that happens. Files are encrypted on disk, and the server never talks to the internet.

It runs as a single container next to PostgreSQL, works on a plain Docker host or on Unraid, and is built for
around ten users and terabytes of data on modest hardware.

> **Status: v0.5 (WebDAV).** Version history is on the
> [roadmap](#roadmap). Sign-in is password-only, so keep Drivik on your LAN or behind a VPN, and expose only share
> links to the internet if you need them. See [Security](#security).

---

## Contents

- [Features](#features)
- [Screenshots](#screenshots)
- [How it works](#how-it-works)
- [Requirements](#requirements)
- [Install with Docker Compose](#install-with-docker-compose)
- [Install on Unraid](#install-on-unraid)
- [First start](#first-start)
- [Managing users](#managing-users)
- [Shrinking](#shrinking)
- [Network drive (WebDAV)](#network-drive-webdav)
- [Configuration](#configuration)
- [HTTPS and certificates](#https-and-certificates)
- [Backups and restore](#backups-and-restore)
- [Upgrading](#upgrading)
- [Security](#security)
- [Building from source](#building-from-source)
- [Releases and CI](#releases-and-ci)
- [API](#api)
- [Troubleshooting](#troubleshooting)
- [Roadmap](#roadmap)
- [License](#license)

---

## Features

**Your drive**

- Folders, breadcrumbs, grid and list layouts, light and dark themes.
- Upload files or whole folders, or drag files onto the page.
- Resumable uploads in 8 MiB pieces. A dropped connection resumes where it stopped, and a file of any size works.
- Name clashes ask you what to do: replace, keep both (`photo (1).jpg`) or skip.
- Downloads with HTTP range support, so large videos can seek and interrupted downloads can resume.
- Thumbnails for pictures, PDFs and videos, made the first time you look and kept encrypted.
- Previews in the browser: pictures, PDF pages, videos, music, and text and code files.
- **Recent** (files you opened, downloaded or uploaded) and **Starred**, including files shared with you.
- Rename, move, filename search, and a details panel with the file's activity: who opened, changed or shared it.
- Keyboard shortcuts. Press `?` to see them.
- Trash with restore. Restoring a folder brings back everything inside it. Trash empties itself after a set number of days.
- See and sign out your other signed-in devices. Change your own password.

**Sharing**

- Share a file or folder with another user as **viewer** (open and download) or **editor** (also add, rename, move,
  delete and share). Sharing a folder shares everything inside it.
- You pick people by their exact username, so nobody can browse a list of every account.
- **Shared with me** lists what others shared with you, with a badge for new shares.
- **Share links** for people without an account: view only, download, edit (upload, rename and delete inside a folder) or file
  drop (upload only, the folder's contents stay hidden). Every link has an expiry, and can have a password and a
  download limit.
- **Every link needs admin approval** before it works, including links an admin asks for. Changing a link sends it
  for approval again.

**Shrinking**

- Make photos, videos and PDFs smaller, in their own format, with [Minifold](https://github.com/a-mayur/minifold)'s
  engines built in. Pick **Shrink after upload** and a level in the **+** menu, or choose **Shrink…** in a file's menu.
  Nothing is shrunk unless someone asks.
- Four levels, from Low (full quality for most files) to Extra. Metadata such as GPS location can be removed on the way.
- The original is kept for 30 days by default, so you can download it or restore it from the details panel.
- Optional GPU video encoding (Intel or AMD with VA-API, NVIDIA with NVENC).

**Network drive**

- Open your files in Windows Explorer, macOS Finder, a Linux file manager or a phone app over WebDAV, with folders for
  your own files and for what others shared with you.
- Every device gets its own app password, which can be read-only and can be revoked alone. Off until an admin turns
  it on.

**Admin portal**

- Overview: disk space, stored data, users, uploads in progress, and security status.
- Users: add, edit, disable, reset password (a temporary password the user must change), see and end sessions.
- Three roles: **Admin** (everything), **User** (own drive and sharing), **Read-only** (only what is shared with them,
  view and download).
- Open any user's drive. Every folder an admin opens and every file an admin opens or downloads there is written to the
  audit log. Thumbnails are off there.
- Audit log: sign-ins, failed sign-ins, lockouts, uploads, previews, downloads, moves, deletes, admin actions and settings changes.
  Filter by person, action, result and date, and export to CSV.
- Access: everything shared between users, with a button to manage each share, and new shared folders.
- Links: the approval queue (with the path, the reason and how many files a link exposes), active links and history.
- Jobs: files waiting to be shrunk, being shrunk and finished, with cancel and retry.
- Settings: trash retention, audit retention, idle sign-out time, the longest link expiry, whether links need a
  password, WebDAV, and shrinking.

**Privacy and security**

- Every file is encrypted at rest with XChaCha20-Poly1305 under its own key. File keys are wrapped by a master key
  that lives in `/config/master.key`, outside the database and outside the file store.
- No outbound connections. No telemetry, no update checks, no external fonts or scripts.
- HTTPS only, served by Drivik itself, with your own certificate or a self-signed one it creates.
- Passwords hashed with argon2id. Account lockout after 5 failed attempts, and a per-IP limit.
- Strict Content Security Policy, HSTS, `SameSite=Strict` session cookies and CSRF checks.
- Append-only audit log: the database refuses updates and deletes, except for the retention job.

**Operations**

- One static web app embedded in one Rust binary. The image is about 270 MB to download and 1 GB on disk, most of it
  the programs that shrink files and draw previews (FFmpeg, libvips, Ghostscript and others).
- Multi-arch images for `linux/amd64` and `linux/arm64`.
- Runs as a non-root user. Health check built in.
- Uses your existing PostgreSQL 15+ or a bundled PostgreSQL container.

## Screenshots

| | |
|---|---|
| ![Sign in](docs/screenshots/02-login.png) **Sign in** | ![First-run setup](docs/screenshots/01-setup.png) **First-run setup with a one-time code** |
| ![New menu](docs/screenshots/04-new-menu.png) **New folder, upload files or a whole folder** | ![Upload progress](docs/screenshots/14-upload-progress.png) **Resumable uploads with live progress** |
| ![Folder with details](docs/screenshots/07-folder-details.png) **Folders and the details panel** | ![Name clash](docs/screenshots/06-name-conflict.png) **Replace, keep both or skip on name clashes** |
| ![Item menu](docs/screenshots/09-item-menu.png) **Download, rename, move, trash** | ![Move dialog](docs/screenshots/10-move-dialog.png) **Move to another folder** |
| ![List view, dark](docs/screenshots/13-list-dark.png) **List layout in dark mode** | ![Search](docs/screenshots/12-search.png) **Filename search** |
| ![Trash](docs/screenshots/11-trash.png) **Trash with restore** | ![Sessions](docs/screenshots/23-sessions.png) **Your signed-in devices** |
| ![Admin overview](docs/screenshots/20-admin-overview.png) **Admin overview** | ![Users](docs/screenshots/18-users.png) **Users and roles** |
| ![Add user](docs/screenshots/15-add-user.png) **Add a user** | ![Temporary password](docs/screenshots/16-temp-password.png) **A temporary password, shown once** |
| ![First sign-in](docs/screenshots/17-first-sign-in.png) **New users choose their own password** | ![Admin viewing a drive](docs/screenshots/19-admin-views-drive.png) **Admins can open any drive, and it is audited** |
| ![Audit log](docs/screenshots/21-audit-log.png) **Audit log with filters and CSV export** | ![Settings](docs/screenshots/22-settings.png) **Retention and session settings** |
| ![Share dialog](docs/screenshots/24-share-dialog.png) **Share with people, see links** | ![Shared with me](docs/screenshots/25-shared-with-me.png) **Shared with me** |
| ![Request a link](docs/screenshots/26-request-link.png) **Ask for a share link** | ![Link approval](docs/screenshots/27-link-approval.png) **Admins approve every link** |
| ![Public link](docs/screenshots/28-public-link.png) **What a visitor sees** | ![Access](docs/screenshots/29-admin-access.png) **Everything shared, in one place** |
| ![Shrunk file](docs/screenshots/30-shrunk-details.png) **A shrunk file, with its original kept** | ![Jobs](docs/screenshots/31-jobs.png) **Shrink jobs** |
| ![Picture preview](docs/screenshots/32-preview-picture.png) **Pictures open in the browser** | ![PDF preview](docs/screenshots/33-preview-pdf.png) **PDFs too, page by page** |
| ![Recent](docs/screenshots/34-recent.png) **Recent files** | ![Activity](docs/screenshots/35-activity.png) **Who did what with a file** |
| ![View-only link](docs/screenshots/36-view-only-link.png) **A view-only link has no download button** | ![App password](docs/screenshots/37-app-password.png) **An app password for each device** |

## How it works

```
 Browser ──HTTPS──▶ Drivik (Rust, axum)
                     │  ├─ web app (Lit, embedded in the binary)
                     │  ├─ REST API  /api/v1
                     │  ├─ WebDAV    /dav (app passwords)
                     │  ├─ thumbnails and previews (libvips, Ghostscript, FFmpeg)
                     │  ├─ shrink worker (Minifold engines; FFmpeg, libvips, qpdf, Ghostscript, pngquant, gifsicle)
                     │  └─ background jobs: trash, stale uploads, sessions, audit retention, kept originals, orphan sweep
                     │
                     ├──▶ PostgreSQL   users, sessions, folders, file metadata, wrapped file keys, audit log
                     ├──▶ /data        encrypted file contents (blobs/aa/bb/<id>) and previews (thumbs/aa/bb/<id>)
                     └──▶ /config      master.key, tls/cert.pem, tls/key.pem
```

- **Encryption.** Each stored file version gets a random 256-bit key. Content is sealed in 1 MiB chunks with
  XChaCha20-Poly1305. Each chunk is bound to its file, its position and whether it is the last one, so chunks cannot be
  swapped, reordered or cut off unnoticed. The file key is wrapped with the master key and stored in PostgreSQL.
  File and folder names are stored in plain text in the database so search works.
- **What a thief gets.** A copy of `/data` alone, or of the database alone, does not reveal file contents. Someone
  with `/data`, the database **and** `master.key` can read everything, so keep backups of the key separate.
- **Uploads** are written to `/data/uploads` as sealed chunks, then moved into place in one step when complete.
  Unfinished uploads are removed after 24 hours.
- **Shrinking** needs the file as plain bytes, because the programs it runs cannot read encrypted files. Drivik
  decrypts the file into `/data/tmp/<job>` (readable only by Drivik), shrinks it there, encrypts the result as a new
  version, and deletes the folder. `/data/tmp` is also emptied on every start. A file is in plain text on disk only
  while its job runs.
- **Thumbnails and previews** work the same way: the file is decrypted into `/data/tmp`, drawn as a WebP picture, and
  the folder is deleted. The picture is stored encrypted under a key of its own, without the original's GPS and camera
  data. When the file goes, that key goes with it. Videos, music and text are not converted: they are decrypted as they
  are sent.

## Requirements

| | |
|---|---|
| CPU | x86_64 or ARM64 |
| Memory | 256 MB for Drivik, plus PostgreSQL. Shrinking a video can use 1 to 2 GB more. A preview usually needs a few hundred MB, and at most 2 GB for a very large picture; two are drawn at once. |
| Disk | Space for your files, plus 256 MB free space that Drivik keeps in reserve. Shrinking a file needs three times its size free while it runs. |
| Database | PostgreSQL **15 or newer** with the `pg_trgm` extension available (it ships with PostgreSQL) |
| Docker | Docker Engine with Compose v2.20 or newer, or Unraid 6.12 / 7.x |
| Browser | Current Chrome, Edge, Firefox or Safari |

## Install with Docker Compose

Each [release](https://github.com/a-mayur/drivik/releases) has `docker-compose.yml` and `env.example` attached. You can
also take them from this repository.

### 1. Get the files

```bash
mkdir drivik && cd drivik
```

```bash
curl -LO https://github.com/a-mayur/drivik/releases/latest/download/docker-compose.yml
```

```bash
curl -L -o .env https://github.com/a-mayur/drivik/releases/latest/download/env.example
```

### 2. Create the folders

Drivik runs as the user and group set by `DRIVIK_UID` and `DRIVIK_GID` in `.env` (1000:1000 by default). Create the
folders and give them to that user:

```bash
mkdir -p drivik-data/files drivik-data/config
```

```bash
sudo chown -R 1000:1000 drivik-data/files drivik-data/config
```

Point `DRIVIK_FILES_PATH` at a big disk if you like, for example `/mnt/storage/drive`.

### 3. Choose a database

**Option A: bundled PostgreSQL (simplest).** Keep `COMPOSE_PROFILES=db` in `.env` and set a strong password:

```bash
sed -i "s/^POSTGRES_PASSWORD=.*/POSTGRES_PASSWORD=$(openssl rand -hex 24)/" .env
```

Use letters and digits only, because the password is part of `DRIVIK_DATABASE_URL`. The database container sits on
an internal Docker network with no route to the outside and no published port.

**Option B: your existing PostgreSQL.** Remove the three lines under *Option A* in `.env` and set
`DRIVIK_DATABASE_URL` to your server. Create the role and database first, as a superuser:

```sql
CREATE ROLE drivik LOGIN PASSWORD 'a-long-random-password';
CREATE DATABASE drivik OWNER drivik;
```

Drivik creates its tables and the `pg_trgm` extension on first start (`pg_trgm` is a trusted extension, so the
database owner may create it). Inside Docker, `localhost` is the container itself: use the host's LAN IP address or a
hostname the container can resolve. Add `?sslmode=require` to the URL if your server uses TLS.

### 4. Start

```bash
docker compose up -d
```

```bash
docker compose logs drivik
```

The log shows a **setup code**. Continue with [First start](#first-start).

## Install on Unraid

Drivik ships two templates: **Drivik-Postgres** (the database) and **Drivik**. If you already run PostgreSQL 15+,
skip the first one.

### 1. Create the folders

Open **Terminal** in the Unraid web UI and run:

```bash
mkdir -p /mnt/user/drive /mnt/user/appdata/drivik
```

```bash
chown -R 99:100 /mnt/user/drive /mnt/user/appdata/drivik
```

Drivik runs as `nobody:users` (99:100), the usual Unraid owner of shares and appdata.

### 2. Add the templates

```bash
wget -O /boot/config/plugins/dockerMan/templates-user/my-Drivik-Postgres.xml https://raw.githubusercontent.com/a-mayur/drivik/main/unraid/drivik-postgres.xml
```

```bash
wget -O /boot/config/plugins/dockerMan/templates-user/my-Drivik.xml https://raw.githubusercontent.com/a-mayur/drivik/main/unraid/drivik.xml
```

The same files are attached to every release as `unraid-drivik-postgres.xml` and `unraid-drivik.xml`; the release copy
of the Drivik template is pinned to that version.

### 3. Install Drivik-Postgres

1. Go to **Docker**, click **Add Container**, and pick **Drivik-Postgres** from the **Template** list.
2. Set **Password** to a long random value made of letters and digits. In the terminal, `openssl rand -hex 24` makes one.
3. Change the host **Database port** if 5432 is already taken.
4. Click **Apply**.

### 4. Install Drivik

1. Click **Add Container** again and pick **Drivik**.
2. Set **Database URL** to `postgres://drivik:PASSWORD@SERVER_IP:5432/drivik`, with the password from step 3, your
   Unraid server's IP address and the database port.
3. Set **Certificate names** to the names you use to reach the server, for example `tower.local,192.168.1.10`.
4. Check **Files** (default `/mnt/user/drive`) and **Config** (default `/mnt/user/appdata/drivik`).
5. Click **Apply**.

### 5. Open it

Click the Drivik icon, choose **Logs**, and copy the setup code. Then choose **WebUI**. Continue with
[First start](#first-start).

## First start

1. Open `https://<server>:8443/`. With the self-signed certificate, the browser shows a warning the first time.
   See [HTTPS and certificates](#https-and-certificates) to trust it.
2. Drivik shows **Set up Drivik**. Enter the setup code from the container log:

   ```
   WARN no admin yet. Open https://<this server>:8443/ and enter this setup code: 7KQ2-M9XD-4TPH-W3NC
   ```

3. Choose the admin's display name, username and a password of at least 12 characters.
4. Sign in.

The setup page closes for good once the first admin exists. A new code is printed on every start until then.

**Back up `/config/master.key` now.** Without it, nobody can read the stored files. See
[Backups and restore](#backups-and-restore).

## Managing users

Open **Admin**, then **Users**.

- **Add user**: choose a display name, a username (`a-z`, `0-9`, `.`, `-`, `_`), a role and a temporary password.
  Drivik suggests a random one. Give it to the person; they must choose their own password at first sign-in.
- **Edit**: change the display name or role.
- **Reset password**: sets a new temporary password, signs the person out everywhere and revokes their app passwords.
- **Sessions**: see where the person is signed in and their app passwords, and end them all.
- **Disable**: blocks sign-in, ends all sessions and revokes all app passwords. Files are kept. **Enable** reverses it.
- **Open drive**: browse the person's files as an admin. This is recorded in the audit log as `admin.access`.

| Role | Own drive | Shared with them | Other drives | Share and ask for links | Admin portal |
|---|---|---|---|---|---|
| Admin | read and write | as shared | read and write (audited) | yes | yes |
| User | read and write | as shared | no | yes, on items they own or edit | no |
| Read-only | none | view and download only | no | no | no |

Drivik will not let you disable, or remove the Admin role from, the last active admin.

## Sharing

**With people.** Open a file or folder's menu, choose **Share**, type the person's exact username and pick
**Viewer** or **Editor**. They see it under **Shared** in the side bar. Owners and editors can change or remove access;
access that comes from a parent folder is shown, and is changed on that folder.

- A file added to a shared folder belongs to the folder's owner, whoever uploaded it.
- Moving an item out of a shared folder removes the access that came from that folder. Drivik asks first.
- When you move a user to Read-only, their files stay readable and shared, but nobody can change them.
- A Read-only user given **Editor** can still only view and download.

**With a link.** In the same dialog, choose **Request a link**:

| Access | Visitors can | For |
|---|---|---|
| View only | open files in the browser, with no download button | files and folders |
| Download | open and download | files and folders |
| Edit | download, upload, rename and delete inside | folders |
| File drop | upload only; they cannot see what is in the folder | folders |

**View only is not copy protection.** The browser has to receive what it shows, so someone determined can still save
it. Pictures and PDFs are sent as preview pictures, but videos, music and text are sent as they are.

Each link has an expiry (at most 30 days unless the admin changes it) and an optional password. Download and edit
links can also have a download limit; such a link has no previews, because a preview would not count. A download counts when it starts, even if the visitor stops it, and link downloads always send the whole file. Visitors' uploads never
replace existing files; a clash gets a numbered name. Deleting through an edit link moves items to the owner's trash.

**Approval.** A new link waits under **Admin → Links** until an admin approves or rejects it. The queue shows the
path, who asked and why, the settings and how many files the link exposes. Any change to a link sends it back to the
queue. The owner, an editor or an admin can turn a link off at any time, and links stop while their owner's account
is disabled. Every link view, download, upload and wrong password is in the audit log.

**Reaching links from the internet.** Share links are the one part of Drivik meant for people outside your network.
If you publish them, put a reverse proxy in front that forwards only the link page, its API and the web app's files,
and nothing else. For nginx:

```nginx
location ~ ^/(s/|api/v1/s/|app\.js$|app\.css$|favicon\.svg$|fonts/) {
    proxy_pass https://drivik:8443;
    proxy_set_header Host $host;
    proxy_ssl_verify off;
    client_max_body_size 0;
    proxy_request_buffering off;
    proxy_buffering off;
}
location / { return 404; }
```

With this in place, the sign-in page and the rest of the API stay unreachable from outside.

## Previews

Double-click a file, or press Enter on it, to open it in the browser. On a phone, tap it.

| Files | What you see |
|---|---|
| JPEG, PNG, GIF, WebP, HEIC, AVIF, TIFF | the picture, up to 2000 pixels; animations show their first frame |
| PDF | every page, as pictures |
| MP4, MOV, WebM, MKV, AVI and other videos | the original file in the browser's player |
| MP3, M4A, OGG, Opus, WAV, FLAC, AAC | the browser's player |
| Text, Markdown, CSV, code and configuration files | the first megabyte, as plain text |

- Browsers play H.264 MP4 and WebM. Many can't play other formats, such as MKV, AVI or HEVC. Drivik then says so and
  offers the download. It does not convert videos.
- Pictures and PDFs over 256 MB, and SVG and camera RAW files, have no preview. Nor do files that need more than
  60 seconds or 2 GB of memory to draw; Drivik tries those again a day later.
- The first visit to a folder full of new photos fills in over a few seconds. After that, thumbnails come from disk.
- Opening a file is written to the audit log once per person and file every 15 minutes.
- **Recent** and **Starred** are your own; nobody else sees them.
- The activity in the details panel is visible to the owner, editors and admins, not to viewers. It never shows IP
  addresses, and it goes back as far as the audit log is kept. A folder's activity covers the folder itself, and what
  link visitors did inside it.

| Key | Action |
|---|---|
| `/` | Search |
| Arrow keys, `Enter` | Move between items, open |
| `S` | Add or remove a star |
| `I` | Show or hide details |
| `F2`, `Delete` | Rename, move to trash |
| `N`, `U` | New folder, upload files |
| `←` `→`, `Esc` | Previous or next file in a preview, close |
| `?` | The list of shortcuts |

## Shrinking

**Shrink a file.** In the **+** menu, set **Shrink after upload** to a level, then upload. The choice is remembered
on that browser until you set it back to **Off**. To shrink a file that is already stored, open its menu and choose
**Shrink…**. Owners and editors can shrink; the file's details panel shows the progress and the result.

| Level | Photos | PDFs | Videos |
|---|---|---|---|
| Low | Lossless, or JPEG quality 90 | Lossless | Near the original quality |
| Medium | Slightly lower quality | Images down to 300 dpi | Smaller, still good on a TV |
| High | Noticeably smaller | Images down to 150 dpi | For phones and laptops |
| Extra | Smallest | Images down to 72 dpi | At most 720p |

Minifold's [level table](https://github.com/a-mayur/minifold#what-each-level-does) has the exact settings per format.

- A file is replaced by its shrunk copy only when the copy is smaller. Otherwise the job ends as **Kept** and nothing
  changes.
- Files Minifold has no shrinker for (documents, archives, audio) are kept as they are, unless the admin turns on
  **Shrink other files into .zst**. A `.zst` file must be unpacked before it can be opened.
- Some formats change their extension (BMP becomes PNG), and the file is renamed to match.
- If the file is changed, moved to the trash or replaced while it waits, or its owner is moved to Read-only, the job
  ends without changing anything.
- A shrunk file cannot be shrunk again. Restore the original first.

**Originals.** The admin chooses what happens to the original once the shrunk copy is ready: keep it for a number of
days (30 by default), keep it, or delete it at once. While an original is kept, the details panel offers
**Original** (download it) and **Restore original** (make it current again and delete the shrunk copy). Kept
originals count toward disk use.

**Jobs.** **Admin → Jobs** lists files waiting, being shrunk and finished, with who asked and the sizes before and
after. Waiting and running jobs can be cancelled, failed and cancelled ones retried. Jobs left running when Drivik
stops start again on the next start.

**GPU video encoding.** Drivik tests each GPU encoder at startup, and **Admin → Settings** offers only those that
work. The default is the CPU, which makes smaller files; a GPU is much faster.

- **Docker Compose, Intel or AMD:** uncomment the `devices` and `group_add` lines in `docker-compose.yml`, and set
  `DRIVIK_RENDER_GID` in `.env` to the output of `stat -c %g /dev/dri/renderD128`.
- **Unraid, Intel or AMD:** set **GPU** to `/dev/dri` (advanced view). If no encoder appears in the settings, add
  `--group-add=GID` to Extra Parameters, with the GID from `ls -n /dev/dri`.
- **NVIDIA:** see Minifold's [hardware video encoding](https://github.com/a-mayur/minifold#hardware-video-encoding)
  notes.

If the chosen encoder is missing at the next start, the overview shows a warning and video jobs fail until another
one is picked. Drivik never switches to the CPU on its own.

## Network drive (WebDAV)

WebDAV lets a computer or phone open Drivik like a network drive.

1. An admin turns on **Allow WebDAV** under **Admin → Settings**.
2. On the web, open the account menu and choose **App passwords**. Name the device, tick **Can only read** if it should
   not change anything, and create the password. It is shown once. The account password does not work here.
3. Connect the device to `https://<your server>:8443/dav` with your username and the app password.

| Device | How to connect |
|---|---|
| Windows | Explorer, **This PC**, **Map network drive**, then the address. The *WebClient* service must be running. |
| macOS | Finder, **Go**, **Connect to Server**, then the address. |
| Linux | GNOME Files or KDE Dolphin, with `davs://<your server>:8443/dav` (Dolphin: `webdavs://`). |
| Phone or tablet | A file manager app with WebDAV support. |
| Scripts, backups | [rclone](https://rclone.org/webdav/), type `webdav`, vendor `other`. |

**The device must trust Drivik's certificate.** Windows and macOS refuse a self-signed one until you add it, see
[HTTPS and certificates](#https-and-certificates).

The drive has two folders. **My files** is your own drive. **Shared with me** has one folder per person, named after
their username, with what they shared with you and the same viewer or editor rights as on the web. These folders, and the
shared items directly inside a person's folder, can't be renamed, moved or deleted. If one person shares two items with
the same name, both get a short code added, such as `Photos (1a2b3c4d)`. Admins don't see other people's drives here.

- Deleted files go to the trash in Drivik. Saving over a file replaces its content, as an upload on the web does. If the
  new file is empty, the old content goes to the trash, because many programs first save an empty file and then the
  content. To get it back, rename or delete the empty file, then restore the old one from the trash. A program that saves
  in two steps leaves a copy in the trash on every save, which takes up space until the trash is emptied.
- Files can be copied but not moved between your files and someone else's folder.
- Moving an item out of a shared folder removes the access that came from that folder. WebDAV can't ask first.
- Changing your account password revokes all app passwords. So does an admin who resets your password, disables your
  account or signs you out everywhere.
- A program can lock a file while it is being edited. Others who use WebDAV then can't change it. The web app does not
  look at these locks, and they end 10 minutes after the program last renewed them, or when Drivik restarts.
- The first time a device reads a file is written to the audit log, then at most once every 15 minutes. Files a device
  only reads don't show in **Recent**; files it saves do.

**Known limits of the programs**

- Windows refuses files over 50 MB until you raise `FileSizeLimitInBytes` under
  `HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Services\WebClient\Parameters` (at most 4 GB) and restart the
  *WebClient* service.
- macOS and Windows write helper files such as `.DS_Store`, `._name` and `Thumbs.db`. Drivik stores them like any other
  file, so they show on the web and in the trash. To stop macOS from writing `.DS_Store` on network drives, run this on
  the Mac and sign in again:

  ```bash
  defaults write com.apple.desktopservices DSDontWriteNetworkStores -bool true
  ```

- Some programs save by deleting the old file and renaming a new one into its place. Shares, links and stars set on the
  old file itself then stay with the copy in the trash. Share the folder instead, and it does not matter.
- Files get the date they were uploaded, not the date they had on the computer.

## Configuration

All settings are environment variables. The Compose file reads them from `.env`.

| Variable | Default | Description |
|---|---|---|
| `DRIVIK_DATABASE_URL` | *(required)* | `postgres://user:password@host:port/database`. Add `?sslmode=require` for TLS to the database. |
| `DRIVIK_BIND` | `0.0.0.0:8443` | Address and port inside the container. |
| `DRIVIK_DATA_DIR` | `/data` | Encrypted file storage. |
| `DRIVIK_CONFIG_DIR` | `/config` | `master.key` and the TLS files. |
| `DRIVIK_TLS_CERT` | *(empty)* | PEM certificate chain. Set together with `DRIVIK_TLS_KEY`. |
| `DRIVIK_TLS_KEY` | *(empty)* | PEM private key. |
| `DRIVIK_TLS_NAMES` | *(empty)* | Extra DNS names and IP addresses for the self-signed certificate, comma separated. |

Compose-only variables in `.env`:

| Variable | Default | Description |
|---|---|---|
| `DRIVIK_VERSION` | `latest` | Image tag, for example `0.5.0`. |
| `DRIVIK_PORT` | `8443` | Port on the host. |
| `DRIVIK_UID`, `DRIVIK_GID` | `1000` | User and group Drivik runs as. They must own the files and config folders. |
| `DRIVIK_FILES_PATH` | `./drivik-data/files` | Host folder for `/data`. |
| `DRIVIK_CONFIG_PATH` | `./drivik-data/config` | Host folder for `/config`. |
| `DRIVIK_POSTGRES_PATH` | `./drivik-data/postgres` | Host folder for the bundled database. |
| `DRIVIK_RENDER_GID` | *(empty)* | Group of `/dev/dri/renderD128`, for GPU video encoding. |
| `COMPOSE_PROFILES` | `db` | Remove it to use your own PostgreSQL. |
| `POSTGRES_PASSWORD` | *(set it)* | Password for the bundled database. |

In-app settings (**Admin**, then **Settings**):

| Setting | Default | Range |
|---|---|---|
| Keep trash for | 30 days | 1 to 365 days |
| Keep audit log for | 365 days | 30 to 3650 days |
| Sign out after inactivity | 12 hours | 1 to 168 hours. Sessions also end after 7 days. |
| Allow shrinking | On | |
| Default level | Low | Low, Medium, High or Extra |
| Originals | Keep for a while | Keep for a while, Keep, Delete |
| Keep originals for | 30 days | 1 to 365 days |
| Remove metadata | On | |
| Shrink other files into .zst | Off | |
| Files at a time | 1 | 1 to 6 |
| Hardware video encoding | Off | The encoders found at startup |

## HTTPS and certificates

Drivik only speaks HTTPS. On first start without a certificate, it creates a self-signed one in `/config/tls/`,
valid for `localhost`, the container hostname and every name in `DRIVIK_TLS_NAMES`.

**Trust the self-signed certificate.** Copy `/config/tls/cert.pem` to your computers and add it as a trusted
certificate (Keychain Access on macOS, *Manage computer certificates* on Windows, `update-ca-certificates` on Debian
and Ubuntu). After changing `DRIVIK_TLS_NAMES`, delete `/config/tls/` and restart so a new certificate is made.

**Use your own certificate.** Put the files in the config folder, for example `/config/tls/fullchain.pem` and
`/config/tls/privkey.pem`, and set `DRIVIK_TLS_CERT` and `DRIVIK_TLS_KEY` to those paths. They must be readable by
the user Drivik runs as. Restart Drivik after renewing them.

**Behind a reverse proxy.** Drivik expects to be reached at `https://<the Host header>`, and refuses changes whose
`Origin` does not match. Proxy to `https://drivik:8443`, keep the original `Host` header, and allow large request
bodies for uploads. For nginx:

```nginx
location / {
    proxy_pass https://drivik:8443;
    proxy_set_header Host $host;
    proxy_ssl_verify off;
    client_max_body_size 0;
    proxy_request_buffering off;
    proxy_buffering off;
}
```

Behind a proxy, every request reaches Drivik from the proxy's address. Drivik does not read `X-Forwarded-For`, so:

- the sign-in limit of 20 failed attempts per address in 15 minutes counts all users together, and someone guessing
  passwords can block sign-in for everyone for 15 minutes. Accounts still lock on their own after repeated failures.
- the audit log and the signed-in devices list show the proxy's address instead of the user's.

## Backups and restore

Back up three things together:

| What | Where | Why |
|---|---|---|
| Master key | `/config/master.key` | Decrypts every file. **Losing it loses every file.** |
| Database | PostgreSQL `drivik` | Users, folders, names and the wrapped file keys. |
| Files | `/data/blobs` | The encrypted file contents. |

Store the master key apart from the other two, for example in a password manager.

Database dump with the bundled container:

```bash
docker exec drivik-postgres pg_dump -U drivik -Fc drivik > drivik-$(date +%F).dump
```

To restore: stop Drivik, restore `/data` and `/config/master.key`, restore the database
(`pg_restore -U drivik -d drivik --clean drivik-YYYY-MM-DD.dump`), then start Drivik. If the key does not match the
database, Drivik stops with `master.key does not match this database` instead of starting.

`/data/uploads` only holds unfinished uploads and does not need a backup. `/data/thumbs`
holds thumbnails and previews, and does not need one either: missing ones are drawn again after the next start.

## Upgrading

Back up first, then:

```bash
docker compose pull && docker compose up -d
```

On Unraid, click **Check for Updates** on the Docker tab, then **Apply Update**. Database changes run automatically on
start. To stay on one version, set `DRIVIK_VERSION` (Compose) or the image tag (Unraid) to a release such as `0.5.0`.

## Security

- **Keep Drivik off the open internet.** Sign-in is password-only; two-factor sign-in comes in a later
  version. Use it on your LAN, or reach it over a VPN such as WireGuard or Tailscale. Do not forward port 8443.
  To publish share links, expose only the link paths, as shown in [Sharing](#sharing).
- **Share links are public.** Anyone with an active link's URL can use it until it expires. Use passwords for
  anything sensitive, keep expiry short, and turn links off when they are no longer needed.
- **Admins can read every file.** Give the Admin role to as few people as possible and use long, unique passwords.
  Every time an admin opens another person's drive, it is written to the audit log.
- **Names are not encrypted.** File and folder names, sizes and dates are stored in plain text in PostgreSQL.
- **Protect the database connection.** If PostgreSQL runs on another machine, use `sslmode=require`.
- **Report a vulnerability** privately, as described in [SECURITY.md](SECURITY.md).

## Building from source

You need Node.js 22, Rust (the version in `rust-toolchain.toml` is installed for you by `rustup`), `nasm` and
PostgreSQL 15+ for running it. Drivik refuses to start without the programs that shrink files and draw previews. On Debian or Ubuntu:

```bash
sudo apt-get install nasm pngquant gifsicle libvips-tools qpdf ghostscript ffmpeg libheif-plugin-x265 libheif-plugin-libde265 libheif-plugin-aomenc libheif-plugin-dav1d
```

```bash
git clone https://github.com/a-mayur/drivik.git && cd drivik
```

Build the web app first. The Rust binary embeds `web/dist`:

```bash
cd web && npm ci && npm run check && npm run build && cd ..
```

```bash
cargo build --release
```

Run it against a local database:

```bash
DRIVIK_DATABASE_URL=postgres://drivik:password@127.0.0.1:5432/drivik DRIVIK_DATA_DIR=./dev/data DRIVIK_CONFIG_DIR=./dev/config ./target/release/drivik
```

When you run Drivik without Docker, also set `TMPDIR` to the full path of the data folder's `tmp` folder. The image
does this. Some of the programs Drivik runs write their own temporary files there, with file contents in them.

Build the image:

```bash
docker build -t drivik:dev .
```

Checks the release pipeline runs:

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

End-to-end test of the web app. Start Drivik against an empty database with its log going to a file, then:

```bash
cd tests/e2e && npm ci && npx playwright install chromium
```

```bash
DRIVIK_LOG=/path/to/drivik.log npm test
```

`DRIVIK_URL` sets the server address (default `https://127.0.0.1:8443`). `DRIVIK_SHOTS=/some/folder` also saves
screenshots there.

### Project layout

```
src/            Rust server
  main.rs       startup and routes
  auth.rs       sessions, sign-in, CSRF, password rules
  items.rs      folders, files, trash, search, downloads
  uploads.rs    resumable uploads
  access.rs     who may do what with an item
  shares.rs     sharing with people
  links.rs      share links and their approval
  previews.rs   thumbnails and previews
  marks.rs      starred and recent
  activity.rs   a file's activity
  dav.rs        the network drive (WebDAV) and its locks
  app_passwords.rs  app passwords and WebDAV sign-in
  shrink.rs     shrink jobs
  admin.rs      users, overview, settings, audit log
  crypto.rs     master key, file keys, chunk sealing
  storage.rs    blob and upload files on disk
  jobs.rs       background cleanup
migrations/     PostgreSQL schema
web/            Lit + TypeScript web app, bundled with esbuild
unraid/         Unraid templates and icon
tests/e2e/      browser end-to-end test
docs/           screenshots and the full design spec
```

The Rust version is pinned in `rust-toolchain.toml`; `rustup` installs it on the first build. Change it together with
the `rust` image tag in the `Dockerfile`.

## Releases and CI

Releases are built only when a version tag is pushed. Nothing runs on ordinary pushes or pull requests.

1. Set the new version in `Cargo.toml` (and run `cargo build` so `Cargo.lock` follows) and commit.
2. Tag and push:

   ```bash
   git tag -a v0.5.1 -m "Drivik v0.5.1"
   ```

   ```bash
   git push origin v0.5.1
   ```

The [Release workflow](.github/workflows/release.yml) then:

1. Checks that the tag matches the `Cargo.toml` version, and runs the web type check, `cargo fmt`, `clippy` and tests.
   Then starts Drivik against a fresh PostgreSQL and runs the browser end-to-end test.
2. Builds the image natively on `amd64` and `arm64` runners and pushes it to `ghcr.io/a-mayur/drivik` as
   `0.1.0`, `0.1` and `latest`. Tags with a suffix, such as `v0.2.0-rc.1`, are published as pre-releases and do not
   move `latest`.
3. Creates the GitHub release with these files attached:

| File | Use |
|---|---|
| `docker-compose.yml`, `env.example` | Docker Compose install, pinned to the release |
| `unraid-drivik.xml`, `unraid-drivik-postgres.xml` | Unraid templates |
| `drivik-<version>-image-linux-<arch>.tar.gz` | Offline install: `gunzip -c FILE \| docker load` |
| `drivik-<version>-linux-<arch>.tar.gz` | The server binary, for running without Docker |
| `SHA256SUMS` | Checksums for all of the above |

If you create the release in the GitHub web UI instead, the workflow attaches the files to that release.

After the first release, open the package page on GitHub (**Packages**, `drivik`, **Package settings**) and set its
visibility to **Public** so Docker and Unraid can pull it without signing in. The `arm64` build uses GitHub's
`ubuntu-24.04-arm` runners, which are free for public repositories.

## API

The web app uses a JSON API under `/api/v1`. Requests that change data need the header `X-Drivik: 1`, and the session
cookie set by `POST /api/v1/auth/login`.

| Method and path | Purpose |
|---|---|
| `GET /api/v1/setup`, `POST /api/v1/setup` | First-run status and admin creation |
| `POST /api/v1/auth/login`, `POST /api/v1/auth/logout`, `POST /api/v1/auth/password` | Sign in, sign out, change password |
| `GET /api/v1/me`, `GET /api/v1/me/sessions`, `DELETE /api/v1/me/sessions/{id}` | Current user and devices |
| `GET` and `POST /api/v1/me/app-passwords`, `DELETE /api/v1/me/app-passwords/{id}` | App passwords for WebDAV |
| `GET /api/v1/folders/{id or root}/children` | List a folder (`?owner=` lets admins list another drive's root) |
| `POST /api/v1/folders` | Create a folder |
| `GET /api/v1/items/{id}`, `GET /api/v1/items/{id}/content` | Details, download (supports `Range`) |
| `POST /api/v1/items/{id}/rename`, `/move`, `/trash`, `/restore`, `DELETE /api/v1/items/{id}` | Change, trash, restore, delete forever |
| `GET /api/v1/trash`, `POST /api/v1/trash/empty` | Trash |
| `GET /api/v1/search?q=`, `GET /api/v1/recent`, `GET /api/v1/starred` | Filename search, your recent and starred items |
| `GET /api/v1/items/{id}/thumbnail` | A WebP thumbnail, or 404 if the file has none |
| `GET /api/v1/items/{id}/preview/info`, then `/preview/{page}`, `/preview/stream` or `/preview/text` | How to show a file, then a page as WebP, the original for a player (supports `Range`), or text |
| `PUT` and `DELETE /api/v1/items/{id}/star` | Add or remove a star |
| `GET /api/v1/items/{id}/activity` | What happened to an item (owner, editors and admins) |
| `POST /api/v1/uploads`, `PUT /api/v1/uploads/{id}` (header `Upload-Offset`), `POST /api/v1/uploads/{id}/complete` | Resumable upload |
| `GET /api/v1/shrink/options`, `GET` and `POST /api/v1/items/{id}/shrink` | Whether shrinking is on, a file's latest job, ask to shrink (`{"level": "medium"}`) |
| `GET /api/v1/items/{id}/original`, `POST /api/v1/items/{id}/original/restore` | Download or restore a shrunk file's original |
| `GET /api/v1/users/lookup?username=` | Find one active user by exact username |
| `GET /api/v1/items/{id}/shares`, `PUT` and `DELETE /api/v1/items/{id}/shares/{user_id}` | People with access |
| `GET /api/v1/shared`, `GET /api/v1/shared/unseen` | Shared with me, and the count of new shares |
| `GET` and `POST /api/v1/items/{id}/links`, `PATCH` and `DELETE /api/v1/links/{id}` | Request, change and turn off links |
| `/api/v1/s/{token}/...` | The public link API used by the link page (no account) |
| `/api/v1/admin/...` | Overview, users, sessions, access, link approvals, shrink jobs, settings, audit log and `audit.csv` (admins only) |
| `/dav/...` | WebDAV, class 1 and 2 (Basic sign-in with an app password) |
| `GET /healthz` | Liveness check |

## Troubleshooting

| Message or symptom | Fix |
|---|---|
| `cannot create /data/...` or `cannot write ...: Permission denied` | The host folders are not owned by the user Drivik runs as. Run the `chown` from the install steps. |
| `master.key does not match this database` | The key in `/config` is not the one this database was created with. Restore the right `master.key`. Never delete it to "fix" this. |
| `Postgres 15 or newer is required` | Upgrade PostgreSQL, or use the bundled container. |
| `The Postgres extension pg_trgm is not installed on this server` | Install your distribution's PostgreSQL contrib package (for example `postgresql-contrib`). |
| `database migration failed ... The database user must own the database` | Run `ALTER DATABASE drivik OWNER TO drivik;` as a superuser. |
| Browser warns about the certificate | Expected with the self-signed certificate. Trust `/config/tls/cert.pem`, or use your own certificate. |
| `Request blocked: it did not come from the Drivik web app.` | A reverse proxy changed the `Host` header. Pass the original `Host` through. |
| The setup page does not appear | An admin already exists. Sign in instead. |
| `Missing programs for shrinking: ...` at start | You are running the binary outside the image. Install the programs listed under [Building from source](#building-from-source). |
| Video jobs fail with `HW_UNAVAILABLE` | The GPU encoder chosen in the settings was not found at start. Pass the GPU to the container again, or pick another encoder. |
| A device can't connect to `/dav` | Check that WebDAV is on under **Admin → Settings**, that the device trusts the certificate, and that you use an app password. Changing your account password revokes them all. |
| A user is locked out | Lockouts end after 15 minutes. An admin can also reset the password. |

## Roadmap

| Version | Adds |
|---|---|
| v0.1 Core | Setup, sign-in, roles, users, folders, resumable uploads, downloads, encryption at rest, trash, search, audit log, TLS, Docker, Unraid. |
| v0.2 Sharing | Share files and folders with other users (viewer or editor). Public links with expiry, password and download limits, each approved by an admin. |
| v0.3 Shrink | Shrink photos, videos and PDFs on request, with the original kept for restore, a jobs page and GPU video encoding. |
| v0.4 Browse | Thumbnails, previews, recent and starred files, file activity, keyboard shortcuts and view-only share links. |
| **v0.5 WebDAV** | Open your drive as a network drive on desktop and phone, with per-device app passwords. **(this release)** |
| v0.6 History | File versions and restore. |
| v1.0 Hardening | Two-factor sign-in, external security review, stable API. |

The full design is in [docs/SPEC.md](docs/SPEC.md).

## License

Drivik is free software, licensed under the **GNU Affero General Public License v3.0 or later**
([AGPL-3.0-or-later](LICENSE)).

In short: you may use, study, change and share Drivik. If you distribute a changed version, or let people use a
changed version over a network, you must make the complete source code of your version available to them under the
same license. This is not legal advice; the [LICENSE](LICENSE) text is what applies.

Bundled third-party components keep their own licenses: Roboto (SIL Open Font License,
[web/static/fonts/LICENSE-Roboto-OFL.txt](web/static/fonts/LICENSE-Roboto-OFL.txt)), Material Symbols icons (Apache 2.0,
[web/static/LICENSE-Material-Symbols.txt](web/static/LICENSE-Material-Symbols.txt)) and Lit (BSD-3-Clause). Rust and
npm dependencies are listed in `Cargo.lock` and `web/package-lock.json` with their licenses.
