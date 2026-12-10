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

> **Status: v0.2 (Sharing).** File shrinking, previews, WebDAV and version history are on the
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
- Rename, move, details panel and filename search.
- Trash with restore. Restoring a folder brings back everything inside it. Trash empties itself after a set number of days.
- See and sign out your other signed-in devices. Change your own password.

**Sharing**

- Share a file or folder with another user as **viewer** (open and download) or **editor** (also add, rename, move,
  delete and share). Sharing a folder shares everything inside it.
- You pick people by their exact username, so nobody can browse a list of every account.
- **Shared with me** lists what others shared with you, with a badge for new shares.
- **Share links** for people without an account: download, edit (upload, rename and delete inside a folder) or file
  drop (upload only, the folder's contents stay hidden). Every link has an expiry, and can have a password and a
  download limit.
- **Every link needs admin approval** before it works, including links an admin asks for. Changing a link sends it
  for approval again.

**Admin portal**

- Overview: disk space, stored data, users, uploads in progress, and security status.
- Users: add, edit, disable, reset password (a temporary password the user must change), see and end sessions.
- Three roles: **Admin** (everything), **User** (own drive and sharing), **Read-only** (only what is shared with them,
  view and download).
- Open any user's drive. Every folder an admin opens and every file an admin downloads there is written to the audit log.
- Audit log: sign-ins, failed sign-ins, lockouts, uploads, downloads, moves, deletes, admin actions and settings changes.
  Filter by person, action, result and date, and export to CSV.
- Access: everything shared between users, with a button to manage each share, and new shared folders.
- Links: the approval queue (with the path, the reason and how many files a link exposes), active links and history.
- Settings: trash retention, audit retention, idle sign-out time, the longest link expiry and whether links need a
  password.

**Privacy and security**

- Every file is encrypted at rest with XChaCha20-Poly1305 under its own key. File keys are wrapped by a master key
  that lives in `/config/master.key`, outside the database and outside the file store.
- No outbound connections. No telemetry, no update checks, no external fonts or scripts.
- HTTPS only, served by Drivik itself, with your own certificate or a self-signed one it creates.
- Passwords hashed with argon2id. Account lockout after 5 failed attempts, and a per-IP limit.
- Strict Content Security Policy, HSTS, `SameSite=Strict` session cookies and CSRF checks.
- Append-only audit log: the database refuses updates and deletes, except for the retention job.

**Operations**

- One static web app embedded in one Rust binary. The image is about 50 MB.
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

## How it works

```
 Browser ──HTTPS──▶ Drivik (Rust, axum)
                     │  ├─ web app (Lit, embedded in the binary)
                     │  ├─ REST API  /api/v1
                     │  └─ background jobs: trash, stale uploads, sessions, audit retention, orphan sweep
                     │
                     ├──▶ PostgreSQL   users, sessions, folders, file metadata, wrapped file keys, audit log
                     ├──▶ /data        encrypted file contents (blobs/aa/bb/<id>)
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

## Requirements

| | |
|---|---|
| CPU | x86_64 or ARM64 |
| Memory | 256 MB for Drivik, plus PostgreSQL |
| Disk | Space for your files, plus 256 MB free space that Drivik keeps in reserve |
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
- **Reset password**: sets a new temporary password and signs the person out everywhere.
- **Sessions**: see where the person is signed in, and sign them out everywhere.
- **Disable**: blocks sign-in and ends all sessions. Files are kept. **Enable** reverses it.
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
| Download | open and download | files and folders |
| Edit | download, upload, rename and delete inside | folders |
| File drop | upload only; they cannot see what is in the folder | folders |

Each link has an expiry (at most 30 days unless the admin changes it), an optional password and an optional download
limit. A download counts when it starts, even if the visitor stops it, and link downloads always send the whole file. Visitors' uploads never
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
| `DRIVIK_VERSION` | `latest` | Image tag, for example `0.2.0`. |
| `DRIVIK_PORT` | `8443` | Port on the host. |
| `DRIVIK_UID`, `DRIVIK_GID` | `1000` | User and group Drivik runs as. They must own the files and config folders. |
| `DRIVIK_FILES_PATH` | `./drivik-data/files` | Host folder for `/data`. |
| `DRIVIK_CONFIG_PATH` | `./drivik-data/config` | Host folder for `/config`. |
| `DRIVIK_POSTGRES_PATH` | `./drivik-data/postgres` | Host folder for the bundled database. |
| `COMPOSE_PROFILES` | `db` | Remove it to use your own PostgreSQL. |
| `POSTGRES_PASSWORD` | *(set it)* | Password for the bundled database. |

In-app settings (**Admin**, then **Settings**):

| Setting | Default | Range |
|---|---|---|
| Keep trash for | 30 days | 1 to 365 days |
| Keep audit log for | 365 days | 30 to 3650 days |
| Sign out after inactivity | 12 hours | 1 to 168 hours. Sessions also end after 7 days. |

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

`/data/uploads` only holds unfinished uploads and does not need a backup.

## Upgrading

Back up first, then:

```bash
docker compose pull && docker compose up -d
```

On Unraid, click **Check for Updates** on the Docker tab, then **Apply Update**. Database changes run automatically on
start. To stay on one version, set `DRIVIK_VERSION` (Compose) or the image tag (Unraid) to a release such as `0.2.0`.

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

You need Node.js 22, a current stable Rust toolchain (edition 2024) and PostgreSQL 15+ for running it.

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
   git tag -a v0.2.0 -m "Drivik v0.2.0"
   ```

   ```bash
   git push origin v0.2.0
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
| `GET /api/v1/folders/{id or root}/children` | List a folder (`?owner=` lets admins list another drive's root) |
| `POST /api/v1/folders` | Create a folder |
| `GET /api/v1/items/{id}`, `GET /api/v1/items/{id}/content` | Details, download (supports `Range`) |
| `POST /api/v1/items/{id}/rename`, `/move`, `/trash`, `/restore`, `DELETE /api/v1/items/{id}` | Change, trash, restore, delete forever |
| `GET /api/v1/trash`, `POST /api/v1/trash/empty` | Trash |
| `GET /api/v1/search?q=` | Filename search |
| `POST /api/v1/uploads`, `PUT /api/v1/uploads/{id}` (header `Upload-Offset`), `POST /api/v1/uploads/{id}/complete` | Resumable upload |
| `GET /api/v1/users/lookup?username=` | Find one active user by exact username |
| `GET /api/v1/items/{id}/shares`, `PUT` and `DELETE /api/v1/items/{id}/shares/{user_id}` | People with access |
| `GET /api/v1/shared`, `GET /api/v1/shared/unseen` | Shared with me, and the count of new shares |
| `GET` and `POST /api/v1/items/{id}/links`, `PATCH` and `DELETE /api/v1/links/{id}` | Request, change and turn off links |
| `/api/v1/s/{token}/...` | The public link API used by the link page (no account) |
| `/api/v1/admin/...` | Overview, users, sessions, access, link approvals, settings, audit log and `audit.csv` (admins only) |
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
| A user is locked out | Lockouts end after 15 minutes. An admin can also reset the password. |

## Roadmap

| Version | Adds |
|---|---|
| v0.1 Core | Setup, sign-in, roles, users, folders, resumable uploads, downloads, encryption at rest, trash, search, audit log, TLS, Docker, Unraid. |
| **v0.2 Sharing** | Share files and folders with other users (viewer or editor). Public links with expiry, password and download limits, each approved by an admin. **(this release)** |
| v0.3 Shrink | Optional, per-folder shrinking of photos, videos and documents after upload. |
| v0.4 Browse | Previews, thumbnails, recent and starred files, and preview-only share links. |
| v0.5 WebDAV | Mount your drive on desktop and phone, with per-device app passwords. |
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
