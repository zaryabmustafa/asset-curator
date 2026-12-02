# Configuration

Curator is configured with command-line flags, most of which can also be set by environment variable.

```text
curator [global options] <command> [command options]
```

Global options work with every command and can go before or after the command name. A flag on the command line
wins over its environment variable.

## Commands

| Command | What it does |
|---|---|
| `scan` | Index the library (incremental), then check the Asset Store and fetch covers |
| `serve` | Run the web UI and API |
| `organize` | Sort the inbox (or everything with `--all`). Dry run unless `--apply` |
| `undo` | Reverse an organize run (default: the last one not yet undone) |
| `watch` | Sort the inbox every `--every` seconds and re-index after moves and at least daily, without the web UI |
| `health` | Exit 0 if `serve` on this machine answers `GET /healthz` within 5 s (uses `CURATOR_HOST`/`CURATOR_PORT`; for a container health check) |

`curator --help`, `curator <command> --help` and `curator --version` print the built-in help.

## Options

| Flag | Environment variable | Default | Applies to | What it does |
|---|---|---|---|---|
| `--root <path>` | `CURATOR_ROOT` | required | all | Your asset library folder |
| `--data <path>` | `CURATOR_DATA` | `curator-data` | all | Where the index, move log and caches live; created if missing, and must be outside the library |
| `--inbox <name>` | `CURATOR_INBOX` | `_Unsorted` | all | The inbox: one folder name at the library root (no `/`), e.g. `Unsorted`. If a folder there differs only in case, it is used |
| `--drop <path>` | `CURATOR_DROP` | none | all | Optional drop folder outside the library (its own mount); settled items move into the inbox |
| `--settle <seconds>` | | `600` | all | Leave items changed in the last N seconds alone |
| `--workers <n>` | `CURATOR_WORKERS` | `4` | all | Packages read in parallel |
| `--offline` | `CURATOR_OFFLINE` | off | all | Never contact the Asset Store |
| `--host <addr>` | `CURATOR_HOST` | `127.0.0.1` | `serve` | Address to listen on |
| `--port <n>` | `CURATOR_PORT` | `8777` | `serve` | Port to listen on |
| `--display-root <path>` | `CURATOR_DISPLAY_ROOT` | the `--root` value as typed | `serve` | Root shown and copied in the UI |
| `--admin-user <name>` | `CURATOR_ADMIN_USER` | `admin` | `serve` | Admin sign-in name |
| `--admin-name <text>` | `CURATOR_ADMIN_NAME` | the sign-in name | `serve` | Admin name shown in the UI |
| `--admin-password <pw>` | `CURATOR_ADMIN_PASSWORD` | none | `serve` | Admin password. Without it there is no sign-in and Curator only serves this machine |
| `--watch` | | off | `serve` | File the inbox automatically, until an admin changes it in **Settings** |
| `--every <seconds>` | | `60` | `serve`, `watch` | Seconds between inbox checks |
| `--all` | | off | `organize` | Plan the whole library, not only the inbox |
| `--apply` | | off | `organize` | Make the moves instead of printing them |
| `--run <id>` | | last run | `undo` | Which run to reverse (the run id from the move log) |

The Docker image sets `CURATOR_ROOT=/assets`, `CURATOR_DATA=/data`, `CURATOR_HOST=0.0.0.0` and runs
`serve --watch`. See [Install](install.md#docker).

Prefer the environment variable for the admin password: command-line arguments are visible to other users of the
machine in process lists.

## Notes

### Display root and Copy path

*Copy path* in the detail panel copies the asset's full path for pasting into Unity's
*Assets › Import Package › Custom Package*. It is built from the display root plus the path inside the library:
the package itself when the asset has one package, otherwise the asset's folder.

By default the display root is `--root` exactly as you typed it. When your team reaches the library another way,
set it to that path:

| Curator runs with | Team opens the share as | Set `CURATOR_DISPLAY_ROOT` to | Copy path gives |
|---|---|---|---|
| `--root /assets` (Docker) | drive `U:` | `U:` | `U:\Tools\Behavior AI\Emerald AI 3.0\...` |
| `--root /mnt/user/assets` | `\\tower\assets` | `\\tower\assets` | `\\tower\assets\Tools\...` |

A display root that starts with a drive letter or `\\` gets backslashes; anything else keeps forward slashes.

### Offline mode

`--offline` stops every request to the Asset Store:

- no category lookups: items that have no cached category are placed by your folder map or their contents, or go
  to `_Needs Review`;
- no update checks;
- no covers downloaded, so existing `Info` images are left as they are.

Lookups cached earlier are still used, however old they are. Everything read from the package headers (title,
publisher, version and so on) works offline.

### Workers

`--workers` is how many packages are read at once. Indexing mostly waits on disk reads, so keep it near the
number of disks the library spans.

### Settle time

An item is left alone while any file in it was modified in the last `--settle` seconds (10 minutes by default),
so a copy in progress is not filed half-finished. This applies to the inbox and to whole-library re-sorts. The Inbox page shows these items with
"changed in the last few minutes, maybe still copying". Raise it if large copies over a slow link pause for longer.

### Watch interval

`serve` checks the inbox every `--every` seconds (60 by default). It re-indexes the library when it starts, when
the inbox's contents change, after any run that moved something, and at least once a day, so new inbox items
show up within a minute. With `--watch` (and the `watch` command) it also files the inbox by itself; an admin
can turn that on or off in **Settings**, and that choice then wins over the flag. Packages
you add straight into category folders, rather than the inbox, appear after the daily scan or when an admin
presses **Scan now**.

### The data folder

| File | What it is |
|---|---|
| `curator.db` (and `curator.db-wal`, `curator.db-shm`) | SQLite: the package and file index, preview thumbnails, pictures drawn from models, the Asset Store lookup cache, user accounts and sessions |
| `moves.log` | One JSON line per move and per undo. The move log and undo read only this file |
| `plan.json` | A whole-library re-sort preview waiting to be applied or discarded. Removed when applied |
| `folders.json` | Optional map from your old folder names to categories. Edit it in **Settings › Folder map** or by hand; see [Organizing](organizing.md#items-not-on-the-store) |
| `extract/` | Cache of files pulled out of packages for the 3D viewer, converted textures and material lookups. Never cleaned up by Curator |
| `thumbs/` | Small copies of cover images and `.blend` previews for the library grid, made the first time a tile is shown. Never cleaned up by Curator |

What you can delete, with Curator stopped:

- **`extract/`**: safe. It refills as people open 3D previews.
- **`thumbs/`**: safe. It refills as people browse the library; the first scroll is slower until it does.
- **`plan.json`**: safe. It is the same as pressing **Discard** on the re-sort preview.
- **`curator.db`** (with its `-wal` and `-shm` files): rebuilds on the next scan, but you lose more than the index.
  User accounts you created, sessions and pictures drawn from models are gone (the environment admin is recreated on start), and every Asset
  Store product is looked up again, one per second. `moves.log` is separate, so undo keeps working.
- **`moves.log`**: don't. Without it the move log is empty and nothing can be undone.
