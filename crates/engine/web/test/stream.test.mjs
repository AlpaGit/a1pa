// The streaming rule as the page runs it, against the engine's own cases
// (`crates/engine/src/stream_tests.rs`), one for one.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { readyLen, TITLE_LEN } = require("../stream.js");

const PROSE = "Pour migrer sans coupure, on copie les données en continu vers la base neuve";
const ready = (text) => text.slice(0, readyLen(text));
const p = (rest) => `${PROSE} ${rest}`;
const eq = (text, want) => assert.equal(ready(text), want, JSON.stringify(text));

test("whole words of the line being written", () => {
  assert.ok(new TextEncoder().encode(PROSE).length > TITLE_LEN);
  eq(p("et voi"), p("et"));
  eq(`Bonjour.\n\n${PROSE} et la`, `Bonjour.\n\n${PROSE} et`);
  eq("- un deux tr", "- un deux");
  eq("* un deux tr", "* un deux");
  eq("1. un deux tr", "1. un deux");
  eq("Intro.\n- un", "Intro.\n");
  eq("Intro.\n12. un", "Intro.\n");
  eq("Intro.\n> Une cit", "Intro.\n> Une");
  eq("Bonjour, voi", "");
  eq("Bonjour.\n", "");
  eq("Bonjour.\nLa sui", "");
  eq("a\nb\n", "");
  eq("a\nb\n\n", "a\nb\n\n");
  eq(`a\n${PROSE} et`, `a\n${PROSE}`);
});

test("an open mark holds the words after it", () => {
  eq(p("un **mot gras et"), p("un"));
  eq(p("un **mot gras** et la"), p("un **mot gras** et"));
  eq(p("lance `cargo test --wor"), p("lance"));
  eq(p("lance `cargo test` puis re"), p("lance `cargo test` puis"));
  eq(p("voir [la doc](https://exa"), p("voir"));
  eq(p("voir [la doc](https://x.y) et en"), p("voir [la doc](https://x.y) et"));
  eq(p("un *peu et"), p("un"));
  eq(p("un _peu et"), p("un"));
  eq(p("la variable snake_case est la"), p("la variable snake_case est"));
  eq(p("le champ créé_par est la"), p("le champ créé_par est"));
  eq(p("le mot कि_x est la"), p("le mot कि_x est"));
  eq(p("si a < b alors c"), p("si a < b alors"));
  eq(p("un \\*vrai astérisque et"), p("un \\*vrai astérisque"));
  eq(`\`adapt.rs\` ${PROSE} et la`, `\`adapt.rs\` ${PROSE} et`);
  eq(`~~ancien~~ ${PROSE} et la`, `~~ancien~~ ${PROSE} et`);
  eq(`**Cause :** ${PROSE} et la`, `**Cause :** ${PROSE} et`);
  eq(`**Cause**: ${PROSE} et la`, `**Cause**: ${PROSE} et`);
});

test("a line that may turn into something else waits", () => {
  eq("Intro.\n## Plan de tra", "Intro.\n");
  eq("Intro.\n\n**Étapes à sui", "Intro.\n\n");
  eq(`Intro.\n\n**${PROSE}**: `, "Intro.\n\n");
  eq(`Intro.\n\n***${PROSE}*** `, "Intro.\n\n");
  eq("Intro.\n| a | b", "Intro.\n");
  eq("Intro.\n``` rust", "Intro.\n");
  eq("Intro.\n\n``", "Intro.\n\n");
  eq("Intro.\n- - -", "Intro.\n");
  eq("Intro.\n\n<details open", "Intro.\n\n");
});

test("a short line waits for the next one not to underline it", () => {
  eq("Intro.\n\nTitre\n", "Intro.\n\n");
  eq("Intro.\n\nTitre\n-", "Intro.\n\n");
  eq("Intro.\n\nTitre\n--- ", "Intro.\n\n");
  eq("Intro.\n\nTitre\n---\n", "Intro.\n\n");
  eq("Intro.\n\nTitre\n---\n\n", "Intro.\n\n");
  eq("Intro.\n\nTitre\n---\n\nContenu.\n\n", "Intro.\n\nTitre\n---\n\nContenu.\n\n");
  eq("Titre\n===\n\nContenu.\n\n", "Titre\n===\n\nContenu.\n\n");
  eq("Intro.\n\nTitre\n- un", "Intro.\n\nTitre\n");
  eq("Intro.\n\nTitre\n## Plan", "Intro.\n\nTitre\n");
  eq("Intro.\n\nTitre\n\n", "Intro.\n\nTitre\n\n");
  eq("Intro.\n\nTitre\nSuite", "Intro.\n\n");
  eq("Intro.\n\nTitre\n-x", "Intro.\n\n");
  eq("Intro.\n\nAb\nCd\n", "Intro.\n\n");
  eq("Intro.\n\nAb\nCd\n---\n", "Intro.\n\n");
  eq("Intro.\n\nAb\nCd\n\n", "Intro.\n\nAb\nCd\n\n");
  eq("_\n", "");
  eq("_\n==\n", "");
  eq("<\n--\r", "");
  eq("<\n--\r\n", "");
  eq("Intro.\n\n---\n", "Intro.\n\n---\n");
  eq("- un\ndeux\n---\n", "- un\ndeux\n---\n");
  eq("> un\ndeux\n---\n", "> un\ndeux\n---\n");
  eq(`${PROSE}\n`, `${PROSE}\n`);
});

