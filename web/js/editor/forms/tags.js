// A list of tags as chips (4.5, 4.5a): each chip has a button "Remove". A text field adds a tag with the Enter key or the button "Add".
// A tag has 1 to 64 characters. A tag that exists gives the error "This tag exists." The list has a limit (4.35).
// With `choices`, a select takes the place of the text field: a choice adds its value at once (the channels of a step, 30a.12).

import { button, el, uniqueId } from "../../ui.js";
import { iconBtn, linkError, setInactive } from "./controls.js";
import { limitText } from "./model.js";
import { checkTag } from "./rules.js";

/**
 * `get()` and `set(array)` read and write the array of texts. `testid` names the hooks: `<testid>`, `<testid>-input`, `<testid>-add`, `<testid>-<n>`.
 * Options of the choice list (30a.12): `choices()` gives [[value, text], ...]; `placeholder` is the first item of the select, and `selectLabel` its
 * name. The select hides at the limit. `chip(node, text)` adds the marks of a chip, `removeLabel(text)` names its "Remove", and `readOnly` shows
 * the chips with no "Remove" and no select.
 */
export function tagsEditor({ label, get, set, limit, testid, choices = null, placeholder = "", selectLabel = null, chip = null, removeLabel = null, readOnly = false }) {
  const root = el("div", { class: "field tags", dataset: { testid } });
  const labelId = uniqueId("tags");
  const input = choices
    ? el("select", { class: "input", id: labelId, dataset: { testid: `${testid}-input` }, ...(selectLabel ? { "aria-label": selectLabel } : {}) })
    : el("input", { class: "input", type: "text", spellcheck: "false", autocomplete: "off", id: labelId, dataset: { testid: `${testid}-input` } });
  const err = el("p", { class: "field-error", role: "alert", hidden: true });
  const show = linkError(input, err);
  const list = el("ul", { class: "tags__list", "aria-label": label });
  const addButton = button("Add", { dataset: { testid: `${testid}-add` }, on: { click: () => add() } }, "plus", { size: "sm" });
  const addRow = el("div", { class: "tags__add" }, input, ...(choices ? [] : [addButton]));

  function draw() {
    const tags = get();
    list.replaceChildren(...tags.map((t, i) => {
      const node = el("li", { class: "tags__chip", dataset: { testid: `${testid}-${i}` } }, el("span", { class: "tags__text", text: t }));
      if (chip) chip(node, t);
      if (!readOnly) {
        node.append(iconBtn(removeLabel ? removeLabel(t) : `Remove tag ${t}`, "close", () => {
          set(get().filter((_, k) => k !== i));
          show("");
          draw();
          input.focus();
        }, { testid: `${testid}-${i}-remove` }));
      }
      return node;
    }));
    if (choices) {
      input.replaceChildren(el("option", { value: "", text: placeholder }), ...choices().map(([v, text]) => el("option", { value: v, text })));
      input.value = "";
      addRow.hidden = readOnly || tags.length >= limit;
    } else setInactive(addButton, tags.length >= limit, limitText(limit, "tags"));
  }

  function add() {
    const text = input.value.trim();
    if (text === "") {
      show("");
      return;
    }
    const tags = get();
    const error = tags.length >= limit ? limitText(limit, "tags") : choices ? (tags.includes(text) ? "This tag exists." : "") : checkTag(text, tags);
    show(error);
    if (error) return;
    set([...tags, text]);
    input.value = "";
    draw();
  }

  if (choices) input.addEventListener("change", () => add());
  else {
    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        add();
      }
    });
    input.addEventListener("input", () => show(""));
  }
  draw();
  root.append(el("label", { class: choices ? "field__label visually-hidden" : "field__label", for: labelId, text: label }), list, addRow, err);
  // The node is the result, as before. The choice list reads its select and draws the chips again through two members of the node.
  root.tagsInput = input;
  root.redraw = draw;
  return root;
}
