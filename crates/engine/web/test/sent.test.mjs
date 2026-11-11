// The files that end a sent message, as the page reads them, against the engine's own cases
// (`crates/engine/src/sent_files/tests.rs` and `attach/tests.rs`), one for one.
import { test } from "node:test";
import assert from "node:assert/strict";

const { sentFiles } = await import("../sent.js");

test("only the files that end a message are files", () => {
  for (const typed of [
    "plain words",
    "main.rs:\n```rust\nfn main() {}\n```",
    "Error:\n```\ntrace\n```\n\nwhat does it mean?",
    "I get this error:\n```\npanic\n```",
    "Voici le log :\n```\nline\n```",
    "Error:\n```\npanic\n```",
    "v1.2 release notes:\n```\nnotes\n```",
    "notes:\n```\nnever closed",
    "[a link] and words",
    "[file x.pdf, 12 B, kept at somewhere]",
    "[file x.pdf, twelve, kept at files/0123456789abcdef0123456789abcdef.pdf]",
    "words\nname:\n```\nnot after a blank line\n```",
  ]) {
    assert.equal(sentFiles(typed), null, typed);
  }
  const shown = sentFiles("see\n\n\nlog.txt:\n````\na ``` b\n````");
  assert.equal(shown.words, "see");
  assert.deepEqual(shown.files, [{ name: "log.txt", kind: "text", words: "a ``` b", end: 32 }]);
  for (const name of ["My notes.txt", ".env", "src/main.rs:12-18", "lib.rs:3", "C:\\w\\a.rs"]) {
    assert.notEqual(sentFiles(`${name}:\n\`\`\`\nx\n\`\`\``), null, name);
  }
});

test("a sent message reads back as its words and its files", () => {
  const hex = "0123456789abcdef0123456789abcdef";
  const text = [
    "look\n",
    "notes.md:\n````\na ``` fence\n\nline, two\n````",
    "src/main.rs:12-18:\n```\nfn main() {}\n```",
    "empty.txt:\n```\n\n```",
    `[file report, final.pdf, 12 B, kept at files/${hex}.pdf]`,
    "[gone.txt could not be read]",
  ].join("\n\n");
  const shown = sentFiles(text);
  assert.equal(shown.words, "look");
  assert.deepEqual(
    shown.files.map((f) => [f.name, f.kind, f.words ?? f.size ?? ""]),
    [
      ["notes.md", "text", "a ``` fence\n\nline, two"],
      ["src/main.rs:12-18", "text", "fn main() {}"],
      ["empty.txt", "text", ""],
      ["report, final.pdf", "kept", "12 B"],
      ["gone.txt", "lost", ""],
    ],
  );
  assert.equal(sentFiles("a.txt:\n```\nhi\n```").words, "");
});

test("a marked fence is a file whatever its name", () => {
  for (const name of ["Makefile", "LICENSE", "Error", "Voici le log "]) {
    const shown = sentFiles(`see\n\n${name}:\n\`\`\`file\nall:\n\`\`\``);
    assert.equal(shown.words, "see", name);
    assert.deepEqual(
      shown.files.map((f) => [f.name, f.kind, f.words]),
      [[name, "text", "all:"]],
    );
  }
  assert.equal(sentFiles("Makefile:\n```files\nall:\n```"), null);
  assert.equal(sentFiles("Makefile:\n```\nall:\n```"), null);
});
