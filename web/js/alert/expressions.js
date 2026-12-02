// The expression cards of the tab Builder (30a.11): Reduce, Math, Resample and Threshold with its levels, and the add row.
// The cards write the draft through `ctx.change` and register the place of each member for the problems (30a.13). Loaded with import().

import { el, icon, uniqueId } from "../ui.js";
import { field, segmented } from "../editor/form.js";
import { setInactive, textField } from "../editor/forms/controls.js";
import {
  FUNCTIONS, KINDS, KIND_WORDS, LIMITS, MODES, OPERATORS, SEVERITIES, addExpression, changeKind, earlierRefs, hasThreshold, isRange, levelValues,
  removeExpression, setMember, setOperator, typeWords,
} from "./builder_model.js";

const MATH_HELP = "Operators: + - * / % ** < > <= >= == != && || !. Functions: abs ceil floor round log is_nan is_inf is_null is_number.";
const NUMBER = /^-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][-+]?[0-9]+)?$/;

const problemList = () => el("ul", { class: "ab-problems", "aria-live": "polite", hidden: true });

// A select of the earlier refs (30a.11): "Choose" while the input is absent; an input that is not earlier shows "(not earlier)".
function inputSelect(ctx, { at, value, ref, apply }) {
  const refs = earlierRefs(ctx.draft(), at);
  const control = el("select", { class: "input input--mono", disabled: ctx.readOnly, dataset: { testid: `alert-expression-${ref}-input` } });
  if (typeof value !== "string") control.append(el("option", { value: "", text: "Choose" }));
  else if (!refs.includes(value)) control.append(el("option", { value, text: `${value} (not earlier)` }));
  control.append(...refs.map((r) => el("option", { value: r, text: r })));
  control.value = typeof value === "string" ? value : "";
  control.addEventListener("change", () => apply(control.value === "" ? undefined : control.value));
  return control;
}

// A select with "Choose" first and no preselection.
function choiceSelect(ctx, { items, value, testid, aria = null }) {
  const control = el("select", { class: "input", disabled: ctx.readOnly, dataset: { testid }, ...(aria ? { "aria-label": aria } : {}) });
  control.append(el("option", { value: "", text: "Choose" }), ...items.map(([v, text]) => el("option", { value: v, text })));
  control.value = typeof value === "string" && items.some(([v]) => v === value) ? value : "";
  return control;
}

// A field of the row of a card, with the label before the control (the look of the query row, 10.3).
const rowItem = (label, control, cls = "") => el("div", { class: `qbar__item ${cls}` }, field(label, control).node);

