// The query area (10.3, 30a.1 rules 2 and 3): the queries of a draft, the row of the settings of a query and its SQL area.
// The panel editor and the alert builder use this one module. A host object gives the draft, the sources, the errors, the eye and the layout.
// The layout "strip" is the chip strip of 10.3 with one query on view. The texts and the hooks (`data-testid`) of 10.3 stay for a panel.

import { button, el, icon, toggle } from "../ui.js";
import { field, segmentedField, selectOf } from "./form.js";
import { deleteAt, hasInstant, refErrorIn, setAt, setInstantAt, setSourceAt } from "./query_ops.js";
import { createSqlEditor } from "./sql_editor.js";

const SOURCE_KINDS = { clickhouse: "ClickHouse", postgres: "PostgreSQL", mongodb: "MongoDB", kafka: "Kafka", prometheus: "Prometheus", mysql: "MySQL", redis: "Redis" };

// The item of a source in a select of sources (6.22, 10.3): "Label (PostgreSQL, up)". An unknown kind shows as the API gives it.
const sourceText = (s) => `${s.label || s.id} (${[SOURCE_KINDS[s.kind] || s.kind, s.state].filter(Boolean).join(", ")})`;

/** The items of a select of sources: each source of `sources`, and first the source `id` with "(not available to you)" when the list does not hold it. */
export function sourceOptions(sources, id) {
  const options = sources.map((s) => [s.id, sourceText(s)]);
  if (!sources.some((s) => s.id === id)) options.unshift([id, `${id} (not available to you)`]);
  return options;
}

/** The kind of the source `id` in `sources`, or "" for a source that the list does not hold. */
export const kindOf = (sources, id) => (sources.find((s) => s.id === id) || {}).kind || "";

// The segments of "Format" (4.15).
const FORMATS = { table: "Table", time_series: "Time series", logs: "Logs" };

/**
 * The query area of the host `host`. All the members are mandatory:
 * - `layout`: "strip". Another value throws an error. The layout "cards" of 30a.10 is not in this module yet.
 * - `items()`: the queries of the draft now, as the items of `query_ops.js`. `apply(fn)` changes the draft with `fn`, a function of a list.
 * - `sources()`: the list of `GET api/sources`. `errors(index)`: the lines (from 1) that the SQL area of the query at `index` marks.
 * - `eye`: `hidden(index)` gives the state of the eye of a query, and `set(index, hide)` changes it.
 * - `scope`: the debounce scope of the host (`forms/controls.js`). A flush of the host applies the text of "Name" that waits.
 * - `at()`: the index of the query on view. `select(index)` puts another query on view and draws the area again.
 * - `formats`: the values of "Format", in order. `refusal()`: the text that tells why "Add query" is off, or "".
 * - `add(items, index)`: the items with the new query of "Add query" at the end. `index` is the query on view.
 * - `rename(index, ref, final, done)`: the rename of the query at `index` to `ref`, a valid name that no other item has. The host also changes
 *   the names of the old ref outside the items. It calls `done(true)` after the change, or `done(false)` to put the old name back in the field.
 *   `final` is true at the end of the entry (the event `change`).
 * - `variables()`: the names of the variables of the SQL area. `run()`: the run of Ctrl+Enter.
 * - `onSource(index)`: the area calls it after a change of the source of the query at `index`.
 * - `row(q, index)`: the nodes at the end of the row "Query settings". `below(q, index, sql)`: the nodes under the row, with `sql.el`.
 * The area gives { el, sql, mark, strip }: its node, the SQL area of the query on view, `mark()` that reads `errors` again, and `strip()`
 * that draws the chips again.
 */
