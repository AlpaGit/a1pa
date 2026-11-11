// A light Markdown renderer of our own, to native elements (no HTML from the text is ever
// trusted): paragraphs, headings (ATX and underlined), bold, italic, strikethrough, inline code,
// fenced code with its language and a copy button, lists (nested), quotes, links, tables, rules.

import { el, icon, t } from "./ui.js";

const FENCE = /^( {0,3})(`{3,}|~{3,})(.*)$/;
const ATX = /^ {0,3}(#{1,6})(?:[ \t]+(.*?))?(?:[ \t]+#+)?[ \t]*$/;
const RULE = /^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/;
const QUOTE = /^ {0,3}> ?(.*)$/;
const ITEM = /^( {0,12})([-*+]|\d{1,9}[.)])([ \t]+)(.*)$/;
const ITEM_EMPTY = /^( {0,12})([-*+]|\d{1,9}[.)])[ \t]*$/;
const SEPARATOR = /^[ \t]*\|?[ \t]*:?-+:?[ \t]*(\|[ \t]*:?-+:?[ \t]*)*\|?[ \t]*$/;
const SETEXT = /^ {0,3}(=+|-+)[ \t]*$/;

/** The text, rendered: a fragment of block elements. */
export function render(text) {
  const frag = document.createDocumentFragment();
  for (const node of blocks(String(text).replace(/\r\n?/g, "\n").split("\n"))) frag.append(node);
  return frag;
}

function isBlank(line) {
  return line.trim() === "";
}

function startsBlock(line, next) {
  return (
    FENCE.test(line) ||
    ATX.test(line) ||
    RULE.test(line) ||
    QUOTE.test(line) ||
    ITEM.test(line) ||
    (line.trim().startsWith("|") && next !== undefined && SEPARATOR.test(next) && next.includes("-"))
  );
}

function blocks(lines) {
  const out = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (isBlank(line)) {
      i++;
      continue;
    }
    let m;
    if ((m = line.match(FENCE))) {
      const [, indent, marker, info] = m;
      const body = [];
      i++;
      while (i < lines.length) {
        const close = lines[i].match(/^ {0,3}(`{3,}|~{3,})[ \t]*$/);
        if (close && close[1][0] === marker[0] && close[1].length >= marker.length) {
          i++;
          break;
        }
        body.push(lines[i].startsWith(indent) ? lines[i].slice(indent.length) : lines[i].trimStart());
        i++;
      }
      out.push(code(body.join("\n"), info.trim().split(/\s+/)[0] || ""));
      continue;
    }
    if ((m = line.match(ATX))) {
      out.push(heading(m[1].length, m[2] || ""));
      i++;
      continue;
    }
    if (RULE.test(line)) {
      out.push(el("hr"));
      i++;
      continue;
    }
    if (line.trim().startsWith("|") && i + 1 < lines.length && SEPARATOR.test(lines[i + 1]) && lines[i + 1].includes("-")) {
      const rows = [line, lines[i + 1]];
      i += 2;
      while (i < lines.length && lines[i].trim().startsWith("|")) rows.push(lines[i++]);
      out.push(table(rows));
      continue;
    }
    if (QUOTE.test(line)) {
      const inner = [];
      while (i < lines.length && !isBlank(lines[i])) {
        const q = lines[i].match(QUOTE);
        if (q) inner.push(q[1]);
        else if (inner.length && !startsBlock(lines[i], lines[i + 1])) inner.push(lines[i]);
        else break;
        i++;
      }
      out.push(el("blockquote", null, blocks(inner)));
      continue;
    }
    if (ITEM.test(line)) {
      const [node, next] = list(lines, i);
      out.push(node);
      i = next;
      continue;
    }
    // A paragraph, up to a blank line or another block; underlined, a heading.
    const para = [line];
    i++;
    while (i < lines.length && !isBlank(lines[i])) {
      if (SETEXT.test(lines[i]) && !ITEM.test(lines[i])) {
        const level = lines[i].trim()[0] === "=" ? 1 : 2;
        out.push(heading(level, para.join(" ")));
        para.length = 0;
        i++;
        break;
      }
      if (startsBlock(lines[i], lines[i + 1])) break;
      para.push(lines[i]);
      i++;
    }
    if (para.length) out.push(paragraph(para));
  }
  return out;
}

function paragraph(lines) {
  const p = el("p");
  lines.forEach((l, k) => {
    if (k > 0) {
      // Two spaces or a backslash at a line's end: a break; else the lines join.
      if (/( {2,}|\\)$/.test(lines[k - 1])) p.append(el("br"));
      else p.append(" ");
    }
    p.append(...inline(l.replace(/( {2,}|\\)$/, "").trim()));
  });
  return p;
}

