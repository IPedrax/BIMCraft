// The site on a plain Node server, for a machine of our own: what Vercel does for it, read from vercel.json (clean URLs, redirects,
// the /download/<target> rewrite, headers), with the two functions of api/ called as they are.
//
// Only files found when it starts are served, from memory, by the exact path asked: no request is ever turned into a file name.
// No dependencies. `node server.js` listens on PORT (8080); a proxy in front gives it HTTPS.

import { createServer } from "node:http";
import { createHash } from "node:crypto";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { extname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = fileURLToPath(new URL(".", import.meta.url));

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".ico": "image/x-icon",
  ".txt": "text/plain; charset=utf-8",
  ".xml": "application/xml; charset=utf-8",
  ".webmanifest": "application/manifest+json",
};

// Not the site: the server, the function code, how the image is built and deployed, dotfiles.
const NOT_SERVED = /^(server(\.test)?\.js|Dockerfile|package\.json|vercel\.json|README\.md|deploy\/|api\/|node_modules\/)/;

function load(root) {
  const files = new Map();
  const walk = (dir, prefix) => {
    for (const name of readdirSync(dir)) {
      const rel = prefix + name;
      if (rel.split("/").some((part) => part.startsWith(".")) || NOT_SERVED.test(rel)) continue;
      const full = join(dir, name);
      if (statSync(full).isDirectory()) walk(full, rel + "/");
      else if (TYPES[extname(name)]) {
        const body = readFileSync(full);
        const etag = `W/"${createHash("sha1").update(body).digest("hex").slice(0, 16)}"`;
        files.set("/" + rel, { body, type: TYPES[extname(name)], etag });
      }
    }
  };
  walk(root, "");
  return files;
}

// A vercel.json source: ":name" is one path segment, "(.*)" anything.
function compile(source) {
  const re = source
    .split(/(:\w+|\(\.\*\))/)
    .map((part) => {
      if (part === "(.*)") return "(.*)";
      if (part.startsWith(":")) return `(?<${part.slice(1)}>[^/]+)`;
      return part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    })
    .join("");
  return new RegExp(`^${re}$`);
}

const fill = (destination, groups, convert = (value) => value) =>
  destination.replace(/:(\w+)/g, (_, name) => convert(groups?.[name] ?? ""));

