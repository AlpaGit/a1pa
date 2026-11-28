// The phone's calls to the engine, as the window's and the terminal's: one sent again to the
// next engine (its host went before answering) says when it first went (`wire::Call::again`).
import { test } from "node:test";
import assert from "node:assert/strict";

// What the page's modules read from a browser, at load.
globalThis.self = globalThis;
globalThis.location = { pathname: "/" };
globalThis.requestAnimationFrame = (f) => setTimeout(f, 0);

const { S, answersByMessage, armCards, armedCards, call, cardsShown, cutoverOf, line, productionOf, roomOf, setProject, linkState, setLink, stopRedrawForTests, thread } = await import("../state.js");

const welcome = () => line(JSON.stringify({ Welcome: { config: null } }));

test("a call sent again to the next engine says when it first went, once it went", () => {
  const lines = [];
  setLink({ send: (text) => lines.push(JSON.parse(text)) > 0 });
  welcome();
  const before = Date.now();
  const went = call("send_queued", { id: "c", q: 3 });
  assert.deepEqual(lines.at(-1), { n: went, command: { send_queued: { id: "c", q: 3 } } });
  // The host goes before answering; a call made meanwhile never went anywhere.
  linkState("connecting");
  const kept = call("unqueue", { id: "c", q: 4 });
  assert.equal(lines.at(-1).n, went);
  welcome();
  const again = lines.find((l) => l.n === went && "again" in l);
  assert.ok(again.again >= before && again.again <= Date.now(), JSON.stringify(again));
  const first = lines.find((l) => l.n === kept);
  assert.equal("again" in first, false, "a call that never went is not sent again");
  // Answered, it is sent no more.
  line(JSON.stringify({ Reply: { n: went, value: null } }));
  line(JSON.stringify({ Reply: { n: kept, value: null } }));
  const count = lines.length;
  welcome();
  assert.equal(lines.length, count);
});

test("linked again to the same engine run, what waited goes as it was; to another, as sent again", () => {
  const lines = [];
  setLink({ send: (text) => lines.push(JSON.parse(text)) > 0 });
  const run = (engine) => line(JSON.stringify({ Welcome: { config: null, engine } }));
  run(5);
  const went = call("send_queued", { id: "c", q: 7 });
  const stop = call("stop", { id: "c" });
  const moment = [stop,
    call("browser_profiles", {}),
    call("browser_import_profile", { owner: "c", profile: "chosen" }),
    call("bench", { owner: "c", command: { Click: { window: 1, x: 10, y: 20 } } }),
  ];
  linkState("connecting");
  run(5);
  const same = lines.filter((l) => l.n === went);
  assert.equal(same.length, 2);
  assert.equal("again" in same[1], false, "the same run: as it was");
  for (const n of moment) assert.equal(lines.filter((l) => l.n === n).length, 2, "the same engine deduplicates a lost reply");
  linkState("connecting");
  run(6);
  const other = lines.filter((l) => l.n === went).at(-1);
  assert.ok("again" in other, "another run: as sent again");
  for (const n of moment) assert.equal(lines.filter((l) => l.n === n).length, 2, "a transient action is not replayed on another engine");
  line(JSON.stringify({ Reply: { n: went, value: null } }));
});

test("a turn that ends in a conversation not shown is marked, a failure first, until seen", async () => {
  const { S, seen } = await import("../state.js");
  setLink({ send: () => true });
  welcome();
  const turn = (id, state) => line(JSON.stringify({ Event: { Turn: { id, state } } }));
  S.screen = "thread";
  S.current = "shown";
  turn("shown", "Running");
  turn("shown", "Idle");
  assert.equal(S.unseen.has("shown"), false, "ended where the user looked");
  turn("other", "Running");
  turn("other", "Idle");
  assert.equal(S.unseen.get("other"), "finished");
  line(JSON.stringify({ Event: { Failure: { id: "other", failure: { kind: "Unknown", text: "x" } } } }));
  assert.equal(S.unseen.get("other"), "failed");
  seen("other");
  assert.equal(S.unseen.has("other"), false);
});

