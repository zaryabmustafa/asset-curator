# Organizing

How Curator decides where each item belongs, moves it there, records the move, and undoes it.

## The short version

- Drop new items into `_Unsorted/` (the inbox). Curator shows where each will go.
- Items are filed when an Editor presses **File inbox**, or by themselves every minute when Curator runs with
  `--watch` (the Docker default).
- Asset Store packages go to `<store category>/<store title>/`. Other items go where your folder map says, or
  where their contents suggest. Anything unclear goes to `_Needs Review/`.
- The rest of the library only moves when an admin applies a whole-library re-sort, after previewing it.
- Every move is written to `moves.log` and can be undone from the Move log.
- An older version of a store product the library already has newer is deleted when it's filed. Deletions are
  logged too, under *Deleted* in the Move log, but can't be undone.

## The inbox

The inbox is the folder `_Unsorted` under the library root. Point it at another folder inside the library with
`CURATOR_INBOX` (`--inbox`), for example an existing `Unsorted`. Copy packages, zips, archives or whole asset
folders into it. Each loose package file and each asset folder in it is one item.

**A drop folder on its own mount.** Set `CURATOR_DROP` (`--drop`) to a folder outside the library, for example a
separate share mounted at `/drop` in Docker. Every minute, settled items there move into the inbox, where they
are previewed and filed as usual. An item is settled when it looks exactly the same as on the previous pass (same
number of files, same total size, same newest modification time of any file or folder in it) **and** nothing in
it changed in the last `--settle` seconds. The two-pass check matters because some copy tools keep the original,
old file times. Hidden files and OS junk (`Thumbs.db`, `desktop.ini`, `.DS_Store`) are left where they are.
Bringing an item in is like copying it into the inbox by hand: it isn't a logged move, but filing it afterwards
is. Only one intake runs at a time, and the watcher doesn't take items in while a job started from the web UI
runs.

At startup Curator refuses a drop folder inside the library or the data folder, or one that holds either. It
also creates and deletes a probe file (`.curator-probe`) there, and stops with an error if it can't (a read-only
mount, or a folder owned by another user, e.g. not writable for 99:100 on unRAID).

**Moves across mounts.** When a move crosses mounts (the drop folder, or a library spread over several shares), a
rename can't work, so Curator:

1. copies the item into a hidden `.curator-incoming-<name>` beside the destination (on the destination's mount;
   scans, the inbox preview and filing ignore names starting with `.curator-`). Nothing is ever overwritten: a
   file whose name is already taken, for example `a.png` next to `A.png` on a share that ignores case, is an
   error. Every copied file must have the source's full length and gets its modification time; copies are never
   read-only, even when the original was;
2. reads the original again. If any file was added, changed or removed while copying, it deletes the temporary
   copy, leaves the original alone and reports "changed while copying; will retry". The drop folder retries it
   once it has settled again;
3. deletes exactly the files it copied, nothing else (a read-only file gets its read-only flag cleared first),
   then removes their folders deepest first, only those that are now empty;
4. renames the temporary copy to the destination.

If the copy fails, only the temporary copy is removed and the original stays. If the very first original file
can't be deleted, nothing has been deleted yet: the temporary copy is removed and the original stays, with an
error. If a later one can't be deleted, the complete copy still goes to the destination (so every file is safe
there), the files that couldn't be deleted stay where they were, and Curator logs a warning listing them. A drop
folder item that fails either way, or that can't be copied, is skipped until something in it changes (or Curator
restarts), so it isn't copied again every minute. If Curator is stopped in the middle of a move, a
`.curator-incoming-*` folder may be left behind; Curator never reuses or deletes one, so check what is in it and
remove or rename it by hand.

The **Inbox** view, and the inbox strip at the top of the Library, show the waiting items, each with its
destination or why it needs you. Curator checks the inbox every minute and re-indexes when its contents change,
so new arrivals show up within a minute.
Items are filed:

- when an Editor or Admin presses **File inbox**, or
- automatically every `--every` seconds (60 by default) when **File the inbox automatically** is on in
  **Settings**. It starts on when Curator runs with `serve --watch` (the Docker default) or `watch`; an admin's
  choice in Settings then sticks across restarts and wins over the flag. Automatic filing waits while a job
  started from the web UI runs, and skips items an undo put back in the inbox (file those by hand), or
