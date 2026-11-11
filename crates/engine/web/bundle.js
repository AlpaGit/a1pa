// The app as a content-addressed bundle (docs/MOBILE.md §2.1), checked the way the relay checks
// it (`alpaa_relay::app`): a manifest, `bundle.txt`, lists each file with its SHA-256
// (`sha256-<base64> <name>`, sorted by name), and the bundle's id is the first 16 bytes of the
// manifest's SHA-256 in unpadded base64url. A bundle whose manifest does not hash to the id it
// was asked by, or a file that does not hash to its line, is refused whole.
//
// A classic script for the service worker (`importScripts`, `self.A1paBundle`), a CommonJS
// module in Node (the tests). WebCrypto only: a service worker always runs in a secure context.
(function (root, make) {
  if (typeof module === "object" && module.exports) module.exports = make();
  else root.A1paBundle = make();
})(typeof self !== "undefined" ? self : this, function () {
  "use strict";

  const MANIFEST = "bundle.txt";
  const INDEX = "index.html";
  const ID = /^[A-Za-z0-9_-]{22}$/;
  const NAME = /^[a-z0-9][a-z0-9._-]{0,63}$/;
  const TYPES = {
    html: "text/html; charset=utf-8",
    css: "text/css; charset=utf-8",
    js: "text/javascript; charset=utf-8",
    webmanifest: "application/manifest+json",
    svg: "image/svg+xml",
    png: "image/png",
    txt: "text/plain; charset=utf-8",
    json: "application/json",
  };

  /** The media type a file is served with, by its extension; null for any other. */
  function mediaType(name) {
    const dot = name.lastIndexOf(".");
    return dot < 0 ? null : TYPES[name.slice(dot + 1)] || null;
  }

  const isId = (id) => typeof id === "string" && ID.test(id);
  const isName = (name) => typeof name === "string" && NAME.test(name) && !name.includes("..") && name !== MANIFEST && !!mediaType(name);

  function base64(bytes) {
    let s = "";
    for (let i = 0; i < bytes.length; i++) s += String.fromCharCode(bytes[i]);
    return btoa(s);
  }

  const base64url = (bytes) => base64(bytes).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");

  async function sha256(bytes) {
    return new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  }

  /** `sha256-<base64>`, as the manifest and the page's `integrity` attributes write it. */
  async function integrity(bytes) {
    return "sha256-" + base64(await sha256(bytes));
  }

  /** The id of the bundle whose manifest is `bytes`. */
  async function idOf(bytes) {
    return base64url((await sha256(bytes)).subarray(0, 16));
  }

  /** The manifest's lines, `{ name, hash }`; only what the engine writes reads back. */
  function parse(text) {
    if (!text.endsWith("\n")) throw new Error("manifest: no final newline");
    const out = [];
    for (const line of text.slice(0, -1).split("\n")) {
      const sp = line.indexOf(" ");
      if (sp < 0) throw new Error("manifest: malformed line");
      const hash = line.slice(0, sp);
      const name = line.slice(sp + 1);
      if (!/^sha256-[A-Za-z0-9+/]{43}=$/.test(hash)) throw new Error("manifest: malformed hash");
      if (!isName(name)) throw new Error("manifest: malformed name");
      if (out.length && out[out.length - 1].name >= name) throw new Error("manifest: not sorted");
      out.push({ name, hash });
    }
    return out;
  }

  /**
   * Where a path sits among the bundles: `{ root, id, name }` for `<root><id>/<name>` (the
   * folder itself is its page), with `<root>` ending in `/app/`; null for any other path.
   */
  function locate(pathname) {
    const m = /^(.*\/app\/)([A-Za-z0-9_-]{22})\/([^/]*)$/.exec(pathname);
    if (!m) return null;
    const name = m[3] || INDEX;
    if (name !== MANIFEST && !isName(name)) return null;
    return { root: m[1], id: m[2], name };
  }

  /**
   * Bundle `id`, each file through `fetchFile(name)` (its bytes), checked whole: the manifest
   * against the id, then each file against its line. `{ manifest, files: [{ name, bytes }] }`;
   * throws at the first thing that does not hold.
   */
  async function verify(id, fetchFile) {
    if (!isId(id)) throw new Error("not a bundle id");
    const manifest = await fetchFile(MANIFEST);
    if ((await idOf(manifest)) !== id) throw new Error("the manifest is not this bundle's");
    const files = [];
    for (const { name, hash } of parse(new TextDecoder().decode(manifest))) {
      const bytes = await fetchFile(name);
      if ((await integrity(bytes)) !== hash) throw new Error(`${name} is not this bundle's`);
      files.push({ name, bytes });
    }
    return { manifest, files };
  }

  return { MANIFEST, INDEX, mediaType, isId, isName, integrity, idOf, parse, locate, verify };
});
