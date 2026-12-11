# HTTP API

Every endpoint the web UI uses, with the role it needs and what it returns.

The API is unversioned and exists to serve Curator's own UI. It may change between releases without notice.

## Basics

- All bodies are JSON. Send `Content-Type: application/json`.
- Authentication is the `curator_session` cookie from `POST /api/login`. In [local mode](users-and-security.md#two-modes)
  every request acts as an admin and no cookie is needed.
- Paths are relative to the library root with `/` separators, for example `Tools/Behavior AI/Emerald AI 3.0`.
- Asset ids are derived from the asset's path, so an asset gets a new id when it moves.

Errors are JSON with an `error` message:

| Status | When |
|---|---|
| `401` | `{"error": "sign in first"}`: no valid session |
| `403` | `{"error": "your role can't do this; ask an admin"}`, or `{"error": "request from another site refused"}`: a write whose `Origin` isn't this server, or (local mode) a `Host` other than `127.0.0.1`, `localhost` or `[::1]` |
| `404` | An unknown asset, package or preview (`{"error": "not found"}`), a file that isn't there, or `{"error": "no such API endpoint"}` |
| `429` | `{"error": "too many failed sign-ins, try again in N minutes"}`: `POST /api/login` after 10 failures for that name from this IP within 15 minutes |
| `500` | Anything else, including invalid input, for example `{"error": "busy: Filing inbox"}` |

### Example with curl

```sh
curl -c jar -H 'Content-Type: application/json' \
  -d '{"name":"admin","password":"your-admin-password"}' http://localhost:8777/api/login
curl -b jar 'http://localhost:8777/api/files?q=explosion%20wav'
```

## Endpoints

| Method | Path | Minimum role |
|---|---|---|
| `GET` | [`/healthz`](#get-healthz) | none |
| `POST` | [`/api/login`](#post-apilogin) | none |
| `POST` | [`/api/logout`](#post-apilogout) | none |
| `GET` | [`/api/me`](#get-apime) | none (401 when signed out) |
| `POST` | [`/api/me/password`](#post-apimepassword) | Viewer |
| `GET` | [`/api/summary`](#get-apisummary) | Viewer |
| `GET` | [`/api/assets`](#get-apiassets) | Viewer |
| `GET` | [`/api/asset/{id}`](#get-apiassetid) | Viewer |
| `GET` | [`/api/files`](#get-apifiles) | Viewer |
| `GET` | [`/api/inbox`](#get-apiinbox) | Viewer |
| `GET` | [`/api/review`](#get-apireview) | Viewer |
| `GET` | [`/api/duplicates`](#get-apiduplicates) | Viewer |
| `GET` | [`/api/log`](#get-apilog) | Viewer |
| `GET` | [`/api/extract`](#get-apiextract) | Viewer |
| `GET` | [`/api/materials`](#get-apimaterials) | Viewer |
| `GET` | [`/prev/{id}`](#get-previd) | Viewer |
| `GET` | [`/thumb/{path}`](#get-thumbpath) | Viewer |
| `GET` | [`/render/{key}`](#get-renderkey) | Viewer |
| `GET` | [`/blendthumb/{path}`](#get-blendthumbpath) | Viewer |
| `GET` | [`/lib/{path}`](#get-libpath) | Viewer |
| `POST` | [`/api/inbox/apply`](#post-apiinboxapply) | Editor |
| `POST` | [`/api/file`](#post-apifile) | Editor |
| `POST` | [`/api/asset/{id}/recheck`](#post-apiassetidrecheck) | Editor |
| `POST` | [`/api/asset/{id}/render`](#post-apiassetidrender) | Editor |
| `POST` | [`/api/plan`](#post-apiplan) | Admin |
| `DELETE` | [`/api/plan`](#delete-apiplan) | Admin |
| `POST` | [`/api/plan/apply`](#post-apiplanapply) | Admin |
| `POST` | [`/api/undo`](#post-apiundo) | Admin |
| `POST` | [`/api/scan`](#post-apiscan) | Admin |
| `GET` | [`/api/settings`](#get-apisettings) | Admin |
| `POST` | [`/api/settings`](#post-apisettings) | Admin |
| `GET` | [`/api/covers/preview`](#get-apicoverspreview) | Admin |
| `POST` | [`/api/store/recheck-all`](#post-apistorerecheck-all) | Admin |
| `POST` | [`/api/asset/{id}/delete-package`](#post-apiassetiddelete-package) | Admin |
| `GET` | [`/api/older`](#get-apiolder) | Admin |
| `POST` | [`/api/older/delete`](#post-apiolderdelete) | Admin |
| `POST` | [`/api/duplicates/delete`](#post-apiduplicatesdelete) | Admin |
| `GET` | [`/api/users`](#get-apiusers) | Admin |
| `POST` | [`/api/users`](#post-apiusers) | Admin |
| `DELETE` | [`/api/users/{name}`](#delete-apiusersname) | Admin |

Any other path returns the web UI.

## Sign-in

### `POST /api/login`

Body: `{"name": "sam", "password": "..."}`. Names are not case-sensitive.

On success, sets the `curator_session` cookie (30 days) and returns the same object as `GET /api/me`. A wrong
name or password returns `401 {"error": "wrong name or password"}` after about a second. After 10 failures for one
name from one IP address within 15 minutes, sign-in with that name from that address returns `429` until the 15
minutes are over; a success clears the count.

### `POST /api/logout`

Ends the session in the cookie, if any, and clears the cookie. Returns `{"ok": true}`.

### `GET /healthz`

`200 ok` while the server answers and its index opens, `503` otherwise. No sign-in, and nothing about the
library. `curator health` calls it; the Docker image's `HEALTHCHECK` runs that.

### `GET /api/me`

The signed-in user, or `401` when signed out.

```json
{"name": "admin", "display": "Jane Doe", "role": "admin", "signin": true, "env": true}
```

`signin` is false in local mode. `env` is true for the admin from `CURATOR_ADMIN_USER`. `display` is
`CURATOR_ADMIN_NAME` for that admin, otherwise the name.

### `POST /api/me/password`

Body: `{"old": "...", "new": "..."}`. The new password needs 8 or more characters. Not allowed for the environment
admin. Your other sessions are signed out; this one stays. Returns `{"ok": true}`.

## Library

### `GET /api/summary`

Counts, categories and indexing status. The UI polls it every few seconds.

```json
{
  "root": "U:",
  "inbox_name": "_Unsorted",
  "counts": {"assets": 3655, "inbox": 2, "review": 1, "duplicates": 0, "updates": 14},
  "categories": [{"path": "Tools", "count": 412, "size": 98234567890}, {"path": "Tools/Behavior AI", "count": 23, "size": 4123456789}],
  "scan": {"running": true, "done": 762, "total": 3075, "last": 1764570000000, "started": 1764560000000, "phase": "packages"},
  "job": null
}
```

- `root` is the display root.
- `categories` covers the first two levels and excludes the inbox and `_Needs Review`.
- `scan.phase` is `folders`, `packages`, `store`, `covers`, or empty when idle. Times are milliseconds since 1970.
- `job` names the running background job (`"Filing inbox"`, `"Planning re-sort"` and so on) or is `null`.

### `GET /api/assets`

Every asset, including those in the inbox and `_Needs Review`.

```json
[{
  "id": "3f9c1a2b4d5e",
  "kind": "folder",
  "name": "Emerald AI 3.0",
  "path": "Tools/Behavior AI/Emerald AI 3.0",
  "category": ["Tools", "Behavior AI"],
  "images": ["/lib/Tools/Behavior%20AI/Emerald%20AI%203.0/Info.jpg"],
  "packages": [{
    "path": "Tools/Behavior AI/Emerald AI 3.0/Emerald AI v3.2.1.unitypackage",
    "size": 512345678, "mtime": 1764570000.0, "nfiles": 1843, "version": "3.2.1", "error": null,
    "store": {"id": "...", "title": "Emerald AI 3.0", "publisher": {"label": "..."}, "category": {"label": "..."},
              "version": "3.2.1", "version_id": "...", "unity_version": "2021.3.0f1", "pubdate": "..."}
  }],
  "size": 512345678,
  "mtime": 1764570000.0,
  "added": 1764590400.0,
  "version": "3.2.1",
  "thumb": "/thumb/Tools/Behavior%20AI/Emerald%20AI%203.0/Info.jpg?v=1764590400000",
  "latest": {"id": "...", "name": "3.3.0", "date": "...", "newer": true, "checked": 1764633600000},
  "models": 12
}]
```

- `kind` is `folder` (an asset folder), `package` (a loose package file) or `model` (a loose model file; `path` is
  the model, the files named after it are its loose files).
- `packages` is sorted newest version first (store version ID, then version name, then modification time). `store` is the metadata found in the package header,
  passed through as is, or `null`. `error` is set when the package can't be read.
- `thumb` is a small copy of the first image in the folder (`/thumb/{path}`, see below), or a package preview
  (`/prev/{id}`), or a picture drawn from its main model (`/render/{key}`), or the preview inside a loose `.blend`
  (`/blendthumb/{path}`), in that order, or `null`. `images` are the full-size originals.
- `latest` is the newest version on the Asset Store, or `null` when unknown. `newer` is true when it is newer than
  the newest package here (also for a re-upload under the same version name). `checked` is when Curator last read
  the store page (ms since 1970).
- `mtime` is its newest file's modification time and `added` when it arrived (seconds since 1970): when Curator
  first indexed its newest package, kept across moves and renames. Without packages, `added` is `mtime`.
- `models` is how many 3D model files it holds, loose or inside its packages. `render` is the key a picture of its
  main model is kept under, or `null` when it has no model the viewer opens.

### `GET /api/asset/{id}`

One asset and its contents.

```json
{
  "asset": { "...": "same shape as in /api/assets" },
  "files": [
    {"name": "Horse.fbx", "kind": "model", "path": "Assets/Hero/Horse.fbx", "size": 81234,
     "preview": "/prev/4182", "url": null, "pkg": "Tools/.../Hero.unitypackage"},
    {"name": "step1.wav", "kind": "audio", "path": "Sounds/step1.wav", "size": 52011,
     "preview": null, "url": "/lib/Audio/Footsteps%20Pack/Sounds/step1.wav", "pkg": null}
  ]
}
```

Files inside packages have `pkg` and maybe `preview`; loose files have `url`. At most 5,000 files per package and
5,000 loose files. `kind` is one of `prefab`, `model`, `texture`, `material`, `audio`, `script`, `shader`,
`scene`, `animation`, `other`.

### `GET /api/files`

Search files inside packages and loose files.

| Parameter | |
|---|---|
| `q` | Search words, case-insensitive; each must appear in the file path. Up to 6 words are used |
| `kind` | Optional: only return files of this kind (the `kinds` counts still cover all) |

```json
{
  "total": 37,
  "kinds": {"audio": 30, "prefab": 7},
  "groups": [{
    "asset": {"id": "3f9c1a2b4d5e", "name": "Explosions Pack", "category": ["Audio"], "thumb": null},
    "count": 30,
    "files": [{"name": "explosion_big.wav", "kind": "audio", "path": "Assets/SFX/explosion_big.wav", "size": 402311,
               "preview": null, "url": null, "pkg": "Audio/Explosions Pack/Explosions Pack.unitypackage"}]
  }]
}
```

Groups are sorted by number of matches. At most 2,000 files from packages and 500 loose files are returned,
before the `kind` filter. When an asset holds several versions of a package, each of its files also has `version`:
the version of the package it is in.

### `GET /api/inbox`

A dry-run plan for the inbox: where each item would go. Uses only Asset Store answers already cached (from scans);
filing the inbox looks up the rest, so an item the store hasn't answered for yet may land elsewhere than shown.

```json
{
  "moves": [{"src": "_Unsorted/Emerald AI v3.1.unitypackage", "dst": "Tools/Behavior AI/Emerald AI 3.0",
             "kind": "package", "ids": ["..."], "publisher": "...", "rename": "Emerald AI 3.0 v3.2.1.unitypackage"}],
  "notes": [{"path": "_Unsorted/weird-thing.rar", "why": "not on the Asset Store, can't tell what it is"}]
}
```

`kind` is `folder` or `package` (moved into the `dst` folder) or `file` (renamed to `dst`).

### `GET /api/review`

Items in `_Needs Review`.

```json
[{"asset": { "...": "asset" }, "why": "Can't look inside .rar files",
  "from": "_Unsorted/weird-thing.rar", "suggest": null}]
```

`why` is one of `Can't look inside .rar files`, `Not on the Asset Store`, `On the Asset Store as <category>`
(the store has answered since; for example `On the Asset Store as Tools / Behavior AI`),
`Asset Store not reached yet; Curator retries on the next scan`, `No longer on the Asset Store` or
`Its store page has no category`.

`from` is the path it was moved from, per the move log. `suggest` is the store category when there is one,
otherwise a category guessed from its contents, as a list such as `["Audio"]`, or `null`.

### `GET /api/duplicates`

Files under `_Duplicates/`: `[{"path": "_Duplicates/_Unsorted/Foo.unitypackage", "size": 1234, "mtime": 1764570000.0}]`.

### `POST /api/duplicates/delete`

Body `{"paths": ["_Duplicates/_Unsorted/Foo.unitypackage"]}`: paths `GET /api/duplicates` listed. Deletes each one
for good if the index knows a file with the same name and size outside the inbox and `_Duplicates/` with identical
bytes; others are kept, as are paths outside `_Duplicates/`. Each deletion is recorded in `moves.log` with a
`why` naming the copy. Job: `Deleting duplicates`; a scan follows.

### `GET /api/log`

The last 100 runs from `moves.log`, newest first, the pending re-sort plan, and the last 200 deletions (newest
first; they can't be undone).

```json
{
  "runs": [{"run": "1764570000000", "trigger": "inbox", "by": "auto", "undone": false, "undone_by": null,
            "moves": [{"src": "_Unsorted/Footsteps Pack", "dst": "Audio/Footsteps Pack"}]}],
  "plan": {"created": 1764571000000, "moves": [], "notes": []},
  "deleted": [{"deleted": "_Unsorted/FPS Engine v1.0.unitypackage", "at": 1764572000000, "by": "auto",
               "why": "an older version (v1.3.2 is in Systems/FPS Engine)"}]
}
```

`trigger` is `inbox`, `all` or `manual`. `by` is a user name, `auto` (watch loop) or `cli`. `plan` is `null`
when there is none.

### `GET /api/extract`

One file pulled out of an indexed package, cached in the data folder. Used by the 3D viewer.

| Parameter | |
|---|---|
| `pkg` | Package path; must be in the index |
| `path` | Path of the file inside the package (must be in the index), or |
| `name` | its file name (first match in the package) |
| `as=image` | Convert TGA, TIFF, BMP or PSD to PNG (at most 2048 pixels) |

Returns the file's bytes.

### `GET /api/materials`

The Unity materials a model in a `.unitypackage` would use. Parameters: `pkg`, `path` (the model inside the
package; both must be in the index).

```json
{
  "materials": {"horse_body": {"color": [1, 1, 1, 1], "map": "Assets/Hero/Textures/Horse_D.png", "normal": "Assets/Hero/Textures/Horse_N.png"}},
  "fallback": null
}
```

Keys are lower-case material names. `map` and `normal` are paths inside the package. `fallback` is a material to
use for meshes that match none.

### `GET /prev/{id}`

The PNG preview thumbnail of a file inside a package. The id comes from a `preview` URL.

### `GET /thumb/{path}`

A grid-sized copy of an image in the library, by its URL-encoded path: at most 480 px wide (and three times that
tall), JPEG, or PNG when the image has transparency. It is made on the first request and kept in the data folder's
`thumbs/`, so the grid doesn't pull 1-2 MB covers off the disk. The `v` in an asset's `thumb` URL changes when the
image does; responses can be cached for a year. GIF and WebP images, and images Curator can't read, redirect to
[`/lib/{path}`](#get-libpath). A path that leads out of the library, or isn't an image, is refused.

### `GET /render/{key}`

A picture the browser drew from an asset's main model, saved with
[`POST /api/asset/{id}/render`](#post-apiassetidrender): JPEG or PNG, at most 480 px wide, kept in `curator.db`.
Responses can be cached for a year (the `v` in the asset's `thumb` changes with a new picture).

### `GET /blendthumb/{path}`

The preview Blender saves inside a library `.blend` file, as PNG, by the file's URL-encoded path. Made on the first
request and kept in `thumbs/`. Plain and gzip-compressed `.blend` files are read; a file without a preview, or
zstd-compressed, or in a format Curator doesn't know, returns an error (the tile shows "no preview").

### `GET /lib/{path}`

Any file under the library root, by its URL-encoded path. Used for images, downloads and audio. A path that
leads out of the library (through a symlink too) returns 404.

Every response has `X-Content-Type-Options: nosniff` and `Content-Security-Policy: sandbox`. Images (PNG, JPEG,
GIF, WebP, BMP, TGA, TIFF) and audio are served inline; everything else, SVG included, has
`Content-Disposition: attachment`.

## Changes

Jobs run in the background, one at a time. They return `{"started": "<job name>"}` right away; when one is
already running they fail with `busy: <job name>`. Every job ends with a rescan. Watch `job` in
`GET /api/summary` to see when it is done; the rescan that follows shows in `scan` (it may wait for a scan
already running).

### `POST /api/inbox/apply`

Files everything in the inbox, like the **File inbox** button. Job: `Filing inbox`.

### `POST /api/file`

Moves items into categories, keeping their names. Body: a list.

```json
[{"path": "_Needs Review/weird-thing", "category": "Tools/Utilities"}]
```

`path` must be an item in `_Needs Review/` or the inbox; anything else is refused. A folder moves to `<category>/<name>`; a file moves into a new folder
`<category>/<file name without extension>/`. All items form one undoable run (`trigger: manual`).
Job: `Filing items`.

### `POST /api/plan`

Plans a whole-library re-sort and saves it to `plan.json`; nothing moves. Job: `Planning re-sort`. Read the
result from `GET /api/log`.

### `DELETE /api/plan`

Discards the saved plan. Returns `{"ok": true}`.

### `POST /api/plan/apply`

Applies the saved plan, skipping items that are gone, then removes `plan.json`. Job: `Applying re-sort`.

### `POST /api/undo`

Body: `{"run": "1764570000000"}`. Reverses that run. Job: `Undoing`.

### `POST /api/scan`

Rescans the library. Job: `Scanning library`. `GET /api/summary` shows who started the current scan in
`scan.by`: a user name, `automatic` or `command line`.

### `POST /api/asset/{id}/recheck`

In an asset folder, first renames store packages to `<title> v<version>.unitypackage` (a logged, undoable run with
trigger `recheck`; see [Package file names](organizing.md#package-file-names)). Then reads the asset's folder
again (new, changed, renamed and removed packages), so a package swapped by hand shows without waiting for the
daily scan. Then looks its products up on the Asset Store now, ignoring the
weekly cache, and returns the updated asset (with its new `latest`). Takes a few seconds. Fails while a scan is
running, when the store doesn't answer (the cached answer stays), with `--offline` (after re-reading the folder), or
for assets not from the store.

### `POST /api/asset/{id}/render`

Saves a picture of the asset's main model as its card image. `?name=<file name>&size=<bytes>` name the model the
picture shows; the body is the image (JPEG or PNG). The main model is the asset's biggest file the 3D viewer opens
(`render` in [`GET /api/assets`](#get-apiassets) is its key); a picture of any other file, or a body that isn't an
image, is refused. The picture is kept under the model's file name and size, so it stays when the asset moves. It
becomes the asset's `thumb` unless the asset has a picture of its own. Returns `{"thumb": "/render/…"}`. The web
UI sends one when it shows a model asset without a picture, and from **Render pictures** in **3D models**.

### `GET /api/settings`

```json
{"auto_file": true, "settle": 600, "replace_covers": false, "folders": {"Old/Props": "3D Models/Props", "Old/Keep": null},
 "inbox": "_Unsorted", "drop": "/drop", "offline": false, "store": {"products": 2410, "unanswered": 12}}
```

`auto_file`: whether the inbox is filed automatically (the saved setting, else `--watch`). `settle`: seconds an
item must sit unchanged before it is filed (`--settle`). `folders`: the folder map from `folders.json`.
`inbox`: the inbox folder's name at the library root (`--inbox`). `drop`: the drop folder's path (`--drop`), or
`null` without one. `replace_covers`: whether scans replace `Info` images with store covers.
`store.unanswered`: products the store never answered for; every scan (`POST /api/scan`) retries them.

### `POST /api/settings`

Body: any of `{"auto_file": false}`, `{"replace_covers": true}` and `{"folders": {...}}`. `auto_file` is saved in
the index and overrides `--watch` from then on. `replace_covers` (default false) lets scans replace `Info` images
with store covers. `folders` replaces `folders.json`; keys and values must be paths inside the library
(values may be `null`, meaning leave that folder where it is).

### `GET /api/covers/preview`

What scans would do if `replace_covers` were on, without changing or fetching anything: one entry per asset
folder that would get a new cover.

```json
[{"id": "33f1439a3ead", "name": "Mega Pack", "path": "3D Models/Props/Mega Pack", "thumb": "/thumb/.../Info.png?v=…",
  "cover": "https://assetstorev1-prd-cdn.unity3d.com/...jpg", "replaces": ["Info.png", "info_old.jpg"]}]
```

`cover` is null when the product hasn't been looked up yet (the next scan does), or when the cached URL isn't an
HTTPS address on Unity's own sites. `replaces` lists the file names of the `Info` images that would be deleted.

### `POST /api/store/recheck-all`

Marks every product's store answer stale; the job's rescan then looks each one up again, one request per second,
with progress in `scan`. Fails with `--offline`. Job: `Re-checking the Asset Store`.

### `POST /api/asset/{id}/delete-package`

Body `{"path": "Systems/FPS Engine/FPS Engine v1.3.2.unitypackage"}`. Deletes that package file for good, then
reads the asset's folder again. Only a package listed in that asset's `packages`, never its last one; fails while
a scan or a job runs. Recorded in `moves.log` as `{"deleted": path, "at": ms, "by": user}` (no run, so it can't be
undone). Returns `{"ok": true}`.

### `GET /api/older`

Older versions in the library: every Asset Store package outside the inbox and `_Needs Review` with a lower
store version ID than the newest package of the same product. From the index; reads only.

```json
[{"path": "Old Stuff/FPS Engine/FPS Engine v1.0.unitypackage", "size": 12345678, "version": "1.0",
  "newer": "v1.3.2 is in Systems/FPS Engine"}]
```

### `POST /api/older/delete`

Body `{"paths": ["Old Stuff/FPS Engine/FPS Engine v1.0.unitypackage"]}`: the paths `GET /api/older` listed.
Deletes them for good, each only if it is still an older version (both headers are read again), and an asset
folder left with only pictures and OS junk. A path that isn't an older version is ignored. Each deletion is
recorded in `moves.log` with a `why`. Job: `Deleting older versions`; a scan follows.

## Users

### `GET /api/users`

```json
[{"name": "admin", "role": "admin", "created": 1764500000000, "env": true},
 {"name": "sam", "role": "editor", "created": 1764510000000, "env": false}]
```

### `POST /api/users`

Creates a user or updates one. Body: `{"name": "sam", "password": "...", "role": "viewer"}`.

- `role` is `viewer`, `editor` or `admin`.
- `password` is required for a new user. For an existing user, leave it out (or empty) to change only the role;
  set it to reset the password, which signs the user out everywhere.
- The environment admin can't be changed here.

Returns `{"ok": true}`.

### `DELETE /api/users/{name}`

Deletes a user and their sessions. You can't delete yourself or the environment admin. Returns `{"ok": true}`.