- when you run `curator organize --apply`.

The inbox folder itself is never removed, even when empty, and is never treated as an asset itself (nor is
`_Needs Review`), even when it holds only loose files.

The **Inbox** view is a preview: it uses only Asset Store answers Curator already has from scans. Filing looks
up the rest, so an item the store hasn't answered for yet can land somewhere other than the preview said.

**Settle time.** An item is skipped while any file in it changed in the last `--settle` seconds (600 by
default), so a copy still in progress is not filed. It is picked up on a later pass.

## Where an item goes

### Asset Store packages

A `.unitypackage` downloaded through Unity carries its store ID in its header. For each product Curator reads
its store page, `https://assetstore.unity.com/packages/slug/<id>`, which redirects to the product's current
category path. The category names come from that page.

- **Destination:** `<store category>/<title>/`, for example `Tools/Behavior AI/Emerald AI 3.0/`. The category
  is the store's current one; the folder name is the title recorded in the package. When an item holds several
  store packages, the one with the highest store version ID decides.
- **Requests:** one per product, then a one-second pause. Results are cached in the index and re-read after a
  week. A product whose page is gone (404) is treated as not on the store. On a network error the cached result
  is kept and the lookup is retried next time.
- **Offline:** with `--offline` only cached lookups are used. A product never looked up is treated like a
  non-store item.
- **Same product, another version:** an inbox item of a product the library already holds goes into the folder
  that holds it (the one with its newest package), wherever that is, even when the store has moved the product
  to another category since. A newer version is filed beside the older ones there; delete those from the detail
  panel, or all at once under **Older versions** in Settings, when you no longer need them. Otherwise, when the destination folder already exists, the new item is merged into it, so
  all versions of a product live in one folder. Several versions of one product in a folder count as one asset
  even without an `Info` image.
- **Older than what's here:** an inbox item that holds only older versions of products the library already has
  newer is **deleted** when it's filed, not filed. Older means a lower Asset Store version ID than the newest
  package of the same product outside the inbox and Needs review; file dates and names don't count. It applies to
  a loose `.unitypackage` and to a folder holding only such packages plus pictures or OS junk. A folder with any
  other file, a package without a store version ID (zips, archives, anything not from the Asset Store) and the
  same version again (filed as usual, to `_Duplicates/` when it's an exact copy) are never deleted. Before
  deleting, Curator reads both packages' headers again, so a newer copy that has been removed since the last scan
  doesn't count. The inbox shows these items as *Older: deleted on filing*.
- **Different product, same name:** when the existing folder holds store packages of a different product only,
  the new folder is named `<title> - <publisher>` instead.

Folder and file names are made safe for Windows and SMB: characters like `< > : " / \ | ? *` become spaces, and
trailing dots and spaces are dropped.

### Package file names

A `.unitypackage` from the Asset Store is named after the title and version recorded inside it:
`<title> v<version>.unitypackage`, made safe for Windows like folder names.

| File name | Inside | Renamed to |
|---|---|---|
| `FPS Engine v1.6.2 (04 Nov 2026).unitypackage` | FPS Engine, `1.6.2` | `FPS Engine v1.6.2.unitypackage` |
| `fps_engine.unitypackage` | FPS Engine, `1.6.2` | `FPS Engine v1.6.2.unitypackage` |
| `Horse.unitypackage` | Horse: Deluxe, `1.3` | `Horse Deluxe v1.3.unitypackage` |
| `FPS Engine v1.6.2.unitypackage` | FPS Engine, `1.6.2` | unchanged |
| `FPS Engine v1.6.2 (2).unitypackage` | FPS Engine, `1.6.2` | unchanged (kept apart from another copy) |

A name that differs only in upper and lower case is left alone. Other packages (zips, and `.unitypackage` files
whose header has a version but no title) keep their name; only a version in it that disagrees with the one inside
is corrected (`Kit v1.0.unitypackage` with `1.2` inside becomes `Kit v1.2.unitypackage`; with no version in the
name, ` v<version>` is appended).

Packages are renamed when they're filed from the inbox (as they move), in a whole-library re-sort (where they
are), and when someone presses **Re-check** on an asset folder (its packages, where they are). If the new name is
taken, ` (2)`, ` (3)` and so on is added. Each rename is a logged, undoable move.

