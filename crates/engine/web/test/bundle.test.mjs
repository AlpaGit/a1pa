// The app as a content-addressed bundle (docs/MOBILE.md §2.1): bundle.js checks it the way the
// relay does (`alpaa_relay::app`, same vector), and the service worker, run here against a fake
// relay and a fake cache, serves only what it checked and takes a new bundle only when asked
// with its id.
import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const B = require("../bundle.js");
const here = path.dirname(fileURLToPath(import.meta.url));
const utf8 = (s) => new TextEncoder().encode(s);

/** The manifest of `files` (`{ name: text }`), as the engine writes it. */
async function manifestOf(files) {
  const names = Object.keys(files).sort();
  let out = "";
  for (const n of names) out += `${await B.integrity(utf8(files[n]))} ${n}\n`;
  return out;
}

test("a bundle's id is its manifest's hash, the same as the relay's", async () => {
  const m = await manifestOf({ "sw.js": "self", "index.html": "<!doctype html>", "app.css": "" });
  assert.ok(m.startsWith("sha256-47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU= app.css\n"));
  // The vector of `alpaa_relay::app::tests::a_bundle_is_its_manifest_and_its_id`.
  assert.equal(await B.idOf(utf8(m)), "WieaBBetGlCm-9pO4AZazA");
  assert.equal(B.parse(m).length, 3);
  assert.throws(() => B.parse(m.trimEnd()));
  const [a, b] = m.split("\n");
  assert.throws(() => B.parse(`${b}\n${a}\n`), /sorted/);
  assert.throws(() => B.parse(m.replace("app.css", "../app.css")));
  assert.throws(() => B.parse("sha256-AAAA x.js\n"));
});

test("paths name a bundle's file, or nothing", () => {
  const id = "WieaBBetGlCm-9pO4AZazA";
  assert.deepEqual(B.locate(`/app/${id}/`), { root: "/app/", id, name: "index.html" });
  assert.deepEqual(B.locate(`/app/${id}/sw.js`), { root: "/app/", id, name: "sw.js" });
  assert.deepEqual(B.locate(`/x/app/${id}/bundle.txt`), { root: "/x/app/", id, name: "bundle.txt" });
  for (const bad of [`/app/${id}`, `/app/${id}/a/b.js`, `/app/${id}/..%2f.js`, `/app/short/`, `/app/${id}/x.exe`, "/health"]) {
    assert.equal(B.locate(bad), null, bad);
  }
});

