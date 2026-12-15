// `node server.test.js`: server.js's routing, against the real site files and stand-ins for the two functions of api/.
// Exits with 1 when a check fails. It makes no request outside this machine.

import assert from "node:assert/strict";
import { request } from "node:http";
import { createServer } from "node:http";
import { createApp } from "./server.js";

const api = {
  "/api/download": {
    GET: async (req) =>
      new Response(null, {
        status: 302,
        headers: { Location: `/got/${new URL(req.url).searchParams.get("target")}`, "Cache-Control": "public, s-maxage=300" },
      }),
  },
  "/api/release": { GET: async () => Response.json({ version: "9.9.9" }) },
};

const server = createServer(createApp({ api }));
await new Promise((done) => server.listen(0, "127.0.0.1", done));
const { port } = server.address();

// The path exactly as written: fetch() would tidy "/../x" away before it was sent.
const raw = (path, method = "GET", headers = {}) =>
  new Promise((done, fail) => {
    const req = request({ host: "127.0.0.1", port, path, method, headers }, (res) => {
      const parts = [];
      res.on("data", (c) => parts.push(c));
      res.on("end", () => done({ status: res.statusCode, headers: res.headers, body: Buffer.concat(parts).toString() }));
    });
    req.on("error", fail);
    req.end();
  });

const checks = {
  async "the home page comes with the security headers"() {
    const r = await raw("/");
    assert.equal(r.status, 200);
    assert.match(r.headers["content-type"], /^text\/html/);
    assert.equal(r.headers["x-frame-options"], "DENY");
    assert.equal(r.headers["x-content-type-options"], "nosniff");
    assert.match(r.body, /<html/i);
  },
  async "clean URLs: /download is the page, and the .html and slash forms go there"() {
    assert.equal((await raw("/download")).status, 200);
    const a = await raw("/download.html?x=1");
    assert.deepEqual([a.status, a.headers.location], [308, "/download?x=1"]);
    const b = await raw("/index.html");
    assert.deepEqual([b.status, b.headers.location], [308, "/"]);
    const c = await raw("/download/");
    assert.deepEqual([c.status, c.headers.location], [308, "/download"]);
  },
  async "the redirects of vercel.json"() {
    const d = await raw("/discord");
    assert.equal(d.status, 307);
    assert.match(d.headers.location, /^https:\/\/discord\.gg\//);
    const w = await raw("/wiki/Features");
    assert.equal(w.headers.location, "https://github.com/IPedrax/BIMCraft/wiki/Features");
    const p = await raw("/downloads");
    assert.deepEqual([p.status, p.headers.location], [308, "/download"]);
  },
  async "/download/<target> reaches the function, with its own cache header and nothing doubled"() {
    const r = await raw("/download/windows");
    assert.deepEqual([r.status, r.headers.location], [302, "/got/windows"]);
    assert.equal(r.headers["cache-control"], "public, s-maxage=300");
    assert.equal(r.headers["x-frame-options"], "DENY");
  },
  async "a target is handed over whole, and a broken one is refused"() {
    assert.equal((await raw("/download/a%26b%3Dc")).headers.location, "/got/a&b=c");
    assert.equal((await raw("/download/%zz")).status, 400);
  },
  async "the release function answers at /api/release"() {
    const r = await raw("/api/release");
    assert.equal(r.status, 200);
    assert.equal(JSON.parse(r.body).version, "9.9.9");
  },
  async "assets are cached for a day, and a repeat request gets a 304"() {
    const r = await raw("/assets/site.css");
    assert.equal(r.status, 200);
    assert.equal(r.headers["cache-control"], "public, max-age=86400, stale-while-revalidate=604800");
    assert.match(r.headers["content-type"], /^text\/css/);
    const again = await raw("/assets/site.css", "GET", { "If-None-Match": r.headers.etag });
    assert.equal(again.status, 304);
  },
  async "nothing but the site is served, however the path is written"() {
    for (const path of [
      "/server.js", "/server.test.js", "/vercel.json", "/package.json", "/README.md", "/.gitignore", "/Dockerfile",
      "/api/_release.js", "/api/download.js", "/api/release.js", "/../server.js", "/%2e%2e/server.js", "/assets/../server.js",
      "/assets/%2e%2e/vercel.json", "/assets/..%2fvercel.json", "/%2fserver.js", "/deploy/compose.yml",
    ]) {
      const r = await raw(path);
      assert.ok(r.status === 404 || r.status === 308, `${path} gave ${r.status}`);
      assert.doesNotMatch(r.body, /createApp|"redirects"|BIMCRAFT_|services:/, path);
    }
  },
  async "a path that could leave the site is refused"() {
    assert.equal((await raw("//example.org/x")).status, 400);
    assert.equal((await raw("/a\\b")).status, 400);
    assert.equal((await raw("/%0d%0aSet-Cookie:x")).status, 404);
  },
  async "only GET and HEAD, and HEAD has no body"() {
    const post = await raw("/", "POST");
    assert.equal(post.status, 405);
    const head = await raw("/", "HEAD");
    assert.equal(head.status, 200);
    assert.equal(head.body, "");
    assert.ok(Number(head.headers["content-length"]) > 0);
  },
  async "an unknown page is the site's own 404"() {
    for (const path of ["/nope", "/404"]) {
      const r = await raw(path);
      assert.equal(r.status, 404, path);
      assert.match(r.body, /<html/i);
    }
  },
  async "robots.txt is plain text"() {
    const r = await raw("/robots.txt");
    assert.equal(r.status, 200);
    assert.match(r.headers["content-type"], /^text\/plain/);
  },
};

let failed = 0;
for (const [name, check] of Object.entries(checks)) {
  try {
    await check();
    console.log("ok    " + name);
  } catch (err) {
    failed++;
    console.log("FAIL  " + name + "\n      " + String(err.message).split("\n").join("\n      "));
  }
}
server.close();
server.closeAllConnections?.();
process.exit(failed ? 1 : 0);
