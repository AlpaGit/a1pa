// The end-to-end layer between the phone and the PC (docs/MOBILE.md §8.4, §8.5), byte for byte:
// the handshake (HELLO, WELCOME, CONFIRM, READY) and the records after it. tweetnacl only
// (X25519, SHA-512, XSalsa20-Poly1305), no WebCrypto: the page also runs outside a secure
// context (plain HTTP on the local network), where `crypto.subtle` is missing.
//
// Loads as a classic script in the page (`self.A1paCrypto`, after `nacl-fast.min.js`) and as a
// CommonJS module in Node (the tests, the mock PC). The PC's side is here too, for the mock PC
// and the tests; the vectors of §8.7 hold both sides to the spec, independently of each other.
(function (root, make) {
  if (typeof module === "object" && module.exports) {
    module.exports = make(require("./nacl-fast.min.js"));
  } else {
    root.A1paCrypto = make(root.nacl);
  }
})(typeof self !== "undefined" ? self : this, function (nacl) {
  "use strict";

  const enc = new TextEncoder();
  const HELLO_LABEL = enc.encode("a1pa relay v1 hello");
  const KEYS_LABEL = enc.encode("a1pa relay v1 keys");

  const HELLO_LEN = 97;
  const WELCOME_LEN = 49;
  const CONFIRM_LEN = 17;
  /** The largest payload of one record: a message is cut in pieces of this size. */
  const CHUNK = 65536;

  /** Record types (§8.5). */
  const T = { MORE: 0, LAST: 1, END: 2, READY: 3 };
  /** Reasons of an end record. */
  const REASON = { NORMAL: 0, REFUSED: 1 };

  function concat(...parts) {
    let n = 0;
    for (const p of parts) n += p.length;
    const out = new Uint8Array(n);
    let at = 0;
    for (const p of parts) {
      out.set(p, at);
      at += p.length;
    }
    return out;
  }

  /** `n` as 8 little-endian bytes, then 16 zeros. */
  function nonce(n) {
    const b = new Uint8Array(24);
    new DataView(b.buffer).setBigUint64(0, BigInt(n), true);
    return b;
  }

  function seal(key, n, type, payload) {
    return nacl.secretbox(concat(Uint8Array.of(type), payload || new Uint8Array(0)), nonce(n), key);
  }

  /** The record's type and payload; null when it does not open (the connection ends). */
  function open(key, n, record) {
    const plain = nacl.secretbox.open(record, nonce(n), key);
    if (!plain || plain.length < 1) return null;
    return { type: plain[0], payload: plain.subarray(1) };
  }

  /** X25519; an all-zero result (a low-order point) fails. */
  function dh(secret, pub) {
    const out = nacl.scalarMult(secret, pub);
    if (out.every((b) => b === 0)) throw new Error("weak key");
    return out;
  }

  function wipe(...arrays) {
    for (const a of arrays) if (a) a.fill(0);
  }

  function zeros16() {
    return new Uint8Array(16);
  }

  function deriveK1(pcPublic, ePublic, es) {
    return nacl.hash(concat(HELLO_LABEL, pcPublic, ePublic, es)).subarray(0, 32);
  }

  function deriveKeys(pcPublic, phPublic, ePh, ePc, token, es, ee, se, ss) {
    const keys = nacl.hash(concat(KEYS_LABEL, pcPublic, phPublic, ePh, ePc, token, es, ee, se, ss));
    return { ph2pc: keys.slice(0, 32), pc2ph: keys.slice(32, 64) };
  }

  /**
   * The phone's side of one handshake attempt. `token`: the QR code's 16 bytes until the first
   * READY, else none (16 zeros). `ephemeral`: a fixed secret, for the tests only.
   */
  class PhoneHandshake {
    constructor({ phoneSecret, phonePublic, pcPublic, token, ephemeral }) {
      this.sPh = phoneSecret;
      this.SPh = phonePublic;
      this.SPc = pcPublic;
      this.token = token && token.length === 16 ? token : zeros16();
      if (ephemeral) {
        this.ePh = ephemeral;
        this.EPh = nacl.scalarMult.base(ephemeral);
      } else {
        const kp = nacl.box.keyPair();
        this.ePh = kp.secretKey;
        this.EPh = kp.publicKey;
      }
      this.keys = null;
    }

    /** HELLO: 0x01 || E_ph || secretbox(k1, nonce(0), S_ph || T). */
    hello() {
      this.es = dh(this.ePh, this.SPc);
      const k1 = deriveK1(this.SPc, this.EPh, this.es);
      const box = nacl.secretbox(concat(this.SPh, this.token), nonce(0), k1);
      wipe(k1);
      return concat(Uint8Array.of(1), this.EPh, box);
    }

    /**
     * WELCOME read: `{ accepted }`. Throws when it does not open (not the PC the QR code named,
     * or bytes damaged): the attempt ends and the phone tries again later.
     */
    welcome(bytes) {
      if (bytes.length !== WELCOME_LEN) throw new Error("welcome size");
      const EPc = bytes.slice(0, 32);
      const ee = dh(this.ePh, EPc);
      const se = dh(this.sPh, EPc);
      const ss = dh(this.sPh, this.SPc);
      this.keys = deriveKeys(this.SPc, this.SPh, this.EPh, EPc, this.token, this.es, ee, se, ss);
      wipe(ee, se, ss, this.es, this.ePh);
      const status = nacl.secretbox.open(bytes.subarray(32), nonce(0), this.keys.pc2ph);
      if (!status || status.length !== 1) throw new Error("welcome does not open");
      return { accepted: status[0] === 0 };
    }

    /** CONFIRM: secretbox(k_ph2pc, nonce(0), 0x00). */
    confirm() {
      return nacl.secretbox(Uint8Array.of(0), nonce(0), this.keys.ph2pc);
    }

    /** The records after CONFIRM: the phone sends with k_ph2pc, reads with k_pc2ph. */
    session() {
      return new Session(this.keys.ph2pc, this.keys.pc2ph, true);
    }
  }

  /**
   * The PC's side, for the mock PC and the tests. `admit(phonePublic, token)` says whether the
   * phone is let in (known, or a valid token).
   */
  class PcHandshake {
    constructor({ pcSecret, pcPublic, ephemeral }) {
      this.sPc = pcSecret;
      this.SPc = pcPublic || nacl.scalarMult.base(pcSecret);
      if (ephemeral) {
        this.ePc = ephemeral;
        this.EPc = nacl.scalarMult.base(ephemeral);
      } else {
        const kp = nacl.box.keyPair();
        this.ePc = kp.secretKey;
        this.EPc = kp.publicKey;
      }
    }

    /** HELLO read: the phone's key and token; throws when it does not read (close 4100). */
    hello(bytes) {
      if (bytes.length !== HELLO_LEN || bytes[0] !== 1) throw new Error("hello");
      this.EPh = bytes.slice(1, 33);
      this.es = dh(this.sPc, this.EPh);
      const k1 = deriveK1(this.SPc, this.EPh, this.es);
      const plain = nacl.secretbox.open(bytes.subarray(33), nonce(0), k1);
      if (!plain || plain.length !== 48) throw new Error("hello does not open");
      this.SPh = plain.slice(0, 32);
      this.token = plain.slice(32, 48);
      return { phonePublic: this.SPh, token: this.token };
    }

    /** WELCOME with the PC's decision. */
    welcome(accepted) {
      const ee = dh(this.ePc, this.EPh);
      const se = dh(this.ePc, this.SPh);
      const ss = dh(this.sPc, this.SPh);
      this.keys = deriveKeys(this.SPc, this.SPh, this.EPh, this.EPc, this.token, this.es, ee, se, ss);
      const box = nacl.secretbox(Uint8Array.of(accepted ? 0 : 1), nonce(0), this.keys.pc2ph);
      return concat(this.EPc, box);
    }

    /** CONFIRM checked: false closes the socket (1008). */
    confirm(bytes) {
      if (bytes.length !== CONFIRM_LEN) return false;
      const plain = nacl.secretbox.open(bytes, nonce(0), this.keys.ph2pc);
      return !!plain && plain.length === 1 && plain[0] === 0;
    }

    /** The records after CONFIRM: the PC sends with k_pc2ph (READY first), reads with k_ph2pc. */
    session() {
      return new Session(this.keys.pc2ph, this.keys.ph2pc, false);
    }
  }

  /**
   * One direction's counter each, implicit: every record expects exactly the next number. The
   * phone's first record from the PC is READY, and only that one.
   */
  class Session {
    constructor(sendKey, recvKey, isPhone) {
      this.sendKey = sendKey;
      this.recvKey = recvKey;
      this.sendN = 1;
      this.recvN = 1;
      this.isPhone = isPhone;
      this.ready = !isPhone;
    }

    /** The records of one message, each for its own binary frame. */
    seal(bytes) {
      const out = [];
      let at = 0;
      do {
        const end = Math.min(at + CHUNK, bytes.length);
        const last = end === bytes.length;
        out.push(seal(this.sendKey, this.sendN++, last ? T.LAST : T.MORE, bytes.subarray(at, end)));
        at = end;
      } while (at < bytes.length);
      return out;
    }

    /** READY: the PC's first record (the PC side only). */
    sealReady() {
      return seal(this.sendKey, this.sendN++, T.READY, new Uint8Array(0));
    }

    /** An end record: `reason` 0 normal, 1 refused. */
    sealEnd(reason) {
      return seal(this.sendKey, this.sendN++, T.END, Uint8Array.of(reason));
    }

    /**
     * One record read: `{ kind: "ready" }`, `{ kind: "data", bytes, last }` or
     * `{ kind: "end", refused }`. Throws when it does not open or breaks the order (replayed,
     * lost, reordered, injected): the connection ends.
     */
    open(record) {
      const r = open(this.recvKey, this.recvN, record);
      if (!r) throw new Error("record does not open");
      this.recvN++;
      if (!this.ready) {
        // The PC decided at CONFIRM that this phone may not come in (removed meanwhile, or the
        // code used by another phone): its end comes in READY's place.
        if (r.type === T.END) {
          return { kind: "end", refused: r.payload.length > 0 && r.payload[0] === REASON.REFUSED };
        }
        if (r.type !== T.READY || r.payload.length !== 0) throw new Error("ready expected");
        this.ready = true;
        return { kind: "ready" };
      }
      switch (r.type) {
        case T.MORE:
        case T.LAST:
          return { kind: "data", bytes: r.payload, last: r.type === T.LAST };
        case T.END:
          return { kind: "end", refused: r.payload.length > 0 && r.payload[0] === REASON.REFUSED };
        default:
          throw new Error("unexpected record");
      }
    }

    /** The keys gone from memory: at the connection's end. */
    wipe() {
      wipe(this.sendKey, this.recvKey);
    }
  }

  /** Base64url without padding, as the QR code carries the PC's key and the token. */
  const b64url = {
    encode(bytes) {
      let s = "";
      for (const b of bytes) s += String.fromCharCode(b);
      return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
    },
    decode(text) {
      const s = text.replace(/-/g, "+").replace(/_/g, "/");
      const bin = atob(s + "===".slice((s.length + 3) % 4));
      const out = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
      return out;
    },
  };

  function keyPair() {
    return nacl.box.keyPair();
  }

  return {
    PhoneHandshake,
    PcHandshake,
    Session,
    nonce,
    seal,
    open,
    keyPair,
    b64url,
    CHUNK,
    T,
    REASON,
  };
});
