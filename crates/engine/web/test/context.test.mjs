// Where the context goes, as the phone keeps and says it (`context.js`): the last call of each
// kind, and the turn's line under the model's panel, the engine's words (`context::said`).
import { test } from "node:test";
import assert from "node:assert/strict";

globalThis.self = globalThis;
globalThis.location = { pathname: "/" };
globalThis.requestAnimationFrame = (f) => setTimeout(f, 0);
// The sheets listen to the page at load; nothing here shows one.
globalThis.document = { addEventListener() {} };
globalThis.A1PA_BOOT = {
  build: "",
  texts: {
    fr: {},
    en: {
      "context.line": "Context: {used} of {window}, memory {memory}, messages {messages}",
      "context.line_no_window": "Context: {used}, memory {memory}, messages {messages}",
    },
  },
};

const { S, line } = await import("../state.js");
const { contextLine } = await import("../context.js");

const spread = (call, memory) => ({
  call,
  shares: [
    { part: "system", bytes: 3300, tokens: 1000 },
    { part: "memory", bytes: memory * 3, tokens: memory },
    { part: "messages", bytes: 60, tokens: 20 },
  ],
  levels: [],
  skills: [],
  instructions: [],
  window: 200000,
  counted: null,
  average: [],
  rate: { centi: 330, learned: false },
});

const told = (s) => line(JSON.stringify({ Event: { Context: { id: "c", spread: s } } }));

test("the last call of each kind is kept, and the turn's says the line", () => {
  assert.equal(contextLine("c"), null, "nothing told yet");
  told(spread("compaction", 9000));
  assert.equal(contextLine("c"), null, "a compaction is no turn");
  told(spread("turn", 41000));
  told(spread("turn", 42000));
  assert.equal(S.threads.get("c").spreads.length, 2);
  assert.equal(contextLine("c"), "Context: 43.0 k of 200.0 k, memory 42.0 k, messages 20");
});
