// The tab Builder of the workspace of an alert (30a.9 to 30a.15): the layout, the draft, the query area, the expression cards, the options
// pane, the problems and the live validation, the JSON view, the Dry run, Save, the versions, the diff, the conflicts and the stored draft.
// The workspace (alert/workspace.js) loads this module with import() only (30a.1 rule 4, 9.30).
//
// The interface with the workspace (one interface, the same in both modules): `mountBuilder(host)` gives
// { el, destroy(), hasChanges(), removeDraft(), applyControl(answer) }. The workspace puts `el` in the tab panel. `hasChanges()` is true while
// the draft differs from its base (the leave question, 30a.15). `removeDraft()` removes the stored draft and stores no more: the workspace
// calls it before a leave with "Discard and leave" and after a delete (10.8). `applyControl(answer)` takes the answer of the control route
// after Disable or Enable of the title row, so a later Save sends the new etag (30.9, 30a.15).
// The members of `host`:
// - `alert`: the answer of `GET /api/alerts/{uid}` (30.6) of a saved alert, with `document`, `etag`, `version`, `folder`, `access`,
//   `read_only`, `updated_at` and `updated_by`; or null for a new alert. The workspace mounts the builder after this read.
// - `item`: the list item of the alert (30.4), for its `unknown_channels`, or null.
// - `newFolder`: the folder of `#new=<folder id>`, or null.
// - `session`: the answer of `GET api/session` (6.10, 30.18): `subject`, `editing` and `alerting` (`min_interval_ms`, `parse_limits`).
// - `folders`: the member `folders` of `GET /api/alerts` (30.4).
// - `api`: the routes of section 30 with the names of alert/api.js. Each one gives a promise of the answer, or throws the error of 6.7
//   ({ status, code, message, extra }): validateAlert(body, signal), dryRunAlert(body, signal), runQuery(body, signal), createAlert(body, saveId),
//   saveAlert(uid, body, etag, saveId), moveAlert, restoreAlert and controlAlert (uid, body, etag, saveId), alert(uid),
//   alertVersions(uid, { limit, after }), alertVersion(uid, n), querySources() for `GET api/sources` (6.22), channels() for `GET /api/channels`,
//   channelTargets(name), findChat(name, q), channelSends(name, { limit, result }) and testChannel(name, body) for the destinations (30.17),
//   folders() for `GET /api/folders` and makeFolder({ id, title }) for `POST /api/folders` (22.17).
// - `chart`: { draw(node, input) } draws the chart of a Dry run of a saved alert in the result card (30a.14 rule 10). `input` is { at, ref,
//   series, unit, steps }: `series` is [{ key, points: [[ms, value]] }], the frame of the query that feeds the condition after the
//   long-to-wide of 9.22 (rule 9).
// - `onDryRun(input)`: for a new alert, the chart of the workspace draws the Dry run, or "No values yet" for null (30a.14 rule 10).
// - `onSaved({ created, uid, folder, etag, version, document })`: after a save, a move or a restore. After a create the workspace replaces
//   the address with `#alert=<uid>` (30a.15).
// - `onControl(answer)`: after the switch "Enabled" of a saved alert sent the control route (30.9).
// - `onLeave()`: "Discard changes" of a new alert: the workspace shows the alerts page.

import { button, copyText, el, icon, notify, uniqueId } from "../ui.js";
import { assetUrl } from "../config.js";
import { saveTextFile } from "../export_file.js";
import { loadEditorCss } from "../editor/form.js";
import { createScope, textField } from "../editor/forms/controls.js";
import { checkTimeFrom, checkTimeShift } from "../editor/forms/rules.js";
import { SOURCE_KINDS, createQueryArea, kindOf } from "../editor/query_area.js";
import { firstFreeRef, setAt } from "../editor/query_ops.js";
import { createJsonArea } from "../editor/json_area.js";
import { locatePointer, prettyJson, scanJson } from "../editor/json_check.js";
import { renderDiff } from "../editor/diff_view.js";
import { makeRecord, makeSaveId, resumeNotice, sameJson } from "../editor/draft.js";
import { ALERT_DRAFT_PREFIX, discardedNotice, readStored, removeStored, storedKey, writeStored } from "../editor/draft_store.js";
import { SaveAttempt, classifySaveError, conflictKind, draftFileName, savedText } from "../editor/save_logic.js";
import { showDraftPanel } from "../editor/conflict.js";
import {
  LIMITS, canonicalOrder, checkBody, clockTime, draftStateText, dropCondition, itemName, limitsOf, newDraft, readAlertRecord, refItems, refTypes, renameRef,
  alertFilePath, restoreQuestion, saveNeeds, shortTime, typeWords, versionFile, versionsText, withFormat, withRefItems, draftUid,
} from "./builder_model.js";
import { cardOf, errorLine, groupOf, isRequired, parentPlace, pointerParts, problemCountText, problemOrder, requiredLine, saveState } from "./model.js";
import { optionsPane } from "./options.js";
import { expressionsSection } from "./expressions.js";
import { createDryRun } from "./dry_run.js";
import { createRunQuery } from "./run_query.js";
import { createDestinations } from "./destinations.js";
import { FOLDER_TEXTS, saveWithFolder } from "./folder.js";
import { DEFAULT_MAX_LISTED, lengthProblems, messageSection, templateProblems } from "./message.js";

const fill = (bytes) => crypto.getRandomValues(bytes);
const DURATION = /^([1-9][0-9]{0,8})(ms|s|m|h|d)$/;
const DURATION_MS = { ms: 1, s: 1000, m: 60000, h: 3600000, d: 86400000 };

let cssLoaded = false;
// The style sheet of the builder, after the style sheets of the editor (10.3).
function loadBuilderCss() {
  if (cssLoaded) return;
  cssLoaded = true;
  document.head.append(el("link", { rel: "stylesheet", href: assetUrl("css/alert-builder.css") }));
}