test("a title waits for its content", () => {
  eq("Intro.\n## Plan\n", "Intro.\n");
  eq("Intro.\n## Plan\n\n", "Intro.\n");
  eq("Intro.\n## Plan\n\nD'abord", "Intro.\n");
  eq(`Intro.\n## Plan\n\n${PROSE} et`, `Intro.\n## Plan\n\n${PROSE}`);
  eq("Intro.\n## Plan\n\nD'abord.\n", "Intro.\n");
  eq("Intro.\n## Plan\n\nD'abord.\n\n", "Intro.\n## Plan\n\nD'abord.\n\n");
  eq("**Étapes :**\n", "");
  eq("**Étapes**:\n- un\n", "**Étapes**:\n- un\n");
  eq("**Un** et **deux**\n\n", "**Un** et **deux**\n\n");
  eq("#hashtag\n\n", "#hashtag\n\n");
});

test("a table waits for its separator", () => {
  eq("| a | b |\n", "");
  eq("| a | b |\n|---|---|\n", "| a | b |\n|---|---|\n");
  eq("| a | b |\n|---|---|\n| 1 | 2 |\n", "| a | b |\n|---|---|\n| 1 | 2 |\n");
});

test("code shows as written", () => {
  eq("```rust\nfn main() {\n", "```rust\nfn main() {\n");
  eq("```rust\nlet x = **y", "```rust\nlet x =");
  eq("```\n# not a title\n", "```\n# not a title\n");
  eq("```\nx\n```\n## Next\n", "```\nx\n```\n");
  eq("````\n```\n# x\n", "````\n```\n# x\n");
  eq("```\nx\n`` ", "```\nx\n");
  eq("```\nx\n---\n", "```\nx\n---\n");
});

test("a formula shows once closed", () => {
  eq(p("vaut $x^2 + y"), p("vaut"));
  eq(p("vaut $x^2$ et la"), p("vaut $x^2$ et"));
  eq(p("soit \\(a_i * b_j\\) et la"), p("soit \\(a_i * b_j\\) et"));
  const open = `${PROSE}.\n\n$$\nx = \\frac{1}{2}\n`;
  eq(open, `${PROSE}.\n\n`);
  eq(`${open}$$\n\n${PROSE} et la`, `${open}$$\n\n${PROSE} et`);
  eq(`${PROSE}.\n\n\\[\nx\n`, `${PROSE}.\n\n`);
  eq(`${PROSE} \`$$\` et la`, `${PROSE} \`$$\` et`);
  eq(p("pour $20 par mois et la"), p("pour $20 par mois et"));
  eq(`${PROSE} voir t\\[0\\] ici.\n\n${PROSE} et la`, `${PROSE} voir t\\[0\\] ici.\n\n${PROSE} et`);
  eq(p("soit \\[ E = mc^2 et la"), p("soit"));
});

test("it only grows", () => {
  const text =
    "Intro **gras** et `code` puis [lien](https://x.y) fin.\n## Plan\n\n" +
    "| a | b |\n|---|---|\n| 1 | 2 |\n```\nlet a = b * c;\n```\n" +
    `- un _deux_ trois\nFin snake_case < 3.\n\nTitre\n---\n\n${PROSE} et la suite.\n` +
    "Sous-titre\n===\nTexte.\n\nAb\nCd\n---\n\n_\n==\n\n<\r\n--\r\nfin\r\n\n" +
    `Soit $x_i * y$ et \\(a\\).\n\n$$\n\\frac{1}{2}\n$$\n\n${PROSE}.\n` +
    `${PROSE} puis \\[ E = mc^2 et la suite sans fin\n\n` +
    `**Cause :** ${PROSE} créé_par moi.\n\n***${PROSE}*** \nContenu.\n\n` +
    `\`adapt.rs\` ${PROSE} et ~~ancien~~ ${PROSE}.\n\nFin, $20 le mois.\n\n`;
  let last = 0;
  for (let end = 0; end <= text.length; end++) {
    const n = readyLen(text.slice(0, end));
    assert.ok(n >= last, `shrank at ${end}: ${JSON.stringify(text.slice(0, end))}`);
    last = n;
  }
  assert.equal(last, text.length);
});

// The pace of a reply in bursts, against the engine's own cases
// (`crates/engine/src/stream/pace_tests.rs`), one for one.
const { Pace, FRAME } = require("../stream.js");
const { readFileSync } = require("node:fs");

