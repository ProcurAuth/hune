// The status panel (9.19j, 4.33h): one card for all the items. The fill is the colour of the worst item. The card says how many items are in
// trouble and lists them, the worst first. The rank of an item is the number of its active threshold step, counted from the good end (status_model.js).
// The text of the data goes in with textContent only. The module has no timer: one ResizeObserver and one listener of `hune-theme`, both removed by `destroy`.
import { fillOf, parseCss, readableTextOn, resolveFill } from "../colors.js";
import { el } from "../ui.js";
import { reduceItems } from "./items.js";
import { selectReduceFields } from "../reduce.js";
import { sharedRange } from "./series.js";
import { MAX_STATUS_ITEMS, activeStep, badStep, buildCard, countText, limitText, lineText } from "../status_model.js";

// The padding of the card: 12 px, or 8 px when its box is 100 px high or less (the rule of the tile of a stat, 9.19).
const PAD = 12;
const PAD_SMALL = 8;
const SMALL_BOX = 100;

// The ink on a fill, by the colour of the fill (9.19j, section 3): black or white from the luminance 0.179. A fill that shows the panel (no
// colour, `transparent`, an alpha below 1) has the text colour of the theme.
export function inkOf(fill) {
  if (typeof fill !== "string" || fill === "transparent") return "var(--text)";
  const parsed = parseCss(fill);
  if (!parsed || parsed.a < 1) return "var(--text)";
  return readableTextOn(fill);
}

// The entries of the model for the reduced items, with the colours of the theme (`dark`). The scale of an item is the scale of its display
// (display.js): an end that the field sets wins over the range of the data.
function entriesOf(items, range, dark) {
  return items.map((item) => {
    const cfg = item.field.config;
    const set = cfg.set || {};
    const th = cfg.thresholds;
    const steps = th && th.steps ? th.steps.length : 1;
    const worse = set.worse_when === "low" ? "low" : "high";
    const min = Number.isFinite(set.min) || !Number.isFinite(range.min) ? cfg.min : range.min;
    const max = Number.isFinite(set.max) || !Number.isFinite(range.max) ? cfg.max : range.max;
    const raw = item.display.raw;
    const hasNumber = typeof raw === "number" && Number.isFinite(raw);
    const index = hasNumber ? activeStep(th, raw, min, max) : -1;
    const bad = th && th.steps && th.steps.length ? resolveFill(th.steps[badStep(steps, worse)].color, dark) : null;
    // An item with no number shows the text `no_value`, else "No data" (a mapping can give its own text).
    const text = hasNumber || item.display.mapped ? item.text : cfg.no_value !== null && cfg.no_value !== undefined ? cfg.no_value : "No data";
    return { name: item.name, text, steps, index, worse, color: fillOf(item.display, dark), badColor: bad };
  });
}

// Draws a panel of type `status` in `host` (9.19j). An error of the data goes to the frame as an exception. The cap of the items gives the state
// `data-limit` and a message, with no card. The return value is the handle of the frame: `state` and `destroy`.
export function render(host, ctx) {
  const { panel, fields, baseNames, key } = ctx;
  const o = panel.options;
  const id = key ?? panel.id;
  const kept = selectReduceFields(fields, baseNames, o.reduce.fields);
  if (kept.length > MAX_STATUS_ITEMS) {
    const note = el("p", { class: "panel-limit", role: "note", text: limitText(kept.length), dataset: { testid: `status-${id}-note` } });
    host.append(note);
    return { state: "data-limit", destroy: () => note.remove() };
  }
  for (const index of kept) {
    const kind = fields[index].kind;
    if (kind !== "number" && kind !== "number_text") throw new Error(`The field ${ctx.names[index]} is not a number field.`);
  }
  if (!kept.length) throw new Error("The data has no number field.");

  const title = panel.title || "Untitled";
  const root = el("div", { class: "status", role: "region", "aria-label": `${title}, status card`, "aria-live": "off", dataset: { testid: `status-${id}` } });
  const count = el("p", { class: "status__count", dataset: { testid: `status-${id}-count` } });
  const body = el("div", { class: "status__body" }, count);
  root.append(body);
  host.append(root);
  let first = null;
  let rest = null;

  // The items are reduced once. A change of the theme keeps the text and the order, so only the colours change.
  const dark = () => !(document.documentElement && document.documentElement.dataset.theme === "light");
  const items = reduceItems(ctx, o.reduce);
  const range = sharedRange(fields);
  const card = buildCard(entriesOf(items, range, dark()), o.show);
  count.textContent = countText(card.trouble, card.items);
  const line = (e) => {
    const text = lineText(e.name, e.text);
    return el("li", { class: "status__item", title: text, text, dataset: { testid: `status-item-${id}` } });
  };
  const inTrouble = card.lines.filter((e) => e.trouble);
  if (inTrouble.length) {
    first = el("ul", { class: "status__list", "aria-label": "In trouble", dataset: { testid: `status-${id}-list` } }, ...inTrouble.map(line));
    body.append(first);
  }
  if (o.show === "all") {
    const others = card.lines.filter((e) => !e.trouble);
    if (others.length) {
      rest = el("ul", { class: "status__list status__list--rest", "aria-label": "Not in trouble", dataset: { testid: `status-${id}-rest` } }, ...others.map(line));
      body.append(rest);
    }
  }

  let tabstop = false;
  const publish = (fill, ink) => {
    root.dataset.status = JSON.stringify({
      items: card.items,
      trouble: card.trouble,
      show: o.show,
      worst: card.worst ? card.worst.name : null,
      fill,
      ink,
      lines: card.lines.map((e) => [e.name, e.text, e.rank]),
      tabstop,
    });
  };

  // The colours depend on the theme: a named colour has its own shade in the light theme (colors.js).
  let fillNow = "transparent";
  let inkNow = "var(--text)";
  function paint() {
    const fresh = buildCard(entriesOf(items, range, dark()), o.show);
    const fill = fresh.fill === null ? "transparent" : fresh.fill;
    fillNow = fill;
    inkNow = inkOf(fill);
    root.style.setProperty("--status-fill", fill);
    root.style.setProperty("--status-ink", inkNow);
    publish(fillNow, inkNow);
  }

  // The size: the padding by the height of the box, and a tab stop while the content scrolls (9.19j, sections 5 and 7).
  function fit() {
    const h = root.clientHeight;
    if (Number.isFinite(h) && h > 0) root.style.setProperty("--status-pad", `${h > SMALL_BOX ? PAD : PAD_SMALL}px`);
    const scrolls = Number.isFinite(root.scrollHeight) && Number.isFinite(h) && root.scrollHeight > h + 1;
    if (scrolls !== tabstop) {
      tabstop = scrolls;
      if (scrolls) root.setAttribute("tabindex", "0");
      else root.removeAttribute("tabindex");
      publish(fillNow, inkNow);
    }
  }

  paint();
  // The padding has its full value from the first draw, so a new draw of the same card has the same markup. `fit` lowers it for a small box.
  root.style.setProperty("--status-pad", `${PAD}px`);
  fit();
  const observer = typeof ResizeObserver === "function" ? new ResizeObserver(fit) : null;
  if (observer) observer.observe(host);
  const onTheme = () => paint();
  document.addEventListener("hune-theme", onTheme);
  return {
    destroy() {
      if (observer) observer.disconnect();
      document.removeEventListener("hune-theme", onTheme);
      root.remove();
    },
  };
}
