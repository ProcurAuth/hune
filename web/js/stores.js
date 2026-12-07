// The words and the pure helpers of the list and the dialogs for the one store of the instance (9.7, 9.8). The functions here are pure, so a test
// runs them without a browser. The texts are the one place of the words that the page says about a refused write and a stale file.

export const STALE_CARD_TEXT = "The file is not valid. The last valid version is shown.";
export const STALE_PAGE_TEXT = "The file of this dashboard is not valid. The last valid version is shown.";
export const READ_ONLY_ERROR_TEXT = "This instance is read-only. It cannot be changed.";

// True when the member `root` of the answer of GET /api/folders says that the user can write at the root (a dashboard with no folder). An older server
// has no member `root`: false. The right never comes from a folder.
export const rootWritable = (root) => Boolean(root) && Boolean(root.access) && root.access.write === true;

// True for the group of the dashboards with no folder (groupDashboards below). Its title never shows.
export const isRootGroup = (group) => Boolean(group) && Boolean(group.folder) && group.folder.root === true;

// True for a dashboard whose file is not valid now: the page shows the last valid state.
export const isStale = (entity) => Boolean(entity) && typeof entity.stale === "string" && entity.stale !== "";

// ASCII-only lower case (9.7): non-ASCII letters keep their case.
export const fold = (text) => String(text ?? "").replace(/[A-Z]/g, (c) => c.toLowerCase());

export const compareText = (a, b) => {
  const x = fold(a);
  const y = fold(b);
  return x < y ? -1 : x > y ? 1 : 0;
};

// Groups the dashboards by folder: the root group first, then the folders in title order, dashboards in title order (9.7).
// A dashboard with no folder (`folder` null) is in the ROOT group, one for the instance: { folder: { id: null, root: true, title: "Root",
// access: { write: false } }, items }. Its title never shows. { descending: true } is the viewer preference "Z-A": the folders and the dashboards in the
// reverse order; the root group stays first. A title shows above a group only when the page has two groups or more (the root group counts).
export function groupDashboards(folders, items, { descending = false } = {}) {
  const byFolder = new Map(folders.map((f) => [f.id, { folder: f, items: [] }]));
  let root = null;
  for (const item of items) {
    if (item.folder === null) {
      if (!root) root = { folder: { id: null, root: true, title: "Root", access: { write: false } }, items: [] };
      root.items.push(item);
      continue;
    }
    if (!byFolder.has(item.folder)) byFolder.set(item.folder, { folder: { id: item.folder, title: item.folder, access: { write: false } }, items: [] });
    byFolder.get(item.folder).items.push(item);
  }
  const groups = [...byFolder.values()].sort((a, b) => compareText(a.folder.title, b.folder.title) || compareText(a.folder.id, b.folder.id));
  for (const group of root ? [root, ...groups] : groups) group.items.sort((a, b) => compareText(a.title, b.title) || compareText(a.uid, b.uid));
  if (descending) {
    groups.reverse();
    for (const group of root ? [root, ...groups] : groups) group.items.reverse();
  }
  return root ? [root, ...groups] : groups;
}

// What a card shows beside the badge of the last change: the mark of a file that is not valid. A read-only instance has no other mark.
export function cardMarks(item) {
  return { stale: isStale(item) };
}
