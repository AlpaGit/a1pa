// A conversation's working copy as the page reads it, against the engine's own cases
// (`crates/engine/src/copies/tests.rs`, `plus/tests.rs`), one for one.
import { test } from "node:test";
import assert from "node:assert/strict";

globalThis.self = globalThis;
globalThis.A1PA_BOOT = {
  build: "t",
  texts: {
    en: {
      "copies.step_exit": "{line}: exit {code}",
      "copies.step_said": "{step} ({said})",
      "copies.step_unreadable": "{line} could not be read ({why})",
      "copies.steps_apart": "; ",
      "copies.setup_failed": "The copy's setup did not do everything: {steps}",
      "copies.made": "In a copy, on {branch}",
    },
    fr: {},
  },
};

const { fromWords, inCopy, madeLine, offered, outside, step } = await import("../copies.js");

test("the copy command's words name what to copy", () => {
  assert.equal(fromWords("  "), "New");
  assert.deepEqual(fromWords("#12"), { Pr: 12 });
  assert.deepEqual(fromWords("12"), { Branch: "12" });
  assert.deepEqual(fromWords("feature/x"), { Branch: "feature/x" });
  assert.equal(fromWords("two words"), null);
});

test("a failed step says why and what it wrote", () => {
  const exit = { line: "npm install", why: { Exit: 1 }, said: "npm ERR! missing script" };
  assert.equal(step(exit), "npm install: exit 1 (npm ERR! missing script)");
  const unreadable = { line: ".a1pa/worktree.toml", why: { Unreadable: "invalid type" } };
  assert.equal(step(unreadable), ".a1pa/worktree.toml could not be read (invalid type)");
  assert.equal(
    madeLine({ copy: { branch: "a1pa/x" }, failed: [exit, unreadable] }),
    "The copy's setup did not do everything: npm install: exit 1 (npm ERR! missing script); .a1pa/worktree.toml could not be read (invalid type)",
  );
  assert.equal(madeLine({ copy: { branch: "a1pa/x" }, failed: [] }), "In a copy, on a1pa/x");
});

test("a copy's folders are listed as its repository's", () => {
  const copy = { repo: "D:\\work\\shop", path: "C:\\data\\copies\\shop-1\\calm-heron" };
  const m = { folders: [copy.path, copy.path + "\\web", "D:\\work\\lib"], copy };
  assert.deepEqual(outside(m), ["D:\\work\\shop", "D:\\work\\shop\\web", "D:\\work\\lib"]);
  assert.deepEqual(outside({ folders: ["D:\\a"] }), ["D:\\a"]);
  // Set to work elsewhere by hand: the record says nothing more, a copy is offered again.
  const moved = { ...m, folders: ["D:\\work\\lib"] };
  assert.equal(inCopy(moved), null);
  assert.deepEqual(outside(moved), ["D:\\work\\lib"]);
  assert.equal(offered(moved, 0, null), true);
});