/** A reply of agy 1.5.17 as its chunks came: each line its time in ms, then its text. */
const AGY = readFileSync(new URL("../../src/stream/bursts_agy.jsonl", import.meta.url), "utf8")
  .split("\n")
  .filter((l) => l)
  .map((l) => JSON.parse(l));

/**
 * At each frame, its time and how much shows: one a frame after text arrives, then one a frame
 * while the pace asks for one.
 */
function frames(pace, chunks, paced) {
  let text = "";
  const seen = [];
  let next = 0;
  let frame = null;
  for (;;) {
    if (next < chunks.length && (frame === null || chunks[next][0] < frame)) {
      text += chunks[next][1];
      if (frame === null) frame = chunks[next][0] + FRAME;
      next++;
      continue;
    }
    if (frame === null) return seen;
    const at = frame;
    const ready = readyLen(text);
    const shown = paced ? pace.show(text, at) : ready;
    assert.ok(shown <= ready, "nothing shows before it can");
    assert.ok(!seen.length || seen[seen.length - 1][1] <= shown);
    seen.push([at, shown]);
    const after = paced ? pace.nextFrame(at) : null;
    frame = after === null ? null : at + after;
  }
}

/** The longest wait for more words between `from` and the last chunk. */
function longestStall(seen, from, lastChunk) {
  let stall = 0;
  let lastMore = null;
  let was = 0;
  for (const [at, shown] of seen.filter(([at]) => at <= lastChunk)) {
    if (shown > was && at >= from) {
      if (lastMore !== null) stall = Math.max(stall, at - lastMore);
      lastMore = at;
    }
    was = shown;
  }
  return lastMore === null ? stall : Math.max(stall, lastChunk - lastMore);
}

test("a reply in bursts shows without stopping mid-sentence", () => {
  const chunks = AGY;
  const last = chunks[chunks.length - 1][0];
  const text = chunks.map((c) => c[1]).join("");
  assert.ok(longestStall(frames(new Pace(), chunks, false), chunks[1][0], last) >= 250);
  const pace = new Pace();
  const seen = frames(pace, chunks, true);
  assert.ok(longestStall(seen, chunks[2][0], last) <= 3 * FRAME, JSON.stringify(seen));
  const [end, shown] = seen[seen.length - 1];
  assert.equal(shown, readyLen(text));
  assert.ok(end <= last + 400, String(end));
  const pieces = chunks.flatMap(([t, s]) => {
    const cut = Math.floor(s.length / 2);
    return [[t, s.slice(0, cut)], [t + 3, s.slice(cut)]];
  });
  const split = frames(new Pace(), pieces, true);
  assert.ok(longestStall(split, chunks[2][0], last) <= 3 * FRAME, JSON.stringify(split));
  const next = chunks.slice(1, 4).map(([t, s]) => [t - chunks[1][0], s]);
  const fresh = frames(new Pace(), next, true);
  pace.restart();
  const again = frames(pace, next, true);
  assert.ok(0 < again[0][1] && again[0][1] < fresh[0][1], JSON.stringify([again, fresh]));
});

test("a steady stream shows as it comes", () => {
  const text = "Une phrase écrite au fil de l'eau, mot après mot, sans jamais attendre. ".repeat(6);
  const words = text.match(/[^ ]* ?/g).filter((w) => w);
  for (const every of [20, 150]) {
    const chunks = words.map((w, k) => [every * k, w]);
    assert.deepEqual(frames(new Pace(), chunks, true), frames(new Pace(), chunks, false), `a word every ${every} ms`);
  }
});

test("a burst after a long silence waits no longer than the gap learned", () => {
  const prose = "Chaque étape du compilateur vérifie un peu plus que la précédente. ";
  const chunks = [[0, prose], [300, prose], [600, prose], [3600, prose]];
  const seen = frames(new Pace(), chunks, true);
  const all = readyLen(prose.repeat(4));
  const shownAt = seen.find(([, s]) => s === all)[0];
  assert.ok(shownAt <= 3600 + FRAME + (300 * 3) / 2 + FRAME, JSON.stringify(seen));
  assert.ok(seen.some(([at, s]) => at > 3600 && s < all), "the burst is revealed");
});

test("a late small burst never slows what came before", () => {
  const big =
    "Le vérificateur compare chaque type à celui qu'attend son contexte, puis il " +
    "mémorise la réponse pour ne jamais refaire deux fois le même travail ici. ";
  const chunks = [[0, big], [400, big], [800, big], [1000, "Fin. "]];
  const alone = frames(new Pace(), chunks.slice(0, 3), true);
  const withIt = frames(new Pace(), chunks, true);
  const ends = (seen, len) => seen.find(([, s]) => s >= len)[0];
  const three = readyLen(big.repeat(3));
  assert.ok(ends(withIt, three) <= ends(alone, three), JSON.stringify(withIt));
});
