// The phone's service worker, only where the browser allows one (a secure context). Two ways,
// by where it was served from (docs/MOBILE.md §2.1):
//
// - From the relay's host (`<root>/app/<id>/sw.js`, for every bundle under `<root>/app/`): it
//   serves only bundles it checked whole (bundle.js), from its own copy, never from the network.
//   It takes a new bundle only with the id the PC announced in the end-to-end channel: fetched
//   from the relay, or handed over by the PC itself in that channel; a page load at any other
//   bundle's address is sent on to the current one. The relay then serves code only the first
//   time, and what it serves after is checked.
// - From the PC (its local network, `localhost`, Tailscale): the network first, always, since the
//   version a phone runs is the PC's; the copy kept serves only when the PC can't be reached.

importScripts("bundle.js");
const B = self.A1paBundle;

const HERE = B.locate(new URL(self.location.href).pathname);

if (HERE && HERE.name === "sw.js") pinned(HERE.root, HERE.id);
else fromThePc();

function pinned(ROOT, OWN) {
  const STATE = "a1pa-state";
  const STATE_KEY = `${ROOT}.current`;
  const cacheOf = (id) => `a1pa-app-${id}`;
  const keyOf = (id, name) => `${ROOT}${id}/${name}`;
  // A page load at another bundle's address goes on to the current one, its fragment (a pairing
  // offer) kept. A constant script, allowed by its hash alone.
  const HOP = "location.replace(document.documentElement.dataset.to+location.hash)";
  const HOP_CSP = "default-src 'none'; script-src 'sha256-GraMoKLT/isZtj9W+jo4agoQef8sADxK1L1CjyAhw2A='";

  /** `{ current, before }`: the bundle page loads get, and the one a page may still run. */
  async function state() {
    try {
      const hit = await (await caches.open(STATE)).match(STATE_KEY);
      const st = hit ? await hit.json() : {};
      return { current: B.isId(st.current) ? st.current : null, before: B.isId(st.before) ? st.before : null };
    } catch (_) {
      return { current: null, before: null };
    }
  }

  async function current() {
    return (await state()).current;
  }

  /** `id` becomes the bundle page loads get; only it and the one before stay kept. */
  async function setCurrent(id) {
    const st = await state();
    if (st.current === id) return;
    const body = JSON.stringify({ current: id, before: st.current });
    await (await caches.open(STATE)).put(STATE_KEY, new Response(body, { headers: { "Content-Type": "application/json" } }));
    const keep = new Set([cacheOf(id), st.current && cacheOf(st.current)]);
    for (const name of await caches.keys()) {
      if (name.startsWith("a1pa-app-") && !keep.has(name)) await caches.delete(name);
    }
  }

  /** A file of bundle `id` from the copy kept, only if the copy is whole (its manifest, put last). */
  async function kept(id, name) {
    if (!(await caches.has(cacheOf(id)))) return null;
    const c = await caches.open(cacheOf(id));
    if (!(await c.match(keyOf(id, B.MANIFEST)))) return null;
    return (await c.match(keyOf(id, name))) || null;
  }

  /** The headers of policy a file is served with, kept with it (`alpaa_relay::app`). */
  const POLICY = ["Content-Security-Policy", "Referrer-Policy", "Cross-Origin-Opener-Policy"];

  function policyOf(headers) {
    const out = {};
    for (const name of POLICY) {
      const v = headers && headers.get(name);
      if (v) out[name] = v;
    }
    return out;
  }

  /** A checked file as kept: its type by its name, and the policy it was served with. */
  function stored(name, bytes, policy) {
    const headers = { ...policy, "Content-Type": B.mediaType(name), "X-Content-Type-Options": "nosniff" };
    return new Response(bytes, { headers });
  }

  /** A bundle checked whole, kept (its manifest last: a copy without it is not whole). */
  async function put(id, got, policyFor) {
    const c = await caches.open(cacheOf(id));
    for (const f of got.files) await c.put(keyOf(id, f.name), stored(f.name, f.bytes, policyFor(f.name)));
    await c.put(keyOf(id, B.MANIFEST), stored(B.MANIFEST, got.manifest, policyFor(B.MANIFEST)));
  }

  /** Bundle `id` fetched, checked whole and kept; nothing is kept from a bundle that fails. */
  async function keep(id) {
    if (await kept(id, B.MANIFEST)) return;
    const policies = new Map();
    const get = (again) => async (name) => {
      const res = await fetch(keyOf(id, name), { cache: again ? "reload" : "default", credentials: "omit" });
      if (!res.ok) throw new Error(`${name}: ${res.status}`);
      policies.set(name, policyOf(res.headers));
      return new Uint8Array(await res.arrayBuffer());
    };
    let got;
    try {
      // The files the page just loaded come from the browser's cache: checked all the same.
      got = await B.verify(id, get(false));
    } catch (_) {
      got = await B.verify(id, get(true));
    }
    await put(id, got, (name) => policies.get(name));
  }

  /**
   * Bundle `id` as the PC handed it over in the end-to-end channel (its manifest, its files in
   * base64), checked whole against the id and kept, with the policy the current copy came with.
   */
  async function keepGiven(id, manifest, files) {
    if (await kept(id, B.MANIFEST)) return;
    const decode = (b64) => Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
    const got = await B.verify(id, async (name) => {
      if (name === B.MANIFEST) return new TextEncoder().encode(manifest);
      if (typeof files[name] !== "string") throw new Error(`${name} was not handed over`);
      return decode(files[name]);
    });
    const ref = await kept((await current()) || OWN, B.INDEX);
    const policy = policyOf(ref && ref.headers);
    await put(id, got, () => policy);
  }

  function hop(id) {
    const html = `<!doctype html><html data-to="${ROOT}${id}/"><meta charset="utf-8"><script>${HOP}</script></html>`;
    const headers = { "Content-Type": "text/html; charset=utf-8", "Content-Security-Policy": HOP_CSP, "Cache-Control": "no-store" };
    return new Response(html, { headers });
  }

  const missing = () => new Response("", { status: 404, headers: { "Cache-Control": "no-store" } });

  async function serve(req, at) {
    const now = (await current()) || OWN;
    if (req.mode === "navigate" && at.id !== now) return hop(now);
    // The current bundle, or one a page still open runs: never from the network unchecked.
    const hit = await kept(at.id, at.name);
    if (hit) return hit;
    if (at.id !== now) return missing();
    try {
      await keep(now);
    } catch (_) {
      return missing();
    }
    return (await kept(at.id, at.name)) || missing();
  }

  self.addEventListener("install", (e) => {
    e.waitUntil(
      (async () => {
        await keep(OWN);
        if (!(await current())) await setCurrent(OWN);
        await self.skipWaiting();
      })(),
    );
  });

  self.addEventListener("activate", (e) => e.waitUntil(self.clients.claim()));

  self.addEventListener("fetch", (e) => {
    const req = e.request;
    if (req.method !== "GET") return;
    const url = new URL(req.url);
    const at = url.origin === location.origin ? B.locate(url.pathname) : null;
    // Not a bundle's file (`/health`, the relay's sockets): the network's.
    if (!at || at.root !== ROOT) return;
    e.respondWith(serve(req, at));
  });

  // The page asks: `{ t: "trust", bundle }` once the PC announced its bundle in the end-to-end
  // channel, `{ t: "store", bundle, manifest, files }` with the bundle the PC handed over there
  // (both answered `{ ok, bundle }`), `{ t: "current" }` (answered `{ current }`).
  self.addEventListener("message", (e) => {
    const m = e.data || {};
    const port = e.ports && e.ports[0];
    const answer = (v) => (port ? port.postMessage(v) : e.source && e.source.postMessage(v));
    const taken = (job) =>
      e.waitUntil(
        job
          .then(() => setCurrent(m.bundle))
          .then(
            () => answer({ ok: true, bundle: m.bundle }),
            () => answer({ ok: false, bundle: m.bundle }),
          ),
      );
    if (m.t === "trust" && B.isId(m.bundle)) {
      taken(keep(m.bundle));
    } else if (m.t === "store" && B.isId(m.bundle) && typeof m.manifest === "string" && m.files && typeof m.files === "object") {
      taken(keepGiven(m.bundle, m.manifest, m.files));
    } else if (m.t === "current") {
      e.waitUntil(current().then((id) => answer({ current: id || OWN })));
    }
  });
}