### Items not on the store

Zips, archives, asset folders and packages without a store ID (or whose store category is unknown) are placed
in this order:

1. **Your folder map.** Admins edit it under **Settings › Folder map**; it is saved as `folders.json` in the data
   folder, which you can also edit by hand. The longest key that matches the start of
   the item's path (including its own name) gives its category. A `null` value means "leave this alone". Copy
   [`folders.example.json`](../folders.example.json) as a starting point:

   ```json
   {
     "3D Models/Vehicles": "3D/Vehicles",
     "Sounds": "Audio",
     "Shaders": "VFX/Shaders",
     "Internal": null
   }
   ```

   Keys are paths relative to the library root, with `/`. The map is meant for the whole-library re-sort of an
   existing collection; items in the inbox have paths that start with `_Unsorted/`.

2. **What's inside.** Curator counts the files in the item by kind and picks the category with the most:

   | Kind | Category | Weight |
   |---|---|---|
   | audio | `Audio` | 1 |
   | shader | `VFX/Shaders` | 1 |
   | animation | `3D/Animations` | 1 |
   | model, prefab | `3D` | 1 each |
   | script | `Tools/Utilities` | 1 |
   | texture, material | `2D/Textures & Materials` | 0.04 each |

   Textures count little because almost every pack has them: a model wears a dozen maps and materials, so it
   takes 25 of them to outvote one model.

   An item that comes out as plain `3D` goes on to the store's 3D subcategory its name points to, so it lands
   beside store packages of its kind: `PoliceCar.fbx` goes to `3D/Vehicles/Land/`, `Zombie Town` to
   `3D/Environments/Urban/`, `donkey.glb` to `3D/Characters/Animals/`. Curator reads the item's own name first,
   then its folders, then what most of its model files are called. Scene words win (`Zombie Town` is a town),
   then vehicles, characters, vegetation and props. The subcategories it uses: Environments (Urban, Industrial,
   Dungeons, Historic, Landscapes, Sci-Fi), Vehicles (Space, Air, Sea, Land), Characters (Robots, Creatures,
   Animals, Humanoids), Vegetation (Trees, Plants) and Props (Guns, Weapons, Furniture). A name that matches
   nothing stays in `3D`.

3. **`_Needs Review`.** If neither gives an answer (for example a `.rar` or `.7z`, whose contents Curator can't
   read), the item goes to `_Needs Review/<name>/`.

Non-store items keep their name. A loose file such as `Footsteps.zip` goes into a folder named after it:
`Audio/Footsteps/Footsteps.zip`. A single model goes the same way with the files named after it:
`3D/Vehicles/Land/PoliceCar/` gets `PoliceCar.fbx`, `PoliceCar.mtl` and `PoliceCar_albedo.png`. Packs move whole.

### Needs review

The **Needs review** view lists everything in `_Needs Review/`, with why it is there (*Can't look inside
.rar files*, *Not on the Asset Store*, *No longer on the Asset Store*, *Asset Store not reached yet* when a
lookup failed and will be retried, *Its store page has no category*, or *On the Asset Store as ...* when the
store has answered since it was filed here), where it came from, and a suggested category: the store's when it
has one, otherwise a guess from its contents. Pick a category and press **File**, or **File N with a category** for all items that
have one. This needs the Editor role. Items keep their names; the move is logged as *Filed by hand* and can be
undone. Items you leave here stay until you file them.

### Name clashes and duplicates

Curator never overwrites a file. When a file with the same name already exists at the destination:

- **same size:** the incoming file is treated as a duplicate and moved to `_Duplicates/`, under the path it came
  from;
- **different size:** the incoming file is renamed `name (2).ext`, `name (3).ext` and so on.

Duplicates are detected by name and size only, not by content. Review `_Duplicates/` (the **Duplicates** view);
**Delete duplicates** there removes the ones that are identical, byte for byte, to a copy in the library.

## Re-sorting the whole library

