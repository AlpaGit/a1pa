// The phone's visible Agent and Permissions menus, with the same public PC commands as taps.
import { test } from "node:test";
import assert from "node:assert/strict";

class Element {
  constructor(tag = "div") {
    this.tagName = tag;
    this.children = [];
    this.events = {};
    this.attrs = {};
    this.style = {};
    this.classList = { add() {}, remove() {} };
  }
  append(child) { this.children.push(child); }
  replaceChildren(...children) { this.children = children; }
  setAttribute(name, value) { this.attrs[name] = value; }
  addEventListener(name, handler) { this.events[name] = handler; }
  querySelector() { return null; }
  get firstChild() { return this.children[0]; }
  get textContent() { return (this.text || "") + this.children.map((c) => c.textContent).join(""); }
  set textContent(text) { this.text = text; this.children = []; }
}
globalThis.self = globalThis;
globalThis.Node = Element;
globalThis.location = { pathname: "/" };
globalThis.A1PA_BOOT = { texts: { en: {}, fr: {} } };
globalThis.requestAnimationFrame = (f) => f();
globalThis.history = { state: null, pushState(s) { this.state = s; }, replaceState(s) { this.state = s; }, back() { this.state = null; } };
const overlay = new Element();
globalThis.document = {
  createElement: (tag) => new Element(tag),
  createTextNode: (text) => Object.assign(new Element(), { textContent: text }),
  getElementById: () => overlay,
  addEventListener() {}, removeEventListener() {}, contains() { return false; },
};

const { S, setLink, stopRedrawForTests } = await import("../state.js");
const { closeSheet, modeOf, modesFor, openAgent, openModes, openPicker } = await import("../sheet.js");
const descendants = (node) => [node, ...node.children.flatMap(descendants)];
const buttons = () => descendants(overlay).filter((node) => node.tagName === "button");
const calls = [];
setLink({ send: (text) => { calls.push(JSON.parse(text).command); return true; } });
const meta = (more = {}) => ({ id: "c", folders: ["/work"], pick: { connector: "code", model: "model" }, ...more });
S.config = { default_mode: "full" };
S.welcomed = true;
S.connectors = [{ config: { id: "code", kind: "chatgpt-account" }, modes: ["supervised", "full"] }];

test("permissions only choose permissions; Agent reaches limits and Python without a folder", () => {
  for (const folders of [["/work"], []]) {
    S.list.set("c", meta({ folders }));
    openModes("c");
    assert.deepEqual(buttons().map((b) => b.attrs.role), ["menuitemradio"]);
    assert.equal(buttons()[0].attrs["aria-checked"], "true");
    assert.ok(!overlay.textContent.includes("python.enter"));
    buttons()[0].events.click();
    assert.equal(calls.at(-1).set_mode.mode, "full");
    openModes("c");
    assert.equal(buttons()[0].attrs["aria-checked"], "true");
    buttons()[0].events.click();
    assert.equal(calls.at(-1).set_mode.mode, "full");
  }

  openAgent("c");
  assert.equal(buttons().length, 4);
  assert.equal(buttons()[0].attrs.role, "menuitemcheckbox");
  assert.equal(buttons()[0].attrs["aria-checked"], "true");
  buttons()[0].events.click();
  assert.ok(calls.some((c) => c.set_review?.on === false));
  openAgent("c");
  assert.equal(buttons()[0].attrs["aria-checked"], "false");
  buttons()[0].events.click();
  assert.ok(calls.some((c) => c.set_review?.on === null));

  for (const folders of [["/work"], []]) {
    S.list.set("c", meta({ folders }));
    openAgent("c");
    assert.equal(buttons().length, 4);
    assert.ok(!buttons().some((b) => b.attrs.role === "menuitemradio"));
    buttons().find((b) => b.textContent === "subagents.settings").events.click();
    assert.ok(calls.some((c) => c.subagent_status?.id === "c"));
    assert.ok(overlay.textContent.includes("subagents.settings"));
    closeSheet();
  }
  stopRedrawForTests();
});

test("Python permissions explain Full access and never offer a false permission switch", () => {
  S.list.set("c", meta({ python_only: true, mode: "supervised" }));
  assert.equal(modeOf("c"), "full");
  assert.deepEqual(modesFor("c"), []);
  openModes("c");
  assert.equal(buttons().length, 0);
  assert.ok(overlay.textContent.includes("python.full"));
  assert.ok(!overlay.textContent.includes("python.leave"));
  openAgent("c");
  assert.equal(buttons().length, 1);
  assert.ok(overlay.textContent.includes("python.leave"));
  assert.ok(overlay.textContent.includes("python.codex_transport"));
  closeSheet();
  stopRedrawForTests();
});

test("the model list identifies the signed-in account below its name", () => {
  S.list.set("c", meta());
  S.connectors[0].usage = { identity: "work@example.test" };
  openPicker("c");
  assert.ok(overlay.textContent.includes("work@example.test"));
  const choices = buttons().filter((b) => b.attrs.role === "menuitemradio");
  assert.ok(choices.length > 0);
  choices[0].events.click();
  assert.equal(calls.at(-1).set_pick.pick.connector, "code");
  closeSheet();
  stopRedrawForTests();
});
