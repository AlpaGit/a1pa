// `@` as the page reads it, against the engine's own cases (`crates/engine/src/plus/tests.rs`),
// one for one.
import { test } from "node:test";
import assert from "node:assert/strict";

const { answers, at, named, offered, others, pathOf, spelled, written } = await import("../mention.js");

const titled = (id, title, updated, trashed) => ({ id, title, updated, trashed: trashed ? 5 : undefined });
const nameOf = (title) => `${title.trim()}, short excerpt.md`;

test("the other conversations are found by their words, newest first", () => {
  const list = [
    titled("a", "Plan de migration", 10, false),
    titled("b", "Migration de la base", 30, false),
    titled("c", "Écrire le plan", 20, false),
    titled("d", "Plan perdu", 40, true),
    titled("e", "", 50, false),
    titled("here", "Plan d'ici", 60, false),
  ];
  const ids = (found) => found.map((m) => m.id);
  assert.deepEqual(ids(others(list, "here", "", 9)), ["b", "c", "a"]);
  assert.deepEqual(ids(others(list, "here", "PLAN", 9)), ["c", "a"]);
  assert.deepEqual(ids(others(list, "here", "ecrire plan", 9)), ["c"]);
  assert.deepEqual(ids(others(list, null, "plan", 1)), ["here"]);
});

test("an @ offers conversations until one is named whole", () => {
  const list = [
    titled("a", "Plan de migration", 10, false),
    titled("b", "Plan", 30, false),
    titled("c", "Recettes", 20, false),
    titled("d", "Cœur du système", 5, false),
    titled("e", "   ", 40, false),
  ];
  const offer = (text, caret, joined) => {
    const o = offered(list.values(), null, text, caret, joined, nameOf);
    return o ? [o.found.map((m) => m.id).join(" "), o.replaced] : null;
  };
  const ids = (text, joined) => {
    const o = offer(text, text.length, joined);
    return o ? o[0] : null;
  };
  assert.equal(ids("Vois @", []), "b c a d");
  assert.equal(ids("@plan", []), "b a");
  assert.equal(ids("@coeur", []), "d", "a ligature spelled out");
  assert.equal(ids("@plan de", []), "a", "a longer title typed");
  assert.equal(ids("@Plan ", []), "b a", "a longer title may follow");
  const plan = ["Plan, short excerpt.md"];
  assert.equal(ids("@Plan ", plan), null);
  assert.equal(ids("@Plan", plan), null);
  assert.equal(ids("@Plan de", plan), null, "words written after it");
  assert.equal(ids("@Recettes ", []), null, "named whole, no longer title");
  assert.equal(ids("@Plan de migration ensuite", []), null, "words no title holds");
  assert.equal(ids("mail a@plan", []), null, "an address");
  assert.equal(ids("@ plan", []), null, "a space after it");
  assert.equal(ids("@plan\nla suite", []), null, "another line");
  assert.deepEqual(offer("@Plan et", 4, [])[1], { start: 0, end: 5 });
  assert.deepEqual(offer("@Plan de migration et", 4, [])[1], { start: 0, end: 18 });
  assert.deepEqual(at("voir @pl et", 8), { start: 5, end: 8, query: "pl" }, "read up to the caret");
  assert.equal(written("Plan ", ""), "@Plan ");
  assert.equal(written("Plan", " et"), "@Plan", "the field's own space kept");
});

test("a range after a path names its lines; anything else stays part of the path", () => {
  assert.deepEqual(named("src/main.rs#20-45").lines, [20, 45]);
  assert.deepEqual(named("src/main.rs#7"), { path: "src/main.rs", lines: [7, 7] });
  assert.deepEqual(named("a.rs#9-3").lines, [3, 9], "the other way round");
  for (const odd of ["notes#todo", "a.rs#0", "a.rs#"]) {
    assert.deepEqual(named(odd), { path: odd, lines: null }, odd);
  }
  assert.equal(spelled("src/main.rs", [7, 7]), "src/main.rs#7");
  assert.equal(spelled("src/main.rs", [20, 45]), "src/main.rs#20-45");
  assert.equal(spelled("src/main.rs", null), "src/main.rs");
  assert.ok(answers("sy", "sync#2"), "the start of what is typed");
  assert.ok(answers("sy", "sy#2-"), "a range being typed");
  assert.equal(pathOf("sy#"), "sy");
  assert.equal(pathOf("notes#todo"), "notes#todo");
  assert.ok(!answers("sync", "sy"), "longer than what is typed");
  assert.ok(!answers("sync.rs", "sync.rs "), "a mention made");
});
