# Using Curator

A tour of the web UI: browsing and searching the library, the detail panel, updates, duplicates and the 3D
preview.

![Curator library view](images/library.png)

## Layout

- **Sidebar** (left): the views (Library, Inbox, Needs review, Updates, Recently added, 3D models, Duplicates,
  Move log, and Users and Settings for admins), the category tree, a status box and your account.
- **Top bar**: the search box, the *Assets* / *Files inside* switch, and in asset views the sort order (Recently
  added, Name, Size) and tile size (S, M, L). Sort and tile size are remembered in your browser.
- **Detail panel** (right): opens when you click an asset. Tiles keep their size; the page just shows fewer per
  row.

Every view has its own address (for example `#/c/Tools/Behavior AI` or `#/files?q=explosion`), so you can
bookmark it or send a link to a teammate.

The **status box** shows what Curator is doing: reading folders, reading packages (with a count and an estimate),
checking the Asset Store, fetching covers, or a running job such as filing the inbox. When idle it shows when the
library was last indexed, and admins get a **Scan now** button. While a scan runs it shows who started it (a
person, *automatically*, or *from the command line*). If the server stops answering, a banner says so and the
page reconnects by itself.

## Library

The Library view starts with the inbox: the items waiting in `_Unsorted/` and where each will go (see
[Organizing](organizing.md)). Below it, one strip per category, two levels deep, such as *Tools / Behavior AI*.
Each strip shows its first 12 assets with a **See all** link.

A tile shows the cover, name, version and size. Tiles say *can't read package* when a package is damaged, and
show `v1.0 → 1.2` when the Asset Store has a newer version, or `v1.1 · re-uploaded` when the publisher uploaded the
same version name again.

The **Categories** tree in the sidebar lists top-level categories with their asset counts. Expand one to see its
subcategories. Items in the inbox and in `_Needs Review` are not counted.

Categories are the library's folders. A folder counts as one asset when it has an `Info` image, Unity project
files (an `Assets` folder or `.meta` files), or no subfolders. A 3D model download also counts as one asset: a
folder whose subfolders are all model parts (`source`, `textures`, `maps`, `materials`, `fbx`, `obj`, `blend`,
`renders` and the like) and that holds a model file, either beside those parts or inside two or more of them. So
`Robot/source/robot.fbx` with `Robot/textures/` is one asset, `Robot`. A category holding a single part folder
(`Models/FBX/`) stays a category.

A pack stays one asset; single models are assets of their own. A model file loose in a category, the inbox or
`_Needs Review` is one asset together with the files named after it: `car.fbx` takes `car.obj`, `car.mtl` and
`car_albedo.png` along. So is each model in a dump folder: a folder without subfolders named `FBX`, `OBJ`, `glTF`,
`GLB`, `Blend`, `DAE`, `STL`, `USDZ`, `Models`, `Model`, `Meshes`, `Mesh` or `New folder` that holds only models
and their sidecars. Any other folder of models (`Car Pack/` with `car1.fbx` and `car2.fbx`) is one pack.

The exception for packages is a folder with no subfolders that
holds two or more packages and no images, like a dump folder: it is a category, and each package in it is an
asset. Loose packages in any category folder are assets of their own. Folders named `_Duplicates`, `#recycle`,
`@eaDir` and `.Recycle.Bin` are skipped, and so are hidden folders (names starting with `.`, like Syncthing's
`.stfolder`): they are never listed or moved. Inside an asset folder they stay part of the asset.

## Search

Press `/` anywhere to jump to the search box.

**Assets** search runs as you type, over the whole library (not the inbox or Needs review), whichever category
you are in. Every word must appear somewhere in the asset's name, path, categories, store title or publisher. `emerald ai` finds *Emerald AI 3.0*; `tools behavior` finds
everything in *Tools / Behavior AI*.

**Files inside** searches the path of every file inside every `.unitypackage` and `.zip`, plus loose files in
asset folders. Every word must appear in the path, in any order: `explosion wav`, `soldier prefab`,
`seeker cs`. Results are grouped by asset, with preview thumbnails where the package has them. Chips above the
results filter by kind: prefab, model, texture, material, audio, script, scene, shader, animation, other.
Loose audio files have a play button, and models have **View in 3D**. Up to 2,000 files from packages and 500
loose files are returned; refine the search if you hit that.