// `api`: the functions by path ("/api/release" -> a module with GET(request)).
export function createApp({ root = HERE, api = {} } = {}) {
  const config = JSON.parse(readFileSync(join(root, "vercel.json"), "utf8"));
  const redirects = (config.redirects ?? []).map((r) => ({ ...r, re: compile(r.source) }));
  const rewrites = (config.rewrites ?? []).map((r) => ({ ...r, re: compile(r.source) }));
  const headerRules = (config.headers ?? []).map((r) => ({ headers: r.headers, re: compile(r.source) }));

  const files = load(root);
  const notFound = files.get("/404.html");
  files.delete("/404.html");
  // Clean URLs: /download is download.html, / is index.html.
  const pages = new Map();
  for (const [path, file] of files) if (path.endsWith(".html")) pages.set(path === "/index.html" ? "/" : path.slice(0, -5), file);

  function reply(req, res, path, status, body, headers = {}) {
    // Header names are one header whatever their case: the defaults, then vercel.json's, then the response's own.
    const all = new Map();
    const set = (name, value) => all.set(name.toLowerCase(), [name, value]);
    set("Cache-Control", "public, max-age=0, must-revalidate");
    for (const rule of headerRules) if (rule.re.test(path)) for (const h of rule.headers) set(h.key, h.value);
    for (const [name, value] of Object.entries(headers)) set(name, value);
    const data = typeof body === "string" ? Buffer.from(body) : (body ?? Buffer.alloc(0));
    set("Content-Length", data.length);
    res.writeHead(status, Object.fromEntries(all.values()));
    res.end(req.method === "HEAD" ? undefined : data);
  }

  const redirect = (req, res, path, location, status, cache = "public, max-age=0, must-revalidate") =>
    reply(req, res, path, status, null, { Location: location, "Cache-Control": cache });

  const text = (req, res, path, status, message) =>
    reply(req, res, path, status, message, { "Content-Type": "text/plain; charset=utf-8", "Cache-Control": "no-store" });

  async function callApi(req, res, path, module, search) {
    const host = /^[A-Za-z0-9.:\-\[\]]+$/.test(req.headers.host ?? "") ? req.headers.host : "localhost";
    const headers = new Headers();
    for (const [name, value] of Object.entries(req.headers)) if (typeof value === "string") headers.set(name, value);
    const response = await module.GET(new Request(`http://${host}${path}${search}`, { headers }));
    const out = Object.fromEntries(response.headers);
    reply(req, res, path, response.status, Buffer.from(await response.arrayBuffer()), out);
  }

  async function respond(req, res) {
    if (req.method !== "GET" && req.method !== "HEAD") return text(req, res, "/", 405, "Method not allowed.");
    const target = req.url ?? "";
    // One slash then a path: "//host/x" and anything else is refused, so no redirect can leave the site.
    if (!target.startsWith("/") || target.startsWith("//") || /[\\\u0000-\u001f\u007f]/.test(target)) {
      return text(req, res, "/", 400, "Bad request.");
    }
    const q = target.indexOf("?");
    const path = q < 0 ? target : target.slice(0, q);
    const search = q < 0 ? "" : target.slice(q);

    if (path.length > 1 && path.endsWith("/")) return redirect(req, res, path, path.replace(/\/+$/, "") + search, 308);
    if (path.endsWith(".html")) {
      const clean = path === "/index.html" ? "/" : path.slice(0, -5);
      return redirect(req, res, path, clean + search, 308);
    }
    for (const r of redirects) {
      const m = r.re.exec(path);
      if (m) return redirect(req, res, path, fill(r.destination, m.groups), r.permanent ? 308 : 307);
    }
    for (const r of rewrites) {
      const m = r.re.exec(path);
      if (!m) continue;
      let inner;
      try {
        inner = fill(r.destination, m.groups, (value) => encodeURIComponent(decodeURIComponent(value)));
      } catch {
        return text(req, res, path, 400, "Bad request.");
      }
      const [innerPath, innerSearch = ""] = inner.split("?");
      const module = api[innerPath];
      if (module) return callApi(req, res, path, module, innerSearch ? "?" + innerSearch : "");
    }
    if (api[path]) return callApi(req, res, path, api[path], search);

    const file = files.get(path) ?? pages.get(path);
    if (file) {
      if (req.headers["if-none-match"] === file.etag) return reply(req, res, path, 304, null, { ETag: file.etag });
      return reply(req, res, path, 200, file.body, { "Content-Type": file.type, ETag: file.etag });
    }
    if (notFound) return reply(req, res, path, 404, notFound.body, { "Content-Type": notFound.type, "Cache-Control": "no-store" });
    return text(req, res, path, 404, "Not found.");
  }

  return async (req, res) => {
    try {
      await respond(req, res);
    } catch (err) {
      console.error(err);
      if (!res.headersSent) text(req, res, "/", 500, "Something went wrong.");
      else res.destroy();
    }
  };
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const api = {
    "/api/release": await import("./api/release.js"),
    "/api/download": await import("./api/download.js"),
  };
  const server = createServer(createApp({ api }));
  server.requestTimeout = 10_000;
  server.headersTimeout = 10_000;
  server.keepAliveTimeout = 5_000;
  const port = Number(process.env.PORT) || 8080;
  server.listen(port, "0.0.0.0", () => console.log(`BIMCraft website on port ${port}`));
  for (const signal of ["SIGTERM", "SIGINT"]) {
    process.on(signal, () => {
      server.close(() => process.exit(0));
      server.closeIdleConnections();
    });
  }
}
