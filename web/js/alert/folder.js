// The Folder field of the tab Builder (30a.12a, 22.17, D194): a text field with the folders of the store as suggestions. It has no select and no row
// "Create folder". A name that matches no folder is the name of a new folder, which the page makes at the save (the two requests of 30a.15).
// The workspace loads this module with the editor, with import() only (30a.1 rule 4).
//
// The module has two parts. The pure functions have no DOM access: the id that a name gives, the match with the folders, the state of the field and
// the filter of the suggestions. The view makes the field with the keys of a combobox.

import { el, icon, uniqueId } from "../ui.js";
import { LIMITS } from "./builder_model.js";

/** The grammar of a folder id (4.3, 22.17 rule 6). */
export const FOLDER_ID = /^[a-z0-9][a-z0-9-]{0,39}$/;
/** The most characters of the title of a folder (4.41). */
export const FOLDER_TITLE_MAX = 256;

/** The texts of the field (30a.12a, 30a.21). */
export const FOLDER_TEXTS = Object.freeze({
  placeholder: "Write a name or choose a folder",
  help: "An alert needs a folder. The folder is the group of the alert: a right on a folder covers its alerts.",
  isNew: "A new folder is made when you save the alert.",
  noId: "The name needs a letter or a digit.",
  tooLong: (max) => `The id would be longer than ${max} characters. Use a shorter name.`,
  titleLong: `The name has more than ${FOLDER_TITLE_MAX} characters. Use a shorter name.`,
  exists: (title) => `A folder with this id exists: ${title}.`,
  raced: (id) => `Another person just created ${id}. Choose it.`,
  createdThenFailed: (reason) => `The folder exists now. The alert was not saved: ${reason}.`,
  needsDashboardWrite: "Creating a folder needs dashboard.write.",
  noRight: (title) => `You cannot save an alert in ${title}.`,
});

/**
 * The id that a name gives (22.17 rule 6): the name in lower case, with the accents removed (the page shows `equipe-reseau-securite` for
 * `Équipe réseau & sécurité`, B814), each run of characters outside `a` to `z` and `0` to `9` as one `-`, and no `-` at the two ends. The result can be
 * empty or longer than the limit: the caller checks it with `folderState`. It never cuts the id, because a cut id could look like another folder.
 */
export function deriveFolderId(name) {
  return String(name ?? "").toLowerCase().normalize("NFD").replace(/\p{M}+/gu, "").replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "");
}

/** The folder that the name matches (22.17 rule 6): the name equals its id or its title, with no case. The first one in the order of `folders`, or null. */
export function matchFolder(name, folders) {
  const n = String(name ?? "").trim().toLowerCase();
  if (n === "") return null;
  return (folders || []).find((f) => f.id.toLowerCase() === n || String(f.title ?? "").toLowerCase() === n) || null;
}

/** True when the reader can save an alert in the folder (30a.12a): `access.write` and not read-only. */
export const canWriteIn = (folder) => Boolean(folder && folder.access && folder.access.write === true && !folder.read_only);

/**
 * The state of the field for a name (30a.12a, 22.17 rule 6): `{ kind }` with
 * - `empty`: no text.
 * - `existing`: the name equals the id or the title of a folder. `folder` is that folder.
 * - `clash`: the id of the name equals the id of a folder: the page uses that folder, and the line says so. `folder` is that folder.
 * - `new`: no folder matches. `id` is the derived id and `title` is the name, with no space at the ends.
 * - `error`: `error` is `no_id`, `too_long` or `title_long`, and `message` is the text of 30a.21.
 * An existing or clashing folder that the reader cannot write in has `kind` `no_right` and its `folder`.
 * `idChars` is the longest id (`folder_id_chars` of the session).
 */
export function folderState(name, folders, idChars = LIMITS.folderIdChars) {
  const text = String(name ?? "").trim();
  if (text === "") return { kind: "empty" };
  const found = matchFolder(text, folders);
  if (found) return canWriteIn(found) ? { kind: "existing", folder: found } : { kind: "no_right", folder: found, message: FOLDER_TEXTS.noRight(found.title || found.id) };
  const id = deriveFolderId(text);
  if (id === "") return { kind: "error", error: "no_id", message: FOLDER_TEXTS.noId };
  if (id.length > idChars) return { kind: "error", error: "too_long", message: FOLDER_TEXTS.tooLong(idChars) };
  const same = (folders || []).find((f) => f.id === id);
  if (same) return canWriteIn(same) ? { kind: "clash", folder: same, message: FOLDER_TEXTS.exists(same.title || same.id) } : { kind: "no_right", folder: same, message: FOLDER_TEXTS.noRight(same.title || same.id) };
  if ([...text].length > FOLDER_TITLE_MAX) return { kind: "error", error: "title_long", message: FOLDER_TEXTS.titleLong };
  return { kind: "new", id, title: text };
}

/**
 * The suggestions for a text (30a.12a): the folders that the reader can write in, whose title or id holds the text with no case, in the order of
 * `folders`. Each item has `folder`, `titleParts` and `idParts`: lists of `{ text, bold }` for the part that matches. An empty text keeps each folder.
 */
