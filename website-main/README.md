# BIMCraft website

The public site: a home page, a download page, and links to the wiki, Discord and GitHub. It lives in this repository but is not
part of the Rust workspace: Cargo, CI and the project's tests and rules don't apply here.

No release files are stored here. Every download link goes through one small function that redirects to the matching file of
the newest release on GitHub.

## What's here

| Path | What it is |
|---|---|
| `index.html` | Home: highlights and a download button for the visitor's system |
| `download.html` | Downloads for Windows, macOS and Linux, the permanent links, checksums, building from source |
| `404.html` | Not found |
| `assets/site.css`, `assets/site.js` | The look, and the system detection and release details (version, sizes) |
| `assets/icons.svg` | Icon sprite: Simple Icons (CC0) for brands, Lucide (ISC) for the rest, a drawn Windows mark |
| `assets/mosaic.svg`, `assets/logo.svg` | The background grid and the app's logo |
| `api/download.js` | `/download/<target>`: a 302 to that file of the newest release |
| `api/release.js` | `/api/release`: the newest version, date and file names and sizes, as JSON |
| `api/_release.js` | Shared: GitHub lookup (API, then the `/releases/latest` redirect if the API fails), a 5-minute cache, the targets |
| `vercel.json` | Clean URLs, the `/download/<target>` rewrite, `/discord` `/wiki` `/github` `/releases` redirects, headers |

## Permanent download links

`/download/<target>` always gives the newest release:

- `auto`: whatever suits the browser that opens it (a phone gets the download page)
- `windows`, `windows-portable`, `macos`, `macos-cli`, `checksums`
- `linux-<arch>-<format>`, with `arch` x86_64, aarch64 or riscv64 and `format` appimage, flatpak, deb, rpm, arch or tar
  (riscv64 has deb, rpm and tar only); `linux` is x86_64's AppImage

Files are matched by their start and ending (`bimcraft-` … `-windows-x64.msi`), so the version in between can be anything. If
the release workflow renames its files, update `TARGETS` in `api/_release.js`.

## Deploying on Vercel

1. Import the repository in Vercel and set **Root Directory** to `website-main`.
2. Framework preset: **Other**. No build command, no output directory: the pages are served as they are and `api/` becomes
   functions (Node 20 or later).
3. Optional: an environment variable `GITHUB_TOKEN` (a fine-grained token with no permissions is enough) raises GitHub's API
   limit from 60 to 5,000 requests an hour. Without it, the CDN cache and the fallback keep links working.

### Links to keep up to date

- **Discord:** the invite is in `vercel.json` (`/discord`); every Discord link on the site goes through it.
- **Domain:** canonical URLs, social cards, `sitemap.xml` and `robots.txt` use `https://bimcraft.app`.

## Running it on a server of our own

Instead of Vercel, `server.js` serves the same site from one Node process with no dependencies. It reads `vercel.json`, so the
redirects, the `/download/<target>` rewrite and the headers stay in one place, and it calls the two functions of `api/` as they are.
Only the files found at start are served, from memory, by the exact path asked. `node server.test.js` checks the routing and that no
path reaches anything else.

`Dockerfile` makes an image of it, and `.github/workflows/website-image.yml` publishes that image to
`ghcr.io/ipedrax/bimcraft-website` on every change to this folder on main. The package has to be made public once (GitHub > Packages >
bimcraft-website > Package settings), or the server has to log in to the registry.

The server runs `deploy/compose.yml` behind its web server (`deploy/nginx.conf`: HTTPS for bimcraft.app, then port 8081) and
`deploy/update.sh` from cron every five minutes, which pulls the newest image and restarts the container only when there is one. A new
release needs nothing from it: the download links ask GitHub, and keep the answer five minutes.

## Trying it locally

`npx vercel dev` in this folder serves the pages and the functions together.
