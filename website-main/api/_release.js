// The newest BIMCraft release on GitHub, and which of its files each download link means.
// Nothing is stored here: every link resolves to a file on GitHub's release page.
// Files under api/ that start with "_" are not routes on Vercel; this one is shared by release.js and download.js.

export const REPO = "IPedrax/BIMCraft";
export const RELEASES_PAGE = `https://github.com/${REPO}/releases/latest`;
const API = `https://api.github.com/repos/${REPO}/releases/latest`;

const APP = "bimcraft-";
const CLI = "bimcraft-cli-";

// Linux formats: the link's word, the file's ending, and the architectures it is built for.
export const LINUX_FORMATS = {
  appimage: { ext: ".AppImage", label: "AppImage", arches: ["x86_64", "aarch64"] },
  flatpak: { ext: ".flatpak", label: "Flatpak", arches: ["x86_64", "aarch64"] },
  deb: { ext: ".deb", label: ".deb", arches: ["x86_64", "aarch64", "riscv64"] },
  rpm: { ext: ".rpm", label: ".rpm", arches: ["x86_64", "aarch64", "riscv64"] },
  arch: { ext: ".pkg.tar.zst", label: "Arch package", arches: ["x86_64", "aarch64"] },
  tar: { ext: ".tar.gz", label: ".tar.gz", arches: ["x86_64", "aarch64", "riscv64"] },
};

// Every download link: /download/<id>. A file is matched by its start and its ending, so the version in between may be anything.
export const TARGETS = (() => {
  const t = {
    windows: { prefix: APP, suffix: "-windows-x64.msi" },
    "windows-portable": { prefix: APP, suffix: "-windows-x64-portable.zip" },
    macos: { prefix: APP, suffix: "-macos-universal.dmg" },
    "macos-cli": { prefix: CLI, suffix: "-macos-universal.zip" },
    checksums: { exact: "SHA256SUMS" },
  };
  for (const [fmt, f] of Object.entries(LINUX_FORMATS)) {
    for (const arch of f.arches) t[`linux-${arch}-${fmt}`] = { prefix: APP, suffix: `-linux-${arch}${f.ext}` };
  }
  // Short names.
  t.linux = t["linux-x86_64-appimage"];
  t["linux-aarch64"] = t["linux-aarch64-appimage"];
  t["linux-riscv64"] = t["linux-riscv64-deb"];
  t.mac = t.macos;
  t.win = t.windows;
  return t;
})();

const TTL_MS = 5 * 60 * 1000;
let cached = null; // { at, release }

function matches(name, target) {
  if (target.exact) return name === target.exact;
  if (!name.startsWith(target.prefix) || !name.endsWith(target.suffix)) return false;
  // "bimcraft-" also starts "bimcraft-cli-": an app target never takes the CLI's file.
  return target.prefix === CLI || !name.startsWith(CLI);
}

export function findAsset(release, id) {
  const target = Object.hasOwn(TARGETS, id) ? TARGETS[id] : null;
  if (!target || !release) return null;
  return release.assets.find((a) => matches(a.name, target)) ?? null;
}

async function fromApi() {
  const headers = {
    Accept: "application/vnd.github+json",
    "User-Agent": "bimcraft-website",
    "X-GitHub-Api-Version": "2022-11-28",
  };
  const token = process.env.GITHUB_TOKEN;
  if (token) headers.Authorization = `Bearer ${token}`;
  const res = await fetch(API, { headers, signal: AbortSignal.timeout(8000) });
  if (!res.ok) throw new Error(`GitHub API ${res.status}`);
  const r = await res.json();
  const tag = String(r.tag_name ?? "");
  if (!tag || !Array.isArray(r.assets)) throw new Error("GitHub API: no release");
  return {
    tag,
    version: tag.replace(/^v/, ""),
    name: String(r.name ?? tag),
    published: r.published_at ?? null,
    url: String(r.html_url ?? RELEASES_PAGE),
    assets: r.assets
      .filter((a) => typeof a?.name === "string" && typeof a?.browser_download_url === "string")
      .map((a) => ({ name: a.name, size: Number(a.size) || null, url: a.browser_download_url })),
  };
}

// Without the API (rate limit, outage): the tag from where /releases/latest redirects, and the files named as releases name them.
async function fromRedirect() {
  const res = await fetch(RELEASES_PAGE, {
    redirect: "manual",
    headers: { "User-Agent": "bimcraft-website" },
    signal: AbortSignal.timeout(8000),
  });
  const location = res.headers.get("location") ?? "";
  const m = location.match(/\/releases\/tag\/([^/?#]+)$/);
  if (!m) throw new Error("no latest tag");
  const tag = decodeURIComponent(m[1]);
  const version = tag.replace(/^v/, "");
  const base = `https://github.com/${REPO}/releases/download/${encodeURIComponent(tag)}/`;
  const names = new Set();
  for (const t of Object.values(TARGETS)) names.add(t.exact ?? `${t.prefix}${version}${t.suffix}`);
  return {
    tag,
    version,
    name: `BIMCraft ${tag}`,
    published: null,
    url: `https://github.com/${REPO}/releases/tag/${encodeURIComponent(tag)}`,
    assets: [...names].map((name) => ({ name, size: null, url: base + encodeURIComponent(name) })),
  };
}

export async function latestRelease() {
  if (cached && Date.now() - cached.at < TTL_MS) return cached.release;
  for (const get of [fromApi, fromRedirect]) {
    try {
      const release = await get();
      cached = { at: Date.now(), release };
      return release;
    } catch {
      // Try the next way; a stale answer beats none.
    }
  }
  return cached?.release ?? null;
}

// Which download a browser's User-Agent most likely wants, for /download/auto.
export function targetFor(userAgent) {
  const ua = String(userAgent ?? "").slice(0, 512);
  if (/Android|iPhone|iPad|iPod|Mobile/i.test(ua)) return null;
  if (/Windows/i.test(ua)) return "windows";
  if (/Macintosh|Mac OS X/i.test(ua)) return "macos";
  if (/Linux|X11|CrOS/i.test(ua)) {
    if (/riscv64/i.test(ua)) return "linux-riscv64-deb";
    if (/aarch64|arm64/i.test(ua)) return "linux-aarch64-appimage";
    return "linux-x86_64-appimage";
  }
  return null;
}
