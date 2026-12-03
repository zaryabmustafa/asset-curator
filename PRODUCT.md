# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

Rust single binary (`curator`) with a Svelte 5 + Vite web UI compiled and embedded into the binary. End users need nothing else: one executable or the shipped Docker image. Node is only needed by people working on the UI. SQLite (bundled) holds the index; three.js is loaded on demand for the 3D preview. Chosen over the original Python prototype for speed, low memory and single-binary distribution; the prototype is gone.

## Users

Primary: small game studios that keep one shared Unity asset library on a NAS or file server and run Curator as an always-on service the whole team opens in a browser. Developers on the team come to it mid-task to find an asset they own, check what's in it, and get it into a Unity project.

Also: solo developers with a large personal collection of `.unitypackage` files on their own machine.

## Product Purpose

Make a large, messy folder of Unity asset packages browsable, searchable and self-organizing. Success: anyone on the team finds the asset (or the single file inside a package) they need in seconds, knows what it is and where it came from, and never has to sort the folder by hand again.

## Positioning

Works on the files you already have, where they already are: a self-hosted catalog over a plain folder or NAS share, not a Unity Editor plugin and not a cloud service. It reads Asset Store metadata embedded in the packages themselves, indexes every file inside every package, and keeps the folder itself sorted into the Asset Store's current categories, with a drop-folder inbox that sorts itself.

## Operating Context

- The library is a directory tree of `.unitypackage`, `.zip`, `.rar`/`.7z` files and loose asset folders, often with an `Info.png` screenshot per asset. Real libraries hold thousands of assets and hundreds of thousands of files.
- Usage scene: a developer working in Unity looks something up, copies the package path, and imports it via *Assets › Import Package*. Team members reach the share via a mapped drive (e.g. `U:`), so "Copy path" can rewrite paths for them.
- Background jobs: a `watch` loop sorts `_Unsorted/` every few minutes and re-indexes; the first full index of a big library over a network can take hours, so the UI must be useful while indexing is incomplete.
- Organizing workflow: dry-run plan → apply → undo, with every move in `moves.log`.

## Capabilities and Constraints

- Catalog: asset strips per category with cover, version and size; a category tree; sort by recently added, name or size; S/M/L tile sizes; search across names, publishers and categories.
- Asset Store metadata read from package headers (store ID, title, publisher, category, version, minimum Unity version, publish date) plus one cached lookup per product for its current category, cover and latest version; links to the store page.
- Search inside packages: every file in every `.unitypackage`/`.zip`/`.7z`, filterable by kind, with per-file preview thumbnails and inline audio.
- Detail panel: cover, metadata, "On the store" version check, versions on disk, filterable contents, Copy path (with a display root such as `U:`), Download.
- Updates view (assets whose store version is newer), Duplicates view, 3D preview of FBX/OBJ/glTF/DAE/STL/PLY/USDZ with Unity materials and textures resolved; a 3D models view, the viewer in the detail panel, and card pictures drawn from models in the browser (kept in the index, never in the library) or read from `.blend` previews.
- Organizer in the UI and CLI: `_Unsorted/` inbox (filed by hand or by `--watch`), `_Needs Review/` with a reason and suggested category, `_Duplicates/`, whole-library re-sort previewed before applying, a move log with undo. Store packages go to `<store category>/<store title>/`; non-store items by `folders.json` or a content guess; store packages are named `<store title> v<version>.unitypackage`.
- Store covers saved beside packages as `Info.jpg`, replacing older `Info` images: off by default, switched on in Settings after a preview of every folder and image it would change.
- Sign-in with Viewer/Editor/Admin roles; the admin comes from the environment; local mode (no sign-in) only on loopback. Light and dark themes.
- Not done: `.rar` contents aren't listed; FBX older than 2011 can't be previewed; the extract cache is never pruned; the API is unversioned.

## Brand Commitments

- Name: **Curator** (repo `asset-curator`). Public open-source project on the author's personal GitHub, MIT license.
- Must not use "Unity" in the product name or imitate Unity's or the Asset Store's branding; "for Unity" only as descriptive text. Footer/README disclaimer: not affiliated with Unity Technologies.

## Evidence on Hand

- A real library is available for testing (thousands of packages, ~10 TB share); its third-party Asset Store images must not be used in public screenshots or README material without care.
- No users, testimonials, stars or adoption figures exist yet; none may be invented.

## Product Principles

1. Fast to the thing you need: search and scan beat browsing; every view answers "what is it, where is it, how do I get it into Unity".
2. The files are the truth: Curator reflects the folder and never hides, rewrites or deletes what's there; every change it makes is visible and reversible.
3. Useful while incomplete: partial indexes, missing thumbnails and unknown categories are normal states, not errors.
4. Zero-setup for the public: one binary or one container, nothing else to install.
