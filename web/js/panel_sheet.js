// The style sheet of a panel type, loaded on first use with the module of the type (9.11, 9.2). A line of `LOADERS` in panel_frame.js joins the
// import of a module and its sheet: `withSheet(<the import of the module>, <the path of the sheet>)`. The quoted path of the
// import stays in panel_frame.js, so the measure of the page budget counts the module (9.30).

import { assetUrl } from "./config.js";
import { el } from "./ui.js";

// The promise of each sheet, by path. A sheet that failed is not in this map: the next call loads it again.
const SHEETS = new Map();

// The promise of the sheet at `path` (relative to the static root, for example "css/panel-status.css"). The page makes one `link` element for each
// path: a second call gives the same promise. The promise resolves on the event `load` and rejects on the event `error`. It has no time limit,
// because the `import()` of a module has none. A failed `link` leaves the page, so a new call makes a new `link`.
export function loadSheet(path) {
  const known = SHEETS.get(path);
  if (known) return known;
  const promise = new Promise((resolve, reject) => {
    const href = assetUrl(path);
    const link = el("link", { rel: "stylesheet", href });
    link.addEventListener("load", () => resolve(), { once: true });
    link.addEventListener("error", () => {
      link.remove();
      SHEETS.delete(path);
      reject(new Error(`The style sheet ${href} did not load.`));
    }, { once: true });
    document.head.append(link);
  });
  SHEETS.set(path, promise);
  return promise;
}

// Joins the import of a module and its sheet. `imported` is the promise of `import(...)`. The result is the promise of the module, and it is
// ready only when the module and the sheet have both loaded. A failed sheet gives a rejected promise, as a failed `import()` does, so the frame
// shows the state `error` with "Retry" (9.11). "Retry" calls the line of `LOADERS` again, and the sheet loads again.
export function withSheet(imported, path) {
  return Promise.all([imported, loadSheet(path)]).then(([mod]) => mod);
}
