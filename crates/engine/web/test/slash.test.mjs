// The `/` commands as the page reads them, against the engine's own cases
// (`crates/engine/src/slash/tests.rs`), one for one.
import { test } from "node:test";
import assert from "node:assert/strict";

const { cliOf, completed, expand, offered, pickFor, runs, typed } = await import("../slash.js");

const REG = [
  { cmd: "Model", fr: "modele", en: "model", about: "cmd_model", words: true },
  { cmd: "Mode", fr: "mode", en: "mode", about: "cmd_mode", words: true },
  { cmd: "Settle", fr: "ranger", en: "settle", about: "cmd_settle", words: false },
  { cmd: "Settings", fr: "reglages", en: "settings", about: "cmd_settings", words: true },
  { cmd: "Stop", fr: "stop", en: "stop", about: "cmd_stop", words: false },
];
const TEMPLATES = [{ name: "revue", about: "x", model: null, body: "Review $1 then $ARGUMENTS" }];
const CLI = {
  name: "Claude Code",
  smart: false,
  commands: [
    // As Claude Code 2.1.319 announces it: `review` is another name of `code-review`.
    { name: "code-review", description: "Review the current diff, or a PR number/branch/path target", aliases: ["review"] },
    { name: "compact", description: "Clear the history but keep a summary" },
  ],
};
const about = (name) => name;

test("a line typed runs a command, a template, or goes as typed", () => {
  assert.deepEqual(typed("/modèle gpt", REG, TEMPLATES), { run: { cmd: "Model", words: "gpt" } });
  assert.deepEqual(typed("/MODEL", REG, TEMPLATES), { run: { cmd: "Model", words: "" } });
  assert.deepEqual(typed("/revue a b", REG, TEMPLATES), { template: { text: "Review a then a b", model: null } });
  assert.deepEqual(typed("//model is a word", REG, TEMPLATES), { send: "/model is a word" });
  assert.deepEqual(typed("/usr/bin is mine", REG, TEMPLATES), { send: "/usr/bin is mine" });
  assert.deepEqual(typed("/review 12", REG, TEMPLATES), { send: "/review 12" });
  assert.deepEqual(typed("/stop doing that", REG, TEMPLATES), { send: "/stop doing that" });
  assert.deepEqual(typed("/model a\nb", REG, TEMPLATES), { send: "/model a\nb" });
  assert.equal(expand("cost $5, $HOME, $2", "a b"), "cost , $HOME, b");
});

test("the list filters while the word is typed", () => {
  const names = (field, lang = "en", cli = CLI) => offered(field, REG, lang, about, TEMPLATES, cli)?.map((o) => o.name) ?? null;
  assert.deepEqual(names("/mod"), ["model", "mode"]);
  assert.deepEqual(names("/mod", "fr"), ["modele", "mode"]);
  assert.deepEqual(names("/modèle"), ["modele"]);
  assert.deepEqual(names("/mode"), ["mode", "model"], "a name typed whole first");
  assert.deepEqual(names("/sett"), ["settle", "settings"]);
  assert.deepEqual(names("/rev"), ["revue", "review"]);
  assert.equal(names("/").length, REG.length + 3);
  assert.equal(names("/model gpt"), null);
  assert.equal(names("//mod"), null);
  assert.equal(names("mod"), null);
  const smart = { ...CLI, smart: true };
  assert.deepEqual(names("/comp", "en", smart), []);
  const list = offered("/review", REG, "en", about, TEMPLATES, CLI);
  assert.deepEqual([list[0].kind, list[0].cli], ["cli", "Claude Code"]);
  assert.equal(completed(list[0]), "/review ");
  assert.equal(completed(offered("/sto", REG, "en", about, [], CLI)[0]), "/stop");
  assert.ok(runs(CLI, "/compact") && runs(CLI, "/review 12") && !runs(smart, "/compact"));
  assert.ok(!runs(CLI, "/nothing") && !runs(CLI, "//review") && !runs(CLI, "review"));
  assert.ok(runs(CLI, "/code-review"), "by its name as by its other one");
  assert.deepEqual(names("/code"), ["code-review"]);
});

test("the CLI's commands follow the conversation's folders", () => {
  const view = {
    commands: [{ name: "context" }],
    in_folders: [{ folders: ["project"], commands: [{ name: "context" }, { name: "pineapple" }] }],
  };
  const of = (folders, smart) => cliOf(view, smart, folders, "Claude Code").commands.map((c) => c.name).join(" ");
  assert.equal(of(["project"], false), "context pineapple");
  assert.equal(of(["elsewhere"], false), "context");
  assert.equal(of([], false), "context", "a chat: what it announces at rest");
  assert.equal(of(["project"], true), "", "Smart-Compact on");
});

test("a template's model is picked where it is offered", () => {
  const models = (c) => ({ claude: ["opus", "sonnet"], openai: ["gpt-6"] })[c] || [];
  const current = { connector: "claude", model: "opus", effort: "high", speed: null };
  assert.equal(pickFor("OPUS", current, ["claude", "openai"], models), current);
  assert.deepEqual(pickFor("sonnet", current, ["claude", "openai"], models), { connector: "claude", model: "sonnet", effort: null, speed: null });
  assert.equal(pickFor("gpt-6", current, ["claude", "openai"], models).connector, "openai");
  assert.equal(pickFor("nothing", current, ["claude", "openai"], models), null);
});