test("a bundle is refused whole when its manifest or one file is not its own", async () => {
  const files = { "index.html": "<p>hi</p>", "app.js": "go()" };
  const m = await manifestOf(files);
  const id = await B.idOf(utf8(m));
  const from = (over) => async (name) => utf8(name === "bundle.txt" ? m : { ...files, ...over }[name]);
  const got = await B.verify(id, from({}));
  assert.deepEqual(got.files.map((f) => f.name), ["app.js", "index.html"]);
  await assert.rejects(B.verify(id, from({ "app.js": "steal()" })), /app.js is not this bundle's/);
  await assert.rejects(B.verify("AAAAAAAAAAAAAAAAAAAAAA", from({})), /manifest is not this bundle's/);
  await assert.rejects(B.verify("../etc", from({})), /not a bundle id/);
});

// The worker against a fake relay (files by path) and fake caches.

const ORIGIN = "https://relay.example";

class FakeCache {
  constructor() {
    this.m = new Map();
  }
  async match(key) {
    const hit = this.m.get(new URL(typeof key === "string" ? key : key.url, ORIGIN).href);
    return hit ? hit.clone() : undefined;
  }
  async put(key, res) {
    this.m.set(new URL(typeof key === "string" ? key : key.url, ORIGIN).href, res);
  }
}

function fakeCaches() {
  const stores = new Map();
  return {
    stores,
    async open(name) {
      if (!stores.has(name)) stores.set(name, new FakeCache());
      return stores.get(name);
    },
    async has(name) {
      return stores.has(name);
    },
    async keys() {
      return [...stores.keys()];
    },
    async delete(name) {
      return stores.delete(name);
    },
  };
}

/** A relay serving bundles; `fetched` counts what was asked of it. */
function fakeRelay() {
  const files = new Map();
  const relay = {
    files,
    fetched: [],
    async add(bundle) {
      const m = await manifestOf(bundle);
      const id = await B.idOf(utf8(m));
      files.set(`/app/${id}/bundle.txt`, m);
      for (const [n, text] of Object.entries(bundle)) files.set(`/app/${id}/${n}`, text);
      return id;
    },
    async fetch(url) {
      const p = new URL(url, ORIGIN).pathname;
      relay.fetched.push(p);
      const headers = { "Content-Security-Policy": "default-src 'none'; script-src 'self'" };
      return files.has(p) ? new Response(utf8(files.get(p)), { headers }) : new Response("", { status: 404 });
    },
  };
  return relay;
}

const bundleSrc = fs.readFileSync(path.join(here, "..", "bundle.js"), "utf8");
const swSrc = fs.readFileSync(path.join(here, "..", "sw.js"), "utf8");

/** The worker of bundle `own`, started in a context of its own. */
function worker(own, relay, caches) {
  const listeners = {};
  const scriptUrl = new URL(`/app/${own}/sw.js`, ORIGIN);
  const ctx = {
    caches,
    fetch: (url) => relay.fetch(url),
    Response,
    URL,
    TextDecoder,
    TextEncoder,
    btoa,
    atob,
    crypto,
    location: { href: scriptUrl.href, origin: ORIGIN, pathname: scriptUrl.pathname },
    addEventListener: (type, fn) => (listeners[type] = fn),
    skipWaiting: async () => {},
    clients: { claim: async () => {} },
    importScripts: (name) => {
      assert.equal(name, "bundle.js");
      vm.runInContext(bundleSrc, ctx);
    },
  };
  ctx.self = ctx;
  vm.createContext(ctx);
  vm.runInContext(swSrc, ctx);
  const until = (p) => p;
  return {
    async install() {
      let job;
      listeners.install({ waitUntil: (p) => (job = p) });
      await job;
    },
    async get(pathname, mode = "cors") {
      let answer = null;
      listeners.fetch({ request: { method: "GET", url: new URL(pathname, ORIGIN).href, mode }, respondWith: (p) => (answer = p) });
      return answer && until(answer);
    },
    async ask(data) {
      const ch = new MessageChannel();
      const got = new Promise((resolve) => (ch.port1.onmessage = (e) => resolve(e.data)));
      let job;
      listeners.message({ data, ports: [ch.port2], waitUntil: (p) => (job = p) });
      await job;
      const v = await got;
      ch.port1.close();
      return v;
    },
  };
}

const V1 = { "index.html": "<p>one</p>", "app.js": "one()", "sw.js": "worker" };
const V2 = { "index.html": "<p>two</p>", "app.js": "two()", "sw.js": "worker" };

test("the worker keeps its bundle checked and serves it without the network", async () => {
  const relay = fakeRelay();
  const caches = fakeCaches();
  const one = await relay.add(V1);
  const w = worker(one, relay, caches);
  await w.install();
  relay.fetched.length = 0;
  const page = await w.get(`/app/${one}/`, "navigate");
  assert.equal(await page.text(), "<p>one</p>");
  assert.equal(page.headers.get("Content-Type"), "text/html; charset=utf-8");
  assert.equal(page.headers.get("Content-Security-Policy"), "default-src 'none'; script-src 'self'", "the policy it was served with");
  assert.equal(await (await w.get(`/app/${one}/app.js`)).text(), "one()");
  assert.deepEqual(relay.fetched, [], "served from the checked copy");
  // Not a bundle's file: left to the network.
  assert.equal(await w.get("/health"), null);
  assert.equal((await w.get(`/app/${one}/nothing.js`)).status, 404);
});

test("a page load at another bundle's address goes on to the current one, its fragment kept", async () => {
  const relay = fakeRelay();
  const caches = fakeCaches();
  const one = await relay.add(V1);
  const two = await relay.add(V2);
  const w = worker(one, relay, caches);
  await w.install();
  // A link to a bundle the PC never announced (or an older one): never run.
  const hop = await w.get(`/app/${two}/`, "navigate");
  const html = await hop.text();
  assert.match(html, new RegExp(`data-to="/app/${one}/"`));
  assert.match(html, /location\.replace\(document\.documentElement\.dataset\.to\+location\.hash\)/);
  // The script is allowed by its hash alone.
  const script = /<script>(.*)<\/script>/.exec(html)[1];
  const hash = Buffer.from(await crypto.subtle.digest("SHA-256", utf8(script))).toString("base64");
  assert.equal(hop.headers.get("Content-Security-Policy"), `default-src 'none'; script-src 'sha256-${hash}'`);
  assert.equal((await w.get(`/app/${two}/app.js`)).status, 404, "nor its files");
});

test("a new bundle is taken only when asked with its id, and only if it checks out", async () => {
  const relay = fakeRelay();
  const caches = fakeCaches();
  const one = await relay.add(V1);
  const two = await relay.add(V2);
  const w = worker(one, relay, caches);
  await w.install();

  // Tampered on the relay: refused, the current bundle stays.
  const good = relay.files.get(`/app/${two}/app.js`);
  relay.files.set(`/app/${two}/app.js`, "steal()");
  assert.deepEqual(await w.ask({ t: "trust", bundle: two }), { ok: false, bundle: two });
  assert.deepEqual(await w.ask({ t: "current" }), { current: one });
  assert.equal(caches.stores.has(`a1pa-app-${two}`) && !!(await (await caches.open(`a1pa-app-${two}`)).match(`/app/${two}/bundle.txt`)), false);
  // Not on the relay at all: refused too.
  assert.equal((await w.ask({ t: "trust", bundle: "AAAAAAAAAAAAAAAAAAAAAA" })).ok, false);

  // As deployed: taken, and page loads at any address now open it.
  relay.files.set(`/app/${two}/app.js`, good);
  assert.deepEqual(await w.ask({ t: "trust", bundle: two }), { ok: true, bundle: two });
  assert.deepEqual(await w.ask({ t: "current" }), { current: two });
  const hop = await (await w.get(`/app/${one}/`, "navigate")).text();
  assert.match(hop, new RegExp(`data-to="/app/${two}/"`));
  assert.equal(await (await w.get(`/app/${two}/`, "navigate")).text(), "<p>two</p>");
  // The page still open on the former bundle keeps its files.
  assert.equal(await (await w.get(`/app/${one}/app.js`)).text(), "one()");
  // Changed on the relay afterwards: the copy kept is what serves.
  relay.files.set(`/app/${two}/app.js`, "steal()");
  assert.equal(await (await w.get(`/app/${two}/app.js`)).text(), "two()");
});

test("a worker whose own bundle does not check out does not install", async () => {
  const relay = fakeRelay();
  const caches = fakeCaches();
  const one = await relay.add(V1);
  relay.files.set(`/app/${one}/index.html`, "<p>changed</p>");
  const w = worker(one, relay, caches);
  await assert.rejects(w.install());
});

test("asking again for the current bundle keeps the one before for a page still open", async () => {
  const relay = fakeRelay();
  const caches = fakeCaches();
  const one = await relay.add(V1);
  const two = await relay.add(V2);
  const w = worker(one, relay, caches);
  await w.install();
  assert.equal((await w.ask({ t: "trust", bundle: two })).ok, true);
  // At each reconnection the page says the PC's bundle again.
  assert.equal((await w.ask({ t: "trust", bundle: two })).ok, true);
  assert.equal(await (await w.get(`/app/${one}/app.js`)).text(), "one()");
});

test("a bundle the PC hands over is checked against its id and kept, without the relay", async () => {
  const relay = fakeRelay();
  const caches = fakeCaches();
  const one = await relay.add(V1);
  const w = worker(one, relay, caches);
  await w.install();
  // Not deployed on the relay: only the PC has it.
  const manifest = await manifestOf(V2);
  const two = await B.idOf(utf8(manifest));
  const files = Object.fromEntries(Object.entries(V2).map(([n, t]) => [n, Buffer.from(t).toString("base64")]));
  relay.fetched.length = 0;

  // Changed on its way (or another bundle under this id): refused, the current one stays.
  const bad = { ...files, "app.js": Buffer.from("steal()").toString("base64") };
  assert.deepEqual(await w.ask({ t: "store", bundle: two, manifest, files: bad }), { ok: false, bundle: two });
  const short = { ...files };
  delete short["app.js"];
  assert.equal((await w.ask({ t: "store", bundle: two, manifest, files: short })).ok, false);
  assert.deepEqual(await w.ask({ t: "current" }), { current: one });

  assert.deepEqual(await w.ask({ t: "store", bundle: two, manifest, files }), { ok: true, bundle: two });
  assert.deepEqual(await w.ask({ t: "current" }), { current: two });
  const page = await w.get(`/app/${two}/`, "navigate");
  assert.equal(await page.text(), "<p>two</p>");
  // With the policy the current copy was served with.
  assert.equal(page.headers.get("Content-Security-Policy"), "default-src 'none'; script-src 'self'");
  assert.deepEqual(relay.fetched, [], "nothing asked of the relay");
});
