// The loading preview of the family `box` (9.11), for the panel types `status`, `treemap`, `service_graph` and `xyzchart`.
// The loaded panels are drawn by web/js/panels/<type>.js and styled by web/css/panel-<type>.css.
//
// The document fixes the box of the plot and the warning line above it. It fixes nothing else that is visible: the items, the tiles, the nodes and the
// points are data. A shape would claim a fact, so the preview draws the plot box only, with no fill and no mark, and the light of the page crosses it.
//
// Tree: the root `.skel` is a flex column. It holds the optional warning line and the plot node `.skel__box`. The box that the registry gives is
// the box of the body inside its padding, so the same code serves the four types. The CSS of the body gives the padding of each type.
//
// Parts that the harness measures: `plot` (the plot node, EXACT: the box of the loaded `.panel__plot`) and `warning`.

import { EXACT, PARTS, exact, node, partAttrs, resultOf, unknown, warningNode } from "./common.js";

export function build(panel, box, doc, ctx) {
  const warning = warningNode(panel);
  const plot = node("skel__box", {}, [], "div", partAttrs(PARTS.PLOT, EXACT));
  // With a warning line the plot node is lower than the preview box by a height that the browser gives: the width stays exact.
  const bounds = { plotW: exact(box.w), plotH: warning ? unknown() : exact(box.h) };
  return resultOf(warning ? [warning, plot] : [plot], bounds, ["box", ...(warning ? ["warning"] : [])]);
}