To bring an existing collection into the store's categories, or to catch up after the store changes its
categories:

1. An admin opens **Move log** and presses **Preview re-sort of whole library**. Curator plans every item in the
   library (this makes store lookups, so it can take a while) and saves the plan to `plan.json`. Nothing moves.
2. The preview shows how many items will move, how many go to Needs review, totals per top-level category and the
   first moves. Deletions are 0 unless the inbox holds older versions of products the library has newer, which
   are deleted as when filing the inbox.
3. Press **Apply N changes**, or **Discard**. Items that moved or vanished since the preview are skipped. After the
   moves, Curator rescans.

What a re-sort leaves alone: `_Duplicates/`, hidden folders (names starting with `.`), items mapped to `null` in `folders.json`, and items without a store
category that already sit under a store top-level folder (`2D`, `3D`, `Add-Ons`, `Audio`, `Decentralization`,
`Essentials`, `Templates`, `Tools`, `VFX`) or in `_Needs Review`. One exception: models that aren't from the store
and sit directly in `3D/` or in a dump folder there (`3D/FBX/`) move to the 3D subcategory their name points to;
ones whose name matches nothing stay. And items that aren't from the store, sit directly in
`2D/Textures & Materials/` and are mostly models go to 3D (their subcategory, or plain `3D/`): textures used to
count enough to outvote the models that wear them. Store packages are moved to their current
category even if they were sorted before.

From the command line, `organize --all` prints the plan and `--apply` plans and applies in one step:

```sh
curator --root "D:/Unity Assets" organize --all           # dry run: prints every move and note
curator --root "D:/Unity Assets" organize --all --apply   # do it
```

## The move log and undo

Every move is appended to `moves.log` in the data folder as one JSON line, with the run it belongs to, what
started it (`inbox`, `all` or `manual`), who (a user name, `auto` for the watch loop, or `cli`), and the source
and destination paths relative to the root.

The **Move log** view lists the last 100 runs, newest first. Click a run to see its moves. Admins can press
**Undo** on any run that hasn't been undone. From the command line:

```sh
curator --root "D:/Unity Assets" undo                      # the last run not yet undone
curator --root "D:/Unity Assets" undo --run 1764570000000  # a specific run
```

Undo moves each file or folder back, in reverse order, and records who undid the run. It skips a move when the
item has been moved again since, or when something now occupies its old path; those are reported and left as
they are. A run can be undone once. To redo it, organize again.

Deletions are logged as `{"deleted": ...}` lines without a run. The Move log lists the last 200 under *Deleted*;
undo passes them by.

## Covers

Cover replacement is **off until an admin turns it on** under **Settings › Store covers**. While it is on, during
every scan (unless `--offline`), each asset **folder** that holds an Asset Store package gets the store's
cover image (420×280, about 20 KB) saved beside the package as `Info.jpg`. Curator downloads the cover first.
Only once the download succeeded does it **delete every image in that folder whose name starts with `Info`**
(`.png`, `.jpg`, `.jpeg`, `.gif` or `.webp`, any case) and put `Info.jpg` in their place. If the store serves a
PNG instead, the file is `Info.png`.

A folder whose only `Info` image is already `Info.jpg` is left alone, so each cover is fetched once. Loose
package files in a category folder get no cover until they are filed into a folder of their own.

Cover replacement is not a move: it is not in `moves.log` and undo does not bring the old image back. So
**Settings › Store covers › Preview changes** lists, before anything happens, every folder that would get a new
cover (with the current and the new image side by side) and every `Info` image that would be deleted. Curator
builds the preview from its index and store cache only; it changes nothing and Curator contacts nothing for it.
The new images shown in it, though, are loaded by your browser straight from Unity's servers (only covers on
Unity's own sites are shown). Leave the switch off to keep your own `Info` images; turning it off while a scan
is replacing covers stops it before the next folder.

## What Curator changes on disk

Curator deletes a package by itself in one case only: an older version of a product the library holds newer,
when it's filed from the inbox (see [Asset Store packages](#asset-store-packages)). Everything else that deletes needs
someone to ask: the `Info` images replaced by store covers when you turn that on (described above), an older
version an Admin deletes in the detail panel, the older versions an Admin deletes from Settings, and the
duplicates an Admin deletes from the Duplicates view. Precisely, it:

