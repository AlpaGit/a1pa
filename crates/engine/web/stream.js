// What of a reply being written can be shown: never half-formed Markdown (AGENTS.md §3,
// "Streaming"), the same rule as the engine's (`crates/engine/src/stream.rs`), line for line. A
// section title waits for the content under it; a table's first row waits for its separator;
// the line being written shows its whole words, as long as each mark it opens (bold, code, a
// link) is closed there. A line that may still turn into a title, a table row, a code fence or a
// rule shows once it ends. Short lines of text may be a title underlined on the next line: they
// show once a line shows they are not. A reply that comes in bursts shows at its pace (`Pace`).
//
// Lengths compared with TITLE_LEN are UTF-8 bytes, as in the engine; every index returned is a
// JavaScript string index (every boundary found is an ASCII character or a line's end).
(function (root, make) {
  if (typeof module === "object" && module.exports) module.exports = make();
  else root.A1paStream = make();
})(typeof self !== "undefined" ? self : this, function () {
  "use strict";

  /** Lines of text this short may be a title underlined on the next line. */
  const TITLE_LEN = 64;

  const enc = new TextEncoder();
  const blen = (s) => (/^[\x00-\x7f]*$/.test(s) ? s.length : enc.encode(s).length);

  const trimEnd = (s) => s.replace(/[ \t\r]+$/, "");
  const trimSpaces = (s) => s.replace(/^ +/, "");
  const lead = (s) => s.length - trimSpaces(s).length;
  const all = (s, f) => {
    for (const c of s) if (!f(c)) return false;
    return true;
  };

  /** The length of the part of `text` that can be shown now. It only grows as `text` grows. */
  function readyLen(text) {
    return readyUpto(text, text.length);
  }

  /**
   * What of `known.slice(0, upto)` can be shown, `known` being what arrived of the reply: as
   * `readyLen` would say had the stream stopped at `upto`, except that the line being cut is
   * judged on all of it that is known (the engine's `ready_upto`).
   */
  function readyUpto(known, upto) {
    const text = known.slice(0, upto);
    let ready = 0;
    let held = false;
    let fence = null;
    let inTable = false;
    let textLine = false;
    let inBlock = false;
    let pending = null;
    // Where a formula on its own lines opened, while it is open: nothing past it shows.
    let formula = null;
    let start = 0;
    for (;;) {
      const nl = text.indexOf("\n", start);
      if (nl < 0) break;
      const end = nl + 1;
      const line = trimEnd(text.slice(start, nl));
      const underline = !fence && textLine && isUnderline(line);
      const goesOn = !fence && isShortTextLine(line, inBlock);
      const at = pending;
      pending = null;
      if (at !== null && !underline && !goesOn) ready = at;
      textLine = false;
      // Open, any mark closes it; closed, only one that starts the line opens one.
      if (!fence) for (const [at, first] of displayMarks(line)) formula = formula !== null ? null : first ? start + at : null;
      let opened;
      if (fence) {
        if (closedBy(fence, line)) fence = null;
        ready = end;
      } else if ((opened = openedBy(line))) {
        fence = opened;
        held = false;
        inTable = false;
        inBlock = false;
        ready = end;
      } else if (underline) {
        held = true;
      } else if (line.trim() === "") {
        if (!held) ready = end;
        inTable = false;
        inBlock = false;
      } else if (isTitle(line)) {
        held = true;
        ready = start;
        inTable = false;
        inBlock = false;
      } else if (isTableRow(line) && !inTable) {
        held = true;
        ready = start;
        inTable = true;
      } else {
        held = false;
        inTable = isTableRow(line);
        const l = trimSpaces(line);
        if (markerLen(l) > 0) inBlock = true;
        textLine = !inTable && !inBlock && !isRule(l) && line.length - l.length <= 3;
        if (textLine && blen(line) <= TITLE_LEN) pending = end;
        else ready = end;
      }
      start = end;
    }
    const rest = text.slice(start);
    // The line being written, as far as it is known.
    const nl = known.indexOf("\n", start);
    const line = known.slice(start, nl < 0 ? known.length : nl);
    if (pending !== null && !mayUnderline(line) && !(!fence && mayGoOn(line, inBlock))) {
      ready = pending;
    }
    const shortText = !fence && !inBlock && isShortText(line);
    const n = words(rest, fence);
    if (n !== null && !shortText) ready = Math.max(ready, start + n);
    return formula === null ? ready : Math.min(ready, formula);
  }

  /** Where a line opens or closes formulas on their own lines (`$$`, `\[`, `\]`), outside its code. */
  function displayMarks(line) {
    const lead = line.replace(/^[ \t]+/, "");
    const first = line.length - lead.length + markerLen(lead);
    const out = [];
    let code = false;
    for (let i = 0; i < line.length; i++) {
      const c = line[i];
      const next = line[i + 1];
      if (c === "`") code = !code;
      else if (code) continue;
      else if (c === "\\" && (next === "[" || next === "]")) {
        out.push([i, i === first]);
        i++;
      } else if (c === "\\") i++;
      else if (c === "$" && next === "$") {
        out.push([i, i === first]);
        i++;
      }
    }
    return out;
  }

  function isUnderline(line) {
    const l = trimSpaces(line);
    if (l === "") return false;
    const mark = l[0];
    return line.length - l.length <= 3 && (mark === "=" || mark === "-") && all(l, (c) => c === mark);
  }

  function mayUnderline(rest) {
    const l = trimSpaces(rest);
    const body = trimEnd(l);
    return rest.length - l.length <= 3 && (all(body, (c) => c === "=") || all(body, (c) => c === "-"));
  }

  function isRule(l) {
    if (l === "") return false;
    const mark = l[0];
    if (mark !== "-" && mark !== "*" && mark !== "_") return false;
    let count = 0;
    for (const c of l) {
      if (c === mark) count++;
      else if (c !== " " && c !== "\t") return false;
    }
    return count >= 3;
  }

  function isShortTextLine(line, inBlock) {
    const l = trimSpaces(line);
    return (
      !inBlock &&
      l !== "" &&
      line.length - l.length <= 3 &&
      blen(line) <= TITLE_LEN &&
      markerLen(l) === 0 &&
      !isRule(l) &&
      !isTitle(line) &&
      !isTableRow(line) &&
      !openedBy(line)
    );
  }

  function mayGoOn(rest, inBlock) {
    const l = trimSpaces(rest);
    const hashes = l.length - l.replace(/^#+/, "").length;
    const after = l.slice(hashes);
    const heading = hashes >= 1 && hashes <= 6 && (after.startsWith(" ") || after.startsWith("\t"));
    return !inBlock && isShortText(rest) && !l.startsWith("|") && !heading && !openedBy(rest);
  }

  function isShortText(rest) {
    const l = trimSpaces(rest);
    return rest.length - l.length <= 3 && markerLen(l) === 0 && blen(trimEnd(rest)) <= TITLE_LEN;
  }

  const isAlpha = (c) => c !== undefined && /^[A-Za-z]$/.test(c);
  const isAlnumAt = (s, i, before) => {
    if (before ? i <= 0 : i >= s.length) return false;
    let ch;
    if (before) {
      const lo = s.charCodeAt(i - 1);
      ch = lo >= 0xdc00 && lo <= 0xdfff && i >= 2 ? s.slice(i - 2, i) : s[i - 1];
    } else {
      const hi = s.charCodeAt(i);
      ch = hi >= 0xd800 && hi <= 0xdbff && i + 1 < s.length ? s.slice(i, i + 2) : s[i];
    }
    return /^[\p{Alphabetic}\p{N}]$/u.test(ch);
  };

  /** Whether a line starting with `` ` `` or `~` is or may still become a code fence. */
  function mayBeFence(l, first) {
    if (first !== "`" && first !== "~") return false;
    let n = 0;
    while (l[n] === first) n++;
    return n >= 3 || n === l.length || (first === "`" && n === 2);
  }

  /** Whether a line starting with `**` may still end as a bold-only title (`isTitle`). */
  function mayBeBoldTitle(l) {
    if (!l.startsWith("**")) return false;
    const rest = l.slice(2);
    const close = rest.indexOf("**");
    if (close < 0) return true;
    let tail = rest.slice(close + 2);
    if (tail.startsWith("*")) tail = tail.slice(1);
    if (tail.startsWith(":")) tail = tail.slice(1);
    return /^[ \t\r]*$/.test(tail);
  }

  /** How much of the line being written can show; null: nothing of it yet. */
  function words(line, fence) {
    const l = line.replace(/^[ \t]+/, "");
    if (l === "") return null;
    const first = l[0];
    const indent = line.length - l.length;
    const body = indent + markerLen(l);
    const lastWord = (upto) => {
      const s = line.slice(0, upto);
      const at = Math.max(s.lastIndexOf(" "), s.lastIndexOf("\t"));
      if (at < 0 || at <= body || line.slice(body, at).trim() === "") return null;
      return at;
    };
    if (fence) return first === fence.marker ? null : lastWord(line.length);
    if ("#|<".includes(first) || mayBeFence(l, first) || mayBeBoldTitle(l)) return null;
    if ("-*_=+".includes(first) && all(l, (c) => c === first || c === " " || c === "\t")) return null;
    const m = { code: false, strong: false, em: false, strike: false, under: false, brackets: 0, target: false, angle: false, formula: false };
    const closed = () => !(m.code || m.formula || m.strong || m.em || m.strike || m.under || m.target || m.angle) && m.brackets === 0;
    let best = null;
    let i = body;
    while (i < line.length) {
      const c = line[i];
      const next = line[i + 1];
      if ((c === " " || c === "\t") && closed() && i > body && line.slice(body, i).trim() !== "") {
        best = i;
      } else if (c === "\\" && !m.code && (next === "(" || next === ")" || next === "[" || next === "]")) {
        // A formula, between `\(` and `\)` or `\[` and `\]`.
        m.formula = next === "(" || next === "[";
        i++;
      } else if (c === "\\" && !m.code) {
        i++;
      } else if (c === "`" && !m.formula) {
        m.code = !m.code;
      } else if (m.code) {
        // Code is plain text.
      } else if (c === "$" && !m.formula && /[0-9]/.test(next || "")) {
        // A dollar before a digit is a price: it opens nothing.
      } else if (c === "$") {
        // A formula between dollars; `$$` in a line opens and closes one too.
        m.formula = !m.formula;
        if (next === "$") i++;
      } else if (m.formula) {
        // Inside a formula, the marks of Markdown are its own signs.
      } else if (c === "*" && next === "*") {
        m.strong = !m.strong;
        i++;
      } else if (c === "*") {
        m.em = !m.em;
      } else if (c === "~" && next === "~") {
        m.strike = !m.strike;
        i++;
      } else if (c === "_") {
        // Inside a word (snake_case, créé_par), an underscore is a letter.
        const inner = isAlnumAt(line, i, true) && isAlnumAt(line, i + 1, false);
        if (!inner) m.under = !m.under;
      } else if (c === "[") {
        m.brackets++;
      } else if (c === "]") {
        m.brackets = Math.max(0, m.brackets - 1);
        if (next === "(") {
          m.target = true;
          i++;
        }
      } else if (c === ")") {
        m.target = false;
      } else if (c === "<" && (isAlpha(next) || next === "/")) {
        m.angle = true;
      } else if (c === ">") {
        m.angle = false;
      }
      i++;
    }
    return best;
  }

  /** A list's bullet or number, or a quote's mark, with the space after it. */
  function markerLen(l) {
    if (l.startsWith("- ") || l.startsWith("* ") || l.startsWith("+ ") || l.startsWith("> ")) return 2;
    const digits = l.length - l.replace(/^[0-9]+/, "").length;
    const rest = l.slice(digits);
    if (digits >= 1 && digits <= 9 && (rest.startsWith(". ") || rest.startsWith(") "))) return digits + 2;
    return 0;
  }

  function openedBy(line) {
    const indent = lead(line);
    const rest = line.slice(indent);
    const marker = rest[0];
    if (marker !== "`" && marker !== "~") return null;
    let len = 0;
    while (rest[len] === marker) len++;
    return len >= 3 ? { marker, len, indent } : null;
  }

  /** A closing fence is only its marker, at least as long, indented at most 3 spaces more. */
  function closedBy(fence, line) {
    const indent = lead(line);
    const rest = line.slice(indent);
    let len = 0;
    while (rest[len] === fence.marker) len++;
    return len >= fence.len && len === rest.length && indent <= fence.indent + 3;
  }

  /** A heading, or a line that is only bold text (a title the way models often write one). */
  function isTitle(line) {
    const indent = lead(line);
    if (indent > 3) return false;
    const rest = line.slice(indent);
    const hashes = rest.length - rest.replace(/^#+/, "").length;
    if (hashes >= 1 && hashes <= 6) {
      const after = rest.slice(hashes);
      return after === "" || after.startsWith(" ") || after.startsWith("\t");
    }
    const bold = rest.endsWith(":") ? rest.slice(0, -1) : rest;
    return (
      blen(bold) > 4 &&
      bold.startsWith("**") &&
      bold.endsWith("**") &&
      !bold.slice(2, bold.length - 2).includes("**")
    );
  }

  function isTableRow(line) {
    return line.trimStart().startsWith("|");
  }

  /** How often a reply being written is drawn, in ms (the engine's `stream::FRAME`). */
  const FRAME = 50;
  /** Gaps up to two frames are a steady stream's: its words show as they come. */
  const STEADY = 100;
  /** What is spread over a gap, in UTF-8 bytes: a burst, more than a few words at once. */
  const BURST = 32;
  /** The longest gap learned: a longer silence is the model's own, not its stream's rhythm. */
  const SPREAD_MAX = 1000;

  /** Where a reveal is due at `t`, toward `to`; null once all of it is. */
  function goalOf(burst, to, t) {
    const into = Math.max(0, t - burst.at);
    return into < burst.over ? burst.from + Math.floor(((to - burst.from) * into) / burst.over) : null;
  }

  /**
   * What of a reply being written shows, frame after frame: a burst is revealed over the gap seen
   * between bursts and half as much again, as much as `readyUpto` shows of what arrived. The
   * engine's `stream::Pace`, line for line; times in ms.
   */
  class Pace {
    constructor() {
      this.gap = null;
      this.restart();
    }

    /** Another reply of the same source begins: it shows from its start, at the rhythm learned. */
    restart() {
      this.seen = 0;
      this.ready = 0;
      this.came = null;
      this.size = 0;
      this.shown = 0;
      this.burst = null;
    }

    /** How much of `text` shows at `now`: a length `readyLen` would give for a start of it. */
    show(text, now) {
      if (text.length < this.seen) this.restart();
      if (text.length > this.seen) {
        this.arrived(now, blen(text.slice(this.seen)));
        this.seen = text.length;
        const ready = readyLen(text);
        // Less than before: another text, of the same length or longer.
        if (ready < this.ready) {
          this.restart();
          this.seen = text.length;
        }
        if (ready > this.ready) this.plan(ready, now);
      }
      // What should show by the next frame.
      if (!this.burst) return this.shown;
      let goal = goalOf(this.burst, this.ready, now + FRAME);
      if (goal === null) {
        this.shown = this.ready;
        this.burst = null;
      } else {
        // Never half a character: a pair of UTF-16 units stays whole.
        const unit = text.charCodeAt(goal - 1);
        if (unit >= 0xd800 && unit <= 0xdbff) goal -= 1;
        this.shown = Math.min(Math.max(readyUpto(text, goal), this.shown), this.ready);
      }
      return this.shown;
    }

    /** `grew` bytes arrived at `now`: pieces less than a frame apart are one burst. */
    arrived(now, grew) {
      const since = this.came === null ? null : Math.max(0, now - this.came);
      if (since !== null && since < FRAME) {
        this.size += grew;
        return;
      }
      if (since !== null && since <= SPREAD_MAX) {
        this.gap = this.gap === null ? since : (this.gap * 3 + since) / 4;
      }
      this.came = now;
      this.size = grew;
    }

    /** More may show, up to `ready`: over the gap and a half for a burst, at once otherwise. */
    plan(ready, now) {
      const ahead = now + FRAME;
      // The reveal under way goes on from where it is due by the next frame, never slower.
      const old = this.burst;
      const goal = old ? goalOf(old, this.ready, ahead) : null;
      const going = goal === null ? null : { goal: Math.max(goal, this.shown), end: Math.max(0, old.at + old.over - ahead) };
      let over = this.gap !== null && this.gap > STEADY && this.size >= BURST ? this.gap + this.gap / 2 : 0;
      if (going && this.ready > going.goal) {
        over = Math.min(over, (going.end * (ready - going.goal)) / (this.ready - going.goal));
      }
      // None under way, or done by the next frame: all it held shows then.
      this.burst = going ? { from: going.goal, at: ahead, over } : { from: this.ready, at: now, over };
      this.ready = ready;
    }

    /**
     * In how many ms the next frame should come though nothing new arrives, or null: while some
     * of what may show is held back, never past the burst's planned end.
     */
    nextFrame(now) {
      const burst = this.burst;
      return burst && this.shown < this.ready && now < burst.at + burst.over ? FRAME : null;
    }
  }

  return { readyLen, TITLE_LEN, Pace, FRAME };
});
