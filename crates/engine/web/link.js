// The phone's link to its PC (docs/MOBILE.md §3, §8): routes tried in order, each a WebSocket
// carrying the end-to-end handshake and its records (crypto.js), the first to complete the
// handshake wins. Then a byte stream of lines both ways: what the PC sends is cut on `\n`
// whatever the records' boundaries; each line the phone sends is one message.
//
// It repairs itself (AGENTS.md §3, principle zero): a lost link comes back with a growing delay
// (with jitter), at once when the page shows again or the network returns; while on the relay,
// the direct routes are tried now and then, and the link moves back to one that answers. Only
// an authenticated refusal stops it: the phone was removed on the PC, and the QR code is needed.
//
// A classic script in the page (`self.A1paLink`, after crypto.js), a CommonJS module in Node.
(function (root, make) {
  if (typeof module === "object" && module.exports) module.exports = make(require("./crypto.js"));
  else root.A1paLink = make(root.A1paCrypto);
})(typeof self !== "undefined" ? self : this, function (C) {
  "use strict";

  /** Between two routes of one round, when the first has not answered yet. */
  const STAGGER = 1200;
  /** A direct route that does not open by then is given up for this round. */
  const OPEN_WAIT = 4000;
  /** A handshake that does not end by then is given up (unless the relay said the PC is away). */
  const HANDSHAKE_WAIT = 8000;
  /** Without a line for this long, the link is dead (the PC beats after 20 s of silence). */
  const SILENCE = 45000;
  /** A beat asked when the page shows again must be answered by then. */
  const BEAT_WAIT = 5000;
  /** How often a link on the relay looks for a direct route. */
  const PROBE_EVERY = 45000;
  const DELAY_MIN = 500;
  const DELAY_MAX = 30000;
  /** Closes with 4100 (the PC could not read HELLO) in a row before the QR code is asked. */
  const UNREAD_MAX = 3;

  /** A byte stream cut into lines, each decoded once whole (UTF-8 may split anywhere). */
  class Lines {
    constructor() {
      this.parts = [];
      this.size = 0;
      this.dec = new TextDecoder();
    }

    /** The lines `bytes` completes, their ends trimmed, empty ones skipped. */
    push(bytes) {
      const out = [];
      let from = 0;
      for (let i = 0; i < bytes.length; i++) {
        if (bytes[i] !== 10) continue;
        const piece = bytes.subarray(from, i);
        let line;
        if (this.size) {
          this.parts.push(piece);
          line = joined(this.parts, this.size + piece.length);
          this.parts = [];
          this.size = 0;
        } else {
          line = piece;
        }
        const text = this.dec.decode(line).replace(/\s+$/, "");
        if (text) out.push(text);
        from = i + 1;
      }
      if (from < bytes.length) {
        // Kept as a copy: the caller's buffer may be reused.
        this.parts.push(bytes.slice(from));
        this.size += bytes.length - from;
      }
      return out;
    }
  }

  function joined(parts, size) {
    const out = new Uint8Array(size);
    let at = 0;
    for (const p of parts) {
      out.set(p, at);
      at += p.length;
    }
    return out;
  }

  const enc = new TextEncoder();

  /** One route tried once: a socket, its handshake, then its records. */
  class Attempt {
    constructor(link, route) {
      this.link = link;
      this.route = route;
      this.phase = "opening";
      this.waiting = false;
      this.lines = new Lines();
      this.session = null;
      this.timer = null;
      const WS = link.WebSocket;
      try {
        this.ws = new WS(route.url);
      } catch (_) {
        this.ws = null;
        setTimeout(() => this.fail(0), 0);
        return;
      }
      this.ws.binaryType = "arraybuffer";
      this.ws.onopen = () => this.opened();
      this.ws.onmessage = (e) => this.message(e.data);
      this.ws.onclose = (e) => this.closed(e.code);
      this.ws.onerror = () => {};
      this.wait(route.kind === "relay" ? HANDSHAKE_WAIT : OPEN_WAIT);
    }

    wait(ms) {
      clearTimeout(this.timer);
      this.timer = setTimeout(() => {
        if (this.phase !== "ready" && !this.waiting) this.fail(0);
      }, ms);
    }

    opened() {
      if (this.phase !== "opening") return;
      try {
        this.hs = new C.PhoneHandshake(this.link.identity());
        this.ws.send(this.hs.hello());
      } catch (_) {
        return this.fail(0);
      }
      this.phase = "hello";
      this.wait(HANDSHAKE_WAIT);
    }

    message(data) {
      if (this.phase === "closed") return;
      if (typeof data === "string") {
        // The relay's own words: the PC is not there; the socket stays, the handshake goes
        // through as soon as it is back.
        let word = null;
        try {
          word = JSON.parse(data);
        } catch (_) {}
        if (word && word.t === "wait") {
          this.waiting = true;
          this.link.away(this);
        }
        return;
      }
      const bytes = new Uint8Array(data);
      if (this.waiting) {
        this.waiting = false;
        this.wait(HANDSHAKE_WAIT);
      }
      try {
        if (this.phase === "hello") {
          const { accepted } = this.hs.welcome(bytes);
          if (!accepted) return this.link.refused(this);
          this.ws.send(this.hs.confirm());
          this.session = this.hs.session();
          this.hs = null;
          this.phase = "confirm";
          return;
        }
        const ev = this.session.open(bytes);
        if (ev.kind === "ready") {
          this.phase = "ready";
          clearTimeout(this.timer);
          this.link.won(this);
        } else if (ev.kind === "data") {
          if (this.phase !== "ready") throw new Error("data before ready");
          for (const line of this.lines.push(ev.bytes)) this.link.line(this, line);
        } else if (ev.kind === "end") {
          if (ev.refused) return this.link.refused(this);
          this.fail(1000);
        }
      } catch (_) {
        this.fail(1008);
      }
    }

    send(text) {
      if (this.phase !== "ready") return false;
      try {
        for (const r of this.session.seal(enc.encode(text + "\n"))) this.ws.send(r);
        return true;
      } catch (_) {
        this.fail(0);
        return false;
      }
    }

    closed(code) {
      if (this.phase === "closed") return;
      this.end();
      this.link.lost(this, code);
    }

    fail(code) {
      if (this.phase === "closed") return;
      this.end();
      this.link.lost(this, code);
    }

    /** Closes without telling the link (it chose another route, or stops). */
    drop() {
      if (this.phase === "closed") return;
      this.end();
    }

    end() {
      this.phase = "closed";
      clearTimeout(this.timer);
      if (this.session) this.session.wipe();
      if (this.ws) {
        this.ws.onopen = this.ws.onmessage = this.ws.onclose = null;
        try {
          this.ws.close();
        } catch (_) {}
      }
    }
  }

  /**
   * The link. `opts`: `routes()` (the routes now, in order: `{ url, kind: "direct" | "relay" }`),
   * `identity()` (the handshake's keys and token), `onState(state)`, `onLinked()`, `onLine(text)`,
   * `WebSocket` (the page's, or a stand-in). States: "connecting", "offline" (no route answers),
   * "away" (the relay answers, the PC is not there), "linked", "refused" (removed on the PC),
   * "rescan" (the PC could not read this phone's HELLO, several times: the QR code again).
   */
  class Link {
    constructor(opts) {
      this.opts = opts;
      this.WebSocket = opts.WebSocket || (typeof WebSocket !== "undefined" ? WebSocket : null);
      this.identity = opts.identity;
      this.state = "idle";
      this.active = null;
      this.attempts = new Set();
      this.queue = [];
      this.tries = 0;
      this.unread = 0;
      this.retry = null;
      this.stagger = null;
      this.lastRx = 0;
      this.beatAsked = 0;
      this.stopped = true;
      this.soon = false;
      this.probing = false;
      this.ticker = null;
    }

    start() {
      if (!this.stopped) return;
      this.stopped = false;
      this.ticker = setInterval(() => this.tick(), 1000);
      this.round();
    }

    stop() {
      this.stopped = true;
      clearInterval(this.ticker);
      clearTimeout(this.retry);
      clearTimeout(this.stagger);
      for (const a of this.attempts) a.drop();
      this.attempts.clear();
      if (this.active) this.active.drop();
      this.active = null;
    }

    /** Starts over, calm: another PC's offer was tried for this page and led nowhere. */
    restart() {
      this.stop();
      this.state = "idle";
      this.tries = 0;
      this.unread = 0;
      this.start();
    }

    set(state) {
      if (this.state === state) return;
      this.state = state;
      this.opts.onState(state);
    }

    /** Sends one line; false while no link holds (the caller keeps it). */
    send(text) {
      return !!this.active && this.active.send(text);
    }

    /** Tries now: the page shows again, the network came back. A live link is asked for a beat. */
    kick() {
      if (this.stopped || this.state === "refused") return;
      if (this.active) {
        this.beat();
        if (this.active.route.kind === "relay") this.probe();
        return;
      }
      clearTimeout(this.retry);
      this.tries = 0;
      if (this.attempts.size === 0 || [...this.attempts].every((a) => a.waiting)) this.round();
    }

    /** A proof of life asked: no line within `BEAT_WAIT` and the link is let go. */
    beat() {
      if (!this.active) return;
      this.beatAsked = Date.now();
      this.active.send('"Beat"');
    }

    /** The PC hands its engine to another front end: the link comes back quickly. */
    handingOver() {
      this.soon = true;
    }

    /** A new round over the routes, staggered: the first that completes the handshake wins. */
    round(only) {
      if (this.stopped) return;
      clearTimeout(this.stagger);
      const routes = this.opts
        .routes()
        .filter((r) => !only || r.kind === only)
        .filter((r) => ![...this.attempts].some((a) => a.route.url === r.url))
        .filter((r) => !(this.active && this.active.route.url === r.url));
      // Calm: a link that is offline stays said so while it tries again, it does not flicker.
      if (!this.active && (this.state === "idle" || this.state === "linked")) this.set("connecting");
      if (routes.length === 0) {
        if (!this.active && this.attempts.size === 0) this.later();
        return;
      }
      const next = (k) => {
        if (this.stopped || k >= routes.length) return;
        if (this.active && !this.probing) return;
        const a = new Attempt(this, routes[k]);
        a.next = () => next(k + 1);
        this.attempts.add(a);
        this.stagger = setTimeout(() => {
          if (a.phase === "opening" || a.phase === "hello") {
            a.next = null;
            next(k + 1);
          }
        }, STAGGER);
      };
      next(0);
    }

    /** The relay says the PC is away: said calmly; direct routes go on being tried. */
    away(a) {
      if (!this.attempts.has(a) || this.active) return;
      this.set("away");
    }

    won(a) {
      this.attempts.delete(a);
      const old = this.active;
      this.active = a;
      this.probing = false;
      for (const other of this.attempts) other.drop();
      this.attempts.clear();
      clearTimeout(this.stagger);
      clearTimeout(this.retry);
      if (old) old.drop();
      this.tries = 0;
      this.unread = 0;
      this.soon = false;
      this.lastRx = Date.now();
      this.beatAsked = 0;
      this.lastProbe = Date.now();
      this.set("linked");
      this.opts.onLinked(a.route);
    }

    line(a, text) {
      if (a !== this.active) return;
      this.lastRx = Date.now();
      this.beatAsked = 0;
      this.opts.onLine(text);
    }

    refused(a) {
      a.drop();
      this.stop();
      this.set("refused");
    }

    lost(a, code) {
      if (this.stopped) return;
      if (code === 4100) this.unread++;
      if (a === this.active) {
        this.active = null;
        this.set(this.unread >= UNREAD_MAX ? "rescan" : "connecting");
        this.tries = this.soon ? 0 : this.tries;
        this.later(this.soon ? 300 : undefined);
        return;
      }
      if (!this.attempts.delete(a)) return;
      if (a.next) {
        const go = a.next;
        a.next = null;
        go();
      }
      if (this.active) return;
      if ([...this.attempts].every((x) => x.waiting)) {
        if (this.unread >= UNREAD_MAX) this.set("rescan");
        // Else, with the relay waiting for the PC, "away" stays.
        else if (this.attempts.size === 0) this.set("offline");
        this.later();
      }
    }

    /** The next round, after a delay that grows (with jitter); `ms` to set it. */
    later(ms) {
      if (this.stopped) return;
      clearTimeout(this.retry);
      const base = Math.min(DELAY_MAX, DELAY_MIN * 2 ** this.tries);
      const delay = ms !== undefined ? ms : base * (0.7 + 0.6 * Math.random());
      this.tries = Math.min(this.tries + 1, 16);
      this.retry = setTimeout(() => this.round(), delay);
    }

    /** While on the relay, a direct route that answers is taken instead. */
    probe() {
      if (!this.active || this.active.route.kind !== "relay" || this.probing) return;
      this.lastProbe = Date.now();
      this.probing = true;
      this.round("direct");
      // Nothing left to try: the probe is over.
      if (this.attempts.size === 0) this.probing = false;
    }

    tick() {
      const now = Date.now();
      if (this.active) {
        if (now - this.lastRx > SILENCE || (this.beatAsked && now - this.beatAsked > BEAT_WAIT)) {
          const a = this.active;
          a.fail(0);
          return;
        }
        if (this.active.route.kind === "relay" && now - (this.lastProbe || 0) > PROBE_EVERY) this.probe();
        if (this.probing && this.attempts.size === 0) this.probing = false;
      }
    }
  }

  return { Link, Lines, SILENCE, BEAT_WAIT };
});
