// The phone app against the real engine (a dev tool, not a test): pairs with the URL the demo
// engine prints, then lists, opens, sends, watches the reply stream, queues a message while it
// streams, picks a model, searches, sees another build, and finally the PC gone. Each step says
// whether it held, and its screen is saved.
//
//   powershell -File tools/cargo.ps1 run -p engine --example phone-demo -- <fresh folder> chat
//   node e2e.mjs --run --url "<the pairing URL it printed>" [--theme dark] [--size 390x844]
//
// At the end it prints STOP-PC-NOW and waits for the engine to be stopped, for the offline steps.
//
// With `--relay` (phone-demo run with `--relay`, its code opening the app on the relay's host,
// docs/MOBILE.md §2.1): the same steps up to search, then the service worker's: the page comes
// from its checked copy, a load at another bundle's address goes on to this one, and the page
// opens with the relay's copy out of reach. The PC's steps (another build, the PC gone) are the
// local run's.

import fs from "node:fs";
import path from "node:path";
import { browser, sleep } from "./cdp.mjs";

const args = process.argv.slice(2);
if (!args.includes("--run")) {
  console.log('usage: node e2e.mjs --run --url "<pairing URL>" [--relay] [--theme dark] [--size 390x844] [--out <folder>]');
  process.exit(0);
}
const opt = (name, def) => {
  const k = args.indexOf(name);
  return k >= 0 ? args[k + 1] : def;
};
const URL_ = opt("--url");
const THEME = opt("--theme", "dark");
const [W, H] = opt("--size", "390x844").split("x").map(Number);
const OUT = path.resolve(opt("--out", "D:\\AlpaaChat\\target\\phone-shots"));
const BASE = new URL(URL_).origin;
const RELAY = args.includes("--relay");
/** The bundle's folder on the relay's host. */
const PAGE = URL_.split("#")[0];
const tag = `e2e-${RELAY ? "relay-" : ""}${THEME}-${W}`;
fs.mkdirSync(OUT, { recursive: true });

const results = [];
const check = (name, ok) => {
  results.push([name, ok]);
  console.log(`${ok ? "ok  " : "FAIL"} ${name}`);
};

