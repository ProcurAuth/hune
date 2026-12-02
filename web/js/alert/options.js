// The options pane of the tab Builder (30a.12): the groups Alert, Evaluation, Failures and Notify, in the `optionGroup` list of 10.3.
// The pane writes the draft through `ctx.change` and registers the place of each member for the problems (30a.13). Loaded with import().

import { el, icon, toggle, uniqueId } from "../ui.js";
import { field, optionGroup, segmented } from "../editor/form.js";
import { textField, setInactive } from "../editor/forms/controls.js";
import { tagsEditor } from "../editor/forms/tags.js";
import { UNIT_CHOICES, isUnitValid } from "../editor/validators.js";
import { FAILURES, LIMITS, channelChoices, durationText, setMember, slugUid } from "./builder_model.js";

/** The icon of a channel type (28.1, 30a.21). */
export const TYPE_ICONS = { telegram: "send", discord: "message", portal: "shield-check", webhook: "link", email: "mail" };

const UNIT_ERROR = "This unit is not valid. Use a unit of the list, suffix:<text> or prefix:<text>.";

// A line under a field for the problems of the server (30a.13 rule 4): "Required." or the message and the code.
const problemLine = () => el("p", { class: "ab-msg", id: uniqueId("ab-msg"), hidden: true });

/**
 * A "none or duration" control (30a.12): a segmented control "None" with "After" or "For", and a duration field. No segment is pressed while
 * the member is absent. "None" writes `null` and makes the field not active. An empty field with the other segment leaves the member out.
 */
function noneOrDuration(ctx, { key, label, word, hint, testid }) {
  const value = ctx.draft()[key];
  const msg = problemLine();
  const text = textField(ctx.scope, { label: null, ariaLabel: `${label}: duration`, value: typeof value === "string" ? value : "", mono: true, placeholder: "5m", testid,
    apply: (t) => ctx.change((d) => setMember(d, key, t === "" ? undefined : t)) });
  const seg = segmented({ label, items: [{ value: "none", label: "None" }, { value: "duration", label: word }], value: value === null ? "none" : typeof value === "string" ? "duration" : null,
    onChange: (choice) => {
      ctx.scope.flush();
      text.control.disabled = choice === "none";
      if (choice === "none") {
        text.set("");
        ctx.change((d) => setMember(d, key, null));
      } else {
        ctx.change((d) => setMember(d, key, undefined));
        text.control.focus();
      }
    } });
  text.control.disabled = value === null || ctx.readOnly;
  if (ctx.readOnly) for (const b of seg.el.querySelectorAll("button")) b.disabled = true;
  const labelNode = el("span", { class: "field__label", id: uniqueId("lbl"), text: label });
  seg.el.setAttribute("aria-labelledby", labelNode.id);
  seg.el.removeAttribute("aria-label");
  ctx.register(`option/${key}`, seg.el, msg);
  return el("div", { class: "field ab-none" }, labelNode, el("div", { class: "ab-none__row" }, seg.el, text.node), el("span", { class: "field__hint", text: hint }), msg);
}

/** A select with no preselection: the first item is "Choose…" (30a.12). */
function choose(ctx, { key, label, items, testid }) {
  const value = ctx.draft()[key];
  const control = el("select", { class: "input", dataset: { testid }, disabled: ctx.readOnly });
  control.append(el("option", { value: "", text: "Choose…" }), ...items.map(([v, text]) => el("option", { value: v, text })));
  control.value = typeof value === "string" && items.some(([v]) => v === value) ? value : "";
  control.addEventListener("change", () => ctx.change((d) => setMember(d, key, control.value === "" ? undefined : control.value)));
  const f = field(label, control);
  const msg = problemLine();
  f.node.append(msg);
  ctx.register(`option/${key}`, control, msg);
  return f.node;
}