/** The rows of a Threshold: Input, then one row for each level (30a.11, 23.19). */
function thresholdBody(ctx, e, i, ref) {
  const write = (fn) => ctx.change((d) => ({ ...d, expressions: d.expressions.map((x, k) => (k === i ? fn(x) : x)) }));
  const steps = Array.isArray(e.steps) ? e.steps : [];
  const writeLevel = (k, fn) => write((x) => ({ ...x, steps: x.steps.map((l, j) => (j === k ? fn(l && typeof l === "object" ? l : {}) : l)) }));
  const rows = steps.map((raw, k) => {
    const l = raw && typeof raw === "object" ? raw : {};
    const n = k + 1;
    const at = `expression/${i}/level/${k}`;
    const severity = choiceSelect(ctx, { items: SEVERITIES.map((s) => [s, s]), value: l.severity, testid: `alert-level-${ref}-${n}-severity`, aria: `Level ${n}: severity` });
    severity.dataset.focus = `level-${ref}-${n}`;
    severity.addEventListener("change", () => writeLevel(k, (x) => setMember(x, "severity", severity.value === "" ? undefined : severity.value)));
    ctx.register(`${at}/severity`, severity, null);
    const op = choiceSelect(ctx, { items: OPERATORS, value: l.is, testid: `alert-level-${ref}-${n}-op`, aria: `Level ${n}: operator` });
    op.addEventListener("change", () => {
      ctx.scope.flush();
      writeLevel(k, (x) => (op.value === "" ? setMember(x, "is", undefined) : setOperator(x, op.value)));
      ctx.redraw(`level-${ref}-${n}-op`);
    });
    op.dataset.focus = `level-${ref}-${n}-op`;
    ctx.register(`${at}/is`, op, null);
    const values = Array.isArray(l.values) ? l.values : [];
    const two = isRange(l.is);
    const valueField = (m, label) => {
      const f = textField(ctx.scope, { label, ariaLabel: `Level ${n}: ${label.toLowerCase()}`, value: typeof values[m] === "number" ? String(values[m]) : "", mono: true, numeric: true, testid: `alert-level-${ref}-${n}-v${m}`,
        check: (t) => (t === "" || NUMBER.test(t.trim()) ? "" : "Enter a number."),
        apply: () => {
          const texts = [0, 1].map((j) => (fields[j] ? fields[j].control.value.trim() : ""));
          writeLevel(k, (x) => setMember(x, "values", levelValues(x.is, texts.map((t) => (t === "" ? null : Number(t))))));
        } });
      f.control.readOnly = ctx.readOnly;
      return f;
    };
    const fields = two ? [valueField(0, "From"), valueField(1, "To")] : [valueField(0, "Value")];
    ctx.register(`${at}/values`, fields[0].control, null);
    const row = el("div", { class: "qbar ab-level", role: "group", "aria-label": `Level ${n}`, dataset: { testid: `alert-level-${ref}-${n}` } },
      el("span", { class: "ab-level__n", "aria-hidden": "true", text: String(n) }),
      el("div", { class: "qbar__item" }, field("Severity", severity).node),
      el("div", { class: "qbar__item ab-level__op" }, op),
      ...fields.map((f) => el("div", { class: "qbar__item qbar__item--num ab-level__value" }, f.node)));
    if (steps.length > 1 && !ctx.readOnly) {
      row.append(el("button", { type: "button", class: "btn btn--ghost btn--sm btn--icon", "aria-label": `Remove level ${n}`, "data-tooltip": "Remove the level", dataset: { testid: `alert-level-${ref}-${n}-remove` }, on: { click: () => {
        ctx.scope.flush();
        write((x) => ({ ...x, steps: x.steps.filter((_, j) => j !== k) }));
        ctx.redraw(`add-level-${ref}`);
        ctx.notice(`Level ${n} removed.`);
      } } }, icon("trash", 16)));
    }
    ctx.register(at, row, null);
    return row;
  });
  const add = el("button", { type: "button", class: "btn btn--sm", dataset: { testid: `alert-level-${ref}-add`, focus: `add-level-${ref}` } }, icon("plus", 16), el("span", { text: "Add level" }));
  const full = steps.length >= LIMITS.levels;
  setInactive(add, full, "Each severity has a level.");
  add.addEventListener("click", () => {
    if (full) return ctx.notice("Each severity has a level.");
    ctx.scope.flush();
    write((x) => ({ ...x, steps: [...(Array.isArray(x.steps) ? x.steps : []), {}] }));
    return ctx.redraw(`level-${ref}-${steps.length + 1}`);
  });
  add.hidden = ctx.readOnly;
  const levels = el("div", { class: "ab-levels", role: "group", "aria-label": `Levels of ${ref}` }, ...rows,
    el("div", { class: "ab-levels__add" }, add, el("span", { class: "field__hint", text: "From the lowest severity to the highest: info, warning, critical." })));
  ctx.register(`expression/${i}/steps`, levels, null);
  return levels;
}

