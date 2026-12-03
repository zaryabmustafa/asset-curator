# FAQ

Answers to common questions and fixes for common problems.

- [The first scan is very slow](#the-first-scan-is-very-slow)
- [Curator won't start](#curator-wont-start)
- [New packages don't show up](#new-packages-dont-show-up)
- [A tile says "can't read package"](#a-tile-says-cant-read-package)
- [The contents of .rar files aren't listed](#the-contents-of-rar-files-arent-listed)
- [A model can't be shown in 3D](#a-model-cant-be-shown-in-3d)
- [Covers are missing](#covers-are-missing)
- [Store lookups fail](#store-lookups-fail)
- [Moves fail with "permission denied" on Unraid](#moves-fail-with-permission-denied-on-unraid)
- [Things moved that I didn't move](#things-moved-that-i-didnt-move)
- [How do I undo a move?](#how-do-i-undo-a-move)
- [How do I reindex from scratch?](#how-do-i-reindex-from-scratch)
- [I forgot the admin password](#i-forgot-the-admin-password)
- [How do I change the admin name?](#how-do-i-change-the-admin-name)
- [My library already has an Unsorted folder](#my-library-already-has-an-unsorted-folder)

## The first scan is very slow

Indexing reads every package from start to end to list its files and previews, so it is limited by disk and
network speed, not CPU. Over SMB from another machine it is many times slower than on the machine that holds
the files.

- Run Curator on the NAS or file server itself, with the library mounted directly. See [Install](install.md#unraid).
- Set `--workers` (`CURATOR_WORKERS`) near the number of disks the library spans.
- Keep using the UI meanwhile: assets appear after the folder walk, and details fill in as packages are read.
  The sidebar shows progress and an estimate; `docker logs -f curator` shows each package.
- After the package phase, Curator checks each Asset Store product once, one per second. Use `--offline` to skip
  that.

The first scan is the slow one. Later scans only read new or changed packages, and moved packages keep their
index.

## Curator won't start

It prints the reason and exits:

- *set CURATOR_ADMIN_PASSWORD (or --admin-password) before serving on …*: you are serving on a network address
  without an admin password. Set one, or serve on `127.0.0.1`. The Docker image always serves on `0.0.0.0`.
- *CURATOR_ADMIN_PASSWORD needs at least 8 characters*: use a longer password.
- *--root (or CURATOR_ROOT) is required*: tell Curator where the library is.

## New packages don't show up

The UI shows what the last scan found. `serve` scans when it starts, when the inbox's contents change (checked
every minute), after any run that moves something, and at least once a day:

- Items dropped into the inbox appear in the Inbox view within a minute. With `--watch` they are filed once they
  have settled (10 minutes by default).
- Packages added anywhere else appear after the next scan.

An admin can press **Scan now** in the sidebar to scan now.

## A tile says "can't read package"

The package couldn't be read, usually because it is damaged or was only partly downloaded or copied. The scan log
shows the error, for example `ERROR not a gzip or tar file` or `ERROR corrupt deflate stream`. Download it again
from Unity, replace the file, and scan again. Uncompressed `.unitypackage` files (a plain tar) are read like
compressed ones.

## The contents of .rar files aren't listed

Curator has no reader for them (the only complete RAR reader is RARLAB's own, under a licence that doesn't fit
this project). They show up as assets with their size, but their files aren't indexed or searchable, and they
can't be sorted by contents, so in the inbox they go to Needs review unless they are in your folder map. Repack
them as `.7z` or `.zip` if you want their contents searchable.

`.7z` archives are read: their file list comes from the archive's headers, and models in them open in the 3D
viewer. LZMA and LZMA2 (7-Zip's default), Deflate and PPMd are supported. One with an encrypted file list (a
password) shows as *can't read*; one packed with BZip2 or a password still lists its files, but they can't be
opened in the viewer.

## A model can't be shown in 3D

- **"It's an FBX 6.1 file"** (or similar): the viewer reads FBX 7 (2011) and newer. Unity still imports the file.
- `.blend`, `.max`, `.ma`, `.mb`, `.3ds` and MikuMikuDance `.pmx`/`.pmd` are listed as models but can't be previewed.
- A model that loads grey or untextured: Curator found no texture or material for it. Materials are read only
  from `.unitypackage` files; loose models get only the textures their own file names. Shading is approximate in
  any case. See [3D preview](using.md#3d-preview).

## Covers are missing

A tile shows the folder's `Info` image, or else a preview baked into a package, or else *no preview*. Store
covers are downloaded during scans, and only:

- when an admin has turned on **Settings › Store covers** (off by default);
- when Curator isn't in `--offline` mode;
- for asset **folders** that hold an Asset Store package (a loose package in a category folder gets one once it
  is filed into its own folder);
- when the product's store page still exists.

Run **Scan now** after going back online. See [Covers](organizing.md#covers) for what a cover replaces.

## Store lookups fail

Failures are printed as `store lookup <id>: <error>`. Curator keeps whatever it had cached and tries again at
the next scan or filing. Check that the server can reach `https://assetstore.unity.com`.

If a lookup fails while an inbox item is being filed, Curator doesn't know its store category, so the item is
placed like a non-store item: by your folder map, by its contents, or in Needs review, which then shows *Asset
Store not reached yet*. A whole-library re-sort later moves it to its store category. If the store is unreachable
for a while, consider turning off **File the inbox automatically** in **Settings** until it is back.

A product removed from the store returns 404. Curator then treats it as not on the store, and Needs review shows
*No longer on the Asset Store*.

## Moves fail with "permission denied" on Unraid

Moving means renaming, which needs write access to both folders.

- Run the container as `nobody:users` (`99:100`): the image does this unless `user:` in `docker-compose.yml`
  says otherwise.
- Make sure the share is owned by `nobody:users` and writable. Unraid's *Docker Safe New Perms* tool resets
  this.
- Make the appdata folder writable too: `chown -R 99:100 /mnt/user/appdata/curator`.
- Mount the whole library as one volume. A rename between two separate mounts fails.

If you set another `user:`, covers and folders Curator creates belong to that user. New folders get mode `0775`
(writable by their group) and new files keep the default mode.

## Things moved that I didn't move

With `--watch`, the inbox is filed automatically every minute; the Docker image runs `serve --watch` by default.
That only touches items in `_Unsorted/`. Everything else moves only when someone files Needs review items,
applies a whole-library re-sort, or undoes a run. *Nothing moves until you say so* on the Needs review page means
exactly that: items in Needs review stay until someone files them.

Check the Move log: every run shows who started it (`automatic` for the watch loop). To stop automatic filing,
turn off **File the inbox automatically** in **Settings** (admins). Once saved there, that setting wins over
`--watch`, so removing the flag alone doesn't stop it. Curator still keeps the index fresh, but files nothing
until someone presses **File inbox**. Automatic filing also waits while a job started from the web UI runs, and
it leaves alone items an undo put back in the inbox: file those by hand.

Scans write store covers into asset folders, replacing older `Info` images, only while **Settings › Store covers**
is on. It is off by default; use **Preview changes** there to see what it would do.

## How do I undo a move?

Open **Move log**, find the run and press **Undo** (admins only). From the command line:

```sh
curator --root "D:/Unity Assets" undo                     # the last run not yet undone
curator --root "D:/Unity Assets" undo --run 1764570000000
docker exec curator /curator undo                         # in Docker
```

Items moved again since are skipped and reported. Replaced `Info` images are not restored. See
[The move log and undo](organizing.md#the-move-log-and-undo).

## How do I reindex from scratch?

**Scan now** (or `curator scan`) is incremental and is what you want in most cases.

For a full rebuild, stop Curator, delete `curator.db`, `curator.db-wal` and `curator.db-shm` from the data folder,
and start it again with `--watch` (or run `curator scan`). Know what you lose: user accounts other than the
environment admin, all sessions, and the Asset Store cache, so every product is looked up again at one per
second. `moves.log` is untouched and undo still works. See [The data folder](configuration.md#the-data-folder).

## I forgot the admin password

The environment admin's password is whatever `CURATOR_ADMIN_PASSWORD` says. Set a new one and restart Curator;
it is applied on start. In Docker:

```sh
docker compose up -d     # after editing CURATOR_ADMIN_PASSWORD in docker-compose.yml
```

For any other account, the environment admin (or any admin) resets the password under **Users**.

## How do I change the admin name?

To change only the name shown in the sidebar, set `CURATOR_ADMIN_NAME` and restart. Sign-in still uses
`CURATOR_ADMIN_USER`.

To change the sign-in name, set `CURATOR_ADMIN_USER` and restart. The environment is the only source of the admin
account, so Curator replaces the old one: it is deleted and signed out, and the new name signs in with
`CURATOR_ADMIN_PASSWORD`. Accounts you added under **Users** are not affected. If the new name matches one of
those, that account becomes the environment admin.

## My library already has an Unsorted folder

Curator's inbox is `_Unsorted` by default, so an existing `Unsorted` folder counts as an ordinary folder: a re-sort
files its contents, and a separate `_Unsorted` appears as the inbox. To use your folder as the inbox, set
`CURATOR_INBOX: "Unsorted"` (or `--inbox Unsorted`) and restart. To drop new packages on a different share
instead, see the drop folder in [Organizing](organizing.md#the-inbox).