/** The mark of a channel chip (30a.12): the icon of its type, a warning mark for a failed last send, a dashed chip for a name not in hune.hcl. */
function channelMark(ctx, node, name) {
  const channel = ctx.channels().find((c) => c.name === name);
  if (!channel) {
    const unknown = ctx.unknownChannels().includes(name);
    node.classList.add(unknown ? "ab-chip--unknown" : "ab-chip--hidden");
    node.prepend(icon(unknown ? "warning" : "link", 14));
    node.setAttribute("data-tooltip", unknown ? `${name}: not in hune.hcl` : `${name}: you have no channel.notify on it`);
    return;
  }
  node.prepend(icon(TYPE_ICONS[channel.type] || "link", 14));
  const last = channel.last_send;
  if (last && last.result === "failed") {
    const mark = el("span", { class: "ab-chip__warn", tabindex: "0", "aria-label": `The last send failed: ${last.detail}`, "data-tooltip": `The last send failed: ${last.detail}` }, icon("warning", 14));
    node.querySelector(".tags__text").after(mark);
  }
}

/** The block of one escalation step (30a.12): "Step <k>", After, the channels as chips and "Add a channel…". */
function stepBlock(ctx, k, steps) {
  const step = steps[k] && typeof steps[k] === "object" ? steps[k] : {};
  const n = k + 1;
  const msgAfter = problemLine();
  const after = textField(ctx.scope, { label: "After", ariaLabel: `Step ${n}: after`, value: typeof step.after === "string" ? step.after : "", mono: true, placeholder: k === 0 ? "0m" : "15m", testid: `alert-step-${n}-after`,
    apply: (t) => ctx.change((d) => ({ ...d, notify: d.notify.map((s, i) => (i === k ? setMember(s, "after", t === "" ? undefined : t) : s)) })) });
  after.control.readOnly = ctx.readOnly;
  after.node.append(msgAfter);
  ctx.register(`step/${k}/after`, after.control, msgAfter);
  const msgChannels = problemLine();
  const tags = tagsEditor({
    label: `Channels of step ${n}`,
    get: () => {
      const s = ctx.draft().notify[k];
      return Array.isArray(s && s.channels) ? s.channels : [];
    },
    set: (next) => ctx.change((d) => ({ ...d, notify: d.notify.map((s, i) => (i === k ? setMember(s, "channels", next.length ? next : undefined) : s)) }), { redraw: true, focus: `step-${n}-channels` }),
    limit: LIMITS.channels,
    testid: `alert-step-${n}-channels`,
    choices: () => channelChoices(ctx.draft(), k, ctx.channels()),
    placeholder: "Add a channel…",
    selectLabel: `Add a channel to step ${n}`,
    chip: (node, name) => channelMark(ctx, node, name),
    removeLabel: (name) => `Remove ${name} from step ${n}`,
    readOnly: ctx.readOnly,
  });
  tags.tagsInput.dataset.focus = `step-${n}-channels`;
  tags.append(msgChannels);
  ctx.register(`step/${k}/channels`, tags.tagsInput, msgChannels);
  const head = el("div", { class: "ab-step__head" }, el("h4", { class: "ab-step__title", text: `Step ${n}` }));
  if (steps.length > 1 && !ctx.readOnly) {
    head.append(el("button", { type: "button", class: "btn btn--ghost btn--sm btn--icon", "aria-label": `Remove step ${n}`, "data-tooltip": "Remove the step", dataset: { testid: `alert-step-${n}-remove` }, on: { click: () => {
      ctx.scope.flush();
      ctx.change((d) => ({ ...d, notify: d.notify.filter((_, i) => i !== k) }), { redraw: true, focus: "add-step" });
      ctx.notice(`Step ${n} removed.`);
    } } }, icon("trash", 16)));
  }
  const msg = problemLine();
  ctx.register(`step/${k}`, null, msg);
  return el("div", { class: "ab-step", role: "group", "aria-label": `Step ${n}`, dataset: { testid: `alert-step-${n}` } }, head, after.node, tags, msg);
}