test("a turn that ends while the link is down is marked at the next link's catch-up, by the same run", async () => {
  const { S } = await import("../state.js");
  setLink({ send: () => true });
  const welcomeBy = (engine) => line(JSON.stringify({ Welcome: { config: null, engine } }));
  const turn = (id, state) => line(JSON.stringify({ Event: { Turn: { id, state } } }));
  welcomeBy(7);
  S.screen = "list";
  S.unseen.clear();
  turn("gone", "Running");
  turn("still", "Running");
  // The link goes and comes back to the same run: a welcome, what streams there, its end.
  welcomeBy(7);
  turn("still", "Running");
  line(JSON.stringify("CaughtUp"));
  assert.equal(S.unseen.get("gone"), "finished");
  assert.equal(S.unseen.has("still"), false, "still at work");
  // Another run cut what worked: nothing is marked.
  turn("cut", "Running");
  welcomeBy(8);
  line(JSON.stringify("CaughtUp"));
  assert.equal(S.unseen.has("cut"), false, "cut by the host that went");
  turn("still", "Idle");
});

test("a card takes a message only after it showed 1.5 s without a keystroke", () => {
  const now = Date.now();
  const th = thread("cards");
  th.asks = [{ id: "p1", came: now - 5000 }];
  // Typed through its coming, the last key a moment ago: no pause, no answer.
  S.typedAt = now - 4000;
  for (const at of [now - 3500, now - 2500, now - 1500, now - 500]) {
    armCards(at);
    S.typedAt = at;
  }
  assert.equal(answersByMessage(th), false);
  // A pause of 1.5 s, then the answer typed: it takes the message from then on.
  armCards(now + 1000);
  S.typedAt = now + 1000;
  assert.equal(th.asks[0].armed, true);
  assert.equal(answersByMessage(th), true);
  // A card that came since takes it not: only the armed one is named.
  th.asks.push({ id: "p2", came: Date.now() });
  assert.deepEqual(armedCards(th), ["p1"]);
  // Armed behind the one shown, never seen: it is not named either.
  th.asks = [{ id: "p4", came: now }, { id: "p1", came: now - 5000, armed: true }];
  assert.deepEqual(armedCards(th), []);
  // Shown again (the conversation opened): a waiting card counts its 1.5 s from then.
  th.asks = [{ id: "p3", came: now - 5000 }];
  S.typedAt = now - 5000;
  assert.equal(answersByMessage(th), true);
  cardsShown("cards");
  assert.equal(answersByMessage(th), false);
  stopRedrawForTests();
  th.asks = [];
});

// What is in production, against the engine's own cases (`crates/engine/src/cutover.rs`), one for one.
test("the conversation speaks over a project in production", async () => {
  const { createRequire } = await import("node:module");
  globalThis.A1paSections = createRequire(import.meta.url)("../sections.js");
  const shop = "D:/work/shop";
  S.projects = { keys: {}, states: {} };
  assert.equal(cutoverOf({ folders: [shop] }), null, "in production at first");
  assert.equal(cutoverOf({ folders: [shop], unreleased: true }), "feature");
  assert.equal(cutoverOf({ folders: [], unreleased: true }), null, "no project, no cutover");
  S.projects.states[shop] = { dev: true };
  assert.equal(cutoverOf({ folders: [shop] }), "project");
  assert.equal(cutoverOf({ folders: [shop], unreleased: true }), "project", "all of it");
  // Another folder whose project is in production keeps its compatibility.
  assert.equal(cutoverOf({ folders: [shop, "D:/work/api"] }), null);
  assert.equal(cutoverOf({ folders: [shop, "D:/work/api"], unreleased: true }), "feature");
});

// A launched conversation follows the mark of the one that launched it, and each project of its
// folders says its own word (`a_launched_conversation_follows_and_each_project_says_its_own`).
test("a launched conversation follows and each project says its own", () => {
  S.projects = { keys: {}, states: { "D:/w/api": { dev: true } } };
  const parent = { id: "p", folders: ["D:/w/shop"], unreleased: true };
  const child = { id: "k", folders: ["D:/w/shop", "D:/w/api"], launched_by: "p" };
  S.list.set("p", parent);
  S.list.set("k", child);
  assert.deepEqual(productionOf(child), {
    projects: [
      ["D:/w/shop", false],
      ["D:/w/api", true],
    ],
    cut: "feature",
    own: false,
    inherited: true,
  });
  assert.equal(productionOf(parent).inherited, false);
  S.list.delete("p");
  S.list.delete("k");
});

