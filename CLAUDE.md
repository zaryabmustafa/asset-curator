# CLAUDE.md

Curator: a self-hosted catalog and organizer for a Unity asset library. One Rust binary (axum + SQLite) with a
Svelte 5 UI embedded from `ui/dist`, run directly or in Docker on a NAS. It indexes every file inside
`.unitypackage`/`.zip`, reads Asset Store metadata from package headers, and **moves files** to keep the library
sorted (inbox, Needs review, re-sort, undo). User docs: `README.md` + `docs/`. Product truth: `PRODUCT.md`. Brand:
`assets/brand/README.md`. Design direction: `.impeccable/` (hybrid of "Contact Sheet" layout and "Texture Atlas"
look: ink rail, checker sheet, violet `--vio` for selection/primary, magenta `--mag` for "needs you", Geist).

**It moves and deletes files in someone's library.** Treat any change to moving, renaming, undo, covers, the drop
folder, path handling or pruning as high-risk: every move goes through `moves.log` and stays undoable, nothing is
deleted except what docs/organizing.md lists, and each such change gets a test.

## Files

- `src/main.rs`: CLI (scan, serve, organize, undo, watch), flags/env vars, startup checks (data dir, inbox, drop).
- `src/core.rs`: package/zip readers, `classify` (what is one asset), `scan` (incremental index, one at a time),
  extract, materials for the 3D viewer, image conversion, DB schema.
- `src/organize.rs`: store lookups and covers, `plan` (where things go), `apply`/`mv` (logged moves), `undo`,
  `watch` (index + optional auto-filing), drop-folder `intake`, cross-mount `move_path`/`copy_then_remove`.
- `src/server.rs`: router and role gates, API handlers, `/lib` file serving, settings.
- `src/auth.rs`: accounts, argon2 passwords, hashed sessions, roles; the env admin.
- `ui/src`: `App.svelte` (shell, rail, routing), `Library`, `Inspector`, `Files`, `Review`, `Log`, `Users`,
  `Settings`, `ModelViewer` (three.js, lazy), `lib.js` (API helpers, theme).
- `tests/parity.rs`, `tests/auth.rs`: integration tests with fake packages in temp dirs.
- `.github/`: CI (`ci.yml`), releases on `v*` tags (`release.yml`), Dependabot, issue forms, rulesets to import
  once the repo is public (`rulesets/`).

## Run

```bash
cd ui && npm ci && npm run build && cd ..          # once: the binary embeds ui/dist
cargo test                                         # all tests
cargo run -- --root "D:/Unity Assets" serve        # http://127.0.0.1:8777, local mode (no sign-in)
cd ui && npm run dev                                # UI dev server proxying /api, /lib, /prev to :8777
```

Same checks as CI: `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`,
`cargo deny check`, `npm run build` + `npm audit --omit=dev --audit-level=high` in `ui/`, zizmor on `.github/`.
On Windows a running `curator.exe` locks `target/release`; build into another dir (`CARGO_TARGET_DIR=target/alt`).
Test against a throwaway demo library, never a real one: scans with Store covers on rewrite `Info` images, and
filing moves files. Run real-library servers with `--offline` unless you mean to fetch covers.

## Conventions

- Minimal code, standard library first; `ponytail:` comments mark deliberate simplifications with a known limit.
- Paths from clients, packages, logs or settings go through `under()` (inside the library, no symlink escapes).
- UI: colours from the CSS variables in `app.css` (light and dark), never raw hex in components; reuse the existing
  `btn`, `chip`, `box`, `row1`, `toast` patterns. Check light, dark and a 375 px wide window after UI changes.
- Docs in `docs/` must match the code: update them with any flag, endpoint or behaviour change.
