# Users and security

How sign-in, roles and sessions work, and how to expose Curator on a network safely.

## Two modes

**Signed-in mode.** When `CURATOR_ADMIN_PASSWORD` (or `--admin-password`) is set, everyone signs in. This is the
mode for a shared server, and the only one the Docker image allows.

**Local mode.** Without an admin password there is no sign-in: whoever opens the page acts as an admin named
`local`. To keep that safe, Curator refuses to start unless `--host` is `127.0.0.1`, `localhost` or `::1`, so
only the same machine can reach it, and it answers only requests addressed to `127.0.0.1`, `localhost` or
`[::1]` (other `Host` headers get 403), so a web page can't reach it through DNS rebinding. The sidebar shows
*Local mode*.

## The admin account

The first admin comes from the environment:

| Variable | Default | What it does |
|---|---|---|
| `CURATOR_ADMIN_USER` | `admin` | Sign-in name |
| `CURATOR_ADMIN_PASSWORD` | none | Password, at least 8 characters and not an example password, or Curator won't start |
| `CURATOR_ADMIN_NAME` | the sign-in name | Name shown in the sidebar, for example `Jane Doe` |

This account is written on every start: if it exists, its password is reset to the environment's and its role
to Admin. So the environment is the only place to manage it. In the UI it shows as *Managed in the server's
environment*, and it can't be edited, deleted or have its password changed there.

To change the admin password, change `CURATOR_ADMIN_PASSWORD` and restart; the admin is signed out everywhere.
To rename the admin, change `CURATOR_ADMIN_USER` and restart: the old admin account is deleted and signed out,
and the new name takes over. Accounts added under **Users** are not affected.

## Roles

Admins add everyone else under **Users** with one of three roles. Each role can do everything the role before it
can.

| What | Viewer | Editor | Admin |
|---|:-:|:-:|:-:|
| Browse, search assets and files inside packages | yes | yes | yes |
| Open the detail panel, Copy path, download any file in the library | yes | yes | yes |
| 3D preview | yes | yes | yes |
| See the Inbox plan, Needs review, Duplicates and Move log | yes | yes | yes |
| Change their own password | yes | yes | yes |
| **File inbox** | | yes | yes |
| File items from Needs review | | yes | yes |
| Re-check one asset on the Asset Store | | yes | yes |
| Save pictures drawn from 3D models as card images | | yes | yes |
| Preview, apply or discard a whole-library re-sort | | | yes |
| Undo a run | | | yes |
| Delete an older version of an asset (for good) | | | yes |
| **Scan now** | | | yes |
| **Settings**: automatic inbox filing, folder map, Asset Store re-checks, store covers and their preview | | | yes |
| Manage users | | | yes |

Role changes apply immediately, including to people already signed in.

Two things to know when picking roles:

- **Viewers can download every file under the library root** through `/lib/`, including `_Duplicates` and
  `_Needs Review`. Give access only to people who may have the whole library.
- **Editors move only waiting items.** Filing by hand (`POST /api/file`) accepts items in `_Needs Review/` or
  the inbox, nothing else in the library. Only admins re-sort the whole library. Every move is logged and an
  admin can undo it.

## Managing users

Under **Users** (admins only):

- **Add someone:** a name, a password and a role. Names use letters, digits, dots, dashes and underscores, up to
  64 characters, and are not case-sensitive (`Sam` and `sam` are the same user).
- **Change role** with the drop-down beside the user.
- **Reset password:** sets a new password and signs that user out everywhere.
- **Delete:** signs the user out and removes the account. You can't delete yourself.

Every move in the Move log records the name of the user who made it.

## Passwords

- At least 8 characters, for every account including the environment admin.
- The environment admin's can't be an example password: `change-me-please` (the docker-compose.yml
  placeholder), `changeme`, `change-me`, `password`, `password1`, `admin`, `administrator`, `12345678`,
  `123456789`, `qwerty123`, `letmein123`, `curator` or `curator123`, in any case. Curator refuses to start until
  `CURATOR_ADMIN_PASSWORD` is a real password.
- Stored as Argon2 hashes in `curator.db`, never in plain text.
- A wrong sign-in takes about one second to answer, which slows down guessing. Unknown names take as long as
  wrong passwords, so the response doesn't reveal which names exist. At most four passwords are checked at once.