export function createQueryArea(host) {
  if (host.layout !== "strip") throw new Error(`query area: unknown layout ${JSON.stringify(host.layout)}`);
  const { scope } = host;
  const at = host.at();
  const q = host.items()[at];

  // The strip of chips above the row (10.3): one chip for each query, with its eye and its "Delete", and "Add query".
  function chipStrip() {
    const list = host.items();
    const strip = el("div", { class: "qchips", role: "group", "aria-label": "Queries", dataset: { testid: "query-chips" } });
    list.forEach((x, i) => {
      const chosen = i === host.at();
      const hidden = host.eye.hidden(i);
      const chip = el("span", { class: "qchip", dataset: { selected: String(chosen), hidden: String(hidden) } },
        el("button", { type: "button", class: "qchip__name", text: x.ref, "aria-pressed": String(chosen), "aria-label": `Query ${x.ref}${hidden ? ", hidden" : ""}`, dataset: { testid: `query-chip-${x.ref}` }, on: { click: () => host.select(i) } }),
        // A toggle keeps its name; aria-pressed gives the state (B08). The tooltip says what a click does.
        el("button", { type: "button", class: "qchip__eye", "aria-pressed": String(hidden), "aria-label": `Hide query ${x.ref}`, "data-tooltip": hidden ? "Show the query" : "Hide the query", dataset: { testid: `query-hide-${x.ref}` }, on: { click: () => {
          scope.flush();
          host.eye.set(i, !hidden);
          host.select(host.at());
        } } }, icon(hidden ? "eye-off" : "eye", 14)));
      if (list.length > 1) {
        chip.append(el("button", { type: "button", class: "qchip__delete", "aria-label": `Delete query ${x.ref}`, "data-tooltip": "Delete", dataset: { testid: `query-delete-${x.ref}` }, on: { click: () => {
          scope.flush();
          host.apply((items) => deleteAt(items, i));
          // The chips after the deleted one move up, so a selection after it moves with them.
          const now = host.at();
          host.select(Math.min(i < now ? now - 1 : now, list.length - 2));
        } } }, icon("close", 14)));
      }
      strip.append(chip);
    });
    const refusal = host.refusal();
    const add = button("Add query", { dataset: { testid: "query-add" }, "aria-disabled": refusal ? "true" : "false", ...(refusal ? { title: refusal, "data-tooltip": refusal } : {}), on: { click: () => {
      if (refusal) return;
      scope.flush();
      host.apply((items) => host.add(items, host.at()));
      host.select(host.items().length - 1);
    } } }, "plus", { size: "sm" });
    if (refusal) add.classList.add("is-disabled");
    strip.append(add);
    return strip;
  }

  // The item shows the kind of the source (6.22): "Label (PostgreSQL, up)".
  const source = field("Source", selectOf(sourceOptions(host.sources(), q.source), q.source));
  // The row has no room for a visible label here: the label stays for the screen reader, and the title says the name.
  source.node.querySelector(".field__label").classList.add("visually-hidden");
  source.control.title = "Source";
  // The kind of the source of the query now, or "" for a source that the list does not hold.
  const kindOfSource = (sourceId) => kindOf(host.sources(), sourceId);
  // The check box "Instant" (10.3, 7.51): only for a query of a `prometheus` source. It is in the row of the query, and the source decides if it shows.
  const instant = toggle({
    label: "Instant",
    kind: "check",
    checked: q.instant === true,
    testid: "query-instant",
    onChange: (checked) => host.apply((x) => setInstantAt(x, host.at(), checked)),
  });
  instant.input.title = "Run an instant query: one value for each series at the end of the range.";
  const instantItem = el("div", { class: "qbar__item qbar__item--check", hidden: !hasInstant(kindOfSource(q.source)) }, instant.el);
  source.control.addEventListener("change", () => {
    const kind = kindOfSource(source.control.value);
    // A change of the source to another kind removes the member `instant` in the same draft change (10.3).
    host.apply((x) => setSourceAt(x, host.at(), source.control.value, kind));
    instantItem.hidden = !hasInstant(kind);
    if (!hasInstant(kind)) instant.input.checked = false;
    // The colours and the tree of the text follow the kind of the source now (10.3c).
    sql.refresh();
    host.onSource(host.at());
  });
  const format = segmentedField("Format", host.formats.map((value) => ({ value, label: FORMATS[value] })), q.format, (value) => host.apply((x) => setAt(x, host.at(), { format: value })));
  // The group of the choices has the name "Format" (aria-label), so the visible label of the field leaves the row.
  format.node.querySelector(".field__label").remove();

  // The field "Name" (10.3): a text of the grammar of 4.3. The text applies 300 ms after the last key. A rename that asks first waits for
  // the end of the entry (the event `change`).
  const name = field("Name", el("input", { class: "input input--mono input--ref", type: "text", value: q.ref, maxlength: "16", spellcheck: "false", autocomplete: "off", dataset: { testid: "query-ref" } }));
  const rename = (final) => {
    const ref = name.control.value.trim();
    const items = host.items();
    const i = host.at();
    if (!items[i]) return;
    const error = refErrorIn(items, i, ref);
    name.error(error);
    if (error || ref === items[i].ref) return;
    const old = items[i].ref;
    host.rename(i, ref, final, (ok) => {
      if (ok) return strip();
      name.control.value = old;
      name.error("");
    });
  };
  name.control.addEventListener("input", scope.debounce(() => rename(false), 300));
  name.control.addEventListener("change", () => rename(true));

  const sql = createSqlEditor({
    lines: q.sql,
    // The dialect of the syntax tree follows the kind of the source now (10.3c); the JSON reader needs the names of the variables.
    dialect: () => kindOfSource(host.items()[host.at()]?.source) || "clickhouse",
    variables: host.variables,
    onChange: (lines) => host.apply((x) => setAt(x, host.at(), { sql: lines })),
    onRun: host.run,
  });

  let chips = chipStrip();
  // A rename draws the chips again, and the text field of the name keeps the focus.
  function strip() {
    const fresh = chipStrip();
    chips.replaceWith(fresh);
    chips = fresh;
  }

  // One row (10.3): Source, Format, Instant, Name, then the items of the host.
  const row = el("div", { class: "qbar", role: "group", "aria-label": "Query settings" },
    el("div", { class: "qbar__item qbar__item--source" }, source.node),
    el("div", { class: "qbar__item qbar__item--fixed" }, format.node),
    instantItem,
    el("div", { class: "qbar__item qbar__item--name" }, name.node),
    ...host.row(q, at));
  return {
    el: el("div", { class: "qarea" }, chips, row, ...host.below(q, at, sql)),
    sql,
    mark: () => sql.markLines(host.errors(host.at())),
    strip,
  };
}