function heading(level, text) {
  return el(level <= 2 ? "h2" : "h3", null, inline(text.trim()));
}

/** A list from line `i`: its items, nested lists inside them; the next line after it. */
function list(lines, i) {
  const first = lines[i].match(ITEM);
  const ordered = /\d/.test(first[2]);
  const base = first[1].length;
  const node = el(ordered ? "ol" : "ul");
  if (ordered) {
    const start = parseInt(first[2], 10);
    if (start !== 1) node.setAttribute("start", String(start));
  }
  let tight = true;
  while (i < lines.length) {
    const m = lines[i].match(ITEM) || lines[i].match(ITEM_EMPTY);
    if (!m || m[1].length !== base || /\d/.test(m[2]) !== ordered) break;
    const contentIndent = base + m[2].length + (m[3] ? m[3].length : 1);
    const body = [m[4] || ""];
    i++;
    let blankRun = 0;
    while (i < lines.length) {
      const l = lines[i];
      if (isBlank(l)) {
        blankRun++;
        body.push("");
        i++;
        continue;
      }
      const indent = l.length - l.trimStart().length;
      const sibling = ITEM.test(l) && indent <= base;
      if (sibling) {
        // A blank line between items makes the list loose.
        if (blankRun) tight = false;
        break;
      }
      if (indent >= contentIndent || (indent > base && ITEM.test(l))) {
        body.push(l.slice(Math.min(indent, contentIndent)));
      } else if (blankRun === 0 && !startsBlock(l, lines[i + 1])) {
        body.push(l.trim());
      } else {
        break;
      }
      if (blankRun) tight = false;
      blankRun = 0;
      i++;
    }
    while (body.length && body[body.length - 1] === "") body.pop();
    const li = el("li");
    const inner = blocks(body);
    for (const b of inner) li.append(b);
    node.append(li);
  }
  if (tight) node.classList.add("tight");
  return [node, i];
}

function cells(row) {
  let s = row.trim();
  if (s.startsWith("|")) s = s.slice(1);
  if (s.endsWith("|") && !s.endsWith("\\|")) s = s.slice(0, -1);
  const out = [];
  let cur = "";
  for (let k = 0; k < s.length; k++) {
    if (s[k] === "\\" && s[k + 1] === "|") {
      cur += "|";
      k++;
    } else if (s[k] === "|") {
      out.push(cur.trim());
      cur = "";
    } else {
      cur += s[k];
    }
  }
  out.push(cur.trim());
  return out;
}

function table(rows) {
  const aligns = cells(rows[1]).map((c) => (c.startsWith(":") && c.endsWith(":") ? "center" : c.endsWith(":") ? "right" : ""));
  const head = cells(rows[0]);
  const cell = (tag, text, k) => el(tag, aligns[k] ? { style: `text-align:${aligns[k]}` } : null, inline(text));
  const thead = el("thead", null, el("tr", null, head.map((c, k) => cell("th", c, k))));
  const tbody = el(
    "tbody",
    null,
    rows.slice(2).map((r) => {
      const cs = cells(r);
      return el("tr", null, head.map((_, k) => cell("td", cs[k] || "", k)));
    }),
  );
  return el("div.table-wrap", null, el("table", null, thead, tbody));
}

/** A code block: its language above, a copy button beside it. */
export function code(text, lang) {
  const copy = el("button.copy", { type: "button", "aria-label": t("copy"), title: t("copy") }, icon("copy"));
  copy.addEventListener("click", () => copyText(text, copy));
  return el(
    "div.code",
    null,
    el("div.code-head", null, el("span.code-lang", { text: lang || "" }), copy),
    el("pre", null, el("code", { text })),
  );
}

/** Copies, and says so on the button for a moment. */
export function copyText(text, button) {
  const done = () => {
    if (!button) return;
    button.classList.add("done");
    button.replaceChildren(icon("check"));
    button.setAttribute("aria-label", t("copied"));
    setTimeout(() => {
      button.classList.remove("done");
      button.replaceChildren(icon("copy"));
      button.setAttribute("aria-label", t("copy"));
    }, 1500);
  };
  if (navigator.clipboard && window.isSecureContext) {
    navigator.clipboard.writeText(text).then(done, () => fallbackCopy(text) && done());
  } else if (fallbackCopy(text)) {
    done();
  }
}

/** Outside a secure context the clipboard API is missing: a hidden field does it. */
function fallbackCopy(text) {
  const area = el("textarea", { readonly: true, style: "position:fixed;top:0;left:0;opacity:0" });
  area.value = text;
  document.body.append(area);
  area.select();
  let ok = false;
  try {
    ok = document.execCommand("copy");
  } catch (_) {}
  area.remove();
  return ok;
}

