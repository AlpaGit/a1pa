// The link as the page runs it: lines cut from a byte stream whatever the records' boundaries,
// and the handshake driven over a socket to an in-process PC (crypto.js's own PC side).
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const C = require("../crypto.js");
const { Link, Lines } = require("../link.js");

const utf8 = (s) => new TextEncoder().encode(s);

test("lines are cut on newlines, wherever the pieces end", () => {
  const lines = new Lines();
  assert.deepEqual(lines.push(utf8('{"a":1}\n{"b"')), ['{"a":1}']);
  assert.deepEqual(lines.push(utf8(":2}")), []);
  assert.deepEqual(lines.push(utf8("\n\n\"Beat\"\r\n")), ['{"b":2}', '"Beat"']);
  // A character cut in two by a record's end.
  const e = utf8("é\n");
  assert.deepEqual(lines.push(e.subarray(0, 1)), []);
  assert.deepEqual(lines.push(e.subarray(1)), ["é"]);
  // A long line over many pieces.
  const long = "x".repeat(200000);
  const bytes = utf8(long + "\n");
  let got = [];
  for (let i = 0; i < bytes.length; i += 65536) got = got.concat(lines.push(bytes.subarray(i, i + 65536)));
  assert.deepEqual(got, [long]);
});

/** A PC behind a fake socket: it admits `known` phones, and says what it got. */
function fakePc({ accept = true, onLine }) {
  const pcSecret = new Uint8Array(32).fill(7);
  const pc = { sockets: [], pcPublic: new C.PcHandshake({ pcSecret }).SPc };
  class FakeSocket {
    constructor(url) {
      this.url = url;
      this.hs = new C.PcHandshake({ pcSecret });
      this.phase = "hello";
      this.lines = new Lines();
      pc.sockets.push(this);
      queueMicrotask(() => this.onopen && this.onopen());
    }
    deliver(bytes) {
      const data = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.length);
      queueMicrotask(() => this.onmessage && this.onmessage({ data }));
    }
    send(bytes) {
      if (this.phase === "hello") {
        this.hs.hello(bytes);
        this.deliver(this.hs.welcome(accept));
        this.phase = "confirm";
      } else if (this.phase === "confirm") {
        assert.ok(this.hs.confirm(bytes));
        this.session = this.hs.session();
        this.deliver(this.session.sealReady());
        this.phase = "ready";
      } else {
        const ev = this.session.open(bytes);
        for (const l of this.lines.push(ev.bytes)) onLine(l, this);
      }
    }
    /** Lines from the PC, cut at odd places on purpose. */
    say(text) {
      const bytes = utf8(text);
      const cut = Math.floor(bytes.length / 2);
      for (const part of [bytes.subarray(0, cut), bytes.subarray(cut)]) {
        for (const r of this.session.seal(part)) this.deliver(r);
      }
    }
    close() {}
  }
  pc.WebSocket = FakeSocket;
  return pc;
}

function phoneLink(pc, events) {
  const kp = C.keyPair();
  return new Link({
    WebSocket: pc.WebSocket,
    routes: () => [{ url: "ws://pc/ws", kind: "direct" }],
    identity: () => ({
      phoneSecret: kp.secretKey,
      phonePublic: kp.publicKey,
      pcPublic: pc.pcPublic,
      token: new Uint8Array(16).fill(1),
    }),
    onState: (s) => events.push(["state", s]),
    onLinked: () => events.push(["linked"]),
    onLine: (l) => events.push(["line", l]),
  });
}

const settle = () => new Promise((r) => setTimeout(r, 10));

test("the handshake completes, then lines go both ways", async () => {
  const got = [];
  const pc = fakePc({ onLine: (l) => got.push(l) });
  const events = [];
  const link = phoneLink(pc, events);
  link.start();
  await settle();
  assert.deepEqual(events.slice(0, 3), [["state", "connecting"], ["state", "linked"], ["linked"]]);
  assert.ok(link.send('{"a1pa":1,"as":"phone","build":"b"}'));
  pc.sockets[0].say('{"Phone":{"lan":[],"relay":null}}\n"Beat"\n');
  await settle();
  link.stop();
  assert.deepEqual(got, ['{"a1pa":1,"as":"phone","build":"b"}']);
  assert.deepEqual(
    events.filter((e) => e[0] === "line"),
    [
      ["line", '{"Phone":{"lan":[],"relay":null}}'],
      ["line", '"Beat"'],
    ],
  );
});

test("a refusal from the PC stops the link and says so", async () => {
  const pc = fakePc({ accept: false, onLine: () => {} });
  const events = [];
  const link = phoneLink(pc, events);
  link.start();
  await settle();
  link.stop();
  assert.deepEqual(events.at(-1), ["state", "refused"]);
  assert.equal(link.send("x"), false);
});
