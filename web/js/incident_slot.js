// The slot of the open incidents (9.7, 30a.4): a dot and a count. The button Alerts of the home page and the chip of the alerts page both have it.
// The slot has a fixed width: the dot has the colour of the highest level, the count has room for three digits.

import { el } from "./ui.js";

const DOT = { critical: "var(--viz-red)", warning: "var(--viz-yellow)", info: "var(--viz-blue)" };

/** One slot: `node` is the element, `set({ n, worst, unknown })` paints it. `worst` is the highest level of the open incidents, or null. */
export function incidentSlot() {
  const dot = el("span", { class: "inc-slot__dot", "aria-hidden": "true" });
  const count = el("span", { class: "badge inc-slot__n" });
  const node = el("span", { class: "inc-slot" }, dot, count);
  const set = ({ n, worst = null, unknown = false }) => {
    count.textContent = unknown ? "-" : String(n);
    count.className = `badge ${unknown ? "badge--unknown" : n ? "badge--error" : ""} inc-slot__n`;
    dot.style.background = unknown ? "var(--muted)" : n ? DOT[worst] || DOT.critical : "var(--success)";
  };
  return { node, set };
}