/** One expression card (30a.11). `i` is its index in `expressions`, `at` its index in the ref space. */
function expressionCard(ctx, e, i, at, types) {
  const raw = e && typeof e === "object" ? e : {};
  const ref = typeof raw.ref === "string" ? raw.ref : "";
  const write = (fn) => ctx.change((d) => ({ ...d, expressions: d.expressions.map((x, k) => (k === i ? fn(x) : x)) }));
  const place = `expression/${i}`;
  // The head: the chip of the ref, the select of the kind, the type, the radio "Alert condition" and "Remove".
  const kind = el("select", { class: "input ab-kind", "aria-label": `Type of ${ref}`, disabled: ctx.readOnly, dataset: { testid: `alert-expression-${ref}-kind`, focus: `kind-${ref}` } });
  if (!KINDS.includes(raw.kind)) kind.append(el("option", { value: "", text: "Choose a type" }));
  kind.append(...KINDS.map((k) => el("option", { value: k, text: KIND_WORDS[k] })));
  kind.value = KINDS.includes(raw.kind) ? raw.kind : "";
  kind.addEventListener("change", () => {
    ctx.scope.flush();
    write((x) => changeKind(x, kind.value));
    ctx.redraw(`kind-${ref}`);
  });
  ctx.register(`${place}/kind`, kind, null);
  const isThreshold = raw.kind === "threshold";
  const radio = el("input", { type: "radio", name: ctx.conditionName, class: "ab-radio", checked: ctx.draft().condition === ref && ref !== "",
    "aria-label": `Alert condition: ${ref}${isThreshold ? "" : ", not possible: not a Threshold"}`, dataset: { testid: `alert-expression-${ref}-condition` } });
  if (!isThreshold || ctx.readOnly) radio.setAttribute("aria-disabled", "true");
  radio.addEventListener("click", (event) => {
    if (!isThreshold || ctx.readOnly) {
      event.preventDefault();
      return;
    }
    ctx.change((d) => setMember(d, "condition", ref));
  });
  const condition = el("label", { class: `ab-condition${isThreshold ? "" : " is-inactive"}`, ...(isThreshold ? {} : { "data-tooltip": "Only the Threshold can be the condition: its levels give the severity." }) }, radio, el("span", { text: "Alert condition" }));
  const typeNode = el("span", { class: "ab-type", text: typeWords(types.get(ref)) });
  const head = el("div", { class: "qcard__head" }, el("span", { class: "qchip" }, el("span", { class: "qchip__name", text: ref })), kind, typeNode, el("span", { class: "ab-spacer" }), condition);
  if (!ctx.readOnly) {
    head.append(el("button", { type: "button", class: "btn btn--ghost btn--sm btn--icon", "aria-label": `Remove expression ${ref}`, "data-tooltip": "Remove", dataset: { testid: `alert-expression-${ref}-remove` }, on: { click: () => {
      ctx.scope.flush();
      ctx.change((d) => removeExpression(d, i), { redraw: true, focus: `add-${raw.kind || "reduce"}` });
      ctx.notice(`Expression ${ref} removed.`);
    } } }, icon("trash", 16)));
  }
  ctx.derived(() => {
    typeNode.textContent = typeWords(ctx.types().get(ref));
  });

  const row = el("div", { class: "qbar", role: "group", "aria-label": `Settings of expression ${ref}` });
  const body = [row];
  const input = () => {
    const control = inputSelect(ctx, { at, value: raw.input, ref, apply: (v) => write((x) => setMember(x, "input", v)) });
    ctx.register(`${place}/input`, control, null);
    return rowItem("Input", control, "ab-input");
  };
  const fn = () => {
    const control = choiceSelect(ctx, { items: FUNCTIONS, value: raw.function, testid: `alert-expression-${ref}-function` });
    control.addEventListener("change", () => write((x) => setMember(x, "function", control.value === "" ? undefined : control.value)));
    ctx.register(`${place}/function`, control, null);
    return rowItem("Function", control);
  };
  if (raw.kind === "reduce") {
    const mode = segmented({ label: `Mode of ${ref}`, items: MODES.map(([value, label]) => ({ value, label })), value: MODES.some(([v]) => v === raw.mode) ? raw.mode : null,
      onChange: (v) => write((x) => setMember(x, "mode", v)) });
    if (ctx.readOnly) for (const b of mode.el.querySelectorAll("button")) b.disabled = true;
    mode.el.dataset.testid = `alert-expression-${ref}-mode`;
    ctx.register(`${place}/mode`, mode.el, null);
    row.append(input(), fn(), el("div", { class: "qbar__item qbar__item--fixed" }, mode.el));
  } else if (raw.kind === "resample") {
    const win = textField(ctx.scope, { label: "Window", value: typeof raw.window === "string" ? raw.window : "", mono: true, placeholder: "5m", testid: `alert-expression-${ref}-window`,
      apply: (t) => write((x) => setMember(x, "window", t === "" ? undefined : t)) });
    win.control.readOnly = ctx.readOnly;
    ctx.register(`${place}/window`, win.control, null);
    row.append(input(), el("div", { class: "qbar__item qbar__item--num" }, win.node), fn());
  } else if (raw.kind === "math") {
    const refs = earlierRefs(ctx.draft(), at);
    const helpId = uniqueId("math-help");
    const math = textField(ctx.scope, { label: "Math", value: typeof raw.expression === "string" ? raw.expression : "", mono: true, placeholder: "$A > 120 && $B == 1", testid: `alert-expression-${ref}-math`,
      apply: (t) => write((x) => setMember(x, "expression", t === "" ? undefined : t)) });
    math.control.maxLength = LIMITS.mathBytes;
    math.control.readOnly = ctx.readOnly;
    math.control.setAttribute("aria-describedby", `${math.control.getAttribute("aria-describedby") || ""} ${helpId}`.trim());
    ctx.register(`${place}/expression`, math.control, null);
    row.append(el("div", { class: "qbar__item qbar__item--grow" }, math.node));
    body.push(el("p", { class: "field__hint ab-math-help", id: helpId, text: `Earlier refs: ${refs.length ? refs.map((r) => `$${r}`).join(" ") : "none"}. ${MATH_HELP}` }));
  } else if (raw.kind === "threshold") {
    row.append(input());
    body.push(thresholdBody(ctx, raw, i, ref));
  }
  const list = problemList();
  ctx.cardList(place, list);
  return el("section", { class: "qcard xcard", "aria-label": `Expression ${ref}`, dataset: { testid: `alert-expression-${ref}` } }, head, ...body, list);
}