function fromThePc() {
  const SHELL = "a1pa-shell";
  const FILES = [
    "./",
    "look.js",
    "theme.css",
    "app.css",
    "boot.js",
    "nacl-fast.min.js",
    "crypto.js",
    "stream.js",
    "sections.js",
    "link.js",
    "app.js",
    "state.js",
    "drafts.js",
    "store.js",
    "ui.js",
    "md.js",
    "list.js",
    "thread.js",
    "waiting.js",
    "sent.js",
    "slash.js",
    "fold.js",
    "mention.js",
    "mention-list.js",
    "composer.js",
    "sheet.js",
    "panel.js",
    "context.js",
    "add.js",
    "copies.js",
    "goal.js",
    "track.js",
    "wake.js",
    "jobs.js",
    "todos.js",
    "worklists.js",
    "scripts.js",
    "decisions.js",
    "usage.js",
    "ready.js",
    "hosted.js",
    "manifest.webmanifest",
    "icon.svg",
    "icon-192.png",
    "icon-512.png",
    "icon-maskable-512.png",
    "apple-touch-icon.png",
  ];

  self.addEventListener("install", (e) => {
    e.waitUntil(
      caches
        .open(SHELL)
        .then((c) => c.addAll(FILES))
        .catch(() => {})
        .then(() => self.skipWaiting()),
    );
  });

  self.addEventListener("activate", (e) => e.waitUntil(self.clients.claim()));

  // A PC that does not answer at all (asleep, another network) must not hold an offline start for
  // a whole TCP timeout: past this, the kept copy serves.
  const PATIENCE_MS = 4000;

  function fetchWithin(req, ms) {
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error("timeout")), ms);
      fetch(req).then(
        (res) => {
          clearTimeout(timer);
          resolve(res);
        },
        (err) => {
          clearTimeout(timer);
          reject(err);
        },
      );
    });
  }

  self.addEventListener("fetch", (e) => {
    const req = e.request;
    const url = new URL(req.url);
    if (req.method !== "GET" || url.origin !== location.origin || url.pathname.endsWith("/ws")) return;
    e.respondWith(
      fetchWithin(req, PATIENCE_MS)
        .then((res) => {
          if (res.ok) {
            const copy = res.clone();
            caches.open(SHELL).then((c) => c.put(req, copy)).catch(() => {});
          }
          return res;
        })
        .catch(() =>
          caches
            .match(req, { ignoreSearch: true })
            // Only a page load falls back to the page; a missing file stays missing.
            .then((hit) => hit || (req.mode === "navigate" ? caches.match("./") : Response.error())),
        ),
    );
  });
}