/** The group Notify (30a.12): Enabled, then the escalation. */
function notifyGroup(ctx) {
  const d = ctx.draft();
  const parts = [];
  const msgEnabled = problemLine();
  if (ctx.isNew) {
    const seg = segmented({ label: "Enabled", items: [{ value: true, label: "On" }, { value: false, label: "Off" }], value: typeof d.enabled === "boolean" ? d.enabled : null,
      onChange: (v) => ctx.change((x) => setMember(x, "enabled", v)) });
    if (ctx.readOnly) for (const b of seg.el.querySelectorAll("button")) b.disabled = true;
    seg.el.dataset.testid = "alert-enabled";
    ctx.register("option/enabled", seg.el, msgEnabled);
    parts.push(el("div", { class: "field" }, el("span", { class: "field__label", "aria-hidden": "true", text: "Enabled" }), seg.el, msgEnabled));
  } else {
    // A saved alert: the switch sends the control route at once (22.18 rule 8, 30a.15). It is active with `access.control` only.
    const t = toggle({ label: "Enabled", checked: d.enabled === true, testid: "alert-enabled", onChange: async (checked, event) => {
      event.target.disabled = true;
      const ok = await ctx.control(checked);
      event.target.disabled = !ctx.canControl;
      if (!ok) event.target.checked = !checked;
    } });
    t.input.disabled = !ctx.canControl;
    ctx.register("option/enabled", t.input, msgEnabled);
    parts.push(el("div", { class: "field field--switch" }, t.el, msgEnabled));
  }
  const steps = Array.isArray(d.notify) ? d.notify : [];
  const msgNotify = problemLine();
  ctx.register("option/notify", null, msgNotify);
  const add = el("button", { type: "button", class: "btn btn--sm", dataset: { testid: "alert-step-add", focus: "add-step" } }, icon("plus", 16), el("span", { text: "Add step" }));
  const full = steps.length >= LIMITS.steps;
  setInactive(add, full, "4 steps at most");
  add.addEventListener("click", () => {
    if (full) return ctx.notice("The escalation has 4 steps at most.");
    ctx.scope.flush();
    return ctx.change((x) => ({ ...x, notify: [...(Array.isArray(x.notify) ? x.notify : []), {}] }), { redraw: true, focus: `alert-step-${steps.length + 1}-after` });
  });
  add.hidden = ctx.readOnly;
  parts.push(el("div", { class: "ab-escalation", role: "group", "aria-label": "Escalation" },
    el("span", { class: "field__label", text: "Escalation" }),
    ...steps.map((_, k) => stepBlock(ctx, k, steps)),
    add,
    el("p", { class: "field__hint", text: "The first step at 0m. Each step goes out while the incident is open and not silenced." }),
    msgNotify));
  return parts;
}

