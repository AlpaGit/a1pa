// The waiting line as the page draws it, against the engine's own cases
// (`crates/engine/src/waiting.rs`), one for one.
import { test } from "node:test";
import assert from "node:assert/strict";

const RESUMED = "resumed note";
globalThis.A1PA_BOOT = {
  verbs: Array.from({ length: 30 }, (_, k) => `verb_${k + 1}`),
  notes: { resumed: RESUMED },
  kept_after_ms: 10000,
};
const { atWork, opener, verbIndex, elapsed, changesIn, kept } = await import("../waiting.js");

const root = (i, kind, date, more = false) => [i, { i, kind, text: kind === "note" ? RESUMED : `m${i}`, date, more, imported: false }];

test("a turn keeps its verb and its timer counts", () => {
  assert.deepEqual([0, 1, 2, 3, 4, 5].map((k) => verbIndex("c1", k)), [17, 28, 25, 6, 17, 14]);
  assert.equal(elapsed(4200), "4 s");
  assert.equal(elapsed(72000), "1 min 12");
  assert.equal(elapsed(3780000), "1 h 03");
  assert.equal(changesIn(4200), 800);
  assert.equal(changesIn(3601000), 59000);
});

test("a turn starts at its message and keeps its duration", () => {
  const roots = new Map([
    root(0, "user", 1000, true),
    root(1, "user", 1000),
    root(2, "a1pa", 5000),
    root(3, "tool", 9000),
    root(4, "echo", 9500),
    root(5, "a1pa", 70000, true),
    root(6, "a1pa", 73000),
  ]);
  assert.equal(opener(roots).i, 0);
  assert.equal(kept(roots, 2, true), null);
  assert.equal(kept(roots, 5, false), null);
  assert.equal(kept(roots, 5, true), 72000);
  roots.set(...root(7, "user", 80000));
  assert.equal(kept(roots, 5, false), 72000);
  roots.set(...root(8, "a1pa", 84000));
  assert.equal(kept(roots, 8, true), null);
  roots.set(...root(9, "note", 200000));
  assert.equal(opener(roots).i, 9);
  roots.set(...root(10, "a1pa", 215000));
  assert.equal(kept(roots, 10, true), 15000);
  roots.get(9).imported = true;
  assert.equal(kept(roots, 10, true), null);
});

test("a turn counts from when the engine began it", () => {
  const roots = new Map([root(0, "user", 1000), root(1, "user", 4995000)]);
  const began = { at: 4990000, opener: 0 };
  assert.deepEqual(atWork(began, roots), { i: 0, at: 4990000 });
  assert.deepEqual(atWork(null, roots), { i: 1, at: 4995000 });
  assert.deepEqual(atWork({ at: 7, opener: null }, new Map()), { i: 0, at: 7 });
  // The reply that ended it: from when the engine began the turn, the message sent into it
  // aside; after a restart (nothing seen), the journal's, from that message.
  roots.set(...root(2, "a1pa", 5030000));
  assert.equal(kept(roots, 2, true, [began]), 40000);
  assert.equal(kept(roots, 2, true, []), 35000);
  // An older turn seen at work keeps its own time when a later one began.
  roots.set(...root(3, "user", 5100000));
  roots.set(...root(4, "a1pa", 5200000));
  const later = { at: 5100000, opener: 3 };
  assert.equal(kept(roots, 2, false, [began, later]), 40000);
  assert.equal(kept(roots, 4, true, [began, later]), 100000);
  // Seen at work, its opener unknown: nothing rather than the journal's guess.
  assert.equal(kept(roots, 4, true, [{ at: 5150000, opener: null }]), null);
  // A turn this phone did not see began after the one it saw: nothing rather than both.
  assert.equal(kept(roots, 4, true, [began]), null);
  // After a restart, a message that follows a step of the agent may have been sent into a turn
  // at work: nothing rather than a wrong time.
  roots.set(...root(5, "tool", 5300000));
  roots.set(...root(6, "user", 5310000));
  roots.set(...root(7, "a1pa", 5400000));
  assert.equal(kept(roots, 7, true, []), null);
});

test("the images a result names are read by their id, as the engine reads them", async () => {
  const { madeIn } = await import("../waiting.js");
  const id = "0123456789abcdef0123456789abcdef";
  assert.deepEqual(madeIn(`Made the image (m, on "k"), kept at /home/a b/data/files/${id}.png. It shows.`), [id]);
  assert.deepEqual(madeIn("kept at a photo.png of mine"), []);
  assert.deepEqual(madeIn(`Made the image (m, on "k"), kept at /srv/x.png_old/files/${id}.jpg.`), [id]);
});

test("the images a shown result names come with their sizes, as the engine reads them", async () => {
  const { shownIn } = await import("../waiting.js");
  const [a, b] = ["0123456789abcdef0123456789abcdef", "fedcba9876543210fedcba9876543210"];
  const said = `Shown to the user in the chat: 2 images, kept at C:\\a1pa\\files\\${a}.png (1280x720), kept at files/${b}.gif.`;
  assert.deepEqual(shownIn(said), [
    { id: a, w: 1280, h: 720 },
    { id: b, w: 0, h: 0 },
  ]);
  assert.deepEqual(shownIn("error: nothing was shown: no image file at shot.png."), []);
});
