// A review's report as the page reads it, against the engine's own cases
// (`review::tests::a_reviews_findings_are_counted`), one for one.
import { test } from "node:test";
import assert from "node:assert/strict";

// What the page's modules read from a browser, at load.
globalThis.self = globalThis;
globalThis.location = { pathname: "/" };
globalThis.requestAnimationFrame = (f) => setTimeout(f, 0);
globalThis.document = { addEventListener() {}, getElementById() { return null; }, querySelector() { return null; } };
// The heads as `subchats::prompt` writes them (`web::boot_js`, `review_heads`).
const HEAD = "reviewed the work of your last turn (";
const END = "). Fix or contest each finding in this turn:\n\n";
globalThis.A1PA_BOOT = { subchat_heads: [], review_heads: [HEAD, END, "no findings", "1 finding", " findings", "findings below"] };

const { readReport } = await import("../track.js");

/** The report `subchats::prompt::reviewed` writes. */
const reviewed = (model, count, body) => `[Review: Fix] Chat c2 ${HEAD}${model}, ${count}${END}${body}`;

test("a review reads back with its model and its count", () => {
  for (const [count, findings] of [["no findings", 0], ["1 finding", 1], ["7 findings", 7], ["findings below", null]]) {
    const r = readReport("work", reviewed("gpt-oss:20b, local", count, "x"));
    assert.deepEqual(r, { said: "reviewed", title: "Review: Fix", id: "c2", model: "gpt-oss:20b, local", findings, body: "x" });
  }
  assert.equal(readReport("work", reviewed("Sonnet 5.5", "many findings", "x")), null);
});