/** Mounts the tab Builder. See the head of this module for `host`. */
export function mountBuilder(host) {
  loadEditorCss();
  loadBuilderCss();
  const { api, session } = host;
  const scope = createScope();
  const alert = host.alert;
  const S = {
    isNew: !alert,
    base: alert,
    baseDoc: canonicalOrder(alert ? alert.document : newDraft()),
    baseFolder: alert ? alert.folder : host.newFolder || null,
    draft: null,
    folder: null,
    // The Folder field (30a.12a): `folderNew` is the folder that the save makes, `folderText` the text that the author did not pick, `folderChip` true
    // when the field shows the chip, `folderErr` the error of the text, `folderNote` the callout, and `made` the folders that this page made.
    folderNew: null,
    folderText: "",
    folderChip: false,
    folderErr: null,
    folderNote: null,
    made: [],
    jsonText: null,
    jsonView: false,
    switchError: "",
    problems: [],
    lastAnswerAt: null,
    checkFailing: false,
    canonical: null,
    hidden: new Set(),
    dryRunState: { result: null, older: false, draftAt: "" },
    runState: { answer: null, error: null, running: null, tab: "table", controller: null, repaint: () => {} },
    compare: null,
    conflict: null,
    uidEdited: false,
    sources: null,
    channels: [],
    open: new Map(),
    cursor: -1,
    saving: false,
    storageWarned: false,
  };
  S.draft = S.baseDoc;
  S.folder = S.baseFolder;
  S.folderChip = Boolean(S.folder);
  const attempt = new SaveAttempt(fill);
  const moveAttempt = new SaveAttempt(fill);
  // A read-only alert is a file only on a volume. A read-only PostgreSQL store has no file, so it has no File line and no menu of a file.
  const readOnlyFile = Boolean(alert && alert.read_only) && !(session && session.backend === "postgres");
  const canWrite = S.isNew || Boolean(alert.access && alert.access.write === true && !alert.read_only);
  const readOnly = !canWrite;
  const canControl = Boolean(alert && alert.access && alert.access.control === true && !alert.read_only);
  const uid = () => (S.isNew ? null : S.base.uid);
  const storeKey = () => draftUid(uid());
  const root = el("div", { class: "ab", dataset: { testid: "alert-builder" } });
  let validateTimer = 0;
  let validateController = null;
  let storeTimer = 0;
  let area = null;
  let json = null;
  let dry = null;
  let runq = null;
  let groups = {};
  let places = new Map();
  let lists = new Map();
  let derivedFns = [];
  let paintStateFn = () => {};
  let destroyed = false;
  let dropped = false;

  const notice = (text, level = "info") => notify({ level, text });
  const dests = createDestinations({ api, channels: () => S.channels, draft: () => S.draft, onGone: () => paintStateFn() });
  const changed = () => S.jsonText !== null || !sameJson(S.draft, S.baseDoc) || S.folder !== S.baseFolder;
  const folders = () => [...(host.folders || []), ...S.made];
  const titleOf = (id) => {
    const f = folders().find((x) => x.id === id);
    return f ? f.title || f.id : S.folderNew && S.folderNew.id === id ? S.folderNew.title : id;
  };
  // The folder that the requests of validate, Dry run and Run query name: they need an existing folder or the uid (30.10). A new folder does not exist yet,
  // so a writable folder of the store stands in for it. With none, the page sends no such request.
  const folderParam = () => {
    if (!(S.folderNew && !S.folderNew.created)) return S.folder;
    const f = folders().find((x) => x.access && x.access.write === true && !x.read_only);
    return f ? f.id : null;
  };
  const title = () => (S.base && S.base.document && S.base.document.title) || (S.base && S.base.uid) || "The alert";
  const kindWord = (sourceId) => SOURCE_KINDS[kindOf(S.sources || [], sourceId)] || "";

  // --- problems (30a.13) ---------------------------------------------------------------------------------------------------------------

  function jsonError() {
    if (S.jsonText === null) return null;
    const scan = scanJson(S.jsonText);
    const fault = scan.errors.find((e) => e.line) || scan.errors[0];
    // The text of a member that occurs two times is the text of 30a.21, with the name of the member (the end of its pointer, 6.13).
    const member = (pointer) => String(pointer || "").split("/").pop().replaceAll("~1", "/").replaceAll("~0", "~");
    if (fault) return { line: fault.line || 1, column: fault.column || 1, message: fault.code === "duplicate_member" ? `member ${member(fault.pointer)} is given 2 times` : fault.message, code: fault.code };
    if (!scan.value || typeof scan.value !== "object" || Array.isArray(scan.value)) return { line: 1, column: 1, message: "The JSON must be an object.", code: "syntax" };
    return null;
  }

  // The problems of the page (30a.13): the folder of a new alert is not a member of the document, so the page tells it (22.17).
  // The page checks the Message and the Line of each series itself, with the grammar and the worst-case size of the server (30a.12b), so a red counter
  // blocks Save at once. The server gives the same errors again: an item of the server with the pointer and the code of a local item is not shown twice.
  function messageProblems() {
    if (readOnly) return [];
    const limits = limitsOf(session);
    const types = new Map(S.channels.map((c) => [c.name, c.type]));
    const names = [];
    for (const step of Array.isArray(S.draft.notify) ? S.draft.notify : []) {
      for (const item of step && Array.isArray(step.channels) ? step.channels : []) {
        const name = itemName(item);
        if (name && !names.includes(name) && types.has(name)) names.push(name);
      }
    }
    const bad = ["message", "series_line"].flatMap((m) => templateProblems(m, S.draft[m], limits));
    const long = lengthProblems(S.draft, names.map((name) => ({ name, type: types.get(name) })));
    return [...bad, ...long].map((p) => ({ pointer: p.pointer, code: p.code, message: p.message, line: p.line, column: p.column, place: `message/${p.pointer.slice(1)}` }));
  }

  function localProblems() {
    if (readOnly) return [];
    const out = [];
    if (S.folderErr) out.push({ pointer: "/folder", code: "", message: S.folderErr.message, line: null, column: null, place: "option/folder" });
    else if (!S.folder) out.push({ pointer: "/folder", code: "missing_member", message: "", line: null, column: null, place: "option/folder", word: "a folder" });
    return [...out, ...messageProblems()];
  }

  const allProblems = () => {
    const local = localProblems();
    const mine = new Set(local.map((p) => `${p.pointer}\u0000${p.code}`));
    return problemOrder([...local, ...S.problems.filter((p) => !mine.has(`${p.pointer}\u0000${p.code}`))], S.draft, { isNew: S.isNew });
  };
  const badPointers = () => new Set(S.problems.filter((p) => !isRequired(p)).map((p) => p.pointer));
  const types = () => refTypes(S.draft, badPointers());

  function register(place, control, msg) {
    places.set(place, { control, msg });
    if (control && msg) {
      const ids = (control.getAttribute("aria-describedby") || "").split(" ").filter(Boolean);
      if (!ids.includes(msg.id)) control.setAttribute("aria-describedby", [...ids, msg.id].join(" "));
    }
  }
  const has = (place) => places.has(place) || lists.has(place);
  function resolve(place) {
    let p = place;
    while (p && !has(p)) p = parentPlace(p);
    return p || "document";
  }

  function paintProblems() {
    for (const { control, msg } of places.values()) {
      if (control) {
        control.classList.remove("ab-required");
        control.removeAttribute("aria-invalid");
      }
      if (msg) {
        msg.hidden = true;
        msg.textContent = "";
        msg.className = "ab-msg";
      }
    }
    const buckets = new Map();
    const all = allProblems();
    for (const item of all) {
      const place = resolve(item.place);
      const at = places.get(place);
      if (at && at.control) {
        if (isRequired(item)) at.control.classList.add("ab-required");
        else at.control.setAttribute("aria-invalid", "true");
      }
      const card = cardOf(place);
      const listKey = card && lists.has(card) ? card : lists.has(place) ? place : null;
      if (at && at.msg && !card) {
        at.msg.hidden = false;
        at.msg.classList.add(isRequired(item) ? "ab-msg--required" : "ab-msg--error");
        at.msg.textContent = isRequired(item) ? "Required." : errorLine(item, { pointer: false });
        continue;
      }
      const key = listKey || (lists.has("document") ? "document" : null);
      if (!key) continue;
      if (!buckets.has(key)) buckets.set(key, []);
      buckets.get(key).push(item);
    }
    for (const [key, list] of lists) {
      const items = buckets.get(key) || [];
      const lines = [];
      const req = requiredLine(items);
      if (req) lines.push(el("li", { class: "ab-problem ab-problem--required" }, icon("warning", 14), el("span", { text: req })));
      for (const item of items.filter((x) => !isRequired(x))) {
        lines.push(el("li", { class: "ab-problem ab-problem--error" }, icon("error", 14), el("span", {}, `${item.message} `, el("code", { text: item.code }), item.pointer ? ` ${item.pointer}` : "")));
      }
      list.replaceChildren(...lines);
      list.hidden = lines.length === 0;
    }
    // The badge of a group: its count of errors, else of required members (30a.12).
    const counts = {};
    for (const item of all) {
      const g = groupOf(resolve(item.place));
      if (!g) continue;
      counts[g] = counts[g] || { errors: 0, required: 0 };
      counts[g][isRequired(item) ? "required" : "errors"] += 1;
    }
    for (const [key, section] of Object.entries(groups)) {
      const c = counts[key];
      section.setBadge(!c ? "" : c.errors ? `${c.errors} error${c.errors === 1 ? "" : "s"}` : `${c.required} required`);
      const b = section.querySelector(".ogroup__head .badge");
      if (b) b.className = `badge ${c && c.errors ? "badge--error" : "badge--warn"}`;
    }
    if (area) area.mark();
    if (json) {
      const scan = scanJson(json.area.input.value);
      json.area.setProblems(scan.positions.size ? S.problems.map((p) => ({ line: lineOf(json.area.input.value, locatePointer(scan.positions, p.pointer)), kind: isRequired(p) ? "required" : "error" })) : []);
    }
    paintStateFn();
  }

  const lineOf = (text, index) => text.slice(0, index).split("\n").length;

  // F8 and the problem count: the next problem in the order of the page (30a.13 rule 6). A closed group opens for it. The place flashes.
  function nextProblem() {
    const all = allProblems();
    if (!all.length) return;
    S.cursor = (S.cursor + 1) % all.length;
    const item = all[S.cursor];
    if (S.jsonView && json) {
      const text = json.area.input.value;
      const scan = scanJson(text);
      const at = scan.positions.size ? locatePointer(scan.positions, item.pointer) : 0;
      json.area.input.focus();
      json.area.input.setSelectionRange(at, at);
      return;
    }
    const place = resolve(item.place);
    const g = groupOf(place);
    if (g && groups[g]) {
      const head = groups[g].querySelector(".ogroup__head");
      if (head && head.getAttribute("aria-expanded") !== "true") head.click();
    }
    const at = places.get(place);
    const card = cardOf(place);
    const target = (at && at.control) || (card && lists.get(card)) || lists.get(place) || root;
    flash(target);
  }

  function flash(target) {
    if (!target.matches("input, select, textarea, button, [tabindex]")) target.setAttribute("tabindex", "-1");
    target.focus();
    target.scrollIntoView({ block: "nearest" });
    target.classList.remove("ab-flash");
    void target.offsetWidth;
    target.classList.add("ab-flash");
  }

  // --- live validation (30a.13 rules 1 and 2) -------------------------------------------------------------------------------------------

  function scheduleValidate(delay = 1000) {
    if (readOnly) return;
    clearTimeout(validateTimer);
    validateTimer = setTimeout(validate, delay);
  }

  async function validate() {
    if (destroyed || readOnly || S.jsonText !== null) return;
    if (S.isNew && !folderParam()) return;
    if (validateController) validateController.abort();
    const controller = new AbortController();
    validateController = controller;
    const document = S.draft;
    try {
      const answer = await api.validateAlert(checkBody({ uid: uid(), folder: folderParam(), document }), controller.signal);
      if (controller.signal.aborted || destroyed) return;
      S.problems = Array.isArray(answer.errors) ? answer.errors : [];
      S.canonical = answer.valid && sameJson(document, S.draft) ? answer.canonical : null;
      S.lastAnswerAt = Date.now();
      S.checkFailing = false;
    } catch (error) {
      if ((error && error.name === "AbortError") || controller.signal.aborted || destroyed) return;
      S.checkFailing = true;
    }
    paintProblems();
  }

  // The problems of a refused save or Dry run (`422 invalid_document`) show at their places, as the answer of validate does.
  function showServerProblems(errors) {
    S.problems = errors;
    S.lastAnswerAt = Date.now();
    paintProblems();
  }

  // The problems of a refused Run query (`422 invalid_document`, pointers `/queries/<index>/...`) replace the problems of that query only.
  function showQueryProblems(index, errors) {
    const own = `/queries/${index}`;
    S.problems = [...S.problems.filter((p) => p.pointer !== own && !String(p.pointer).startsWith(`${own}/`)), ...errors];
    S.lastAnswerAt = Date.now();
    paintProblems();
  }

  // --- the stored draft (10.8, 30a.15) -------------------------------------------------------------------------------------------------

  function record() {
    return { ...makeRecord({ baseEtag: S.base ? S.base.etag : null, baseVersion: S.base ? S.base.version : 0, subject: session.subject, folder: S.folder, document: S.draft, now: Date.now() }), json_text: S.jsonText };
  }

  function store() {
    clearTimeout(storeTimer);
    if (readOnly || destroyed || dropped) return;
    if (!changed()) {
      removeStored(storeKey(), ALERT_DRAFT_PREFIX);
      return;
    }
    if (!writeStored(storeKey(), record(), ALERT_DRAFT_PREFIX) && !S.storageWarned) {
      S.storageWarned = true;
      notify({ level: "warning", key: "alert-draft-storage", text: "Hune cannot keep your draft in this browser. Save soon." });
    }
  }
  const scheduleStore = () => {
    clearTimeout(storeTimer);
    storeTimer = setTimeout(store, 500);
  };

  function offerResume() {
    if (readOnly) return;
    const raw = readStored(storeKey(), ALERT_DRAFT_PREFIX);
    if (raw === null) return;
    const read = readAlertRecord(raw, uid(), session.subject);
    if (!read.draft) {
      removeStored(storeKey(), ALERT_DRAFT_PREFIX);
      discardedNotice(read.discard);
      return;
    }
    const text = resumeNotice(read.draft, S.base ? S.base.etag : null, (ms) => `${shortTime(ms)} UTC`, "alert");
    notify({
      level: "info",
      key: "alert-draft",
      text,
      actions: [
        { label: "Resume", onClick: (node) => {
          node.remove();
          S.draft = canonicalOrder(read.draft.document);
          setFolderId(read.draft.folder ?? S.folder);
          S.jsonText = read.draft.json_text ?? null;
          S.jsonView = S.jsonText !== null;
          afterChange();
          draw();
        } },
        { label: "Discard", onClick: (node) => {
          removeStored(storeKey(), ALERT_DRAFT_PREFIX);
          node.remove();
        } },
      ],
    });
  }

  const onStorage = (event) => {
    if (event.key === storedKey(storeKey(), ALERT_DRAFT_PREFIX) && event.newValue !== null) notify({ level: "warning", key: "alert-draft-tab", text: "This alert is open for edit in another tab." });
  };
  const onPageHide = () => {
    flushAll();
    store();
  };

  // --- changes of the draft ------------------------------------------------------------------------------------------------------------

  function afterChange() {
    attempt.reset();
    moveAttempt.reset();
    scheduleValidate();
    scheduleStore();
    for (const fn of derivedFns) fn();
    if (dry) dry.stale();
    if (runq) runq.refresh();
    paintStateFn();
  }

  /** Applies `fn` to the draft. `redraw` draws the builder again, and `focus` names the control that gets the focus (30a.20). */
  function change(fn, { redraw = false, focus = null } = {}) {
    const next = withFormat(canonicalOrder(fn(S.draft)));
    if (!sameJson(next, S.draft)) {
      S.draft = next;
      if (json && S.jsonView && !redraw) {
        json.area.input.value = prettyJson(S.draft);
        json.area.paint();
      }
      afterChange();
    }
    if (redraw) draw(focus);
  }

  // --- the Folder field (30a.12a, 30a.15) -----------------------------------------------------------------------------------------------

  let folderView = null;
  const folderChanged = () => {
    afterChange();
    scheduleValidate(0);
    paintProblems();
  };

  // The state of a typed name or of a pick (folder.js `folderState`) sets the folder of the draft. A name that matches no folder is a folder that the save makes.
  function resolveFolder(state, text, commit) {
    S.folderNote = null;
    const keep = S.folderNew && state.kind === "new" && S.folderNew.id === state.id ? S.folderNew : null;
    S.folderErr = state.kind === "error" || state.kind === "no_right" ? { message: state.message } : null;
    S.folderNew = null;
    if (state.kind === "existing" || state.kind === "clash") S.folder = state.folder.id;
    else if (state.kind === "new") {
      S.folder = state.id;
      S.folderNew = keep || { id: state.id, title: state.title, created: false };
    } else S.folder = null;
    S.folderChip = commit && Boolean(S.folder);
    S.folderText = S.folderChip ? "" : text;
    folderChanged();
  }

  // The folder of a resumed draft or of a conflict: an id that the store does not have is a new folder with the id as its title.
  function setFolderId(id) {
    S.folderNote = null;
    S.folderErr = null;
    S.folder = id || null;
    S.folderNew = id && !folders().some((f) => f.id === id) && id !== S.baseFolder ? { id, title: id, created: false } : null;
    S.folderChip = Boolean(S.folder);
    S.folderText = "";
  }

  function folderOptions() {
    return {
      folders,
      counts: (id) => ((host.items || []).filter((a) => a.folder === id).length),
      value: () => (S.folderChip && S.folder ? { id: S.folder, title: titleOf(S.folder), isNew: Boolean(S.folderNew), created: Boolean(S.folderNew && S.folderNew.created) } : null),
      text: () => S.folderText,
      onText: (t) => {
        S.folderText = t;
      },
      idChars: limitsOf(session).folderIdChars,
      readOnly,
      onResolve: resolveFolder,
      onClear: () => {
        S.folder = null;
        S.folderNew = null;
        S.folderErr = null;
        S.folderNote = null;
        S.folderChip = false;
        S.folderText = "";
        folderChanged();
      },
      note: () => S.folderNote,
    };
  }

  function flushAll() {
    scope.flush();
    if (area) area.flush();
  }

  // --- the query area (30a.10) ---------------------------------------------------------------------------------------------------------

  function queryRow(q, i) {
    const write = (key) => (t) => change((d) => withRefItems(d, (items) => setAt(items, i, { [key]: t })));
    const range = textField(scope, { label: "Range", value: typeof q.time_from === "string" ? q.time_from : "", mono: true, placeholder: "now-10m", testid: `alert-query-${i}-range`,
      check: checkTimeFrom, apply: (t) => write("time_from")(t === "" ? undefined : t) });
    range.control.title = "The range of the query: now-10m, now/d";
    const shift = textField(scope, { label: "Shift", value: typeof q.time_shift === "string" ? q.time_shift : "", mono: true, testid: `alert-query-${i}-shift`,
      check: checkTimeShift, apply: (t) => write("time_shift")(t === "" ? undefined : t) });
    shift.control.title = "Empty: no shift. Or a time shift such as 1d.";
    const min = textField(scope, { label: "Min interval", value: typeof q.min_interval === "string" ? q.min_interval : "", mono: true, placeholder: "1ms", testid: `alert-query-${i}-min`,
      check: (t) => {
        const m = DURATION.exec(t);
        return t === "" || (m && Number(m[1]) * DURATION_MS[m[2]] <= 86400000) ? "" : "Use a duration of one unit from 1ms to 1d, for example 30s.";
      },
      apply: (t) => write("min_interval")(t === "" ? null : t) });
    min.control.title = "Minimum interval. Empty (1ms), or a duration from 1ms to 1d.";
    const max = textField(scope, { label: "Max points", value: Number.isInteger(q.max_data_points) ? String(q.max_data_points) : "", mono: true, testid: `alert-query-${i}-max`,
      check: (t) => (t === "" || (/^[0-9]+$/.test(t) && Number(t) >= 1 && Number(t) <= LIMITS.maxPoints) ? "" : "Use a whole number from 1 to 10000."),
      apply: (t) => write("max_data_points")(t === "" ? undefined : Number(t)) });
    max.control.title = "Mandatory: 1 to 10000";
    max.control.inputMode = "numeric";
    for (const f of [range, shift, min, max]) f.control.readOnly = readOnly;
    register(`query/${i}/time_from`, range.control, null);
    register(`query/${i}/time_shift`, shift.control, null);
    register(`query/${i}/min_interval`, min.control, null);
    register(`query/${i}/max_data_points`, max.control, null);
    return [
      el("div", { class: "qbar__item ab-range" }, range.node),
      el("div", { class: "qbar__item ab-shift" }, shift.node),
      el("div", { class: "qbar__item qbar__item--num ab-min" }, min.node),
      el("div", { class: "qbar__item qbar__item--num ab-max" }, max.node),
    ];
  }

  function querySection() {
    const queries = Array.isArray(S.draft.queries) ? S.draft.queries : [];
    area = createQueryArea({
      layout: "cards",
      items: () => refItems(S.draft),
      count: () => (Array.isArray(S.draft.queries) ? S.draft.queries.length : 0),
      apply: (fn) => change((d) => withRefItems(d, fn)),
      sources: () => S.sources || [],
      errors: (i) => S.problems.flatMap((p) => {
        const parts = pointerParts(p.pointer);
        return parts[0] === "queries" && parts[1] === String(i) && parts[2] === "sql" && parts[3] !== undefined ? [Number(parts[3]) + 1] : [];
      }),
      eye: {
        hidden: (i) => S.hidden.has(queries[i] && queries[i].ref),
        set: (i, hide) => {
          const ref = S.draft.queries[i] && S.draft.queries[i].ref;
          if (hide) S.hidden.add(ref);
          else S.hidden.delete(ref);
        },
      },
      scope,
      formats: ["table", "time_series"],
      refusal: () => (S.draft.queries.length >= LIMITS.queries ? "8 queries at most" : ""),
      add: (items) => {
        const n = S.draft.queries.length;
        return [...items.slice(0, n), { ref: firstFreeRef(items), min_interval: null }, ...items.slice(n)];
      },
      rename: (i, ref, final, done) => {
        change((d) => renameRef(d, i, ref), { redraw: true });
        done(true);
      },
      variables: () => [],
      onSource: () => {},
      tools: (q, i) => (runq ? runq.buttons(i) : []),
      head: (q, i) => {
        const words = el("span", { class: "ab-type" });
        const paint = () => {
          const now = S.draft.queries[i];
          if (!now) return;
          words.textContent = [kindWord(now.source), typeWords(types().get(now.ref))].filter(Boolean).join(" · ");
        };
        paint();
        derivedFns.push(paint);
        return [words];
      },
      row: (q, i) => queryRow(q, i),
      below: (q, i) => {
        // The text area of a card takes its height from its lines (alert-builder.css): 8 lines at least, 60 % of the window at most (30a.10).
        const list = el("ul", { class: "ab-problems", "aria-live": "polite", hidden: true });
        lists.set(`query/${i}`, list);
        return [list];
      },
      changed: (what, i, ref) => {
        if (what === "refused") return notice("An alert has 8 queries at most.");
        if (what === "eye") {
          draw();
          return dry && dry.redrawChart();
        }
        if (what === "delete") {
          S.hidden.delete(ref);
          change((d) => dropCondition(d, ref), { redraw: true, focus: "query-add" });
          return notice(`Query ${ref} removed.`);
        }
        const added = S.draft.queries[i];
        return draw(added ? `sel:[data-testid="alert-query-${added.ref}"] select` : null);
      },
      readOnly,
    });
    // The places of the parts of a card that the area makes (30a.13): Source, Format, Instant, Name and the text.
    area.el.querySelectorAll(".qcard").forEach((card, i) => {
      register(`query/${i}/source`, card.querySelector(".qbar__item--source select"), null);
      register(`query/${i}/format`, card.querySelector(".qbar__item--fixed .seg"), null);
      register(`query/${i}/instant`, card.querySelector("[data-testid=query-instant]"), null);
      register(`query/${i}/ref`, card.querySelector("[data-testid=query-ref]"), null);
      register(`query/${i}/sql`, area.sqls[i] ? area.sqls[i].input : null, null);
    });
    const list = el("ul", { class: "ab-problems", "aria-live": "polite", hidden: true });
    lists.set("queries", list);
    return el("section", { class: "ab-section", "aria-labelledby": "ab-queries-title" },
      el("h3", { class: "ab-section__title", id: "ab-queries-title" }, el("span", { text: "Queries" }), el("span", { class: "ab-count", text: `${queries.length} of ${LIMITS.queries}` })),
      area.el,
      list);
  }

  // --- the JSON view (30a.13 rules 7 to 10) -------------------------------------------------------------------------------------------------

  function jsonSection() {
    const frame = createJsonArea({ label: `Alert JSON${readOnly ? ", read-only" : ""}`, testid: "alert-json", tall: true, grow: true });
    frame.input.value = S.jsonText !== null ? S.jsonText : prettyJson(S.draft);
    frame.input.readOnly = readOnly;
    frame.paint();
    frame.setBase(() => prettyJson(S.baseDoc));
    const status = el("p", { class: "ab-json__status", role: "status" });
    const paintError = () => {
      const e = jsonError();
      frame.setError(e ? e.line : 0, e ? e.column : 0);
      status.textContent = e ? `${e.code === "duplicate_member" ? e.message : e.message} (line ${e.line}:${e.column})` : "";
      if (e) frame.input.setAttribute("aria-invalid", "true");
      else frame.input.removeAttribute("aria-invalid");
    };
    frame.input.addEventListener("input", () => {
      const text = frame.input.value;
      const scan = scanJson(text);
      if (scan.ok && scan.value && typeof scan.value === "object" && !Array.isArray(scan.value)) {
        // A valid object applies at once (30a.13 rule 7). The options pane shows the new values after the keys stop.
        S.jsonText = null;
        const next = canonicalOrder(scan.value);
        if (!sameJson(next, S.draft)) {
          S.draft = next;
          afterChange();
          redrawOptions();
        } else paintStateFn();
      } else {
        S.jsonText = text;
        attempt.reset();
        scheduleStore();
        paintStateFn();
      }
      paintError();
    });
    paintError();
    json = { area: frame };
    return el("section", { class: "ab-json" },
      el("div", { class: "ab-json__head" }, el("h3", { class: "ab-section__title", text: "Alert JSON" }), el("span", { class: "ab-muted", text: "The whole alert. The builder edits the same members." })),
      status, frame.el);
  }

  // The options pane again, 300 ms after the last key of the JSON view: the JSON area keeps its text, its caret and its scroll.
  const redrawOptions = scope.debounce(() => {
    const slot = root.querySelector(".ab-area-options");
    if (!slot || destroyed) return;
    const pane = optionsPane(context());
    groups = pane.groups;
    slot.replaceChildren(pane.el);
    paintProblems();
  });

  function setJsonView(on) {
    flushAll();
    if (!on && S.jsonText !== null) {
      const e = jsonError();
      S.switchError = e && e.message === "The JSON must be an object." ? "The JSON must be an object." : `Fix the JSON first: line ${e ? e.line : 1}:${e ? e.column : 1}.`;
      draw("alert-json-switch");
      return;
    }
    S.switchError = "";
    S.jsonView = on;
    draw("alert-json-switch");
  }

  // --- versions, Compare and Restore (30a.15) -----------------------------------------------------------------------------------------------

  let popover = null;
  function closeVersions() {
    if (!popover) return;
    popover.cleanup();
    popover.node.remove();
    popover = null;
  }

  async function versionText(n) {
    const v = await api.alertVersion(S.base.uid, n);
    return prettyJson(v.document);
  }

  async function copyJson(textOf) {
    try {
      notice((await copyText(await textOf())) ? "Copied." : "Copy is not available here. Select the text.");
    } catch (error) {
      notice(`The request failed: ${error.code || error.message}.`, "error");
    }
  }

  async function download(name, textOf) {
    try {
      saveTextFile(name, await textOf());
      notice(`Downloaded ${name}.`);
    } catch (error) {
      notice(error && error.code ? `The request failed: ${error.code}.` : "Download is not available here.", "error");
    }
  }

  async function restore(n) {
    try {
      const answer = await api.restoreAlert(S.base.uid, { version: n, message: "" }, S.base.etag, makeSaveId(fill));
      notice(`Version ${n} is restored as version ${answer.version}.`);
      const fresh = await api.alert(S.base.uid);
      removeStored(storeKey(), ALERT_DRAFT_PREFIX);
      takeBase(fresh);
      S.compare = null;
      closeVersions();
      if (host.onSaved) host.onSaved({ created: false, uid: fresh.uid, folder: fresh.folder, etag: fresh.etag, version: fresh.version, document: fresh.document });
      draw();
    } catch (error) {
      if (error && error.code === "conflict") notice("The alert changed. Load the history again.", "warning");
      else notice(`The request failed: ${error && error.code}.`, "error");
    }
  }

  // An inline question (30a.1: no dialog). `onYes` runs on the second button.
  function ask(text, no, yes, onYes, { danger = false } = {}) {
    const node = el("div", { class: "ab-ask", role: "group", "aria-label": text });
    const cancel = el("button", { type: "button", class: "btn btn--sm", text: no, on: { click: () => node.remove() } });
    node.append(el("span", { class: "ab-ask__text", text }), cancel, el("button", { type: "button", class: `btn btn--sm ${danger ? "btn--danger" : "btn--primary"}`, text: yes, on: { click: () => {
      node.remove();
      onYes();
    } } }));
    node.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        node.remove();
      }
    });
    setTimeout(() => cancel.focus());
    return node;
  }

  function versionRow(item, isCurrent) {
    const n = item.version;
    const canBytes = item.kind !== "delete";
    const textOf = () => versionText(n);
    const actions = el("div", { class: "ab-vrow__actions" });
    if (canBytes) {
      actions.append(
        button("Compare", { class: "btn btn--sm", "aria-label": `Compare version ${n} with the draft`, on: { click: async () => {
          try {
            S.compare = { n, item, text: await textOf() };
            closeVersions();
            draw();
          } catch (error) {
            notice(`The request failed: ${error.code || error.message}.`, "error");
          }
        } } }),
        ...(!isCurrent && canWrite ? [button("Restore", { class: "btn btn--sm", on: { click: (event) => event.currentTarget.closest(".ab-vrow").append(ask(restoreQuestion(n, S.base.version + 1, changed()), "Cancel", "Restore", () => restore(n))) } })] : []),
        el("button", { type: "button", class: "btn btn--ghost btn--sm btn--icon", "aria-label": `Copy the JSON of version ${n}`, "data-tooltip": "Copy the JSON", on: { click: () => copyJson(textOf) } }, icon("copy", 16)),
        el("button", { type: "button", class: "btn btn--ghost btn--sm btn--icon", "aria-label": `Download ${versionFile(S.base.uid, n)}`, "data-tooltip": "Download", on: { click: () => download(versionFile(S.base.uid, n), textOf) } }, icon("download", 16)));
    }
    return el("li", { class: "ab-vrow", dataset: { version: String(n) } },
      el("div", { class: "ab-vrow__line" },
        el("span", { class: "ab-vrow__n", text: `v${n}` }),
        el("span", { class: "badge", text: item.kind }),
        ...(isCurrent ? [el("span", { class: "badge badge--accent", text: "saved" })] : []),
        el("span", { class: "ab-vrow__by", text: item.saved_by }),
        el("span", { class: "ab-muted", text: shortTime(item.saved_at) })),
      ...(item.message ? [el("p", { class: "ab-vrow__message", text: item.message })] : []),
      actions);
  }

  function openVersions(anchor) {
    if (popover) return closeVersions();
    const node = el("div", { class: "ab-pop", role: "group", "aria-label": "Versions", dataset: { testid: "alert-versions-menu" } });
    const list = el("ul", { class: "ab-vlist" });
    if (readOnlyFile) {
      const path = alertFilePath(S.base);
      const textOf = async () => prettyJson(S.base.document);
      node.append(el("p", { class: "ab-pop__head", text: `File ${path}: no version in Hune.` }),
        el("ul", { class: "ab-vlist" }, el("li", { class: "ab-vrow" },
          el("div", { class: "ab-vrow__line" }, el("span", { class: "ab-vrow__n", text: "File" }), el("span", { class: "ab-muted", text: "the document that Hune runs" })),
          el("div", { class: "ab-vrow__actions" },
            el("button", { type: "button", class: "btn btn--ghost btn--sm btn--icon", "aria-label": "Copy the JSON", "data-tooltip": "Copy the JSON", on: { click: () => copyJson(textOf) } }, icon("copy", 16)),
            el("button", { type: "button", class: "btn btn--ghost btn--sm btn--icon", "aria-label": `Download ${S.base.uid}.alert.json`, "data-tooltip": "Download", on: { click: () => download(`${S.base.uid}.alert.json`, textOf) } }, icon("download", 16))))));
    } else {
      const more = button("Load more", { class: "btn btn--sm", hidden: true });
      const status = el("p", { class: "ab-muted", role: "status" });
      node.append(el("p", { class: "ab-pop__head", text: `${S.base.version} versions${canWrite ? "" : " · Restore needs alert.write"}` }), list, status, more);
      let next = null;
      let first = true;
      const load = async () => {
        more.disabled = true;
        try {
          const page = await api.alertVersions(S.base.uid, { limit: 50, ...(next ? { after: next } : {}) });
          for (const item of page.items) {
            list.append(versionRow(item, first && item.version === S.base.version));
          }
          first = false;
          next = page.next;
          more.hidden = !next;
          status.textContent = "";
        } catch (error) {
          status.textContent = error && error.code === "storage_unavailable" ? "Unknown: the versions are in PostgreSQL, which does not answer." : `The request failed: ${error && error.code}.`;
        } finally {
          more.disabled = false;
        }
      };
      more.addEventListener("click", load);
      load();
    }
    document.body.append(node);
    node.classList.add("popup");
    const place = () => {
      const box = anchor.getBoundingClientRect();
      const width = node.offsetWidth;
      node.style.left = `${Math.round(Math.max(8, Math.min(box.left, document.documentElement.clientWidth - width - 8)))}px`;
      node.style.top = `${Math.round(box.bottom + 4)}px`;
    };
    place();
    const onKey = (e) => {
      if (e.key === "Escape") {
        closeVersions();
        anchor.focus();
      }
    };
    const onDown = (e) => {
      if (!node.contains(e.target) && !anchor.contains(e.target)) closeVersions();
    };
    document.addEventListener("keydown", onKey);
    document.addEventListener("pointerdown", onDown, true);
    window.addEventListener("resize", place);
    popover = { node, cleanup: () => {
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("pointerdown", onDown, true);
      window.removeEventListener("resize", place);
    } };
    anchor.setAttribute("aria-expanded", "true");
  }

  function compareSection() {
    const { n, item, text } = S.compare;
    const by = item.saved_by ? `, by ${item.saved_by}` : "";
    const back = button("Back to the builder", { class: "btn btn--sm", on: { click: () => {
      S.compare = null;
      draw("alert-versions");
    } } }, "arrow-left");
    const bar = el("div", { class: "ab-compare__bar" },
      el("span", { text: `Version ${n} of ${shortTime(item.saved_at)} UTC${by}, and the draft${changed() ? " (not saved)" : ""}` }), back);
    if (canWrite && n !== S.base.version) bar.append(button("Restore this version", { class: "btn btn--sm", on: { click: () => bar.append(ask(restoreQuestion(n, S.base.version + 1, changed()), "Cancel", "Restore", () => restore(n))) } }));
    const diff = renderDiff({ text, name: versionFile(S.base.uid, n) }, { text: S.jsonText !== null ? S.jsonText : prettyJson(S.draft), name: draftFileName(S.base.uid, new Date(), { suffix: ".alert.json", utc: true }) },
      { title: `Changes from version ${n} to the draft`, same: "The two documents are the same." });
    return el("section", { class: "ab-compare", dataset: { testid: "alert-compare" } }, bar, diff.el);
  }

  // --- save (30a.15, 10.9) ----------------------------------------------------------------------------------------------------------------

  function takeBase(fresh) {
    S.base = fresh;
    S.baseDoc = canonicalOrder(fresh.document);
    S.baseFolder = fresh.folder;
    S.draft = S.baseDoc;
    setFolderId(fresh.folder);
    S.jsonText = null;
    attempt.reset();
    moveAttempt.reset();
  }

  function afterSaved(answer, created) {
    const document = S.draft;
    for (const w of answer.warnings || []) notice(`Warning ${w.pointer}: ${w.message}`, "warning");
    notice(savedText(answer));
    removeStored(storeKey(), ALERT_DRAFT_PREFIX);
    const access = S.base ? S.base.access : { write: true, control: true, silence: true, history: true };
    S.base = { ...(S.base || {}), uid: answer.uid || S.base.uid, folder: answer.folder ?? S.folder, etag: answer.etag, version: answer.version, document, updated_at: answer.saved_at, updated_by: answer.saved_by, access, read_only: false };
    S.baseDoc = document;
    S.baseFolder = S.base.folder;
    setFolderId(S.base.folder);
    S.jsonText = null;
    S.compare = null;
    S.conflict = null;
    S.isNew = false;
    attempt.reset();
    moveAttempt.reset();
    if (host.onSaved) host.onSaved({ created, uid: S.base.uid, folder: S.base.folder, etag: S.base.etag, version: S.base.version, document });
    if (!destroyed) draw();
  }

  function saveStatus() {
    const problems = allProblems();
    const needs = saveNeeds(S.draft, S.baseDoc);
    const folder = folders().find((f) => f.id === S.folder);
    return saveState({ json: jsonError(), problems, changed: changed(), isNew: S.isNew, needs: { folder: folder ? folder.title || folder.id : S.folderNew ? S.folderNew.title : S.folder || "", ...needs, newFolder: Boolean(S.folderNew && !S.folderNew.created) } });
  }

  async function save({ byKey = false } = {}) {
    if (readOnly || S.saving) return;
    flushAll();
    const st = saveStatus();
    if (!st.active) {
      if (!byKey) return;
      const problems = allProblems();
      if (jsonError() || problems.length) {
        notify({ level: "error", text: `Save refused: ${problems.length || 1} problem${problems.length > 1 ? "s" : ""}.` });
        S.cursor = -1;
        nextProblem();
      } else notify({ level: "info", text: "No change to save." });
      return;
    }
    S.saving = true;
    paintStateFn();
    const created = S.isNew;
    // The alert requests: a create, or a move and then a save (30a.15).
    const saveAlert = async () => {
      if (S.isNew) return api.createAlert({ folder: S.folder, message: "", document: S.draft }, attempt.id());
      let etag = S.base.etag;
      let answer = null;
      if (S.folder !== S.baseFolder) {
        // A new folder of a saved alert is a move, then the save when the document changed too (30a.15).
        answer = await api.moveAlert(S.base.uid, { folder: S.folder, message: "" }, etag, moveAttempt.id());
        etag = answer.etag;
        S.base = { ...S.base, folder: answer.folder, etag: answer.etag, version: answer.version };
        S.baseFolder = answer.folder;
        moveAttempt.reset();
      }
      if (!sameJson(S.draft, S.baseDoc)) answer = await api.saveAlert(S.base.uid, { message: "", document: S.draft }, etag, attempt.id());
      return answer;
    };
    try {
      // A new folder is made first, then the alert is saved: two requests that are not atomic (22.17 rule 5). A failure of the second leaves the folder.
      const done = await saveWithFolder({
        folder: S.folderNew,
        created: Boolean(S.folderNew && S.folderNew.created),
        makeFolder: async (body) => {
          await api.makeFolder(body);
          S.folderNew.created = true;
          S.made.push({ id: body.id, title: body.title, access: { write: true }, read_only: false });
        },
        saveAlert,
      });
      afterSaved(done.alert, created);
    } catch (error) {
      if (error && error.step === 1) folderFailed(error);
      else {
        if (S.folderNew && S.folderNew.created) {
          S.folderNote = { level: "warning", text: FOLDER_TEXTS.createdThenFailed(classifySaveError(error, "alert").text || (error && error.message) || "the request failed") };
          if (folderView) folderView.paint();
        }
        saveFailed(error);
      }
    } finally {
      S.saving = false;
      paintStateFn();
    }
  }

  // The first request of a save with a new folder failed (30a.15): the folder does not exist, and the draft stays.
  async function folderFailed(error) {
    const code = error && error.code;
    if (code === "already_exists") {
      // A person made the folder first: the page reads the folders again, and the author chooses the folder.
      const id = S.folderNew.id;
      try {
        const answer = await api.folders();
        S.made = (answer.items || []).filter((f) => !(host.folders || []).some((x) => x.id === f.id));
      } catch (e) {
        // The list stays as it is: the typed name still resolves to a new folder.
      }
      S.folderNew = null;
      S.folder = null;
      S.folderChip = false;
      S.folderText = id;
      S.folderNote = { level: "warning", text: FOLDER_TEXTS.raced(id) };
    } else if (code === "forbidden") {
      S.folderNote = { level: "error", text: FOLDER_TEXTS.needsDashboardWrite };
    } else {
      const c = classifySaveError(error, "alert");
      S.folderNote = { level: "error", text: c.text || `The request failed: ${code || "network_error"}.` };
    }
    if (folderView) folderView.paint();
    folderChanged();
    notice(S.folderNote.text, "error");
  }

  function saveFailed(error) {
    const c = classifySaveError(error, "alert");
    // A saved alert that another person deleted gives `404 not_found` to the save: the conflict screen reads theirs and says so (10.10, 30a.15).
    if (c.kind === "conflict" || (!S.isNew && error && error.code === "not_found")) {
      S.conflict = { error };
      draw();
      return;
    }
    if (c.kind === "invalid") {
      showServerProblems((error.extra && error.extra.errors) || []);
      notice(c.text, "error");
      return;
    }
    if (c.kind === "reused") {
      attempt.reset();
      moveAttempt.reset();
    }
    if (c.kind === "retry") {
      notify({ level: "warning", key: "alert-save", text: c.text, action: { label: "Retry", onClick: (node) => {
        node.remove();
        save();
      } } });
      return;
    }
    notice(c.text || error.message, "error");
  }

  // The conflict screen of 10.10 in the left column (30a.15): a change, a move or a delete.
  function conflictSection() {
    const { error } = S.conflict;
    const extra = error.extra || {};
    const node = el("section", { class: "ab-conflict", dataset: { testid: "alert-conflict" } });
    const cancel = button("Cancel", { class: "btn", dataset: { testid: "conflict-cancel" }, on: { click: () => {
      S.conflict = null;
      draw();
    } } });
    const head = el("div", { class: "callout callout--warning" }, icon("warning", 16), el("div", { class: "callout__text ab-conflict__text" }));
    const text = head.querySelector(".callout__text");
    const choices = el("div", { class: "ab-conflict__choices" });
    node.append(head, choices);
    const overwrite = async (etag) => {
      attempt.reset();
      try {
        const answer = await api.saveAlert(S.base.uid, { message: "", document: S.draft }, etag, attempt.id());
        afterSaved(answer, false);
      } catch (e) {
        S.conflict = null;
        saveFailed(e);
      }
    };
    if (conflictKind(error, S.base.etag, S.baseFolder) === "move") {
      const folder = (host.folders || []).find((f) => f.id === extra.current_folder);
      text.append(el("p", { text: `The alert moved to the folder ${folder ? folder.title : extra.current_folder} after you opened it.` }));
      choices.append(button("Save in the new folder", { class: "btn btn--primary", dataset: { testid: "conflict-new-folder" }, on: { click: () => {
        S.base = { ...S.base, folder: extra.current_folder };
        S.baseFolder = extra.current_folder;
        setFolderId(extra.current_folder);
        overwrite(extra.current_etag);
      } } }), cancel);
      return node;
    }
    text.append(el("p", { class: "ab-muted", text: "Loading" }));
    (async () => {
      let theirs = null;
      try {
        theirs = await api.alert(S.base.uid);
      } catch (e) {
        if (e.code !== "not_found") {
          text.replaceChildren(el("p", { text: `The request failed: ${e.code}.` }));
          choices.append(cancel);
          return;
        }
      }
      const file = draftFileName(S.base.uid, new Date(), { suffix: ".alert.json", utc: true });
      const mine = S.jsonText !== null ? S.jsonText : prettyJson(S.draft);
      if (!theirs) {
        text.replaceChildren(el("p", { text: "The alert was deleted after you opened it." }));
        choices.append(button("Download my draft", { class: "btn btn--primary", on: { click: () => saveTextFile(file, mine) } }, "download"), cancel);
        return;
      }
      let valid = true;
      try {
        const answer = await api.validateAlert(checkBody({ uid: S.base.uid, document: S.draft }));
        valid = answer.valid === true;
      } catch (e) {
        valid = false;
      }
      text.replaceChildren(el("p", { class: "ab-conflict__lead", text: "The alert changed after you opened it." }),
        el("p", { class: "ab-muted", text: `Version ${theirs.version}, saved by ${theirs.updated_by} at ${shortTime(theirs.updated_at)} UTC.` }),
        ...(valid ? [] : [el("p", { class: "field-error", text: "Your draft is not a valid document." })]));
      const confirmBox = el("div");
      choices.append(
        button("Load theirs and keep my draft", { class: "btn btn--primary", dataset: { testid: "conflict-load-theirs" }, on: { click: () => {
          saveTextFile(file, mine);
          showDraftPanel(mine);
          removeStored(storeKey(), ALERT_DRAFT_PREFIX);
          takeBase(theirs);
          S.conflict = null;
          draw();
        } } }),
        button("Overwrite with mine", { class: "btn", dataset: { testid: "conflict-overwrite" }, on: { click: () => confirmBox.replaceChildren(ask("Their version stays in the history.", "Cancel", "Overwrite with mine", () => overwrite(extra.current_etag || theirs.etag), { danger: true })) } }),
        cancel, confirmBox);
      node.append(renderDiff({ text: prettyJson(theirs.document), name: `${S.base.uid}-theirs.alert.json` }, { text: mine, name: `${S.base.uid}-mine.alert.json` }, { title: "Changes from theirs to mine", same: "The two documents are the same." }).el);
    })();
    return node;
  }

  // --- the switch "Enabled" of a saved alert (30a.12, 30a.15) -----------------------------------------------------------------------------

  async function control(enabled) {
    try {
      const answer = await api.controlAlert(S.base.uid, { enabled, message: "" }, S.base.etag, makeSaveId(fill));
      applyControl(answer);
      if (host.onControl) host.onControl(answer);
      return true;
    } catch (error) {
      const code = error && error.code;
      const first = code === "invalid_document" && error.extra && error.extra.errors && error.extra.errors[0];
      notice(code === "forbidden" ? `${title()} is not changed: you have no alert.control.`
        : code === "conflict" ? `${title()} changed. Load the page again.`
          : first ? `${title()} is not enabled: ${first.message}.` : `The request failed: ${code}.`, "error");
      return false;
    }
  }

  /** After a control of the alert (the switch, Disable or Enable), the new `enabled` goes into the draft and into its base (30a.15). */
  function applyControl(answer) {
    if (!S.base || answer.noop) return;
    S.base = { ...S.base, etag: answer.etag, version: answer.version, document: { ...S.base.document, enabled: answer.enabled } };
    S.baseDoc = { ...S.baseDoc, enabled: answer.enabled };
    S.draft = canonicalOrder({ ...S.draft, enabled: answer.enabled });
    afterChange();
    draw();
  }

  // --- discard (30a.15) ---------------------------------------------------------------------------------------------------------------------

  function discard() {
    scope.cancel();
    removeStored(storeKey(), ALERT_DRAFT_PREFIX);
    S.draft = S.baseDoc;
    setFolderId(S.baseFolder);
    S.jsonText = null;
    S.problems = [];
    notice("The changes are discarded.");
    afterChange();
    if (S.isNew && host.onLeave) {
      host.onLeave();
      return;
    }
    draw();
    scheduleValidate(0);
  }

  // --- the layout (30a.9) -----------------------------------------------------------------------------------------------------------------

  // The parts of the one toolbar row (30a.9): the problem count, the chip of the last Dry run and the state of the draft; Discard, JSON, Dry run and
  // Save. A read-only alert has no Dry run, no Save and no Discard: its row has only the versions and JSON.
  function toolbarParts() {
    const count = el("button", { type: "button", class: "ab-count-btn", "data-tooltip": "Next problem (F8)", dataset: { testid: "alert-problems" }, on: { click: nextProblem } });
    const state = el("span", { class: "ab-state-text", role: "status" });
    const away = el("p", { class: "ab-away", hidden: true });
    const saveBtn = el("button", { type: "button", class: "btn btn--primary btn--icon ab-save", "aria-label": "Save", "data-tooltip-align": "end", dataset: { testid: "alert-save" }, on: { click: () => save() } }, icon("save", 16));
    const discardBtn = button("Discard changes", { class: "btn btn--sm", dataset: { testid: "alert-discard" } });
    const askBox = el("div", { class: "ab-actions__ask" });
    discardBtn.addEventListener("click", () => askBox.replaceChildren(ask(S.isNew ? "Discard the new alert?" : "Discard the changes?", "Keep", "Discard", discard, { danger: true })));
    const gone = el("button", { type: "button", class: "ab-chip ab-gone", hidden: true, "data-tone": "error", dataset: { testid: "alert-gone-chip" }, on: { click: () => {
      const row = root.querySelector(".dest--gone .dest__why .btn");
      if (row) row.focus();
    } } });
    const left = el("div", { class: "ab-actions__left" }, count, gone, ...(dry ? [dry.chip] : []), state);
    const sw = el("button", { type: "button", class: "btn btn--sm", "aria-pressed": String(S.jsonView), dataset: { testid: "alert-json-switch", focus: "alert-json-switch" }, on: { click: () => setJsonView(!S.jsonView) } }, icon("code", 16), el("span", { text: "JSON" }));
    const right = el("div", { class: "ab-actions__right" });
    if (!readOnly) right.append(discardBtn);
    right.append(sw);
    if (!readOnly) right.append(el("div", { class: "ab-actions__group", role: "group", "aria-label": "Dry run and Save" }, ...(dry ? [dry.button] : []), saveBtn));
    paintStateFn = () => {
      const all = allProblems();
      const text = readOnly ? "" : problemCountText(all);
      count.hidden = !text;
      count.textContent = "";
      if (text) count.append(icon(all.some((p) => !isRequired(p)) ? "error" : "warning", 14), el("span", { text }));
      count.dataset.tone = all.some((p) => !isRequired(p)) ? "error" : "warn";
      const n = readOnly ? 0 : dests.goneCount();
      gone.hidden = n === 0;
      gone.replaceChildren(...(n ? [icon("error", 14), el("span", { text: `${n} destination${n === 1 ? "" : "s"} gone` })] : []));
      state.textContent = readOnly ? "" : draftStateText({ isNew: S.isNew, changed: changed() });
      discardBtn.hidden = !changed();
      const st = saveStatus();
      saveBtn.setAttribute("data-tooltip", st.lines.join("\n"));
      if (st.active && !S.saving) saveBtn.removeAttribute("aria-disabled");
      else saveBtn.setAttribute("aria-disabled", "true");
      away.hidden = !(S.checkFailing && !readOnly);
      away.textContent = `The server does not check the draft now.${S.lastAnswerAt ? ` The problems are from ${clockTime(S.lastAnswerAt)} UTC.` : ""}`;
    };
    return { left, right, askBox, away };
  }

  function toolbar(parts) {
    const disabled = S.isNew || (!readOnlyFile && !(S.base.access && S.base.access.history === true));
    const versions = el("button", { type: "button", class: "btn btn--sm ab-versions", "aria-haspopup": "true", "aria-expanded": "false", dataset: { testid: "alert-versions", focus: "alert-versions" } },
      icon("history", 16), el("span", { text: versionsText({ alert: S.isNew ? null : S.base, compare: S.compare ? S.compare.n : null, file: readOnlyFile }) }), icon("chevron-down", 14));
    if (disabled) versions.setAttribute("aria-disabled", "true");
    versions.addEventListener("click", () => {
      if (!disabled) openVersions(versions);
    });
    const err = el("p", { class: "field-error ab-switch-error", role: "alert", text: S.switchError, hidden: !S.switchError });
    return el("div", { class: "ab-toolbar" },
      el("div", { class: "ab-toolbar__bar", role: "toolbar", "aria-label": "Builder tools", dataset: { testid: "alert-actions" } },
        versions, ...(readOnlyFile ? [el("span", { class: "muted-note", dataset: { testid: "alert-file" }, text: `File ${alertFilePath(S.base)}` })] : []), ...(readOnly ? [] : [parts.left]), el("span", { class: "ab-spacer" }), parts.right, parts.askBox),
      parts.away, err);
  }

  function context() {
    return {
      draft: () => S.draft,
      change,
      redraw: (focus) => draw(focus),
      scope,
      readOnly,
      isNew: S.isNew,
      session,
      canControl,
      control,
      register,
      cardList: (place, list) => lists.set(place, list),
      derived: (fn) => derivedFns.push(fn),
      types,
      notice,
      open: S.open,
      folder: () => S.folder,
      folderOptions,
      folderView: (view) => {
        folderView = view;
      },
      dests,
      paintProblems,
      limits: limitsOf(session),
      channelTypes: () => {
        const types = new Map(S.channels.map((c) => [c.name, c.type]));
        const out = [];
        for (const step of Array.isArray(S.draft.notify) ? S.draft.notify : []) {
          for (const item of step && Array.isArray(step.channels) ? step.channels : []) {
            const name = itemName(item);
            if (name && types.has(name) && !out.some((c) => c.name === name)) out.push({ name, type: types.get(name) });
          }
        }
        return out;
      },
      dryResult: () => S.dryRunState.result,
      channels: () => S.channels,
      unknownChannels: () => (host.item && Array.isArray(host.item.unknown_channels) ? host.item.unknown_channels : []),
      uidEdited: (set) => {
        if (set) S.uidEdited = true;
        return S.uidEdited;
      },
      conditionName: radioName,
    };
  }
  const radioName = uniqueId("alert-condition");
  // The link of the preview (28.3): the page of the alert on this server. The key `alerting.public_url` is not in the session, so the page uses its own address.
  const previewLink = (uid) => new URL(`alerts#alert=${uid}`, document.baseURI).href;
  const maxListed = () => {
    const n = session && session.alerting && session.alerting.max_series_listed;
    return Number.isInteger(n) && n >= 1 ? n : DEFAULT_MAX_LISTED;
  };

  // The focus after a draw (30a.20): the named control, else the control at the same place in the order of the builder.
  function focusKey() {
    const a = document.activeElement;
    if (!a || !root.contains(a)) return null;
    const all = [...root.querySelectorAll("input, select, textarea, button")];
    return { index: all.indexOf(a), start: a.selectionStart, end: a.selectionEnd };
  }
  function restoreFocus(key, saved) {
    let target = null;
    if (typeof key === "string") {
      target = key.startsWith("sel:") ? root.querySelector(key.slice(4)) : root.querySelector(`[data-focus="${key}"]`) || root.querySelector(`[data-testid="${key}"]`);
    } else if (saved && saved.index >= 0) {
      target = [...root.querySelectorAll("input, select, textarea, button")][saved.index] || null;
    }
    if (!target) return;
    target.focus();
    if (saved && typeof saved.start === "number" && typeof target.setSelectionRange === "function" && !key) {
      try {
        target.setSelectionRange(saved.start, saved.end);
      } catch (error) {
        // A control with no selection.
      }
    }
  }

  function draw(focus = null) {
    if (destroyed) return;
    const saved = focusKey();
    if (area) for (const sql of area.sqls) sql.destroy();
    if (json) json.area.destroy();
    if (dry) dry.destroy();
    if (runq) runq.destroy();
    area = null;
    json = null;
    places = new Map();
    lists = new Map();
    derivedFns = [];
    const ctx = context();
    dry = createDryRun({
      dryRunState: S.dryRunState,
      session,
      host,
      api,
      canWrite,
      isNew: S.isNew,
      uid: uid(),
      folder: folderParam,
      draft: () => S.draft,
      jsonError,
      problems: allProblems,
      sources: () => S.sources,
      hidden: () => S.hidden,
      kindWord,
      flush: flushAll,
      showServerProblems,
      changed: () => {
        for (const fn of derivedFns) fn();
      },
    });
    runq = createRunQuery({
      runState: S.runState,
      host,
      api,
      canWrite,
      isNew: S.isNew,
      uid: uid(),
      folder: folderParam,
      draft: () => S.draft,
      sources: () => S.sources,
      flush: flushAll,
      showQueryProblems,
    });
    const parts = toolbarParts();
    const docList = el("ul", { class: "ab-problems", "aria-live": "polite", hidden: true });
    lists.set("document", docList);
    let main;
    if (S.conflict) main = conflictSection();
    else if (S.compare) main = compareSection();
    else if (S.jsonView) main = jsonSection();
    else main = el("div", { class: "ab-cards" }, querySection(), expressionsSection(ctx), messageSection({ ...ctx, channels: ctx.channelTypes, result: ctx.dryResult, link: previewLink, maxListed: maxListed() }).el);
    dests.reset();
    const pane = optionsPane(ctx);
    groups = pane.groups;
    root.replaceChildren(
      el("div", { class: `ab-grid${S.jsonView && !S.conflict && !S.compare ? " ab-grid--json" : ""}` },
        el("div", { class: "ab-area-toolbar" }, toolbar(parts), docList),
        el("div", { class: "ab-area-main" }, main),
        el("div", { class: "ab-area-options" }, pane.el)),
      runq.card,
      dry.card);
    paintProblems();
    restoreFocus(focus, saved);
  }

  // --- keys (30a.13 rule 6, 30a.15) ------------------------------------------------------------------------------------------------------

  const onKey = (event) => {
    if (!root.isConnected || root.closest("[hidden]")) return;
    if (event.key === "F8") {
      event.preventDefault();
      nextProblem();
    } else if ((event.ctrlKey || event.metaKey) && (event.key === "s" || event.key === "S")) {
      event.preventDefault();
      save({ byKey: true });
    }
  };

  // --- start ----------------------------------------------------------------------------------------------------------------------------------

  document.addEventListener("keydown", onKey);
  window.addEventListener("storage", onStorage);
  window.addEventListener("pagehide", onPageHide);
  draw();
  offerResume();
  Promise.all([
    api.querySources().then((a) => {
      S.sources = a.items || a.sources || [];
    }).catch(() => {
      S.sources = [];
    }),
    api.channels().then((a) => {
      S.channels = a.items || [];
    }).catch(() => {
      S.channels = [];
    }),
  ]).then(() => {
    if (destroyed) return;
    draw();
    if (!readOnly) dests.load();
  });
  scheduleValidate(0);

  return {
    el: root,
    /** True when the draft has changes (the leave question, 30a.15). */
    hasChanges: () => {
      flushAll();
      return changed();
    },
    /** Removes the stored draft and stores no more: a leave with "Discard and leave", or a delete of the alert (10.8). */
    removeDraft() {
      dropped = true;
      removeStored(storeKey(), ALERT_DRAFT_PREFIX);
    },
    applyControl,
    destroy() {
      flushAll();
      store();
      destroyed = true;
      clearTimeout(validateTimer);
      clearTimeout(storeTimer);
      if (validateController) validateController.abort();
      if (area) for (const sql of area.sqls) sql.destroy();
      if (json) json.area.destroy();
      if (dry) dry.destroy();
      if (runq) runq.abort();
      dests.destroy();
      closeVersions();
      document.removeEventListener("keydown", onKey);
      window.removeEventListener("storage", onStorage);
      window.removeEventListener("pagehide", onPageHide);
    },
  };
}