- **Lockout:** after 10 failed sign-ins for one name from one IP address within 15 minutes, signing in with that
  name from that address gets `429 too many failed sign-ins, try again in N minutes` until the 15 minutes
  (counted from its first failure) are over. A successful sign-in clears the count. Behind a reverse proxy every
  client has the proxy's address, so a locked name is locked for everyone; other names still sign in. The count
  lives in memory and starts over when Curator restarts.
- **Headers:** Curator's pages can't be shown in a frame on another site (`frame-ancestors 'none'`) and are sent
  with `X-Content-Type-Options: nosniff` and `Referrer-Policy: same-origin`.

**Changing your own password.** Click your name at the bottom of the sidebar. A small form asks for your current
password and the new one twice. You stay signed in on this device; your other sessions are signed out. The
environment admin can't use this form.

## Sessions

Signing in sets one cookie:

| Property | Value |
|---|---|
| Name | `curator_session` |
| Content | A random 256-bit token; `curator.db` stores only its Blake2s hash, so a copy of the database can't sign anyone in |
| Flags | `HttpOnly`, `SameSite=Lax`, `Path=/`, plus `Secure` behind an HTTPS proxy |
| Lifetime | 30 days from sign-in |

Curator itself serves plain HTTP. Behind a reverse proxy that terminates HTTPS and sends
`X-Forwarded-Proto: https`, the cookie is marked `Secure` so browsers only send it over HTTPS. Signing out deletes the session on the
server. Expired sessions are cleaned up at the next sign-in. (Sessions from versions that stored the token itself
no longer match: everyone signs in once more after upgrading.)

**Requests from other sites.** A request that changes something (anything but `GET`/`HEAD`) is refused with 403
when its `Origin` header names a different host and port than the request's `Host` header (or `X-Forwarded-Host`,
for proxies that rewrite `Host`). Browsers always send `Origin` on such requests, so another web page can't make
your browser act in Curator; tools like `curl` send none and are unaffected.

## Exposing Curator safely

Curator serves plain HTTP; it has no TLS of its own. Passwords and session cookies cross the network
unencrypted unless you add encryption in front of it.

- **On a trusted LAN or over a VPN** (WireGuard, Tailscale and the like): serve on `0.0.0.0` with an admin
  password, and don't forward the port on your router.
- **Anywhere else:** put Curator behind a reverse proxy that terminates HTTPS (Caddy, nginx, Traefik, Nginx Proxy
  Manager or SWAG on Unraid) and bind Curator so only the proxy can reach it.
- Don't expose it to the internet without HTTPS. Anyone who can sign in can download the whole library.

In Docker, the image runs as user `99:100` (Unraid's `nobody:users`), not root. The library and data volumes
must be writable by that user; set `user:` in docker-compose.yml to run as someone else.

## Path safety

- Library files are served only from under the library root; a path that leads out of it through a symlink
  gets 404.
- Library files (`/lib/...`) are sent with `X-Content-Type-Options: nosniff` and `Content-Security-Policy:
  sandbox`. Only images (PNG, JPEG, GIF, WebP, BMP, TGA, TIFF) and audio are shown inline; everything else,
  SVG and HTML included, is sent as `Content-Disposition: attachment` and downloads, so a file in an asset pack
  can't run as a Curator page.
- The data folder can't be inside the library: Curator refuses to start if it is, so `/lib` can never serve the
  index.
- Paths sent to the API for filing must be plain names: no `..`, `.`, absolute paths, drive letters, or names
  that Windows would trim to nothing.
- The 3D viewer endpoints only open packages that are in the index, and only files the index lists inside them,
  so they can't be pointed at arbitrary files or fill the cache with misses.
- Reading packages is capped: a file's path entry at 4 KB, a baked preview at 8 MB, one extracted file (and
  everything held while extracting) at 512 MB. PSD textures over 8192 px on a side aren't converted.
- Curator contacts only `assetstore.unity.com` (product ids are digits only) and cover images on `https://`
  hosts under `unity.com` or `unity3d.com`, without following redirects, and nothing at all with `--offline`.
