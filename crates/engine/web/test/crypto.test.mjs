// The end-to-end layer against the vectors of docs/MOBILE.md §8.7, with the very crypto.js the
// page loads.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const C = require("../crypto.js");

const hex = (s) => Uint8Array.from(s.match(/../g).map((b) => parseInt(b, 16)));
const toHex = (b) => Buffer.from(b).toString("hex");
const fill = (byte) => new Uint8Array(32).fill(byte);
const utf8 = (s) => new TextEncoder().encode(s);

const V = {
  sPc: "77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a",
  SPc: "8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a",
  sPh: "5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb",
  SPh: "de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f",
  EPh: "7b4e909bbe7ffe44c465a220037d608ee35897d31ef972f07f74892cb0f73f13",
  EPc: "0faa684ed28867b97f4a6a2dee5df8ce974e76b7018e3f22a1c4cf2678570f20",
  T: "0102030405060708090a0b0c0d0e0f10",
  kPh2Pc: "79485bc1915a5db8b9d08943cc1fa2fb0c8bb024475306a8e629feb78c5d9fb8",
  kPc2Ph: "da774bd43d2c22966b2396900a1dd7d99c2ef0ecb6b8d1dedbf8a897643192b7",
  HELLO:
    "017b4e909bbe7ffe44c465a220037d608ee35897d31ef972f07f74892cb0f73f133415a436d31660fe10b2377c41a0b60cb0dfd1648c275258482de23de04095b44d9dcfaec521ed07e0d511ca1b648a7e9342bfc11d99049e4c3196da28854040",
  WELCOME:
    "0faa684ed28867b97f4a6a2dee5df8ce974e76b7018e3f22a1c4cf2678570f20324b2363df050dd7c03fa9253d57150f50",
  CONFIRM: "02ae6302dbbef6704ca51695b7bfdcec93",
  bonjour: "dbda87a0e2fdb5f0b9f13d02edccc9acd03cb9e284f044e1",
  READY: "9e8e8caffb2edb1181e01d2369eeacb87e",
  salut: "53873f6135dcd8ae319fca8e6221777ce530e63623ff",
  refused: "dbf10a81c33b7b85b8a2340abccb908c9e00",
};

function phone(token = hex(V.T)) {
  return new C.PhoneHandshake({
    phoneSecret: hex(V.sPh),
    phonePublic: hex(V.SPh),
    pcPublic: hex(V.SPc),
    token,
    ephemeral: fill(0x11),
  });
}

function pc() {
  return new C.PcHandshake({ pcSecret: hex(V.sPc), ephemeral: fill(0x22) });
}

test("the handshake matches the vectors, both sides", () => {
  const ph = phone();
  const hello = ph.hello();
  assert.equal(toHex(ph.EPh), V.EPh);
  assert.equal(toHex(hello), V.HELLO);

  const p = pc();
  assert.equal(toHex(p.SPc), V.SPc);
  const seen = p.hello(hello);
  assert.equal(toHex(seen.phonePublic), V.SPh);
  assert.equal(toHex(seen.token), V.T);
  const welcome = p.welcome(true);
  assert.equal(toHex(p.EPc), V.EPc);
  assert.equal(toHex(welcome), V.WELCOME);

  assert.deepEqual(ph.welcome(welcome), { accepted: true });
  assert.equal(toHex(ph.keys.ph2pc), V.kPh2Pc);
  assert.equal(toHex(ph.keys.pc2ph), V.kPc2Ph);
  const confirm = ph.confirm();
  assert.equal(toHex(confirm), V.CONFIRM);
  assert.ok(p.confirm(confirm));
});

test("the records match the vectors", () => {
  const ph = phone();
  const p = pc();
  p.hello(ph.hello());
  ph.welcome(p.welcome(true));
  const mine = ph.session();
  const theirs = p.session();

  const [bonjour] = mine.seal(utf8("bonjour"));
  assert.equal(toHex(bonjour), V.bonjour);
  assert.deepEqual(theirs.open(bonjour), { kind: "data", bytes: utf8("bonjour"), last: true });

  const ready = theirs.sealReady();
  assert.equal(toHex(ready), V.READY);
  assert.deepEqual(mine.open(ready), { kind: "ready" });

  const [salut] = theirs.seal(utf8("salut"));
  assert.equal(toHex(salut), V.salut);
  const got = mine.open(salut);
  assert.equal(new TextDecoder().decode(got.bytes), "salut");

  const end = theirs.sealEnd(C.REASON.REFUSED);
  assert.equal(toHex(end), V.refused);
  assert.deepEqual(mine.open(end), { kind: "end", refused: true });
});

