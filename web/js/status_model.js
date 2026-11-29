// The model of the status card (4.33h, 9.19j): the active step of an item, its rank, the order of the lines, the count line, the choice of
// the worst item and the cap. Pure functions: no DOM access, no colour maths. The panel module `panels/status.js` calls them.

// The cap of 4.35: the fields that `reduce` keeps, in all the queries together.
export const MAX_STATUS_ITEMS = 200;

// The index of the active step of `thresholds` for `value` (9.16), or -1 when the value is no number or the steps are absent.
// `min` and `max` serve the mode `percentage`: an empty scale gives the first step.
export function activeStep(thresholds, value, min, max) {
  if (typeof value !== "number" || !Number.isFinite(value)) return -1;
  const steps = thresholds && thresholds.steps;
  if (!steps || steps.length === 0) return -1;
  let compared = value;
  if (thresholds.mode === "percentage") {
    if (!(max !== min) || !Number.isFinite(min) || !Number.isFinite(max)) return 0;
    compared = ((value - min) / (max - min)) * 100;
  }
  let active = 0;
  for (let i = 1; i < steps.length; i++) {
    const at = steps[i].value;
    if (at !== null && at !== undefined && at <= compared) active = i;
    else break;
  }
  return active;
}

// The rank of an item (9.19j, section 2). `steps` is the number of steps, `index` the active step (-1: no number), `worse` is "high" or "low".
// A rank of 0 is the good end. An item with no number has the rank of the bad end, at 1 or more, so it is always in trouble.
export function rankOf(steps, index, worse) {
  if (index < 0) return Math.max(steps - 1, 1);
  return worse === "low" ? steps - 1 - index : index;
}

// The index of the bad end step: the last step for "high", the first step for "low" (9.19j, section 3).
export function badStep(steps, worse) {
  return worse === "low" ? 0 : steps - 1;
}

// The text of the count line (9.19j, section 4): the form has no plural.
export function countText(trouble, items) {
  return `${trouble} of ${items} items in trouble`;
}

// The text of a line: the name, a hyphen between two blanks, and the display text.
export function lineText(name, text) {
  return `${name} - ${text}`;
}

// The message of the state `data-limit` (9.19j, section 6).
export function limitText(count) {
  return `Too many items: ${count.toLocaleString("en-US")}. The limit is ${MAX_STATUS_ITEMS.toLocaleString("en-US")}.`;
}

/**
 * The card of the items. Each entry is { name, text, steps, index, worse, color, badColor }: `steps` is the number of steps of the field,
 * `index` its active step (-1: no number), `worse` is "high" or "low", `color` the colour of its display or null, and `badColor` the colour
 * of its bad end step or null. `show` is "problems" or "all".
 * Gives { items, trouble, order, worst, fill, lines }: `order` lists the entries from the worst, with a stable sort; `worst` is the first one;
 * `fill` is the colour of the worst item, else the colour of its bad end when it has no number, else null; `lines` are the entries to draw.
 */
export function buildCard(entries, show) {
  const ranked = entries.map((e, order) => {
    const rank = rankOf(e.steps, e.index, e.worse);
    return { ...e, rank, trouble: rank > 0 || e.index < 0, order };
  });
  ranked.sort((a, b) => b.rank - a.rank || a.order - b.order);
  const trouble = ranked.filter((e) => e.trouble).length;
  const worst = ranked.length ? ranked[0] : null;
  let fill = null;
  if (worst) fill = worst.color !== null && worst.color !== undefined ? worst.color : worst.index < 0 ? worst.badColor ?? null : null;
  const lines = show === "all" ? ranked : ranked.filter((e) => e.trouble);
  return { items: ranked.length, trouble, order: ranked, worst, fill, lines };
}