![Files inside search](images/files.png)

`.zip` and `.7z` archives are indexed like packages (without preview thumbnails). `.rar` archives are listed as
assets, but their contents are not indexed.

## Detail panel

![Asset detail panel](images/inspector.png)

Click a tile to open it; press `Escape` or the close button to close it.

- **Cover.** The asset's `Info` image, or a preview baked into the package. Folders with several images show
  thumbnails to switch between (up to 20).
- **Publisher** and an *Asset Store* chip for store assets, or *Not on the Asset Store*.
- **Copy path** copies the full path for *Assets › Import Package › Custom Package* in Unity: the package when
  the asset has one, otherwise its folder. Set the [display root](configuration.md#display-root-and-copy-path)
  so this matches the path your team uses.
- **Asset Store** opens the product's store page. For non-store items it is **Search store** instead.
- **Download** downloads the newest package on disk (by modification time).
- **Details**: category, store category, version, the newest version on the store with *newer* or *up to date*,
  minimum Unity version, publish date, size and location.
- **Versions on the share**: every package in the asset, with the version from its header (or its file name),
  file name and size, or *can't read* if the package is damaged. Newest first; Admins can **Delete** the older
  ones after a confirmation. That deletes the file for good (see
  [What Curator changes on disk](organizing.md#what-curator-changes-on-disk)).
- **Contents**: the files inside the packages and loose files, with thumbnails. A filter box appears for more
  than 8 files. The panel shows 300 at a time and lists up to 5,000 per package. Loose audio files play inline;
  models have a **View** button.

On a screen narrower than about 1,100 pixels the panel floats over the page.

## Recently added

Recently added shows the 200 newest assets, grouped as Today, Yesterday, Last 7 days, Last 30 days and Earlier;
each tile says when it arrived. The number in the sidebar counts the ones added in the last 7 days. Assets still in
the inbox or in Needs review are left out. The *Recently added* sort order uses the same times.

An asset counts as added when Curator first indexed its newest version, not when the file was last changed: a
package copied with its old date still shows as new. Moving, renaming or filing it keeps that time. On the first
scan, and for packages indexed before this was recorded, file times are used instead. Assets with no packages
(loose files only) always go by their newest file time.

## Updates

The Updates view lists assets that have a newer version on the Asset Store than the newest package you have.

During scans, Curator reads each store product's page once a week and records its current version. It compares
that with your packages by the store's version ID, which only grows. When a package has no version ID it compares
version names number by number (`1.2.10` is older than `1.10`). Updates are not checked in
[offline mode](configuration.md#offline-mode), and nothing shows until the first store check after indexing.

To check one asset now, open it and press **Re-check** under *On the store* (Editors and Admins). It also reads the
asset's folder again, so a package you replaced by hand shows right away instead of after the daily scan, and
renames its store packages to `<title> v<version>.unitypackage` (logged and undoable, see
[Package file names](organizing.md#package-file-names)). Admins can
retry failed lookups (every scan does) or re-check every product under **Settings › Asset Store**.

## Duplicates

The Duplicates view lists the files in `_Duplicates/`. When Curator files an item into a folder that already has
a file with the same name and the same size, it moves the new copy there instead of overwriting anything.

Admins can press **Delete duplicates** and confirm. Curator then compares each listed file byte for byte with a
file of the same name and size in the library (outside the inbox) and deletes it, for good, only if they are
identical. Files that differ or have no such copy stay in `_Duplicates/`. Each deletion is listed under *Deleted*
in the Move log.

## Inbox, Needs review and Move log

These views are about sorting the library. See [Organizing](organizing.md). The Move log lists every run of
moves (each can be undone) and, under *Deleted*, every package or folder Curator deleted, which can't be undone.

## Settings

Admins get a **Settings** page with five parts:

- **Inbox**: where the inbox and the optional drop folder are (`CURATOR_INBOX`, `CURATOR_DROP`), and a switch
  for automatic inbox filing with the settle time (`--settle`). This overrides
  `--watch` and survives restarts.
- **Folder map**: where items that aren't on the Asset Store go, by the folder they were in. Saved as
  `folders.json` in the data folder. See [Organizing](organizing.md#items-not-on-the-store).
- **Asset Store**: how many products Curator knows and how many the store hasn't answered for, with buttons to
  retry those lookups (a scan) or re-check every product (one request per second).
- **Store covers**: whether scans replace `Info` images with the Asset Store cover (off by default), with a
  **Preview changes** list of every folder that would change and every image that would be deleted, and
  **Replace now** to run a scan once it is on. See [Organizing](organizing.md#covers).
- **Older versions**: **Find older versions** lists every Asset Store package with a newer version of the same
  product elsewhere in the library, with the space it takes; **Delete** removes them for good after a
  confirmation. Older versions arriving in the inbox are deleted when they're filed. See
  [Organizing](organizing.md#what-curator-changes-on-disk).

## 3D preview

**3D models** in the sidebar lists every asset that holds model files, loose or inside its packages, by
category; their tiles say `3D`. Open one and its biggest model shows in the detail panel in place of the cover
when the asset has no picture; otherwise press **View in 3D** there (and **Show pictures** to go back). With
several models, pick one from the list. The arrow button opens it full screen.

**Pictures for models.** An asset without a picture of its own gets one from its main model (its biggest file the
viewer opens): when an Editor or Admin opens it, the opening view is saved as its card image. In **3D models**,
**Render pictures** does that for every asset in the library still without one, one model at a time in that
browser tab. The pictures are kept in the index (`curator.db`), never written into the library, and stay with a
model when it moves. A `.blend` file shows the preview Blender saved in it, as long as the asset has nothing else.

Click **View** or **View in 3D** on a model file to open it full screen. Curator opens `.fbx`, `.obj`, `.gltf`, `.glb`, `.dae`, `.stl`,
`.ply` and `.usdz`, loose or inside a `.unitypackage` or `.zip`.

- Drag to orbit, scroll to zoom, right-drag to pan. **Turntable** spins the model; **Wireframe** shows the mesh.
- The header shows meshes, triangles, animations and textured materials. The first animation plays.
- `Escape` or the close button closes the preview.

**How a model inside a package gets its look.** The model is pulled out of the package on the server and cached
in the data folder. Then:

1. Textures the model file names are looked up by file name in the same package. PNG and JPEG are used as they
   are; TGA is read in the browser; TIFF, BMP and PSD are converted to PNG on the server (at most 2048 pixels).
2. For `.unitypackage` files, Curator reads the Unity materials the model would use: the model's import settings
   (its `.meta` remapping) first, then materials with the same name as the model's materials, then a material
   named after the model or in a `Materials` folder beside it. From each material it takes the base color, the
   main texture and the normal map. Both text and binary `.mat` files are read.

**Limits.**

- Shading is approximate: Unity shaders are not available outside Unity.
- FBX files older than FBX 7 (2011) can't be shown. The viewer says so; Unity still opens them.
- A loose model's textures are looked up by file name among its asset's own files, wherever the model says they
  are (often a path on the author's machine). PNG, JPEG, TGA, BMP and GIF work; loose TIFF and PSD textures don't.
  Unity materials are read only from `.unitypackage` files.
- `.blend`, `.max`, `.ma`/`.mb`, `.3ds` and MikuMikuDance `.pmx`/`.pmd` are listed as models but can't be previewed.

## Theme

The sun or moon button at the bottom of the sidebar switches between light and dark. Curator follows your
system setting until you pick one; picking the theme your system already uses goes back to following it. The
choice is stored in your browser.

![Dark theme](images/dark.png)

## Keyboard shortcuts

| Key | What it does |
|---|---|
| `/` | Focus the search box (when you are not typing in a field) |
| `Escape` | Close the detail panel, or the 3D preview when it is open |

## Phones and small screens

Below about 760 pixels wide, the sidebar becomes a scrolling row of views across the top. The category tree, the
status box, the sort menu and the tile-size buttons are hidden; browse categories through the **See all** links
on the Library view. The detail panel opens over the page.
