<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/logo-dark.svg">
    <img src="assets/brand/logo.svg" alt="Curator" width="300">
  </picture>
</p>

<p align="center"><b>A self-hosted catalog for your Unity asset library.</b></p>

Curator turns the folder (or NAS share) where you keep `.unitypackage` files into a searchable web catalog. It
indexes every file inside every package, reads the Asset Store details Unity stores in each download, and keeps
the folder sorted into Asset Store categories, with an inbox folder that files new packages for you. It is one
small binary with the web UI built in; run it directly or in Docker.

![Curator library view](docs/images/library.png)

## Features

- **Web catalog.** Assets in strips per category with cover, publisher, version and size. Search, sort, browse.
- **Search inside packages.** Every file in every `.unitypackage`, `.zip` and `.7z` is indexed, with its preview thumbnail.
- **Asset Store details without an account.** Store ID, title, publisher, category, version, minimum Unity version
  and publish date come from the package header; each asset links to its store page.
- **Detail panel.** Covers, metadata, every version on disk, a filterable file list, audio preview, *Copy path*
  for *Assets › Import Package*, and a download button.
- **Update check.** Lists assets with a newer version on the Asset Store than the one you have.
- **3D preview.** Orbit `.fbx`, `.obj`, `.gltf`/`.glb`, `.dae`, `.stl`, `.ply` and `.usdz` models, loose or inside
  a package, with their Unity materials and textures applied where Curator can find them. Model assets without a
  picture get one drawn from their main model, and `.blend` files show the preview Blender saved in them.
- **Sorted into Asset Store categories.** Store packages go to `<store category>/<store title>/`; versions of the
  same product merge into one folder.
- **Inbox.** Drop packages into `_Unsorted/`; Curator files them every minute (with `--watch`) or on one click.
- **Everything else too.** Non-store items are placed by a map of your old folders or by what they contain;
  anything unclear goes to `_Needs Review/`, where you pick a category.
- **Reversible.** Whole-library re-sorts are previewed first, every move is logged and can be undone, and
  same-name, same-size copies go to `_Duplicates/` instead of being deleted. The one exception: an older version
  of a store product you already have newer is deleted when it's filed (logged, not undoable).
- **Team sign-in.** Viewer, Editor and Admin roles; the admin account comes from the environment.

![Asset detail panel](docs/images/inspector.png)

## Quick start

With Docker:

```sh
mkdir curator && cd curator
curl -fsSLO https://raw.githubusercontent.com/zaryabmustafa/asset-curator/main/docker-compose.yml
# edit docker-compose.yml: your library path, and CURATOR_ADMIN_PASSWORD (8+ characters)
docker compose up -d
docker logs -f curator
```

The image is `ghcr.io/zaryabmustafa/asset-curator` (amd64 and arm64).

Open http://localhost:8777 and sign in as `admin` with the password you set. The page is usable right away and
fills in while the first index runs. After that, only new or changed packages are read.

Without Docker, download the `curator` binary for your system from the
[latest release](https://github.com/zaryabmustafa/asset-curator/releases/latest) and run:

```sh
curator --root "D:/Unity Assets" serve --watch
```

That serves http://127.0.0.1:8777 to this machine only, with no sign-in. To share it on your network, set
`CURATOR_ADMIN_PASSWORD` and add `--host 0.0.0.0`. See [Install](docs/install.md) for Unraid, Windows, Linux,
macOS and building from source.

## Documentation

| Page | What it covers |
|---|---|
| [Install](docs/install.md) | Docker, Unraid, running the binary, building from source, first run, upgrading |
| [Configuration](docs/configuration.md) | Every flag and environment variable, and what lives in the data folder |
| [Using Curator](docs/using.md) | The library, search, detail panel, Updates, Duplicates, 3D preview, themes, shortcuts |
| [Organizing](docs/organizing.md) | How the inbox, sorting, Needs review, re-sorts, the move log and undo work |
| [Users and security](docs/users-and-security.md) | Sign-in, roles, sessions, and how to expose Curator safely |
| [HTTP API](docs/api.md) | Every endpoint, the role it needs, and what it returns |
| [FAQ](docs/faq.md) | Troubleshooting and common questions |

## Development

See [CONTRIBUTING.md](CONTRIBUTING.md) for the project layout, the dev loop and tests.

Report security problems privately: see [SECURITY.md](SECURITY.md). Everyone taking part follows the
[code of conduct](CODE_OF_CONDUCT.md).

Not affiliated with or endorsed by Unity Technologies. Unity and Asset Store are trademarks of Unity Technologies.
Logo and brand files are in [assets/brand](assets/brand); see its README for how to use them.

## License

MIT. See [LICENSE](LICENSE).