const b = await browser(path.join(OUT, "tmp", `profile-${tag}`), OUT);
await b.size(W, H);
// The engine's theme follows its settings; the look asked here is the page's first paint only.
await b.page("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: THEME }] });

await b.go(URL_);
check("pairs and lists the conversations", await b.until(`document.querySelectorAll('.list-screen .row').length >= 1`, 15000));
check("the fragment leaves the address bar", !(await b.eval(`location.hash`)));
await b.shot(`${tag}-list`);

const firstTitle = await b.eval(`document.querySelector('.list-screen .row .row-title').textContent`);
await b.click(`document.querySelector('.list-screen .row')`);
check("a conversation opens with its messages", await b.until(`document.querySelectorAll('.thread-screen .msg').length >= 1`, 8000));
await b.shot(`${tag}-thread`);

await b.eval(`document.querySelector('.field-input').focus()`);
await b.type("Peux-tu me redire ça en trois points, avec un petit exemple de code ?");
await b.click(`document.querySelector('.main-btn')`);
check("the message sent shows in the thread", await b.until(`[...document.querySelectorAll('.thread-screen .msg.user .bubble')].some((n) => n.textContent.includes('trois points'))`, 8000));
check("the reply streams in whole words", await b.until(`!!document.querySelector('.live .md')`, 15000));
await sleep(500);
await b.shot(`${tag}-streaming`);

await b.eval(`document.querySelector('.field-input').focus()`);
await b.type("Et ajoute une conclusion courte.");
const role = await b.eval(`document.querySelector('.main-btn').dataset.role`);
check("while it streams, the main button queues", role === "queue");
await b.click(`document.querySelector('.main-btn')`);
const queued = await b.until(`document.querySelectorAll('.queue-row').length >= 1`, 6000);
check("the message waits in the queue, above the composer", queued);
if (queued) await b.shot(`${tag}-queue`);
check("the queue goes on its own once the turn ends", await b.until(`document.querySelectorAll('.queue-row').length === 0 && [...document.querySelectorAll('.thread-screen .msg.user .bubble')].some((n) => n.textContent.includes('conclusion'))`, 60000));
check("the turn ends and the reply is logged", await b.until(`!document.querySelector('.live .md') && document.querySelector('.main-btn').dataset.role === 'send'`, 60000));
await b.shot(`${tag}-done`);

await b.click(`document.querySelector('.chip')`);
check("the picker opens with the connectors", await b.until(`document.querySelectorAll('#overlay.open .picker-row').length >= 1`, 4000));
await b.shot(`${tag}-picker`);
await b.eval(`history.back()`);
// The sheet gone before the next step: typing would land under it.
await b.until(`!document.querySelector('#overlay.open')`, 4000);
await sleep(400);

await b.eval(`history.back()`);
await b.until(`!document.querySelector('.list-screen').hidden`, 4000);
await sleep(400);
await b.click(`document.querySelector('.list-screen .bar .icon-btn')`);
await b.until(`!!document.querySelector('.search-screen:not([hidden]) .search-input')`);
await b.eval(`document.querySelector('.search-input').focus()`);
const word = "trois";
await b.type(word);
check("search finds the message just sent", await b.until(`document.querySelectorAll('.row.hit').length >= 1`, 10000));
await b.shot(`${tag}-search`);
await b.click(`document.querySelector('.row.hit')`);
const opened = await b.until(`!document.querySelector('.thread-screen').hidden`, 4000);
check("a hit opens its conversation", opened);
if (!opened) {
  console.log("  page:", await b.eval(`JSON.stringify({ state: history.state, hits: document.querySelectorAll(".row.hit").length, screens: [...document.querySelectorAll(".screen")].map((s) => s.className + ":" + s.hidden), link: document.querySelector(".link-state").textContent })`));
  await b.shot(`${tag}-hit-missed`);
}
await b.eval(`history.back()`);
await sleep(400);

if (RELAY) {
  check("the page is served by the relay's host, the routes are the relay alone", (await b.eval(`location.href`)).startsWith(PAGE));
  check("the service worker controls the page", await b.until(`!!navigator.serviceWorker.controller`, 15000));
  await b.go(PAGE);
  await b.until(`document.querySelectorAll('.list-screen .row').length >= 1`, 15000);
  check(
    "a reload comes from the worker's checked copy",
    await b.eval(`(() => { const n = performance.getEntriesByType('navigation')[0]; return !!navigator.serviceWorker.controller && n.workerStart > 0; })()`),
  );
  // A link to a bundle the PC never announced: never run, the current one opens instead.
  const other = PAGE.replace(/\/app\/[A-Za-z0-9_-]{22}\//, "/app/AAAAAAAAAAAAAAAAAAAAAA/");
  await b.go(`${other}#kept`);
  check("another bundle's address goes on to this one, its fragment kept", await b.until(`location.href.startsWith(${JSON.stringify(PAGE)}) || location.pathname.startsWith(${JSON.stringify(new URL(PAGE).pathname)})`, 8000));
  await b.until(`document.querySelectorAll('.list-screen .row').length >= 1`, 15000);
  // A link with another PC's offer (any page of the relay's host can be sent one): tried, and,
  // since that PC never lets this phone in, the pairing and what it kept stay as they were.
  const other64 = (n) => Buffer.from(Array.from({ length: n }, () => Math.floor(Math.random() * 256))).toString("base64url");
  const crafted = new URLSearchParams(new URL(URL_).hash.slice(1));
  crafted.set("k", other64(32));
  crafted.set("t", other64(16));
  await b.go(`${PAGE}#${crafted.toString()}`);
  check(
    "another PC's offer that leads nowhere changes nothing",
    await b.until(`document.querySelectorAll('.list-screen .row').length >= 1 && !document.querySelector('.link-state').textContent`, 45000),
  );
  await b.go(PAGE);
  check("the pairing kept is still this PC's", await b.until(`document.querySelectorAll('.list-screen .row').length >= 1 && !document.querySelector('.link-state').textContent`, 15000));
  // The relay out of reach (the phone offline): the page opens all the same, and reads what it
  // kept.
  await b.page("Network.enable");
  await b.page("Network.emulateNetworkConditions", { offline: true, latency: 0, downloadThroughput: -1, uploadThroughput: -1 });
  await b.go(PAGE);
  check("with the relay out of reach, the page opens from the worker", await b.until(`document.querySelectorAll('.list-screen .row').length >= 1`, 15000));
  await sleep(1500);
  await b.shot(`${tag}-from-worker`);
  await b.page("Network.emulateNetworkConditions", { offline: false, latency: 0, downloadThroughput: -1, uploadThroughput: -1 });
  await b.close();
  const failed = results.filter(([, ok]) => !ok).length;
  console.log(`${results.length - failed}/${results.length} held`);
  process.exit(failed ? 1 : 0);
}

// Another build on the PC, as an older page would run it: the build boot.js declares is
// rewritten as it is set, before any script of the page runs. In the page, not on the wire: a
// page fulfilled by the DevTools counts as public for Chrome's local network checks, which
// would block its socket to the PC. From the network, not the worker's copy.
await b.page("Network.enable");
await b.page("Network.setCacheDisabled", { cacheDisabled: true });
await b.page("Network.setBypassServiceWorker", { bypass: true });
const older = await b.page("Page.addScriptToEvaluateOnNewDocument", {
  source: `Object.defineProperty(self, "A1PA_BOOT", { configurable: true, get() { return this.__boot; }, set(v) { v.build = "0.0.1+p0"; this.__boot = v; } });`,
});
await b.go(`${BASE}/`);
// The browser's language is French (cdp.mjs): the very title, not merely a text.
check("another build is said calmly", await b.until(`(document.querySelector('.state-title') || {}).textContent === "a1pa a été mis à jour sur le PC"`, 10000));
await sleep(2500);
await b.shot(`${tag}-other-build`);
await b.page("Page.removeScriptToEvaluateOnNewDocument", { identifier: older.identifier });
await b.page("Network.setBypassServiceWorker", { bypass: false });
await b.eval(`sessionStorage.clear()`);
await b.go(`${BASE}/`);
check("the same build links again", await b.until(`document.querySelectorAll('.list-screen .row').length >= 1 && !document.querySelector('.link-state').textContent`, 15000));

// The PC goes: what the phone kept stays readable, what is typed waits.
await b.click(`[...document.querySelectorAll('.list-screen .row')].find((n) => n.textContent.includes(${JSON.stringify(firstTitle)}))`);
await b.until(`document.querySelectorAll('.thread-screen .msg').length >= 1`, 8000);
console.log("STOP-PC-NOW");
for (let k = 0; k < 600; k++) {
  try {
    await fetch(`${BASE}/boot.js`, { signal: AbortSignal.timeout(1000) });
    await sleep(500);
  } catch (_) {
    break;
  }
}
check("the PC gone is said in the thread", await b.until(`(document.querySelector('.status-text') || {}).textContent?.length > 0`, 60000));
await b.eval(`document.querySelector('.field-input').focus()`);
await b.type("Je reprends ça ce soir.");
await b.click(`document.querySelector('.main-btn')`);
check("a message typed offline waits on the phone", await b.until(`!!document.querySelector('.msg.pending .pending-note')`, 4000));
await b.shot(`${tag}-offline-thread`);
await b.eval(`history.back()`);
await sleep(400);
check("the list stays readable offline", await b.until(`document.querySelectorAll('.list-screen .row').length >= 1`, 4000));
await b.shot(`${tag}-offline-list`);

await b.close();
const failed = results.filter(([, ok]) => !ok).length;
console.log(`${results.length - failed}/${results.length} held`);
process.exit(failed ? 1 : 0);
