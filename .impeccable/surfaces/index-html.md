---
version: 1
slug: "index-html"
primary_target: "index.html"
related_targets: []
---

# Curator web UI (index.html)

Scope: the whole single-page app: library browse, search (assets and files inside packages), asset inspector, and organizer (inbox, needs review, duplicates, move log with dry run / apply / undo). Visitor mode: Operate.

Audience and job: studio developers (and solo devs) finding an asset or a file inside a package mid-task, checking what it is and where it came from, and getting its path into Unity; plus whoever keeps the library sorted.

Constraints: zero-build static HTML/CSS/JS served by curator.py; must stay useful while indexing is incomplete; must not look like the Asset Store, a generic admin dashboard, or anything playful; minimal chrome, thumbnails and names dominate. Search and browse carry equal weight.

Chosen direction: user-pinned hybrid of two dealt cards. Layout of Contact Sheet (category strips with an inbox strip on top, inspector at right), look of Texture Atlas.

## Direction contract

THESIS: The library is one packed texture sheet read strip by strip: every asset a tile sliced by hairlines, every category a labelled strip. Refuses the rounded-card grid inside a dark editor-grey dashboard.

OWN-WORLD: Light transparency-checker ground (#f1f1ee / #e3e3df), ink rail (#141518) with bone type, 1px slice lines (#c4c4be), flat fills only, no shadows or gradients in chrome. Violet (#5b3cff) is selection and primary action; magenta (#ff2bd6) is "missing / needs you" (the missing-texture checker). Geist for UI, Geist Mono for measurements, coordinates, sizes. Index state as line form: solid indexed, dashed indexing, half stale, struck unreadable.

STORY: The visitor sees what's new (inbox) and where everything lives (category strips), finds an asset by search or scanning, selects it, reads what it is and copies its path; the librarian approves inbox moves in place.

FIRST VIEWPORT: Ink rail left (Library, Inbox, Needs review, Duplicates, Move log, categories with counts, indexing status). Search across the top with Assets / Files inside scope. Work area: Inbox strip first (destination tag per tile, approve/needs-you marks, "Sort 9" action), then one packed strip per category with title, count, total size and "See all". Selected tile carries a violet slice box with corner handles and a coordinate tag. Inspector right: cover, title, publisher, Copy path primary, store link, metadata in mono, contents preview.

FORM: Texture Atlas (candidate 4 of 7, assigned) with layout from Contact Sheet (candidate 1, pick); seed:79ad99b7d4400a6c. User pinned the combination in words: "i like the layout of contact sheet but the look of texture atlas".

FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance
