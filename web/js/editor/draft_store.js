// The draft in localStorage (10.8). Every access is in a try block: a failure never stops the page.
// A dashboard draft has the key `hune.draft.v1.<uid>`. An alert draft has the prefix ALERT_DRAFT_PREFIX (30a.15): the alert builder gives it
// as the last argument, and the rules of 10.8 stay the same.

import { DRAFT_PREFIX, draftKey, readRecord, resumeNotice } from "./draft.js";
import { absoluteTime, notify } from "../ui.js";

/** The key prefix of an alert draft (30a.15): `hune.alert-draft.v1.<uid>`, and `hune.alert-draft.v1.new` for a new alert. */
export const ALERT_DRAFT_PREFIX = "hune.alert-draft.v1.";

const keyOf = (uid, prefix) => (prefix === DRAFT_PREFIX ? draftKey(uid) : `${prefix}${uid}`);

export function readStored(uid, prefix = DRAFT_PREFIX) {
  try {
    return window.localStorage.getItem(keyOf(uid, prefix));
  } catch (error) {
    return null;
  }
}

// Returns true when the draft is kept.
export function writeStored(uid, record, prefix = DRAFT_PREFIX) {
  try {
    window.localStorage.setItem(keyOf(uid, prefix), JSON.stringify(record));
    return true;
  } catch (error) {
    return false;
  }
}

export function removeStored(uid, prefix = DRAFT_PREFIX) {
  try {
    window.localStorage.removeItem(keyOf(uid, prefix));
  } catch (error) {
    // Nothing to remove.
  }
}

/** The key of a stored draft with the prefix `prefix`, for the `storage` event of another tab. */
export const storedKey = (uid, prefix = DRAFT_PREFIX) => keyOf(uid, prefix);

// The key of the draft of this uid, for the `storage` event of another tab.
export { draftKey };

// The notice of a draft that the page removes (10.8). A draft of an older format has its own text: the people save or discard a draft before an upgrade.
export function discardedNotice(reason) {
  if (reason === "subject") return;
  const text = reason === "format" ? "A draft of an older format was removed. Save or discard your drafts before an upgrade." : "A draft that is not valid was removed.";
  notify({ level: "warning", key: "draft-removed", text });
}

// Reads the stored draft for the editor. Returns { draft } or { none: true }. A draft that cannot be used is removed (10.8).
export function loadDraft(uid, subject) {
  const raw = readStored(uid);
  if (raw === null) return { none: true };
  const read = readRecord(raw, uid, subject);
  if (read.draft) return { draft: read.draft };
  removeStored(uid);
  discardedNotice(read.discard);
  return { none: true };
}

// The notice of a dashboard that has a draft: "Resume" and "Discard" (10.8). `raw` is the stored text.
export function showResumeNotice(api, raw, onResume) {
  const uid = api.uid;
  const read = readRecord(raw, uid, api.session.subject);
  if (!read.draft) {
    removeStored(uid);
    discardedNotice(read.discard);
    return;
  }
  const text = resumeNotice(read.draft, api.loaded.etag, (ms) => absoluteTime(new Date(ms).toISOString()));
  notify({
    level: "info",
    key: "draft",
    text,
    actions: [
      { label: "Resume", onClick: (node) => { node.remove(); onResume(); } },
      { label: "Discard", onClick: (node) => { removeStored(uid); node.remove(); } },
    ],
  });
}
