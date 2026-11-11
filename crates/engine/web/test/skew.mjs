// Version skew on the relay's host (a dev tool, not a test; docs/MOBILE.md §2.1): a page of an
// older bundle, the only one the relay has, opened from a pairing link on a phone with no worker
// yet, pairs, gets the PC's app in the end-to-end channel, has its worker check and keep it, and
// moves to it, though the relay never had it.
//
//   target/debug/examples/phone-web.exe <pc folder>      (the PC's bundle, flat)
//   target/debug/a1pa-relay.exe --listen 127.0.0.1:8799 --app-dir <apps folder>
//   target/debug/examples/phone-demo.exe <fresh folder> chat --relay ws://127.0.0.1:8799
//   node skew.mjs --run --apps <apps folder> --pc <pc folder> --url "<the pairing URL it printed>"

import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
import { browser, sleep } from "./cdp.mjs";

const args = process.argv.slice(2);
if (!args.includes("--run")) {
  console.log('usage: node skew.mjs --run --apps <relay apps folder> --pc <pc bundle folder> --url "<pairing URL>" [--out <folder>]');
  process.exit(0);
}
const opt = (name, def) => {
  const k = args.indexOf(name);
  return k >= 0 ? args[k + 1] : def;
};
const require = createRequire(import.meta.url);
const B = require("../bundle.js");
const apps = opt("--apps");
const pcDir = opt("--pc");
const url = new URL(opt("--url"));
const OUT = path.resolve(opt("--out", "D:\\AlpaaChat\\target\\phone-shots"));

// The PC's bundle, and an older one: the same files, another build in boot.js (and its hash in
// the page).
const files = {};
for (const name of fs.readdirSync(pcDir)) if (name !== "bundle.txt") files[name] = fs.readFileSync(path.join(pcDir, name));
const current = await B.idOf(fs.readFileSync(path.join(pcDir, "bundle.txt")));
const oldBoot = Buffer.from(files["boot.js"].toString("utf8").replace(/"build":"[^"]*"/, '"build":"0.0.1+p0"'));
const before = await B.integrity(files["boot.js"]);
files["boot.js"] = oldBoot;
files["index.html"] = Buffer.from(files["index.html"].toString("utf8").replace(before, await B.integrity(oldBoot)));
let manifest = "";
for (const name of Object.keys(files).sort()) manifest += `${await B.integrity(files[name])} ${name}\n`;
const older = await B.idOf(Buffer.from(manifest));
fs.rmSync(path.join(apps, current), { recursive: true, force: true });
fs.mkdirSync(path.join(apps, older), { recursive: true });
for (const [name, bytes] of Object.entries(files)) fs.writeFileSync(path.join(apps, older, name), bytes);
fs.writeFileSync(path.join(apps, older, "bundle.txt"), manifest);
console.log(`the relay has ${older} only; the PC runs ${current}`);

// The relay's host serves what the pairing link's relay names (`r`, ws:// for the local one).
const fragment = url.hash.slice(1);
const relay = new URLSearchParams(fragment).get("r").replace(/^ws:/, "http:").replace(/^wss:/, "https:");
const start = `${relay.replace(/\/+$/, "")}/app/${older}/#${fragment}`;

fs.mkdirSync(OUT, { recursive: true });
const b = await browser(path.join(OUT, "tmp", "profile-skew"), OUT);
await b.size(390, 844);
const results = [];
const check = (name, ok) => {
  results.push(ok);
  console.log(`${ok ? "ok  " : "FAIL"} ${name}`);
};
await b.go(start);
check("the older page moves to the PC's bundle", await b.until(`location.pathname.endsWith(${JSON.stringify(`/app/${current}/`)})`, 40000));
check("and lists the conversations, paired", await b.until(`document.querySelectorAll('.list-screen .row').length >= 1`, 20000));
const worker = await b.eval(`new Promise((resolve) => { const ch = new MessageChannel(); ch.port1.onmessage = (e) => resolve(e.data.current); navigator.serviceWorker.ready.then((r) => r.active.postMessage({ t: "current" }, [ch.port2])); setTimeout(() => resolve(null), 5000); })`);
check("the worker serves the PC's bundle, which the relay never had", worker === current);
await b.go(`${relay.replace(/\/+$/, "")}/app/${older}/`);
check("a load at the older address goes on to the PC's bundle", await b.until(`location.pathname.endsWith(${JSON.stringify(`/app/${current}/`)}) && document.querySelectorAll('.list-screen .row').length >= 1`, 15000));
await sleep(800);
await b.shot("skew-moved");
await b.close();
process.exit(results.every(Boolean) ? 0 : 1);