export function suggestions(text, folders) {
  const q = String(text ?? "").trim().toLowerCase();
  const parts = (value) => {
    const s = String(value ?? "");
    if (q === "") return [{ text: s, bold: false }];
    const at = s.toLowerCase().indexOf(q);
    if (at < 0) return [{ text: s, bold: false }];
    return [{ text: s.slice(0, at), bold: false }, { text: s.slice(at, at + q.length), bold: true }, { text: s.slice(at + q.length), bold: false }].filter((p) => p.text !== "");
  };
  return (folders || []).filter(canWriteIn).filter((f) => q === "" || String(f.title ?? "").toLowerCase().includes(q) || f.id.toLowerCase().includes(q))
    .map((folder) => ({ folder, titleParts: parts(folder.title || folder.id), idParts: parts(folder.id) }));
}

/**
 * The two requests of the save with a new folder (30a.15, 22.17 rule 5): the folder first, then the alert. `makeFolder({ id, title })` is the
 * request `POST /api/folders`, `saveAlert()` is the create or the move. A folder that exists already (`created`) is not made again. The result is
 * `{ folder: "made" | "kept", alert }`, or it throws the error of the failed request with `step` 1 or 2 in `error.step`.
 */
export async function saveWithFolder({ folder, created, makeFolder, saveAlert }) {
  if (folder && !created) {
    try {
      await makeFolder({ id: folder.id, title: folder.title });
    } catch (error) {
      if (error && typeof error === "object") error.step = 1;
      throw error;
    }
  }
  try {
    return { folder: folder && !created ? "made" : "kept", alert: await saveAlert() };
  } catch (error) {
    if (error && typeof error === "object") error.step = 2;
    throw error;
  }
}

// --- the view ------------------------------------------------------------------------------------------------------------------------------

const partNodes = (parts) => parts.map((p) => (p.bold ? el("b", { text: p.text }) : p.text));
const ROWS = 6;

/**
 * The Folder field. `opts`:
 * - `folders()`: the folders of the store, as `GET /api/folders` gives them.
 * - `counts(id)`: the count of alerts of a folder.
 * - `value()`: the chosen folder `{ id, title, isNew, created }`, or null. A value gives a chip in the place of the text field.
 * - `text()` and `onText(text)`: the text that the author typed and did not pick.
 * - `idChars`: the longest id (`folder_id_chars`). `readOnly`: no change.
 * - `onResolve(state, text, commit)`: the state of `folderState` for the text. `commit` is true after a pick, Enter or blur.
 * - `onClear()`: the cross of the chip.
 * - `note()`: the callout `{ level, text }`, or null.
 * It gives `{ node, control, msg, paint() }`. The text field is one element for the life of the field, so the page registers it once for its
 * problems: it gets `aria-invalid` and the dashed edge. The chip hides it.
 */