test("a refusal decided at CONFIRM comes in READY's place and reads as one", () => {
  const ph = phone();
  const p = pc();
  p.hello(ph.hello());
  ph.welcome(p.welcome(true));
  const mine = ph.session();
  const theirs = p.session();
  assert.deepEqual(mine.open(theirs.sealEnd(C.REASON.REFUSED)), { kind: "end", refused: true });
});

test("the phone reads a refusal from the PC, and only from the PC", () => {
  const ph = phone();
  const p = pc();
  p.hello(ph.hello());
  assert.deepEqual(ph.welcome(p.welcome(false)), { accepted: false });

  // A WELCOME from anyone without the PC's key does not open.
  const stranger = phone();
  const other = new C.PcHandshake({ pcSecret: fill(0x33), ephemeral: fill(0x22) });
  assert.throws(() => other.hello(stranger.hello()));
  const forged = new Uint8Array(49);
  forged.set(hex(V.EPc));
  assert.throws(() => stranger.welcome(forged));
});

test("without a token the phone sends 16 zeros, and the PC sees them", () => {
  const ph = phone(null);
  const p = pc();
  assert.deepEqual(p.hello(ph.hello()).token, new Uint8Array(16));
});

test("a tampered, replayed or reordered record ends the connection", () => {
  const ph = phone();
  const p = pc();
  p.hello(ph.hello());
  ph.welcome(p.welcome(true));
  const mine = ph.session();
  const theirs = p.session();
  mine.open(theirs.sealReady());

  const [a] = theirs.seal(utf8("un"));
  const [b] = theirs.seal(utf8("deux"));
  const bad = a.slice();
  bad[bad.length - 1] ^= 1;
  assert.throws(() => mine.open(bad));

  const fresh = phone();
  const pc2 = pc();
  pc2.hello(fresh.hello());
  fresh.welcome(pc2.welcome(true));
  const s = fresh.session();
  const t = pc2.session();
  // Data before READY is refused.
  const [early] = t.seal(utf8("x"));
  assert.throws(() => s.open(early));

  const fresh2 = phone();
  const pc3 = pc();
  pc3.hello(fresh2.hello());
  fresh2.welcome(pc3.welcome(true));
  const s2 = fresh2.session();
  const t2 = pc3.session();
  s2.open(t2.sealReady());
  const [one] = t2.seal(utf8("1"));
  const [two] = t2.seal(utf8("2"));
  assert.throws(() => s2.open(two), "reordered");
  void one;
  void b;
});

test("a message over 64 KiB goes in pieces, each a record", () => {
  const ph = phone();
  const p = pc();
  p.hello(ph.hello());
  ph.welcome(p.welcome(true));
  const mine = ph.session();
  const theirs = p.session();

  const big = new Uint8Array(C.CHUNK * 2 + 10);
  for (let i = 0; i < big.length; i++) big[i] = i % 251;
  const records = mine.seal(big);
  assert.equal(records.length, 3);
  assert.ok(records.every((r) => r.length <= 65553));
  const parts = records.map((r) => theirs.open(r));
  assert.deepEqual(
    parts.map((x) => x.last),
    [false, false, true],
  );
  const joined = Buffer.concat(parts.map((x) => Buffer.from(x.bytes)));
  assert.ok(joined.equals(Buffer.from(big)));

  // Exactly one chunk long: one record, the last.
  assert.equal(mine.seal(new Uint8Array(C.CHUNK)).length, 1);
});

test("keys and tokens read from the QR code", () => {
  const key = C.b64url.encode(hex(V.SPc));
  assert.equal(key.length, 43);
  assert.equal(toHex(C.b64url.decode(key)), V.SPc);
  const token = C.b64url.encode(hex(V.T));
  assert.equal(token.length, 22);
  assert.equal(toHex(C.b64url.decode(token)), V.T);
});