- **moves and renames** items when filing the inbox, filing from Needs review, applying a re-sort or undoing
  (all logged and undoable, except that undo itself is not undoable);
- **creates folders** for destinations, including the inbox and `_Duplicates`. On Linux and macOS new folders
  get mode `0775` so the share stays writable for its group (`users` on Unraid);
- **removes folders left empty** by a move or an undo, walking upward, but never the library root or the inbox. A
  folder holding only OS junk (`Thumbs.db`, `desktop.ini`, `.DS_Store`) counts as empty: those files are deleted
  with it. Folders that were already empty before a run are left alone;
- **writes covers** during scans and deletes the `Info` images they replace, only while **Store covers** is on in
  Settings, as described in [Covers](#covers);
- **deletes one package** when an Admin presses **Delete** next to an older version under *Versions on the share*
  in the detail panel and confirms. Only a package of that asset, never its last one, and not while a scan or job
  runs. It is recorded in `moves.log` as `{"deleted": "<path>", "at": ..., "by": ...}`, but it can't be undone.
- **deletes an older version from the inbox** when filing it (by hand or automatically), as described under
  *Older than what's here* above, with the folder it came in when that held only it and pictures;
- **deletes older versions already in the library** when an Admin presses **Find older versions** and then
  **Delete** in Settings and confirms: exactly the packages the preview listed, each only if its header still
  shows a lower version ID than a newer package that is still there. An asset folder left holding only pictures
  and OS junk is deleted with it;
- **deletes duplicates** when an Admin presses **Delete duplicates** in the Duplicates view and confirms: only
  files under `_Duplicates/` that the view listed, each only if the index knows a file with the same name and size
  outside the inbox and `_Duplicates/` whose bytes are identical. Folders left empty in `_Duplicates/` go too.

Every deletion is recorded in `moves.log` as `{"deleted": "<path>", "at": ..., "by": ..., "why": ...}` and listed
under *Deleted* in the Move log. Deletions can't be undone.

Plain scans and the inbox preview never move anything.

## Worked example

Before, with Curator running `serve --watch`:

```text
U:\
├── _Unsorted\
│   ├── Emerald AI v3.1.unitypackage    store package, header version 3.2.1, store category Tools / Behavior AI
│   ├── Footsteps Pack\                 40 .wav files, not on the store
│   └── weird-thing.rar
└── Tools\
    └── Behavior AI\
        └── Emerald AI 3.0\
            ├── Emerald AI v3.0.4.unitypackage
            └── Info.png
```

Once nothing in them has changed for the settle time (10 minutes), the next watch pass files all three:

```text
U:\
├── _Unsorted\                          kept, now empty
├── _Needs Review\
│   └── weird-thing\
│       └── weird-thing.rar             can't look inside .rar
├── Audio\
│   └── Footsteps Pack\                 sorted by contents
└── Tools\
    └── Behavior AI\
        └── Emerald AI 3.0\
            ├── Emerald AI v3.0.4.unitypackage
            ├── Emerald AI 3.0 v3.2.1.unitypackage   merged, named after the title and version inside
            └── Info.jpg                          store cover; replaced Info.png in the scan after the move
```

`moves.log` gains one line per move, all with the same run:

```json
{"run":"1764570000000","trigger":"inbox","by":"auto","src":"_Unsorted/Emerald AI v3.1.unitypackage","dst":"Tools/Behavior AI/Emerald AI 3.0/Emerald AI 3.0 v3.2.1.unitypackage"}
{"run":"1764570000000","trigger":"inbox","by":"auto","src":"_Unsorted/Footsteps Pack","dst":"Audio/Footsteps Pack"}
{"run":"1764570000000","trigger":"inbox","by":"auto","src":"_Unsorted/weird-thing.rar","dst":"_Needs Review/weird-thing/weird-thing.rar"}
```

Undoing that run puts all three back in `_Unsorted/` and removes folders the undo leaves empty (here `Audio`
and `_Needs Review`, if nothing else is in them). `Info.jpg`
stays: cover replacement is not undone.