// The PC takes a project's state whole: what the phone sends keeps every field said of it.
test("a project's state goes whole, its icon, editor and development kept", () => {
  const lines = [];
  setLink({ send: (text) => lines.push(JSON.parse(text)) > 0 });
  welcome();
  setProject("D:/w/shop", { name: "Boutique", icon: "f1", editor: "zed", dev: true, pinned: null });
  assert.deepEqual(lines.at(-1).command.set_project, { key: "D:/w/shop", state: { name: "Boutique", icon: "f1", editor: "zed", dev: true } });
  stopRedrawForTests();
});

// A conversation's room, found as the PC finds it (`rooms::room_of`): one the user put it in
// wins, then its launcher's whatever its folder, then its project's; one taken out of its
// project's has none, and a room is in none.
test("a conversation finds its room as the PC does", async () => {
  const { createRequire } = await import("node:module");
  globalThis.A1paSections = createRequire(import.meta.url)("../sections.js");
  S.projects = { keys: { "D:/w/shop/copy": "D:/w/shop" }, states: {} };
  const shop = { id: "r1", room: { projects: ["D:/w/shop"], without: ["out"] } };
  const team = { id: "r2", room: { with: ["put"] } };
  const gone = { id: "r3", trashed: 5, room: { projects: ["D:/w/api"] } };
  for (const r of [shop, team, gone]) S.list.set(r.id, r);
  assert.equal(roomOf({ id: "a", folders: ["D:/w/shop/copy"] }), shop, "its project's, by its working copy");
  assert.equal(roomOf({ id: "put", folders: ["D:/w/shop"] }), team, "the one the user put it in");
  assert.equal(roomOf({ id: "out", folders: ["D:/w/shop"] }), null, "taken out of its project's");
  assert.equal(roomOf({ id: "b", folders: ["D:/w/api"] }), null, "a room in the trash is none");
  assert.equal(roomOf({ id: "c", folders: [] }), null);
  assert.equal(roomOf(shop), null, "a room is in none");
  const lead = { id: "lead", folders: ["D:/w/shop"] };
  const far = { id: "far", folders: ["D:/w/api"] };
  for (const m of [lead, far]) S.list.set(m.id, m);
  assert.equal(roomOf({ id: "kid", folders: ["D:/w/api"], launched_by: "lead" }), shop, "its launcher's, whatever its folder");
  assert.equal(roomOf({ id: "kid", folders: ["D:/w/shop"], launched_by: "far" }), null, "its launcher's is not made yet");
  const kid = { id: "kid", folders: ["D:/w/api"], launched_by: "lead" };
  S.list.set(kid.id, kid);
  assert.equal(roomOf({ id: "cut", folders: ["D:/w/api"], parent: { id: "kid", at: 2 } }), shop, "a branch has its parent's launcher");
  S.list.delete(kid.id);
  for (const r of [shop, team, gone, lead, far]) S.list.delete(r.id);
});

test("a sibling branch finishing unseen never hijacks the chosen branch in its family", async () => {
  const { createRequire } = await import("node:module");
  globalThis.A1paSections = createRequire(import.meta.url)("../sections.js");
  globalThis.document = globalThis.document || { addEventListener() {}, getElementById() { return null; }, querySelector() { return null; } };
  const { rememberBranch } = await import("../state.js");
  const { families, familyMember } = await import("../list.js");
  S.list.clear();
  S.threads.clear();
  S.unseen.clear();
  S.chosenBranches.clear();
  S.current = null;
  const parent = { id: "p", title: "Work", created: 1, updated: 200 };
  const branch = { id: "b", title: "Work", created: 2, updated: 100, parent: { id: "p", at: 1 } };
  const other = { id: "o", title: "Other", created: 3, updated: 50 };
  for (const m of [parent, branch, other]) S.list.set(m.id, m);

  // User works in branch `b`, then switches to `o`. Parent `p` finishes unseen with newer updated.
  S.current = "b";
  rememberBranch("b");
  S.current = "o";
  S.unseen.set("p", "finished");
  const fam = families([...S.list.values()]).find((f) => f.root === "p");
  assert.equal(fam.latest.id, "p", "parent has the newer updated timestamp");
  assert.equal(familyMember(fam), "b", "chosen branch stays selected despite sibling unseen mark");

  // If the chosen branch is trashed, selection falls back cleanly.
  S.list.set("b", { ...branch, trashed: 300 });
  const afterTrash = families([...S.list.values()]).find((f) => f.root === "p");
  assert.equal(familyMember(afterTrash), "p");

  S.list.clear();
  S.unseen.clear();
  S.chosenBranches.clear();
  S.current = null;
});
