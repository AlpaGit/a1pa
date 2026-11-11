// The agent's questions to the user (the engine's `questions`), as the window's block: a card
// for each question waiting (its choices, the recommended first, "Other…" for one's own words),
// a quiet line for each one answered (taken on its own, with "Change", and "Always" that writes
// it as a rule in the folder's instructions), "Accept all", the chip of the agent's next step,
// and the "Auto decisions" switch. A secret's answer is hidden. The answers go to the PC; the
// list brings the
// questions back as they stand. And the user's message that carried their answers, read back
// from its logged English (the engine's `said::read`, a faithful copy) and shown in the page's
// words.

import { call, send } from "./state.js";
import { toast } from "./sheet.js";
import { el, t } from "./ui.js";

const BOOT = self.A1PA_BOOT || {};

/** Choices picked on a question that takes several, before "Answer", by `id:n:k`. */
const picks = new Map();
/** The question whose own words are being written, by `id:n:k`. */
let writing = null;
/** The own words being written, by `id:n:k`: a page drawn again keeps them. */
const drafts = new Map();

/** `text` as Markdown that reads it as written, on one line (the engine's `said::literal`). */
const literal = (text) =>
  text
    .trim()
    .split("\n")
    .join(" ")
    .replace(/[\\*_`\[\]<>#~|]/g, (c) => "\\" + c);

const recommended = (q) => {
  const at = (q.choices || []).map((c, k) => (c.recommended ? k : -1)).filter((k) => k >= 0);
  return q.multi ? at : at.slice(0, 1);
};

const words = (q, a) => {
  if (!a) return "";
  if (a.own !== undefined) return a.own;
  return (a.picked || []).map((k) => ((q.choices || [])[k] || {}).label).filter(Boolean).join(", ");
};

/** A question answered, as the screen shows its answer: its words, or hidden (a secret). */
const shownAnswer = (asked) => (asked.question.secret ? t("decisions_hidden") : words(asked.question, asked.answer.answer));

/** What the agent does while a question waits, as the tool told it (the engine's `said::meanwhile`). */
const meanwhile = (s, q) => {
  if (s.cli || s.from_cli || q.blocks) return "";
  const labels = recommended(q).map((k) => ((q.choices || [])[k] || {}).label).filter(Boolean);
  return labels.length ? t("decisions_meanwhile_apply", { choice: labels.join(", ") }) : t("decisions_meanwhile_on");
};

/** What came of "Always": the rule written, offered back; or why none was. */
function always(id, n, k) {
  call("always", { id, n, k }, (said) => {
    if (!said) return;
    if ("Ok" in said) {
      const rule = said.Ok;
      const file = (rule.path || "").split(/[\\/]/).pop();
      toast(t("decisions_always_done", { file }), t("undo"), () => call("always_undo", { rule }));
      return;
    }
    const why = said.Err;
    if (why && why.There) toast(t("decisions_always_there", { file: why.There.file }));
    else if (why && why.Io) toast(t("decisions_always_failed", { file: why.Io.file, why: why.Io.why }));
  });
}

const open = (sets) => sets.reduce((n, s) => n + (s.questions || []).filter((q) => !q.answer).length, 0);

/** The block for conversation `id`'s meta `m`, or null without questions. */
export function decisionsCard(id, m, autoSetting) {
  const sets = (m && m.questions) || [];
  if (!sets.length) return null;
  const auto = m.auto_answers === undefined || m.auto_answers === null ? autoSetting : m.auto_answers;
  const waiting = open(sets);
  const kids = [];
  for (const s of sets) {
    (s.questions || []).forEach((q, k) => {
      const a = q.answer;
      if (a) {
        const said = a.auto ? "decisions_taken" : "decisions_chosen";
        const offered = (m.folders || []).length > 0 && !q.question.secret;
        kids.push(
          el(
            "div.decision-taken",
            null,
            el("span", { text: q.question.text + " " + t(said, { answer: shownAnswer(q) }) }),
            el("button.text-btn", { type: "button", onclick: () => call("change_question", { id, n: s.n, k }) }, t("decisions_change")),
            offered ? el("button.text-btn", { type: "button", title: t("decisions_always_tip"), onclick: () => always(id, s.n, k) }, t("decisions_always")) : null,
          ),
        );
      } else {
        kids.push(question(id, s, k, q));
      }
    });
  }
  const next = sets.map((s) => s.next).filter(Boolean).pop();
  const goOn = (BOOT.answer_heads || [])[3];
  const recommends = sets.some((s) => (s.questions || []).some((q) => !q.answer && recommended(q.question).length));
  return el(
    "div.decisions",
    null,
    el(
      "div.decisions-head",
      null,
      el("span", { text: waiting ? t("decisions_title", { n: waiting }) : t("decisions_done") }),
      el(
        "label.decisions-auto",
        null,
        el("input", { type: "checkbox", checked: !!auto, onchange: (e) => call("set_auto_answers", { id, on: e.currentTarget.checked }) }),
        el("span", { text: t("decisions_auto") }),
      ),
    ),
    ...kids,
    next || recommends
      ? el(
          "div.decisions-foot",
          null,
          next && goOn ? el("button.secondary-btn", { type: "button", onclick: () => send(id, goOn + next.trim()) }, t("decisions_continue", { next })) : el("span"),
          recommends ? el("button.primary-btn", { type: "button", onclick: () => call("accept_questions", { id, sets: sets.map((s) => s.n) }) }, t("decisions_accept_all")) : null,
        )
      : null,
  );
}

/** A question waiting: its words, what the agent does meanwhile, its choices, the user's own words. */
function question(id, s, k, asked) {
  const n = s.n;
  const q = asked.question;
  const key = `${id}:${n}:${k}`;
  const chosen = asked.answer && asked.answer.answer ? asked.answer.answer.picked || [] : null;
  if (q.multi && !picks.has(key)) picks.set(key, recommended(q));
  const answer = (a) => call("answer_question", { id, n, k, answer: a });
  const head = [q.head, q.blocks ? t("decisions_blocks") : ""].filter(Boolean).join(", ");
  const buttons = (q.choices || []).map((c, at) => {
    const picked = chosen ? chosen.includes(at) : q.multi && picks.get(key).includes(at);
    const cls = picked || c.recommended ? "button.secondary-btn.choice" : "button.text-btn.choice";
    return el(
      cls + (picked ? ".picked" : ""),
      {
        type: "button",
        title: c.detail || "",
        onclick: (e) => {
          if (!q.multi) return answer({ picked: [at] });
          const list = picks.get(key);
          const i = list.indexOf(at);
          if (i >= 0) list.splice(i, 1);
          else list.push(at);
          e.currentTarget.classList.toggle("picked");
        },
      },
      c.label,
      c.recommended ? el("span.choice-rec", { text: t("decisions_recommended") }) : null,
    );
  });
  const confirm = q.multi
    ? el("button.secondary-btn", { type: "button", onclick: () => picks.get(key).length && answer({ picked: [...picks.get(key)].sort((a, b) => a - b) }) }, t("decisions_answer"))
    : null;
  const own =
    writing === key
      ? el(
          "form.decision-own",
          {
            onsubmit: (e) => {
              e.preventDefault();
              const text = e.currentTarget.elements.own.value.trim();
              if (text) {
                writing = null;
                drafts.delete(key);
                answer({ own: text });
              }
            },
          },
          // A secret's words hide while the field has not the focus, as a sensitive value does.
          el("input", {
            name: "own",
            type: q.secret ? "password" : "text",
            placeholder: t("decisions_own_hint"),
            autocomplete: "off",
            value: drafts.get(key) || "",
            oninput: (e) => drafts.set(key, e.currentTarget.value),
            // A token typed as it is: no capital, no correction.
            autocapitalize: q.secret ? "off" : undefined,
            autocorrect: q.secret ? "off" : undefined,
            spellcheck: q.secret ? false : undefined,
            onfocus: (e) => q.secret && (e.currentTarget.type = "text"),
            onblur: (e) => q.secret && (e.currentTarget.type = "password"),
          }),
          el("button.secondary-btn", { type: "submit" }, t("decisions_answer")),
        )
      : el(
          "button.text-btn.choice",
          {
            type: "button",
            onclick: (e) => {
              writing = key;
              const card = e.currentTarget.closest(".card");
              const form = question(id, s, k, asked);
              card.replaceWith(form);
              const input = form.querySelector("input[name=own]");
              if (input) input.focus();
            },
          },
          // With no choice to take, the field is the answer.
          (q.choices || []).length ? t("decisions_other") : t("decisions_answer"),
        );
  return el(
    "div.card.decision",
    { role: "group", "aria-label": q.text },
    head ? el("p.card-tool.decision-head", { text: head }) : null,
    el("p.strong.decision-q", { text: q.text }),
    q.context ? el("p.card-words", { text: q.context }) : null,
    meanwhile(s, q) ? el("p.card-tool", { text: meanwhile(s, q) }) : null,
    el("div.decision-choices", null, ...buttons, writing === key ? null : own, confirm),
    writing === key ? own : null,
  );
}

/** What the user's message `text` says when a1pa made it of their answers, in Markdown in the
 * page's words; null for any other message. */
export function answersShown(text) {
  const [head, ownHead, changedHead, goOn, secret] = BOOT.answer_heads || [];
  if (!head) return null;
  if (goOn && text.startsWith(goOn)) {
    const next = text.slice(goOn.length).trim();
    return next ? t("decisions_continue", { next }) : null;
  }
  if (!text.startsWith(head)) return null;
  let rest = text.slice(head.length);
  const lines = [];
  for (let k = 1; ; k++) {
    if (!rest.startsWith(`${k}. `)) return null;
    rest = rest.slice(`${k}. `.length);
    const nl = rest.indexOf("\n");
    if (nl < 0) return null;
    const question = rest.slice(0, nl);
    const after = rest.slice(nl + 1);
    const at = after.indexOf(`\n\n${k + 1}. `);
    let answer = at >= 0 ? after.slice(0, at) : after;
    let own = false;
    let was = null;
    if (answer.startsWith(ownHead)) {
      own = true;
      answer = answer.slice(ownHead.length);
    }
    const c = answer.lastIndexOf(changedHead);
    if (c >= 0 && answer.endsWith(")")) {
      was = answer.slice(c + changedHead.length, -1);
      answer = answer.slice(0, c);
    }
    // A secret is said hidden, as every screen says it.
    if (secret && answer === secret) answer = t("decisions_hidden");
    const notes = [own ? t("decisions_in_your_words") : "", was !== null ? t("decisions_instead", { was }) : ""].filter(Boolean);
    lines.push(`- ${literal(question)} **${literal(answer)}**${notes.length ? ` (${notes.join(", ")})` : ""}`);
    if (at < 0) break;
    rest = after.slice(at + 2);
  }
  return `**${t("decisions_your_answers")}**\n\n${lines.join("\n")}`;
}
