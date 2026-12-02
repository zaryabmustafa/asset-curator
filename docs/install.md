# Install

This page shows how to run Curator in Docker, on Unraid, or as a plain binary, and what happens on first start.

Run Curator on the machine that holds the files whenever you can. Indexing reads every package from start to
end, and reading them over a network share is many times slower than reading local disks.

## Docker

Each release publishes an image for amd64 and arm64: `ghcr.io/zaryabmustafa/asset-curator`. Tags: `0.1.0` (that
exact release), `0.1` (the newest 0.1.x) and `latest`. Pin `0.1` or an exact version on a server you don't want to
change under you.

Get the compose file into an empty folder:

```sh
mkdir curator && cd curator
curl -fsSLO https://raw.githubusercontent.com/zaryabmustafa/asset-curator/main/docker-compose.yml
```

Edit `docker-compose.yml`:

```yaml
services:
  curator:
    image: ghcr.io/zaryabmustafa/asset-curator:0.1
    container_name: curator
    # user: "99:100"          # the image already runs as 99:100 (Unraid's nobody:users)
    ports: ["8777:8777"]
    environment:
      CURATOR_ADMIN_USER: "admin"
      CURATOR_ADMIN_PASSWORD: "change-me-please"   # change it: Curator won't start with this placeholder
      # CURATOR_ADMIN_NAME: "Your Name"
      # CURATOR_DISPLAY_ROOT: "U:"
      CURATOR_WORKERS: "4"
    volumes:
      - /path/to/your/asset-library:/assets
      - ./data:/data
    restart: unless-stopped
```

Then start it:

```sh
docker compose up -d
docker logs -f curator
```

Open http://localhost:8777 (or `http://<server>:8777`) and sign in with `CURATOR_ADMIN_USER` and
`CURATOR_ADMIN_PASSWORD`.

What the image sets for you:

| Setting | Value in the image |
|---|---|
| `CURATOR_ROOT` | `/assets` |
| `CURATOR_DATA` | `/data` |
| `CURATOR_HOST` | `0.0.0.0` |
| Command | `serve --watch` |
| User | `99:100` (`nobody:users` on Unraid); `user:` in the compose file overrides it |
| Port | `8777` |
| Health check | `curator health` every 30 s (asks the server for `/healthz`), so Docker and Unraid show *healthy* |

Because the container listens on `0.0.0.0`, Curator refuses to start without `CURATOR_ADMIN_PASSWORD`, and also
while it is still `change-me-please` or another example password. See [Users and security](users-and-security.md).

**Volumes.**

- `/assets` is your library. It must be writable: organizing moves files, and scans write cover images. Mount the
  library as one volume. Moves within it are plain renames.
