// The card's steps as the page shows them, against the engine's own cases
// (`crates/engine/src/todos.rs`), one for one.
import { test } from "node:test";
import assert from "node:assert/strict";

globalThis.self = globalThis;
globalThis.A1PA_BOOT = {};
const { shown, words } = await import("../todos.js");

const list = (states) => states.map((state) => ({ text: "x", state }));
const [D, W, P] = ["done", "doing", "pending"];

test("a card shows its step at work and keeps a long list short", () => {
  const short = list([D, W, P]);
  assert.deepEqual(shown(short, false), [1, 2, 0]);
  assert.deepEqual(shown(short, true), [0, 3, 0]);
  assert.deepEqual(shown(list([D, D]), false), [0, 0, 0], "all done");
  assert.deepEqual(shown(list([D, D, D, W, P, P, P, P, P, P]), true), [2, 8, 2], "the last one done, then five");
  assert.deepEqual(shown(list([D, D, D, D, D, D, D, D, D, W]), true), [4, 10, 0], "the end in sight");
});

test("the step at work reads its words at work, the others their own", () => {
  assert.equal(words({ text: "Run the tests", state: W, doing: "Running the tests" }), "Running the tests");
  assert.equal(words({ text: "Run the tests", state: P, doing: "Running the tests" }), "Run the tests");
  assert.equal(words({ text: "Look", state: W }), "Look", "an agent that gives none");
});
