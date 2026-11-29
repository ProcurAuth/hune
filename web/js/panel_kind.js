// The panel types that have no query (4.13): a text panel and a clock panel have no `data`, no `transforms`, no `fields` and no `repeat`. The page
// and the editor use this one test in place of a test of the type `text`.

/** True when a panel of the type `type` has a query. */
export const hasQuery = (type) => type !== "text" && type !== "clock";
