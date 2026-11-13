// A script's run as the page says it, against the engine's words (`scripts::said::state`) and
// the shape `Run` and `Unoffered` take on the wire, one for one.
import { test } from "node:test";
import assert from "node:assert/strict";

// What the page's modules read from a browser, at load.
globalThis.self = globalThis;
globalThis.location = { pathname: "/" };
globalThis.requestAnimationFrame = (f) => setTimeout(f, 0);
globalThis.document = { addEventListener() {}, getElementById() { return null; }, querySelector() { return null; } };
// Each text says its own name and its holes, so the test reads which one was picked.
const names = ["running", "starting", "healthy", "unhealthy", "no_answer", "done", "failed_code", "ended", "stopped", "did_not_start", "no_folder", "held", "unreadable", "no_script", "not_now"];
const en = Object.fromEntries(names.map((n) => [`scripts.${n}`, `${n} {port}{code}{why}{name}`]));
globalThis.A1PA_BOOT = { texts: { en, fr: en } };

const { failed, running, stateWords, unofferedWords } = await import("../scripts.js");

const run = (state, service = false, port = null) => ({ root: "/w", name: "x", service, state, port, started: 0 });

test("each state a run takes on the wire says its words", () => {
  const cases = [
    [run("Running"), "running", false, true],
    [run("Running", true, 41234), "starting", false, true],
    [run("Healthy", true, 41234), "healthy 41234", false, true],
    [run("Unhealthy", true, 41234), "unhealthy 41234", true, true],
    [run("NoAnswer", true, 41234), "no_answer 41234", false, true],
    [run({ Exited: 0 }), "done", false, false],
    [run({ Exited: 1 }), "failed_code 1", true, false],
    [run({ Exited: null }), "ended", false, false],
    [run("Stopped"), "stopped", false, false],
    [run({ Failed: "not found" }), "did_not_start not found", true, false],
  ];
  for (const [r, words, bad, at] of cases) {
    assert.equal(stateWords(r).replace(/\{\w+\}/g, "").trim(), words, JSON.stringify(r.state));
    assert.equal(failed(r), bad, JSON.stringify(r.state));
    assert.equal(running(r), at, JSON.stringify(r.state));
  }
});

test("why none is offered, as the engine writes it", () => {
  const said = (u) => unofferedWords(u).replace(/\{\w+\}/g, "").trim();
  assert.equal(said("NoFolder"), "no_folder");
  assert.equal(said("Held"), "held");
  assert.equal(said({ Unreadable: "expected `=`" }), "unreadable expected `=`");
  assert.equal(said({ NoScript: "lint" }), "no_script lint");
  assert.equal(said("NotNow"), "not_now");
});
