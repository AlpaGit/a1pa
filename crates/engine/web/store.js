// What the phone keeps (IndexedDB): its pairing with the PC (its own key pair, the PC's key,
// the routes, the token until the first READY), the last list and the last pages read, so they
// stay readable offline, the drafts, and the commands no PC took yet (sent in order once one
// does). Every read and write tolerates a store that is missing or refuses (a private window):
// the app then works, it only forgets on reload.

const DB = "a1pa";
const VERSION = 1;
const STORES = ["kv", "pages", "drafts", "outbox"];

let db = null;

function opened() {
  if (db) return db;
  db = new Promise((resolve) => {
    let req;
    try {
      req = indexedDB.open(DB, VERSION);
    } catch (_) {
      return resolve(null);
    }
    req.onupgradeneeded = () => {
      const d = req.result;
      for (const name of STORES) if (!d.objectStoreNames.contains(name)) d.createObjectStore(name);
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => resolve(null);
    req.onblocked = () => resolve(null);
  });
  return db;
}

async function run(store, mode, work) {
  const d = await opened();
  if (!d) return undefined;
  return new Promise((resolve) => {
    try {
      const tx = d.transaction(store, mode);
      const os = tx.objectStore(store);
      const req = work(os);
      tx.oncomplete = () => resolve(req ? req.result : undefined);
      tx.onerror = tx.onabort = () => resolve(undefined);
    } catch (_) {
      resolve(undefined);
    }
  });
}

export const get = (store, key) => run(store, "readonly", (os) => os.get(key));
export const put = (store, key, value) => run(store, "readwrite", (os) => os.put(value, key));
export const del = (store, key) => run(store, "readwrite", (os) => os.delete(key));
export const clear = (store) => run(store, "readwrite", (os) => os.clear());

/** Every `[key, value]` of a store, keys in order. */
export async function entries(store) {
  const d = await opened();
  if (!d) return [];
  return new Promise((resolve) => {
    const out = [];
    try {
      const tx = d.transaction(store, "readonly");
      const req = tx.objectStore(store).openCursor();
      req.onsuccess = () => {
        const c = req.result;
        if (!c) return;
        out.push([c.key, c.value]);
        c.continue();
      };
      tx.oncomplete = () => resolve(out);
      tx.onerror = tx.onabort = () => resolve(out);
    } catch (_) {
      resolve(out);
    }
  });
}

/** The look remembered for the next start, read before the first paint (index.html). */
export function rememberLook(look) {
  try {
    localStorage.setItem("a1pa.look", JSON.stringify(look));
  } catch (_) {}
}