/** The options pane (30a.12). `ctx` is the context of the builder (builder.js). It gives the node and registers the groups for their badges. */
export function optionsPane(ctx) {
  const d = ctx.draft();
  const { scope } = ctx;
  const groups = {};

  // Alert: Title, Uid (a new alert only), Folder and Unit.
  const msgTitle = problemLine();
  let uid = null;
  const title = textField(scope, { label: "Title", value: typeof d.title === "string" ? d.title : "", testid: "alert-title",
    apply: (t) => ctx.change((x) => {
      let next = setMember(x, "title", t === "" ? undefined : t);
      // The uid follows the title until the author edits it (30a.12).
      if (ctx.isNew && !ctx.uidEdited()) {
        const slug = slugUid(t);
        next = setMember(next, "uid", slug === "" ? undefined : slug);
        if (uid) uid.set(slug);
      }
      return next;
    }) });
  title.control.maxLength = LIMITS.titleChars;
  title.control.readOnly = ctx.readOnly;
  title.node.append(msgTitle);
  ctx.register("option/title", title.control, msgTitle);
  const alertFields = [title.node];
  if (ctx.isNew) {
    const msgUid = problemLine();
    uid = textField(scope, { label: "Uid", value: typeof d.uid === "string" ? d.uid : "", mono: true, hint: "Fixed after the save", testid: "alert-uid",
      apply: (t) => {
        ctx.uidEdited(true);
        ctx.change((x) => setMember(x, "uid", t === "" ? undefined : t));
      } });
    uid.control.maxLength = 40;
    uid.control.readOnly = ctx.readOnly;
    uid.node.append(msgUid);
    ctx.register("option/uid", uid.control, msgUid);
    alertFields.push(uid.node);
  }
  const msgFolder = problemLine();
  const folders = ctx.folderChoices();
  const folder = el("select", { class: "input", dataset: { testid: "alert-folder" }, disabled: ctx.readOnly });
  folder.append(...(ctx.folder() ? [] : [el("option", { value: "", text: "Choose a group" })]), ...folders.map((f) => el("option", { value: f.id, text: f.title || f.id })));
  folder.value = ctx.folder() || "";
  folder.addEventListener("change", () => ctx.setFolder(folder.value || null));
  const folderField = field("Folder", folder);
  folderField.node.append(msgFolder);
  ctx.register("option/folder", folder, msgFolder);
  const msgUnit = problemLine();
  const listId = uniqueId("unit-list");
  const unit = textField(scope, { label: "Unit", value: typeof d.unit === "string" ? d.unit : "", list: listId, placeholder: "none", hint: "The chart, the Dry run, the messages", testid: "alert-unit",
    check: (t) => (t === "" || isUnitValid(t) ? "" : UNIT_ERROR),
    apply: (t) => ctx.change((x) => setMember(x, "unit", t === "" ? undefined : t)) });
  unit.control.readOnly = ctx.readOnly;
  unit.node.append(el("datalist", { id: listId }, ...UNIT_CHOICES.map((u) => el("option", { value: u }))), msgUnit);
  ctx.register("option/unit", unit.control, msgUnit);
  alertFields.push(el("div", { class: "field-grid" }, folderField.node, unit.node));

  // Evaluation: Every, Fire after and Keep firing for.
  const msgEvery = problemLine();
  const minMs = ctx.session.alerting && ctx.session.alerting.min_interval_ms;
  const every = textField(scope, { label: "Every", value: typeof d.every === "string" ? d.every : "", mono: true, placeholder: "1m", hint: `${Number.isFinite(minMs) ? durationText(minMs) : "alerting.min_interval"} to 7d`, testid: "alert-every",
    apply: (t) => ctx.change((x) => setMember(x, "every", t === "" ? undefined : t)) });
  every.control.readOnly = ctx.readOnly;
  every.node.append(msgEvery);
  ctx.register("option/every", every.control, msgEvery);
  const evaluation = [every.node, el("div", { class: "field-grid" },
    noneOrDuration(ctx, { key: "fire_after", label: "Fire after", word: "After", hint: "None: fires at the first breach.", testid: "alert-fire-after" }),
    noneOrDuration(ctx, { key: "keep_firing_for", label: "Keep firing for", word: "For", hint: "None: clears at the first clear run.", testid: "alert-keep-firing" }))];

  // Failures: two selects with no preselection, and one help line for each value (24.7).
  const items = FAILURES.map(([v, text]) => [v, text]);
  const failures = [el("div", { class: "field-grid" },
    choose(ctx, { key: "if_no_data", label: "If there is no data", items, testid: "alert-if-no-data" }),
    choose(ctx, { key: "if_error", label: "If the run fails", items, testid: "alert-if-error" })),
  el("dl", { class: "ab-help" }, ...FAILURES.flatMap(([, word, help]) => [el("dt", { text: word }), el("dd", { text: help })]))];

  const make = (key, label, children) => {
    const section = optionGroup({ key, title: label, open: ctx.open, defaultOpen: true, children });
    section.dataset.testid = `alert-group-${key}`;
    groups[key] = section;
    return section;
  };
  const pane = el("div", { class: "ab-options", role: "region", "aria-label": "Options", dataset: { testid: "alert-options" } },
    make("alert", "Alert", alertFields),
    make("evaluation", "Evaluation", evaluation),
    make("failures", "Failures", failures),
    make("notify", "Notify", notifyGroup(ctx)));
  return { el: pane, groups };
}
