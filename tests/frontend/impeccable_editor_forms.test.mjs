// SPDX-License-Identifier: MIT OR Apache-2.0
// The fixes of the editor forms of the Impeccable audit (Hune 0.6.2, lot E) on a fake DOM:
// B04 (the focus after "Remove step"), B06 (each error line is linked to its control), B13 (the head of an option group is in a heading)
// and B14 (a list of check boxes that scrolls is a named group).
import test from "node:test";
import assert from "node:assert/strict";
import { byId, click, installFakeDom, type } from "./fake_dom.mjs";

installFakeDom();
// The colour field calls classList.add: the fake DOM of this file gets a small one.
Object.defineProperty(Node.prototype, "classList", {
  get() {
    const names = () => this.className.split(/\s+/).filter(Boolean);
    return { add: (...c) => { this.className = [...new Set([...names(), ...c])].join(" "); }, contains: (c) => names().includes(c) };
  },
});
const controls = await import("../../web/js/editor/forms/controls.js");
const { createScope, textField, colorChoice, choiceField, checksField } = controls;
const { colorField, thresholdsEditor } = await import("../../web/js/editor/forms/colors_form.js");
const { mappingsForm } = await import("../../web/js/editor/forms/mappings.js");
const { tagsEditor } = await import("../../web/js/editor/forms/tags.js");
const { propertyControl } = await import("../../web/js/editor/forms/properties.js");
const { transformsForm } = await import("../../web/js/editor/forms/transforms.js");
const { optionGroup } = await import("../../web/js/editor/form.js");

// The node with this id under `root` (the fake DOM keeps an id as a property or as an attribute).
const nodeById = (root, id) => root.all().find((n) => n.id === id || n.getAttribute("id") === id) || null;
// The texts of the nodes that `aria-describedby` of `control` names.
const described = (root, control) => (control.getAttribute("aria-describedby") || "").split(" ").filter(Boolean).map((id) => nodeById(root, id)).filter(Boolean).map((n) => n.textContent);
// The error line that `control` names, with this text: B06 asks for one.
const linked = (root, control, text) => described(root, control).includes(text);
const host = (...nodes) => {
  const h = document.createElement("div");
  h.append(...nodes);
  return h;
};

test("B06: the helper linkError of controls.js gives the line an id, names it in aria-describedby and sets aria-invalid with the text", () => {
  assert.equal(typeof controls.linkError, "function", "controls.js exports linkError");
  const input = document.createElement("input");
  input.setAttribute("aria-describedby", "keys-1");
  const other = document.createElement("input");
  const err = document.createElement("p");
  const root = host(input, other, err);
  const show = controls.linkError([input, other], err);
  assert.ok(err.id, "the line has an id");
  assert.deepEqual(input.getAttribute("aria-describedby").split(" "), ["keys-1", err.id], "the old description stays");
  assert.equal(other.getAttribute("aria-describedby"), err.id);
  show("Bad.", other);
  assert.equal(err.textContent, "Bad.");
  assert.equal(err.hidden, false);
  assert.equal(other.getAttribute("aria-invalid"), "true", "the control with the fault");
  assert.equal(input.getAttribute("aria-invalid"), null, "the other control of a shared line");
  show("Also bad.");
  assert.equal(input.getAttribute("aria-invalid"), "true");
  assert.equal(other.getAttribute("aria-invalid"), "true");
  show("");
  assert.equal(err.hidden, true);
  assert.equal(input.getAttribute("aria-invalid"), null);
  assert.equal(other.getAttribute("aria-invalid"), null);
  assert.ok(linked(root, input, ""), "the link stays when the line is empty");
});

test("B06: a text field with no label (a slider value, a row of a list) links its error line", () => {
  const scope = createScope();
  const f = textField(scope, { ariaLabel: "Line width, value", testid: "lw", check: (v) => (v === "9999" ? "Use a whole number from 0 to 10." : ""), apply() {} });
  const root = host(f.node);
  type(scope, root, "lw", "9999");
  assert.equal(f.control.getAttribute("aria-invalid"), "true");
  assert.ok(linked(root, f.control, "Use a whole number from 0 to 10."), `described by ${JSON.stringify(described(root, f.control))}`);
  type(scope, root, "lw", "3");
  assert.equal(f.control.getAttribute("aria-invalid"), null);
});

