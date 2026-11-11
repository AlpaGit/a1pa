// The phone's calls to the engine, as the window's and the terminal's: one sent again to the
// next engine (its host went before answering) says when it first went (`wire::Call::again`).
import { test } from "node:test";
import assert from "node:assert/strict";

// What the page's modules read from a browser, at load.
globalThis.self = globalThis;
globalThis.location = { pathname: "/" };
globalThis.requestAnimationFrame = (f) => setTimeout(f, 0);

const { call, line, linkState, setLink } = await import("../state.js");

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
  linkState("connecting");
  run(5);
  const same = lines.filter((l) => l.n === went);
  assert.equal(same.length, 2);
  assert.equal("again" in same[1], false, "the same run: as it was");
  assert.equal(lines.filter((l) => l.n === stop).length, 2, "a stop lost on the way still stops");
  linkState("connecting");
  run(6);
  const other = lines.filter((l) => l.n === went).at(-1);
  assert.ok("again" in other, "another run: as sent again");
  assert.equal(lines.filter((l) => l.n === stop).length, 2, "a stop belongs to its moment");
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