const PUNCT = "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~";
const isSpace = (c) => c === undefined || /\s/.test(c);
const isWord = (c) => c !== undefined && /[\p{L}\p{N}]/u.test(c);

/** A line's inline marks, as nodes. */
export function inline(s) {
  const out = [];
  let text = "";
  const flush = () => {
    if (text) out.push(document.createTextNode(text));
    text = "";
  };
  let i = 0;
  while (i < s.length) {
    const c = s[i];
    if (c === "\\" && PUNCT.includes(s[i + 1] || "x")) {
      text += s[i + 1];
      i += 2;
      continue;
    }
    if (c === "`") {
      let run = 1;
      while (s[i + run] === "`") run++;
      const fence = "`".repeat(run);
      const end = s.indexOf(fence, i + run);
      if (end > 0) {
        flush();
        let body = s.slice(i + run, end);
        if (/^ .* $/.test(body)) body = body.slice(1, -1);
        out.push(el("code", { text: body }));
        i = end + run;
        continue;
      }
      text += fence;
      i += run;
      continue;
    }
    if (c === "[") {
      const link = readLink(s, i);
      if (link) {
        flush();
        out.push(anchor(link.href, inline(link.label)));
        i = link.end;
        continue;
      }
    }
    if (c === "<") {
      const m = s.slice(i).match(/^<(https?:\/\/[^\s>]+)>/);
      if (m) {
        flush();
        out.push(anchor(m[1], [m[1]]));
        i += m[0].length;
        continue;
      }
    }
    if ((c === "h" || c === "w") && !isWord(s[i - 1])) {
      const m = s.slice(i).match(/^(https?:\/\/|www\.)[^\s<]+/);
      if (m) {
        let url = m[0].replace(/[.,;:!?)\]'"]+$/, "");
        // A closing parenthesis that the URL opened stays.
        while (url.split("(").length > url.split(")").length && m[0].length > url.length && m[0][url.length] === ")") url += ")";
        flush();
        out.push(anchor(url.startsWith("www.") ? "https://" + url : url, [url]));
        i += url.length;
        continue;
      }
    }
    if (c === "*" || c === "_" || c === "~") {
      const em = readEmphasis(s, i);
      if (em) {
        flush();
        out.push(el(em.tag, null, inline(em.body)));
        i = em.end;
        continue;
      }
      let run = 1;
      while (s[i + run] === c) run++;
      text += s.slice(i, i + run);
      i += run;
      continue;
    }
    text += c;
    i++;
  }
  flush();
  return out;
}

function readLink(s, i) {
  let depth = 0;
  let k = i;
  for (; k < s.length; k++) {
    if (s[k] === "\\") {
      k++;
      continue;
    }
    if (s[k] === "[") depth++;
    else if (s[k] === "]" && --depth === 0) break;
  }
  if (k >= s.length || s[k + 1] !== "(") return null;
  let p = k + 2;
  let parens = 1;
  for (; p < s.length; p++) {
    if (s[p] === "(") parens++;
    else if (s[p] === ")" && --parens === 0) break;
  }
  if (p >= s.length) return null;
  const href = s.slice(k + 2, p).trim().split(/\s+/)[0].replace(/^<|>$/g, "");
  return { label: s.slice(i + 1, k), href, end: p + 1 };
}

/** Links open outside the app; only web and mail addresses are links. */
function anchor(href, kids) {
  if (!/^(https?:|mailto:)/i.test(href)) return el("span", null, kids);
  return el("a", { href, target: "_blank", rel: "noopener noreferrer" }, kids);
}

function readEmphasis(s, i) {
  const c = s[i];
  let run = 1;
  while (s[i + run] === c) run++;
  if ((c === "~" && run !== 2) || run > 3) return null;
  if (isSpace(s[i + run])) return null;
  if (c === "_" && isWord(s[i - 1])) return null;
  const mark = c.repeat(run);
  let k = i + run;
  for (;;) {
    const at = s.indexOf(mark, k);
    if (at < 0) return null;
    let closeRun = 0;
    while (s[at + closeRun] === c) closeRun++;
    const closes =
      closeRun === run &&
      at > i + run &&
      !isSpace(s[at - 1]) &&
      s[at - 1] !== "\\" &&
      !(c === "_" && isWord(s[at + run]));
    if (closes) {
      const body = s.slice(i + run, at);
      // Three marks: bold and italic at once.
      if (run === 3) return { tag: "strong", body: c + body + c, end: at + 3 };
      return { tag: c === "~" ? "del" : run === 2 ? "strong" : "em", body, end: at + run };
    }
    k = at + Math.max(closeRun, 1);
  }
}