test("B06: the colour choice links its error line to the text of the colour", () => {
  const scope = createScope();
  const c = colorChoice(scope, { value: "red", ariaLabel: "Mapping colour", testid: "mc", apply() {} });
  const root = host(c.node);
  type(scope, root, "mc-text", "nope");
  assert.equal(c.text.getAttribute("aria-invalid"), "true");
  assert.ok(linked(root, c.text, "A colour is a name, #rgb, #rrggbb, #rrggbbaa, rgb(...) or rgba(...)."), `described by ${JSON.stringify(described(root, c.text))}`);
});

test("B06: a choice with a value that no item has links its error to each radio input", () => {
  const c = choiceField({ label: "Mode", items: [["a", "A"], ["b", "B"]], value: "zz", apply() {} });
  const root = host(c.node);
  const radios = root.querySelectorAll("input");
  assert.equal(radios.length, 2);
  for (const r of radios) {
    assert.ok(linked(root, r, 'The value "zz" is not valid. Choose a value.'), `described by ${JSON.stringify(described(root, r))}`);
    assert.equal(r.getAttribute("aria-invalid"), "true");
  }
  c.set("a");
  for (const r of radios) assert.equal(r.getAttribute("aria-invalid"), null);
});

test("B14 and B06: a list of check boxes that scrolls is a group named by its legend, and its error is linked to the boxes", () => {
  const items = ["a", "b", "c", "d", "e", "f", "g"].map((v) => [v, v.toUpperCase()]);
  const c = checksField({ label: "Calculations", items, value: ["a"], apply() {}, testid: "calcs" });
  const root = host(c.node);
  const list = byId(root, "calcs-list");
  assert.equal(list.tabIndex, 0, "the list is a stop of the Tab key");
  assert.equal(list.getAttribute("role"), "group", "B14: the list has a role");
  const legend = root.querySelector("legend");
  const legendId = legend.id || legend.getAttribute("id");
  assert.ok(legendId, "B14: the legend has an id");
  assert.equal(list.getAttribute("aria-labelledby"), legendId, "B14: the legend names the list");
  c.error("Choose one calculation or more.");
  const boxes = list.querySelectorAll("input");
  for (const b of boxes) {
    assert.ok(linked(root, b, "Choose one calculation or more."), `described by ${JSON.stringify(described(root, b))}`);
    assert.equal(b.getAttribute("aria-invalid"), "true");
  }
  c.error("");
  for (const b of boxes) assert.equal(b.getAttribute("aria-invalid"), null);
});

test("B06: the colour field of the swatches links its error line", () => {
  const node = colorField("Fixed colour", "green", () => {});
  const root = host(node);
  const text = root.querySelector("input");
  text.value = "nope";
  text.dispatch("input");
  assert.equal(text.getAttribute("aria-invalid"), "true");
  assert.ok(linked(root, text, "A colour is a name, #rgb, #rrggbb, #rrggbbaa, rgb(...) or rgba(...)."), `described by ${JSON.stringify(described(root, text))}`);
});

const stepInput = (root, label) => root.querySelectorAll("input").find((n) => n.getAttribute("aria-label") === label);
const stepButton = (root, text) => root.querySelectorAll("button").find((n) => n.textContent === text);

test("B06: the thresholds mark the step that has the fault and link the shared error line", () => {
  const scope = createScope();
  const node = thresholdsEditor(scope, { value: { mode: "absolute", steps: [{ value: null, color: "green" }, { value: 50, color: "orange" }, { value: 80, color: "red" }] }, onCommit() {} });
  const root = host(node);
  const v1 = stepInput(root, "Step 1 value");
  v1.value = "abc";
  v1.dispatch("input");
  scope.flush();
  assert.equal(v1.getAttribute("aria-invalid"), "true", "the step with no number");
  assert.equal(stepInput(root, "Step 2 value").getAttribute("aria-invalid"), null, "a step with no fault");
  assert.ok(linked(root, v1, "Each step needs a number."), `described by ${JSON.stringify(described(root, v1))}`);
  v1.value = "90";
  v1.dispatch("input");
  scope.flush();
  const v2 = stepInput(root, "Step 2 value");
  assert.equal(v2.getAttribute("aria-invalid"), "true", "the step that does not go up");
  assert.equal(v1.getAttribute("aria-invalid"), null);
  assert.ok(linked(root, v2, "Step values must go up."));
  v1.value = "60";
  v1.dispatch("input");
  scope.flush();
  assert.equal(v2.getAttribute("aria-invalid"), null, "no fault: no mark");
});

