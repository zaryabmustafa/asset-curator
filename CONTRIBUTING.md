# Contributing

Curator is small on purpose. This page covers the layout, the dev loop and what a change should look like.

## Project layout

| Path | What it is |
|---|---|
| `src/main.rs` | Command line: flags, environment variables and the `scan`, `serve`, `organize`, `undo`, `watch` commands |
| `src/core.rs` | Package readers (`.unitypackage`, `.zip`), library classification, the incremental SQLite index, 3D materials |
| `src/organize.rs` | Sorting: Asset Store lookups, plan, apply, undo, the watch loop, covers |
| `src/server.rs` | HTTP API (axum), role gating, session cookie, the embedded UI |
| `src/auth.rs` | Users, Argon2 password hashes, sessions and roles |
| `src/lib.rs` | Exposes the modules to the binary and the tests |
| `ui/src/` | Svelte 5 UI, built with Vite into `ui/dist` and embedded into the binary |
| `tests/` | Integration tests: `parity.rs` (readers, classify, organize/undo, versions, materials, path safety), `auth.rs` |
| `assets/brand/` | Logo and brand files, with usage rules in its README |
| `.impeccable/`, `PRODUCT.md` | Design tooling and the product brief it reads; not needed to build or run Curator |

## Dev loop

You need current stable Rust, a C toolchain (SQLite is compiled from source) and Node 24 (LTS).

Build the UI once so `ui/dist` exists, since the Rust build embeds it:

```sh
cd ui && npm ci && npm run build && cd ..
```

Then run the server against a test library and the Vite dev server beside it:

```sh
cargo run -- --root /path/to/test-library --data ./dev-data serve --watch
cd ui && npm run dev
```

Open the URL Vite prints (http://localhost:5173 by default). Vite proxies `/api`, `/lib` and `/prev` to the
server on `127.0.0.1:8777` (see `ui/vite.config.js`), so UI edits reload instantly. Without
`CURATOR_ADMIN_PASSWORD` the server runs in local mode with no sign-in, which is convenient for development.

Use a copy of a library, not your real one: organizing moves files.

## Tests

```sh
cargo test
```

Tests build fake packages in temporary folders; they need no network and no real library.

## CI and releases

Every push to `main` and every pull request runs [`ci.yml`](.github/workflows/ci.yml). To run the same checks
locally before you push:

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo deny check                       # cargo install cargo-deny
(cd ui && npm ci && npm run build && npm audit --omit=dev --audit-level=high)
```

The Rust version is pinned in `rust-toolchain.toml`; rustup installs it on first use. Lint and tests don't need the
UI built (it's embedded only in release builds).

To release, push a version tag: `git tag v0.2.0 && git push origin v0.2.0`. [`release.yml`](.github/workflows/release.yml)
then publishes binaries for Linux (static, x86_64 and arm64), Windows and macOS on a GitHub Release with
`SHA256SUMS`, and a multi-arch image at `ghcr.io/zaryabmustafa/asset-curator`. Check an artifact with
`gh attestation verify <file> --repo zaryabmustafa/asset-curator`.

### Repository settings (maintainers)

`main` and `v*` tags are protected by the two rulesets in [`.github/rulesets`](.github/rulesets): pull requests only,
linear history, the CI checks must pass, no force-pushes or deletion, and release tags can't be moved. GitHub only
allows rulesets on private repositories with a paid plan, so apply them once the repository is public:

```sh
gh api -X POST repos/zaryabmustafa/asset-curator/rulesets --input .github/rulesets/protect-main.json
gh api -X POST repos/zaryabmustafa/asset-curator/rulesets --input .github/rulesets/protect-release-tags.json
```

Also enable **private vulnerability reporting** then (Settings › Code security), and upload
[`assets/brand/social-preview.png`](assets/brand/social-preview.png) under Settings › General › Social preview.

## Code style

- Small and boring. Prefer the standard library and the dependencies already in `Cargo.toml` and
  `ui/package.json` over new ones.
- Comments explain why, not what.
- `ponytail:` comments mark deliberate simplifications with a known limit, for example
  `// ponytail: one background job at a time`. If you hit that limit, that comment is where the upgrade goes.
- The files are the truth: Curator must never delete library files beyond what [organizing.md](docs/organizing.md)
  documents, and every move must go through `moves.log` so it can be undone.
- Update the docs in `docs/` when you change a flag, an endpoint or a behaviour they describe.

## Proposing changes

Open an issue first for anything larger than a fix, so the approach can be agreed before you write it. Keep pull
requests focused on one change, run `cargo test` and `npm run build` before you push, and say in the description
how you tested it against a real library.