/** The section "Expressions" (30a.11): the count, the cards, the add row and the list of the section (the condition). */
export function expressionsSection(ctx) {
  const d = ctx.draft();
  const list = Array.isArray(d.expressions) ? d.expressions : [];
  const nq = Array.isArray(d.queries) ? d.queries.length : 0;
  const types = ctx.types();
  const cards = list.map((e, i) => expressionCard(ctx, e, i, nq + i, types));
  const full = list.length >= LIMITS.expressions;
  const threshold = hasThreshold(d);
  const adds = KINDS.map((kind) => {
    const b = el("button", { type: "button", class: "btn btn--sm", dataset: { testid: `alert-add-${kind}`, focus: `add-${kind}` } }, icon("plus", 16), el("span", { text: KIND_WORDS[kind] }));
    const why = full ? "16 expressions at most" : kind === "threshold" && threshold ? "One Threshold: the condition" : "";
    setInactive(b, Boolean(why), why);
    b.addEventListener("click", () => {
      if (full) return ctx.notice("An alert has 16 expressions at most.");
      if (why) return ctx.notice("An alert has one Threshold: its condition.");
      ctx.scope.flush();
      const ref = (() => {
        const next = addExpression(ctx.draft(), kind);
        return next.expressions[next.expressions.length - 1].ref;
      })();
      return ctx.change((x) => addExpression(x, kind), { redraw: true, focus: `kind-${ref}` });
    });
    return b;
  });
  const addRow = el("div", { class: "ab-addrow", role: "group", "aria-label": "Add an expression" }, el("span", { class: "ab-addrow__word", "aria-hidden": "true", text: "Add" }), ...adds);
  addRow.hidden = ctx.readOnly;
  const sectionList = problemList();
  ctx.cardList("expressions", sectionList);
  return el("section", { class: "ab-section", "aria-labelledby": "ab-expressions-title" },
    el("h3", { class: "ab-section__title", id: "ab-expressions-title" }, el("span", { text: "Expressions" }), el("span", { class: "ab-count", text: `${list.length} of ${LIMITS.expressions}` })),
    ...(list.length ? cards : [el("p", { class: "ab-empty", text: "No expression. Add a Threshold: it is the condition." })]),
    addRow,
    sectionList);
}