test("B04: after Remove step the focus goes to the remove button at the same index, else to Add step", () => {
  const scope = createScope();
  const node = thresholdsEditor(scope, { value: { mode: "absolute", steps: [{ value: null, color: "green" }, { value: 50, color: "orange" }, { value: 80, color: "red" }] }, onCommit() {} });
  const root = host(node);
  const first = stepButton(root, "Remove step 1");
  first.focus();
  first.dispatch("click");
  assert.equal(document.activeElement && document.activeElement.textContent, "Remove step 1", "the next step takes the index 1");
  assert.ok(document.activeElement !== first && root.all().includes(document.activeElement), "a button of the new list");
  stepButton(root, "Remove step 1").dispatch("click");
  assert.equal(document.activeElement && document.activeElement.textContent, "Add step", "no step at that index: Add step");
});

test("B06: a mapping links its range error and its row error to the controls", () => {
  const scope = createScope();
  const state = { draft: [{ kind: "range", from: 0, to: 10, text: null, color: "red" }] };
  const root = mappingsForm(scope, { get: () => state.draft, set: (next) => { state.draft = next; } });
  const from = type(scope, root, "mapping-0-from", "20");
  assert.equal(from.getAttribute("aria-invalid"), "true", "the bound that the person changed");
  assert.ok(linked(root, from, "From must be at most To."), `described by ${JSON.stringify(described(root, from))}`);
  assert.equal(byId(root, "mapping-0-to").getAttribute("aria-invalid"), null);
  type(scope, root, "mapping-0-from", "5");
  assert.equal(from.getAttribute("aria-invalid"), null);
  // "No colour" and no text: the row needs one of them.
  const select = byId(root, "mapping-0-color");
  select.value = "";
  select.dispatch("change");
  assert.ok(linked(root, select, "A mapping needs a text or a colour."), `described by ${JSON.stringify(described(root, select))}`);
  assert.equal(select.getAttribute("aria-invalid"), "true");
});

test("B06: the tags editor links its error line to the input", () => {
  let tags = ["a"];
  const node = tagsEditor({ label: "Tags", get: () => tags, set: (next) => { tags = next; }, limit: 20, testid: "tags" });
  const root = host(node);
  const input = byId(root, "tags-input");
  input.value = "a";
  click(root, "tags-add");
  assert.equal(input.getAttribute("aria-invalid"), "true");
  assert.ok(linked(root, input, "This tag exists."), `described by ${JSON.stringify(described(root, input))}`);
});

test("B06: the footer calculations of an override link their error line to the boxes", () => {
  const scope = createScope();
  const out = propertyControl({ id: "footer", kind: "footer", label: "Footer calculations" }, { reducers: ["last_not_null"] }, { scope, id: "ov-footer", getSet: () => ({}), setValue() {} });
  const root = host(out.node);
  const box = root.querySelectorAll("input").find((n) => n.dataset.calc === "last_not_null");
  box.checked = false;
  box.dispatch("change", { target: box });
  assert.equal(box.getAttribute("aria-invalid"), "true");
  assert.ok(linked(root, box, "Choose 1 to 8 calculations."), `described by ${JSON.stringify(described(root, box))}`);
});

test("B06: the range of a filter and the group line of a sort link their error to the control that has the fault", () => {
  const scope = createScope();
  const state = { draft: [
    { kind: "filter_by_value", mode: "include", match: "all", filters: [{ field: "a", matcher: { kind: "range", from: 0, to: 10 } }] },
    { kind: "sort_by", sort: [{ field: "a", desc: false }, { field: "a", desc: true }] },
  ] };
  const root = transformsForm(scope, { get: () => state.draft, set: (next) => { state.draft = next; }, hints: () => ["a", "b"], queryCount: () => 1 });
  const from = type(scope, root, "transform-0-filter-0-matcher-from", "20");
  assert.equal(from.getAttribute("aria-invalid"), "true");
  assert.ok(linked(root, from, "From must be at most To."), `described by ${JSON.stringify(described(root, from))}`);
  const desc = click(root, "transform-1-sort-0-desc");
  assert.equal(desc.getAttribute("aria-invalid"), "true", "the switch that makes the key twice");
  assert.ok(linked(root, desc, "This key is in the list twice."), `described by ${JSON.stringify(described(root, desc))}`);
});

test("B13: the head button of an option group is inside a heading", () => {
  const section = optionGroup({ key: "k", title: "Standard options", open: new Map(), children: [] });
  const head = section.querySelector(".ogroup__head");
  assert.ok(head, "the head button");
  assert.equal(head.parent.tag, "h3", "the button is in an h3");
  assert.ok(head.parent.className.split(" ").includes("ogroup__h"), "the heading has the class ogroup__h");
});
