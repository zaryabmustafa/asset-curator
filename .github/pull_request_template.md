## What this changes

<!-- What does it fix or add, and why? Link the issue, e.g. "Fixes #12". -->

## How I tested it

<!-- Your OS, how you ran Curator (Docker / binary), what you clicked or checked. Light and dark screenshots for anything visual. -->

## Checklist

- [ ] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass
- [ ] `npm run build` in `ui/` passes (for UI changes)
- [ ] Changes to moving, renaming, undo, covers or the drop folder keep every move logged and undoable and never lose data (see [CONTRIBUTING.md](https://github.com/zaryabmustafa/asset-curator/blob/main/CONTRIBUTING.md)), with a test that shows it
- [ ] Docs in `docs/` updated for any flag, endpoint or behaviour they describe
- [ ] One change per pull request
