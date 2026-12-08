// The events of the handle of a table column (9.20): a drag with the pointer, the keys Left and Right, a double click and Escape.
// The module holds no layout and no draft. The table gives the functions that read and show the width, and the one that keeps it.

import { clampColumnWidth, widthAfterKey } from "../table_model.js";

/**
 * Binds the events of `handle`. `o` has these functions:
 * - `width()`: the width (px) of the column now.
 * - `begin()`: a drag starts. The table keeps the state that `revert` gives back.
 * - `preview(w)`: shows the width `w` at once, with no save.
 * - `revert()`: shows the state that `begin` kept (Escape, or a drag that ends on its start width).
 * - `commit(w, { fromKey })`: keeps the final width `w`.
 * - `fit()`: the width that shows the whole content (a double click).
 * - `dragging(on)`: marks the table while a drag runs.
 * `doc` is the document: it gets the key Escape during a drag, because the mouse leaves the focus where it was.
 * Returns `{ destroy }`, which removes the listener of the document.
 */
export function attachResize(handle, o, doc = globalThis.document) {
  let drag = null; // { startX, startW, w, pointerId }

  const onDragKey = (event) => {
    if (event.key !== "Escape" || !drag) return;
    event.preventDefault();
    event.stopPropagation();
    cancel();
  };

  function stop() {
    if (doc) doc.removeEventListener("keydown", onDragKey, { capture: true });
    o.dragging(false);
    const d = drag;
    drag = null;
    return d;
  }

  function cancel() {
    if (!drag) return;
    const id = drag.pointerId;
    stop();
    o.revert();
    // The release gives a `lostpointercapture` event: it finds no drag and does nothing.
    if (handle.hasPointerCapture && handle.hasPointerCapture(id)) handle.releasePointerCapture(id);
  }

  function finish() {
    if (!drag) return;
    const d = stop();
    // No change: the column keeps its old state. An automatic column stays automatic.
    if (d.w === d.startW) o.revert();
    else o.commit(d.w, { fromKey: false });
  }

  handle.addEventListener("pointerdown", (event) => {
    if (event.pointerType === "mouse" && event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    if (drag) return;
    if (handle.setPointerCapture) handle.setPointerCapture(event.pointerId);
    const startW = Math.floor(o.width());
    drag = { startX: event.clientX, startW, w: startW, pointerId: event.pointerId };
    o.begin();
    o.dragging(true);
    if (doc) doc.addEventListener("keydown", onDragKey, { capture: true });
  });
  handle.addEventListener("pointermove", (event) => {
    if (!drag) return;
    const w = clampColumnWidth(drag.startW + event.clientX - drag.startX);
    if (w === drag.w) return;
    drag.w = w;
    o.preview(w);
  });
  handle.addEventListener("pointerup", finish);
  handle.addEventListener("pointercancel", cancel);
  handle.addEventListener("lostpointercapture", finish);
  // A click on the handle is not a click on the header: it never sorts.
  handle.addEventListener("click", (event) => event.stopPropagation());
  handle.addEventListener("dblclick", (event) => {
    event.preventDefault();
    event.stopPropagation();
    const w = o.fit();
    if (w === Math.floor(o.width())) return;
    o.preview(w);
    o.commit(w, { fromKey: false });
  });
  handle.addEventListener("keydown", (event) => {
    const now = Math.floor(o.width());
    const w = widthAfterKey(now, event.key, event.shiftKey);
    if (w === null) return;
    event.preventDefault();
    event.stopPropagation();
    if (w === now) return;
    o.preview(w);
    o.commit(w, { fromKey: true });
  });

  return {
    destroy() {
      if (doc) doc.removeEventListener("keydown", onDragKey, { capture: true });
    },
  };
}
