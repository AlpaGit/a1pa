// The ready-made agents' lines as the page writes them, as the engine keeps them
// (`ready::Changed`, `Engine::set_ready_agent`): what equals an agent's own is none, a line that
// changes nothing goes, and what a newer version wrote stays.
import { test } from "node:test";
import assert from "node:assert/strict";

// What the page's modules read from a browser, at load.
globalThis.self = globalThis;
globalThis.location = { pathname: "/" };
globalThis.requestAnimationFrame = (f) => setTimeout(f, 0);
globalThis.document = { addEventListener() {}, getElementById() { return null; }, querySelector() { return null; } };
// The agents' own values, as the engine gives them (`ready::for_page`).
globalThis.A1PA_BOOT = {
  // No words: a line reads as its text's name.
  texts: {},
  ready: [
    { name: "explorer", rule: "light", effort: "low", mode: "plan" },
    { name: "planner", rule: "best", effort: "high", mode: "plan" },
    { name: "reviewer", rule: "other", effort: "high", mode: "plan" },
    { name: "worker", rule: "own", effort: null, mode: null },
  ],
};

const { AGENTS, changedOf, changeOf, changes, levelsFor, nowWords, putIn } = await import("../ready.js");
const { S } = await import("../state.js");
const { setModels } = await import("../ui.js");
const agent = (name) => AGENTS.find((a) => a.name === name);

test("what equals an agent's own is written as none, and a line that changes nothing goes", () => {
  const explorer = agent("explorer");
  // Its own effort and mode, chosen: nothing to write.
  assert.deepEqual(changeOf(explorer, null, { effort: "low", mode: "plan" }), { name: "explorer" });
  const set = changeOf(explorer, null, { model: { connector: "openai", model: "gpt-6.1-sol" }, effort: "high", mode: "supervised", when: "  For long searches ", hidden: true });
  assert.deepEqual(set, { name: "explorer", connector: "openai", model: "gpt-6.1-sol", effort: "high", mode: "supervised", when: "For long searches", hidden: true });
  // Automatic again, an empty note, offered again.
  const less = changeOf(explorer, set, { model: null, when: " ", hidden: false });
  assert.deepEqual(less, { name: "explorer", effort: "high", mode: "supervised" });
  // The conversation's mode (full, which runs as the conversation's) is the Worker's own.
  assert.deepEqual(changeOf(agent("worker"), null, { mode: "full" }), { name: "worker" });
  assert.deepEqual(changeOf(agent("worker"), null, { mode: "plan" }), { name: "worker", mode: "plan" });
  assert.deepEqual(changeOf(explorer, null, { mode: "full" }), { name: "explorer", mode: "full" });
  // In its place in the list, gone once it holds its name only.
  const list = [{ name: "planner", hidden: true }, less, { name: "worker", mode: "plan" }];
  assert.deepEqual(putIn(list, set).map((c) => c.name), ["planner", "explorer", "worker"]);
  assert.deepEqual(putIn(list, { name: "explorer" }).map((c) => c.name), ["planner", "worker"]);
  assert.deepEqual(putIn(undefined, { name: "explorer" }), []);
});

test("back to its defaults, an agent keeps what a newer version wrote in its line", () => {
  const was = { name: "planner", connector: "c", model: "m", hidden: true, mode: "newer", later: 1 };
  assert.equal(changes(was), true);
  const back = changeOf(agent("planner"), was, {}, true);
  assert.deepEqual(back, { name: "planner", mode: "newer", later: 1 });
  assert.equal(changes(back), false);
  // A mode chosen here takes the place of the newer one's.
  assert.deepEqual(changeOf(agent("planner"), back, { mode: "edits" }), { name: "planner", mode: "edits", later: 1 });
});

test("an agent's line is found by its name whatever its case, as the engine reads it", () => {
  S.config = { agent: [{ name: " Explorer", hidden: true }] };
  assert.deepEqual(changedOf(agent("explorer")), { name: " Explorer", hidden: true });
  assert.equal(changedOf(agent("planner")), null);
  // Changed here, it takes that line's place.
  const set = changeOf(agent("explorer"), changedOf(agent("explorer")), { hidden: false, when: "Fast" });
  assert.deepEqual(putIn(S.config.agent, set), [{ name: "explorer", when: "Fast" }]);
});

test("what an agent takes is what the PC found, and its efforts are that model's", () => {
  S.config = {};
  S.connectors = [{ config: { id: "claude", name: "Perso" } }];
  const levels = [{ id: "low", label: "bas" }, { id: "high", label: "haut" }];
  setModels({ claude: [{ id: "claude-opus-5-5", label: "Opus 5.5", efforts: levels }, { id: "claude-haiku-5-5", label: "Haiku 5.5" }] });
  const explorer = agent("explorer");
  const haiku = { connector: "claude", model: "claude-haiku-5-5" };
  const opus = { connector: "claude", model: "claude-opus-5-5" };
  // Before the PC answers: Automatic alone, every level a model takes.
  assert.equal(nowWords(explorer, null, undefined), "ready.automatic");
  assert.deepEqual(levelsFor(null, undefined).map((l) => l.id), ["low", "high"]);
  // Then the model its rule finds, and its levels: none for Haiku.
  assert.equal(nowWords(explorer, null, haiku), "ready.automatic_now");
  assert.deepEqual(levelsFor(null, haiku), []);
  assert.equal(nowWords(explorer, null, null), "ready.none_can");
  // A model fixed that runs says its name; one that cannot, the rule's model in its place.
  const fixed = { name: "explorer", connector: "claude", model: "claude-opus-5-5" };
  assert.equal(nowWords(explorer, fixed, opus), "Opus 5.5");
  assert.equal(nowWords(explorer, fixed, haiku), "ready.automatic_now");
  assert.equal(nowWords(explorer, { ...fixed, hidden: true }, opus), "ready.hidden");
});