export function folderField(opts) {
  const id = uniqueId("folder");
  const ui = { text: opts.text ? opts.text() : "", open: false, active: 0, list: [] };
  const rights = () => opts.folders() || [];
  const stateOf = () => (ui.text.trim() === "" ? { kind: "empty" } : folderState(ui.text, rights(), opts.idChars));

  const input = el("input", { class: "input fcombo__in", id: `${id}-in`, type: "text", role: "combobox", autocomplete: "off", spellcheck: "false", placeholder: FOLDER_TEXTS.placeholder,
    "aria-expanded": "false", "aria-controls": `${id}-list`, "aria-autocomplete": "list", "aria-describedby": `${id}-help ${id}-line`, dataset: { testid: "alert-folder" } });
  input.value = ui.text;
  input.readOnly = Boolean(opts.readOnly);
  const list = el("ul", { class: "fcombo__list", id: `${id}-list`, role: "listbox", "aria-label": "Folders", hidden: true, dataset: { testid: "alert-folder-list" } });
  const combo = el("div", { class: "fcombo" }, input, list);
  const chipBox = el("div", { class: "fcombo__chip", hidden: true });
  const label = el("label", { class: "field__label", for: `${id}-in`, text: "Folder" });
  const msg = el("p", { class: "ab-msg", id: `${id}-msg`, hidden: true });
  const line = el("p", { class: "ab-folder__line", id: `${id}-line`, role: "status", hidden: true, dataset: { testid: "alert-folder-line" } });
  const help = el("span", { class: "field__hint", id: `${id}-help`, text: FOLDER_TEXTS.help });
  const callout = el("div", { class: "callout", role: "alert", hidden: true, dataset: { testid: "alert-folder-callout" } });
  const root = el("div", { class: "field ab-folder", dataset: { testid: "alert-folder-field" } }, label, combo, chipBox, help, line, callout, msg);

  function chipNode(value) {
    const clear = el("button", { type: "button", class: "btn btn--ghost btn--sm btn--icon", "aria-label": "Clear the folder", "data-tooltip": "Clear the folder", dataset: { testid: "alert-folder-clear" }, on: { click: () => {
      ui.text = "";
      input.value = "";
      opts.onClear();
      paint();
      input.focus();
    } } }, icon("close", 16));
    return el("div", { class: "fchip", role: "group", "aria-label": `Folder ${value.title || value.id}`, dataset: { testid: "alert-folder-chip" } },
      icon("folder", 16), el("span", { class: "fchip__t", text: value.title || value.id }), el("span", { class: "fchip__sep", "aria-hidden": "true", text: "·" }), el("span", { class: "fchip__id", text: value.id }),
      ...(value.isNew ? [el("span", { class: "badge", text: value.created ? "Created" : "New" })] : []), el("span", { class: "fchip__sp" }), ...(opts.readOnly ? [] : [clear]));
  }

  function pick(folder) {
    ui.open = false;
    ui.text = "";
    input.value = "";
    opts.onText("");
    opts.onResolve({ kind: "existing", folder }, "", true);
    paint();
  }

  function paintList() {
    ui.list = suggestions(ui.text, rights());
    if (ui.active >= ui.list.length) ui.active = 0;
    const show = ui.open && ui.list.length > 0 && !opts.readOnly;
    list.hidden = !show;
    list.className = `fcombo__list${ui.list.length > ROWS ? " fcombo__list--scroll" : ""}`;
    input.setAttribute("aria-expanded", String(show));
    if (show) input.setAttribute("aria-activedescendant", `${id}-opt-${ui.active}`);
    else input.removeAttribute("aria-activedescendant");
    list.replaceChildren(...ui.list.map((item, i) => {
      const n = opts.counts(item.folder.id);
      const o = el("li", { class: `fopt${i === ui.active ? " is-active" : ""}`, role: "option", id: `${id}-opt-${i}`, "aria-selected": String(i === ui.active), dataset: { testid: "alert-folder-option", id: item.folder.id } },
        icon("folder", 16), el("span", { class: "fopt__t" }, ...partNodes(item.titleParts)), el("span", { class: "fopt__id" }, ...partNodes(item.idParts)), el("span", { class: "fopt__n", text: `${n} alert${n === 1 ? "" : "s"}` }));
      o.addEventListener("mousedown", (event) => {
        event.preventDefault();
        pick(item.folder);
      });
      return o;
    }));
  }

  // The line under the field: what a new name does, or that an id exists. The errors have their own line, which the page shows at the place of the
  // field (30a.13), so the field never writes the same text two times.
  function paintLine(value) {
    const state = value ? null : stateOf();
    let text = "";
    if (value && value.isNew) text = value.created ? "" : FOLDER_TEXTS.isNew;
    else if (state && state.kind === "new") text = `${FOLDER_TEXTS.isNew} The id is ${state.id}.`;
    else if (state && state.kind === "clash") text = state.message;
    line.hidden = text === "";
    line.textContent = text;
    const note = opts.note ? opts.note() : null;
    callout.replaceChildren();
    callout.hidden = !note;
    callout.className = `callout callout--${note ? note.level : "info"} ab-folder__callout`;
    if (note) callout.append(icon(note.level === "error" ? "error" : "warning", 16), el("div", { class: "callout__text", text: note.text }));
  }

  function paint() {
    const value = opts.value();
    chipBox.hidden = !value;
    combo.hidden = Boolean(value);
    chipBox.replaceChildren(...(value ? [chipNode(value)] : []));
    if (!value) {
      if (document.activeElement !== input) input.value = ui.text;
      paintList();
    }
    paintLine(value);
  }

  input.addEventListener("focus", () => {
    if (opts.readOnly) return;
    ui.open = true;
    paint();
  });
  input.addEventListener("input", () => {
    ui.text = input.value;
    ui.open = true;
    ui.active = 0;
    opts.onText(ui.text);
    opts.onResolve(stateOf(), ui.text, false);
    paint();
  });
  input.addEventListener("blur", () => {
    ui.open = false;
    // A pick shows the chip and hides the field: the hidden field loses the focus, and its empty text must not clear the pick.
    if (opts.value()) return;
    const s = stateOf();
    opts.onResolve(s, ui.text, true);
    paint();
  });
  input.addEventListener("keydown", (event) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (!ui.list.length) return;
      ui.open = true;
      ui.active = (ui.active + (event.key === "ArrowDown" ? 1 : -1) + ui.list.length) % ui.list.length;
      paintList();
      const row = list.querySelector(".fopt.is-active");
      if (row && row.scrollIntoView) row.scrollIntoView({ block: "nearest" });
    } else if (event.key === "Enter") {
      event.preventDefault();
      // Enter picks the active row. With no row, the text is the name of a folder (22.17 rule 6).
      if (ui.open && ui.list.length) pick(ui.list[ui.active].folder);
      else {
        opts.onResolve(stateOf(), ui.text, true);
        paint();
      }
    } else if (event.key === "Escape" && ui.open) {
      event.preventDefault();
      event.stopPropagation();
      ui.open = false;
      paintList();
    }
  });

  paint();
  return {
    node: root,
    control: input,
    msg,
    /** Draws the field again for a new value or a new note. */
    paint,
    /** The state of the typed text, for the page. */
    state: stateOf,
  };
}
