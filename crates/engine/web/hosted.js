// Where the page comes from (docs/MOBILE.md §2.1): the PC itself (its local network), or the
// relay's host, at `<root>/app/<id>/`, where every bundle is addressed by its content. There,
// the service worker serves only bundles it checked, and takes a new one only with the id the
// PC announces in the end-to-end channel: this module asks it, hands it the PC's own app when the
// PC sends it, and moves the page when the PC runs another version.

const at = /^(.*\/app\/)([A-Za-z0-9_-]{22})\/(index\.html)?$/.exec(location.pathname);

/** `{ root, id }` when the page is a bundle served by the relay's host; null when the PC serves it. */
export const hosted = at ? { root: at[1], id: at[2] } : null;

/** How long the worker has to fetch and check a bundle (a few dozen small files). */
const WORKER_WAIT = 30000;
/** The page says it moves at least this long before it does (no flash of a screen). */
const MOVE_AFTER = 1200;

/** The PC's app, handed in the end-to-end channel, and what the worker made of it. */
let given = null;

/** The worker, where the browser allows one: on the relay's host, one for every bundle. */
export function registerWorker() {
  if (!window.isSecureContext || !("serviceWorker" in navigator)) return;
  const options = hosted ? { scope: "../" } : undefined;
  navigator.serviceWorker.register("sw.js", options).catch(() => {});
}

/**
 * The worker's answer to `message`: "taken", "refused", or "none" when there is no worker to ask
 * (a browser without one here, a private window).
 */
async function ask(message) {
  if (!hosted || !("serviceWorker" in navigator)) return "none";
  try {
    if (!(await navigator.serviceWorker.getRegistration())) return "none";
    const reg = await Promise.race([navigator.serviceWorker.ready, wait(WORKER_WAIT)]);
    const worker = reg && reg.active;
    if (!worker) return "none";
    const answer = new Promise((resolve) => {
      const ch = new MessageChannel();
      ch.port1.onmessage = (e) => resolve(!!(e.data && e.data.ok && e.data.bundle === message.bundle));
      worker.postMessage(message, [ch.port2]);
    });
    return (await Promise.race([answer, wait(WORKER_WAIT)])) ? "taken" : "refused";
  } catch (_) {
    return "none";
  }
}

/**
 * The PC announced bundle `id`: the worker fetches it from the relay, checks it whole against `id`
 * and serves it from now on ("taken"); "refused" when the relay does not have it as announced.
 */
export function trust(id) {
  return ask({ t: "trust", bundle: id });
}

/**
 * The PC's app itself (`App`: its id, manifest and files in base64), for a page of another build:
 * the worker checks it against its id, keeps it and serves it from now on, whether the relay has
 * that version or not.
 */
export function received(app) {
  if (!hosted || !app || typeof app.id !== "string" || typeof app.manifest !== "string" || !app.files) return;
  given = { id: app.id, done: ask({ t: "store", bundle: app.id, manifest: app.manifest, files: app.files }) };
}

/**
 * The PC runs another build, whose app is bundle `id`: the bundle the PC handed over, or else the
 * relay's copy, taken by the worker, then opened. False when it can't be (the relay does not have
 * it and the PC did not hand it over): the page says so.
 */
export async function follow(id) {
  const started = Date.now();
  let said = given && given.id === id ? await given.done : "none";
  if (said !== "taken") said = await trust(id);
  if (said === "refused") return false;
  if (said === "none") {
    // No worker to keep it: the relay at least has to have it, or the page would open a 404.
    const there = await fetch(`${hosted.root}${id}/bundle.txt`, { cache: "no-store" }).then(
      (r) => r.ok,
      () => false,
    );
    if (!there) return false;
  }
  setTimeout(() => location.replace(`${hosted.root}${id}/`), Math.max(0, MOVE_AFTER - (Date.now() - started)));
  return true;
}

function wait(ms) {
  return new Promise((resolve) => setTimeout(() => resolve(null), ms));
}
