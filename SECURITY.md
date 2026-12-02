# Security

Curator moves and deletes files in your asset library, serves those files over the network, and holds the
accounts that decide who may do that. A security bug in it matters, so please report one privately.

## Reporting a vulnerability

Use [GitHub's private vulnerability reporting](https://github.com/zaryabmustafa/asset-curator/security/advisories/new):
on the repository's **Security** tab, choose **Report a vulnerability**. Please don't open a public issue for it.

Say what an attacker can do and what they need for it (a place on the LAN, a Viewer or Editor account, a crafted
package dropped into the inbox, control of a page the admin visits, and so on), and how to reproduce it. You'll get
an answer within a week, and a fix or a plan once the report is confirmed. Reporters are credited in the release
notes unless they'd rather not be.

## Supported versions

Only the [latest release](https://github.com/zaryabmustafa/asset-curator/releases/latest) gets fixes.

## Most worth looking at

- **Files on disk.** Curator must only move what a person or the inbox rules asked for, log every move so it can be
  undone, and never delete library files except the `Info` images that store covers replace (only when an admin turns
  that on) and an older package of an asset an admin deletes in the detail panel. Anything that makes it delete or overwrite something else, lose data in a move across mounts, or move
  files outside the library is in scope. See [What Curator changes on disk](docs/organizing.md#what-curator-changes-on-disk).
- **Paths from outside.** Paths in API requests, inside packages and archives, in `moves.log` and in the folder map
  must stay inside the library (`under()`), including through symlinks and Windows path forms.
- **Roles.** A Viewer must not be able to change anything, and an Editor must not be able to do an admin's job
  (re-sort, undo, scan, users, settings). See [Users and security](docs/users-and-security.md).
- **Sign-in and sessions.** Password hashing, session tokens (stored hashed), the login lockout, and the environment
  admin.
- **Other sites.** Cross-site requests, DNS rebinding in local mode, and files under `/lib` running as Curator's
  own pages.
- **Crafted input.** Packages, zips, PSD and other images, models and `.mat` files that crash Curator, exhaust memory
  or make it read outside the package.
- **Network fetches.** Curator only contacts the Asset Store (product ids are digits) and Unity's image hosts for
  covers.