- `/drop` (optional) is a drop folder on its own mount, outside the library: set `CURATOR_DROP: /drop` and mount a
  share there. Settled items move into the inbox (copied, checked, then deleted from `/drop`). See
  [Organizing](organizing.md#the-inbox).
- `/data` holds the index, the move log and caches. Keep it on fast local storage if you can, and outside the
  library (Curator refuses to start with its data folder inside the library). See
  [Configuration](configuration.md#the-data-folder).
- Both must be writable by the container's user, `99:100` unless you set `user:`. For `./data`:
  `mkdir -p data && sudo chown -R 99:100 data`.

**Other options.** Flags without an environment variable, such as `--settle` or `--every`, go in `command`:

```yaml
    command: ["serve", "--watch", "--every", "300", "--settle", "1800"]
```

**One-off commands.** The image contains only the `curator` binary, so run commands through it:

```sh
docker exec curator /curator organize --all        # dry run of a full re-sort, printed to the terminal
docker exec curator /curator undo                  # reverse the last run
```

## Unraid

The same compose file works with a compose plugin for Unraid. Three things matter:

1. **Mount the share directly**, for example `/mnt/user/assets:/assets`. Do not point Curator at an SMB mount of
   the same share: local reads are far faster.
2. **Keep `/data` in appdata**, for example `/mnt/user/appdata/curator:/data`.
3. **Run as `nobody:users`.** The image already does (`99:100`). Files Curator moves keep their owner, and
   folders it creates get mode `0775` (group `users` can write), so the share stays editable over SMB. The
   appdata folder must be writable by that user:

   ```sh
   mkdir -p /mnt/user/appdata/curator && chown -R 99:100 /mnt/user/appdata/curator
   ```

Set `CURATOR_WORKERS` near the number of array disks the library spans, and `CURATOR_DISPLAY_ROOT` to the path
your team uses for the share (for example `U:` or `\\tower\assets`) so *Copy path* gives them a path that works on
their machines.

## Running the binary

Download the archive for your system from the
[latest release](https://github.com/zaryabmustafa/asset-curator/releases/latest), or build it (below). It is a single
file with the UI inside. Linux builds are static (musl), so they run on any distribution.

To check a download, compare it with `SHA256SUMS` from the same release, or verify where it was built:

```sh
gh attestation verify curator-v0.1.0-x86_64-unknown-linux-musl.tar.gz --repo zaryabmustafa/asset-curator
```

**Windows**

```powershell
curator.exe --root "D:\Unity Assets" serve --watch
```

**Linux and macOS**

```sh
./curator --root "/srv/unity-assets" serve --watch
```

The data folder defaults to `curator-data` in the current directory; set `--data` or `CURATOR_DATA` to keep it
somewhere fixed.

Without `CURATOR_ADMIN_PASSWORD`, Curator runs in local mode: no sign-in, and it only listens on `127.0.0.1`,
`localhost` or `::1`. To serve your network:

```sh
CURATOR_ADMIN_PASSWORD='a-long-password' ./curator --root /srv/unity-assets serve --watch --host 0.0.0.0
```

On Windows PowerShell, set the variable first: `$env:CURATOR_ADMIN_PASSWORD = 'a-long-password'`.

To keep it running, use whatever your system uses for services (systemd, launchd, Task Scheduler or NSSM).

## Building from source

You need current stable Rust, a C toolchain (SQLite is compiled from source) and Node 24 (LTS). Build the UI first: it
is embedded into the binary at compile time.

```sh
git clone https://github.com/zaryabmustafa/asset-curator && cd asset-curator
cd ui && npm ci && npm run build && cd ..
cargo build --release
```

The binary is `target/release/curator` (`curator.exe` on Windows).

## First run

1. **Reading folders.** Curator walks the library to find every package, folder and image. Assets appear in the
   UI as soon as this finishes. On a network share it takes a few minutes; locally it is faster.
2. **Reading packages.** Each package is read for its file list, Asset Store header and preview thumbnails,
   `--workers` at a time. This is the long part: for a large library it can take hours, and it is limited by disk
   and network speed. The sidebar shows progress and an estimate. You can browse and search while it runs.
3. **Checking the Asset Store.** Each store product's page is read once (one request per second) for its current
   category, cover and latest version. Skip this with `--offline`.
4. **Fetching covers** (only when an admin has turned on **Settings › Store covers**; off by default). Asset
   folders that hold a store package get the store cover saved as `Info.jpg`. See
   [Organizing](organizing.md#covers) for exactly what this changes on disk, and preview it first.

`serve` starts this first scan in the background as soon as it starts; when automatic filing is on (`--watch`,
the Docker default, until an admin turns it off in **Settings**, whose saved choice then wins) it files the
inbox first. The UI is usable while the scan runs.

Later scans are incremental: unchanged packages are skipped, and moved or renamed packages (same size and
modification time) keep their index.

## Upgrading

Docker:

```sh
docker compose pull
docker compose up -d
```

With a `0.1` tag this moves to the newest 0.1.x; change the tag in `docker-compose.yml` to move to a new minor
version. If you build from a clone instead: `git pull && docker compose up -d --build`.

Binary: stop Curator, replace the file with the one from the
[latest release](https://github.com/zaryabmustafa/asset-curator/releases/latest), start it again.

Your data folder carries over; the index schema is created or extended on start. If the index ever looks wrong
after an upgrade, rebuild it: see [How to reindex](faq.md#how-do-i-reindex-from-scratch).
