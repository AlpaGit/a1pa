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
globalThis.A1PA_BOOT = {
  subchat_heads: [],
  review_heads: [HEAD, END, "no findings", "1 finding", " findings", "findings below"],
  // As `bang::prompt` writes them (`shell_heads`).
  shell_heads: [
    "[Shell] The user ran a command in ", "; ", "it exited with code ", "it ended without an exit code.",
    "the user stopped it.", "it did not start: ", "Its output:\n", "It wrote nothing.",
    "The whole output is ", "kept at", "The output is ", ", its first and last 32 MB; ",
    " bytes in the middle are left out.",
  ],
};

// The subagents' words, each saying its own name and its holes (`track::agents`).
globalThis.A1PA_BOOT.texts = {
  en: Object.fromEntries(
    ["agents_working_one", "agents_working_many", "agents_rest_one", "agents_rest_many"].map((n) => [n, n.endsWith("_one") ? n : `${n} {n}`]),
  ),
};
globalThis.A1PA_BOOT.texts.en.agents_title = "agents_title {cli}";
globalThis.A1PA_BOOT.texts.en.agents_title_mixed = "agents_title_mixed";
globalThis.A1PA_BOOT.texts.fr = globalThis.A1PA_BOOT.texts.en;

const { readReport, shellOf, agentsShown, agentsLine, agentsHeading } = await import("../track.js");
const { S, thread } = await import("../state.js");

/** The report `subchats::prompt::reviewed` writes. */
const reviewed = (model, count, body) => `[Review: Fix] Chat c2 ${HEAD}${model}, ${count}${END}${body}`;

test("a review reads back with its model and its count", () => {
  for (const [count, findings] of [["no findings", 0], ["1 finding", 1], ["7 findings", 7], ["findings below", null]]) {
    const r = readReport("work", reviewed("gpt-oss:20b, local", count, "x"));
    assert.deepEqual(r, { said: "reviewed", title: "Review: Fix", id: "c2", model: "gpt-oss:20b, local", findings, body: "x" });
  }
  assert.equal(readReport("work", reviewed("Sonnet 5.5", "many findings", "x")), null);
});

test("a command the user ran reads back as the engine reads it (`bang::tests`)", () => {
  const ran = "[Shell] The user ran a command in /work/shop; old; it exited with code 1.\n````sh\nnpm test\n````\nIts output:\n````\n1 failed\n```\nfence inside\n````";
  assert.deepEqual(shellOf(ran), {
    dir: "/work/shop; old",
    ended: { code: 1 },
    command: "npm test",
    output: "````\n1 failed\n```\nfence inside\n````",
    kept: null,
    leftOut: 0,
  });
  // An output its message cut, kept whole: its path read apart, its block as it is.
  const cut = "[Shell] The user ran a command in /w; it exited with code 0.\n```sh\nmake\n```\nIts output:\n```\nhead\n```\nThe whole output is kept at files/ab.txt.";
  assert.deepEqual(shellOf(cut), { dir: "/w", ended: { code: 0 }, command: "make", output: "```\nhead\n```", kept: "files/ab.txt", leftOut: 0 });
  // Past the kept file's ceiling: its path and the bytes left out of its middle.
  const part = cut.replace("The whole output is kept at files/ab.txt.", "The output is kept at files/ab.txt, its first and last 32 MB; 1234 bytes in the middle are left out.");
  assert.deepEqual(shellOf(part), { dir: "/w", ended: { code: 0 }, command: "make", output: "```\nhead\n```", kept: "files/ab.txt", leftOut: 1234 });
  // A count the engine never writes (another form, or 0): the line stays the output's.
  for (const odd of ["1e3", "0", " 12"]) {
    assert.equal(shellOf(part.replace("1234", odd)).kept, null, odd);
  }
  const stopped = "[Shell] The user ran a command in /w; the user stopped it.\n```sh\ncd web\nnpm run dev\n```\nIt wrote nothing.";
  assert.deepEqual(readReport("work", stopped), { said: "shell", title: "cd web", id: "", body: "", ended: { stopped: true } });
  const unstarted = "[Shell] The user ran a command in /w; it did not start: Access is denied.\n```sh\nx\n```\nIt wrote nothing.";
  assert.deepEqual(shellOf(unstarted).ended, { unstarted: "Access is denied" });
  assert.equal(shellOf("[Shell] The user ran a command in /w; it exited with code x.\n```sh\nx\n```\nIt wrote nothing."), null);
});

// The subagents a track shows, its line and its title, against the engine's own cases
// (`track::agents::tests::a_track_shows_the_subagents_of_the_latest_turn`): the rows and the
// line one for one; each row's words are drawn by the page, seen on its screenshots.
test("a track shows the subagents of the latest turn", () => {
  const agent = (call, started, ended, background) => ({ call, what: "Find the parser", kind: "Explore", started, ended, ok: ended !== null, background, cli: "Codex" });
  const th = thread("c-agents");
  th.agents = [agent("old", 10, 20, false), agent("done", 110, 120, false), agent("bg", 105, null, true)];
  assert.deepEqual(agentsShown("c-agents").map((a) => a.call), ["bg"]);
  th.roots.set(0, { i: 0, kind: "user", text: "go", date: 100 });
  const rows = agentsShown("c-agents");
  assert.deepEqual(rows.map((a) => a.call), ["bg", "done"]);
  assert.equal(agentsLine("", rows), "agents_working_one");
  assert.equal(agentsLine("2 working", rows), "2 working, agents_working_one");
  assert.equal(agentsLine("", rows.slice(1)), "agents_rest_one");
  assert.equal(agentsLine("1 waits", rows.slice(1)), "1 waits");
  assert.equal(agentsLine("", []), "");
  // Their CLI's name over them; a plain word over those of two CLIs.
  assert.equal(agentsHeading(rows), "agents_title Codex");
  assert.equal(agentsHeading([rows[0], { ...agent("c", 130, null, false), cli: "Claude Code" }]), "agents_title_mixed");
  S.threads.delete("c-agents");
});
