// SPDX-License-Identifier: MIT OR Apache-2.0
//! The bounded sets of the walks of SCAN, HSCAN and SSCAN (7.85, 7.86, 8f.7).
//!
//! A walk gives its items in no order, and it can give an item two times. The set keeps the first
//! `min(limit, R + 1)` items in byte order, with `R` the effective `max_result_rows`. An item above the largest
//! item of a full set is dropped at once. An item that would be the row `R + 1` of the result is the fault
//! [`BuildFault::RowLimit`]: the set holds `R + 1` items only when `limit` is above `R`.
//!
//! - [`ScanKeys`]: the keys of a query `scan`, as [`Key`] values. The set counts the length of each key that it
//!   holds, plus 64 bytes, against `max_result_bytes`.
//! - [`CountSet`]: the different keys of a query `count`, with the size of 7.85.
//! - [`HashScanBuilder`]: the fields of a query `hash` with no `fields`. A field that the walk gives two
//!   times keeps its first value.
//! - [`SetBuilder`]: the members of a query `set`.
//!
//! The source calls `offer` for each item of each reply, in the order of the reply, and then `into_keys` or
//! `finish`. Each builder checks the decode of the item and the count of bytes before it keeps the item.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};

use crate::frame::{Frame, FrameStats};
use crate::redis::frame::{BuildFault, Cell, FrameCaps, Rows, Ty, decode, finish_rows, key_text, mode_ty};
use crate::redis::limits::{COUNT_KEY_OVERHEAD_BYTES, MAX_KEY_BYTES, ROW_OVERHEAD_BYTES};
use crate::redis::pattern::{Key, KeyLists, KeyPattern};
use crate::redis::plan::ValueMode;

/// The effect of an offer on a [`WalkMap`].
#[derive(Debug, PartialEq, Eq)]
pub enum Offered<K, V> {
    /// The map already holds the key: it keeps its first value.
    Duplicate,
    /// The map is full and the key is above its largest key: the key is dropped.
    Dropped,
    /// The map keeps the key. `evicted` is the largest entry that it dropped to make room.
    Kept {
        /// The entry that the map dropped.
        evicted: Option<(K, V)>,
    },
}

/// An ordered map that holds `min(limit, R + 1)` entries at most, the smallest keys. It weighs each entry, and
/// it checks the total weight against an optional bound.
#[derive(Debug)]
pub struct WalkMap<K: Ord, V> {
    cap: usize,
    caps: FrameCaps,
    entries: BTreeMap<K, (V, u64)>,
    weight: u64,
    max_weight: Option<u64>,
}

impl<K: Ord, V> WalkMap<K, V> {
    /// Makes a map for a query with the member `limit`. `max_weight` is the largest total weight of the
    /// entries, or `None` for no bound.
    pub fn new(limit: u64, caps: FrameCaps, max_weight: Option<u64>) -> WalkMap<K, V> {
        let cap = usize::try_from(limit.min(caps.max_rows.saturating_add(1))).unwrap_or(usize::MAX);
        WalkMap { cap, caps, entries: BTreeMap::new(), weight: 0, max_weight }
    }

    /// The number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when the map has no entry.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Gives one item of the walk. `weight` is the count of bytes of the entry (8f.7).
    ///
    /// # Errors
    ///
    /// [`BuildFault::RowLimit`] when the map holds more than `R` entries. [`BuildFault::ByteLimit`] when the
    /// total weight is above the bound.
    pub fn offer(&mut self, key: K, value: V, weight: u64) -> Result<Offered<K, V>, BuildFault> {
        if self.entries.contains_key(&key) {
            return Ok(Offered::Duplicate);
        }
        let mut evicted = None;
        if self.entries.len() >= self.cap {
            // Full: the key joins only when it is below the largest key.
            match self.entries.last_key_value() {
                Some((last, _)) if key < *last => {}
                _ => return Ok(Offered::Dropped),
            }
            if let Some((k, (v, w))) = self.entries.pop_last() {
                self.weight -= w;
                evicted = Some((k, v));
            }
        }
        self.weight += weight;
        self.entries.insert(key, (value, weight));
        if self.entries.len() as u64 > self.caps.max_rows {
            return Err(BuildFault::rows(&self.caps));
        }
        if self.max_weight.is_some_and(|m| self.weight > m) {
            return Err(BuildFault::ByteLimit);
        }
        Ok(Offered::Kept { evicted })
    }

    /// Gives the entries in byte order of the keys.
    pub fn into_sorted(self) -> Vec<(K, V)> {
        self.entries.into_iter().map(|(k, (v, _))| (k, v)).collect()
    }
}

// ---- The keys of scan and count ----

/// Admits one key of a reply of SCAN for the walk of a pattern: the key starts with the prefix (else the
/// reply is bad), it is valid UTF-8 and it has `MAX_KEY_BYTES` bytes at most (else `422 query_error` that names
/// the pattern only).
fn admit(lists: &KeyLists, pattern: &KeyPattern, key: Vec<u8>, query: &str) -> Result<Key, BuildFault> {
    let key_ok = std::str::from_utf8(&key).is_ok();
    let long = key.len() > MAX_KEY_BYTES;
    let admitted = lists.admit_scanned(pattern, key).map_err(|_| {
        BuildFault::bad_reply(format!(
            "a key of a reply of SCAN does not start with the prefix of the pattern {}",
            crate::redis::frame::name_in_message(pattern.as_str())
        ))
    })?;
    if !key_ok {
        return Err(BuildFault::decode(format!(
            "A key of the pattern {} is not valid UTF-8 in the query {query}.",
            crate::redis::frame::name_in_message(pattern.as_str())
        )));
    }
    if long {
        return Err(BuildFault::decode(format!(
            "A key of the pattern {} has more than {MAX_KEY_BYTES} bytes in the query {query}.",
            crate::redis::frame::name_in_message(pattern.as_str())
        )));
    }
    Ok(admitted)
}

/// The keys of the walk of a query `scan` (7.85): at most `min(limit, R + 1)` keys in byte order. The set counts
/// the length of each key that it holds, plus 64 bytes: a count above `max_result_bytes` is
/// [`BuildFault::ByteLimit`].
#[derive(Debug)]
pub struct ScanKeys<'a> {
    lists: &'a KeyLists,
    pattern: KeyPattern,
    map: WalkMap<Key, ()>,
}

impl<'a> ScanKeys<'a> {
    /// Makes the set for a query `scan` with the pattern and the member `limit`.
    pub fn new(lists: &'a KeyLists, pattern: &KeyPattern, limit: u64, caps: FrameCaps) -> ScanKeys<'a> {
        ScanKeys { lists, pattern: pattern.clone(), map: WalkMap::new(limit, caps, Some(caps.max_result_bytes)) }
    }

    /// Gives one key of a reply of SCAN.
    ///
    /// # Errors
    ///
    /// [`BuildFault::BadReply`] for a key outside the prefix of the pattern. [`BuildFault::DecodeFault`] for a
    /// key that is not valid UTF-8 or longer than `MAX_KEY_BYTES`. [`BuildFault::RowLimit`] when the set holds
    /// more than `R` keys. [`BuildFault::ByteLimit`] when the size of the set is above `max_result_bytes`.
    pub fn offer(&mut self, key: Vec<u8>) -> Result<(), BuildFault> {
        let key = admit(self.lists, &self.pattern, key, "scan")?;
        let weight = key.as_bytes().len() as u64 + COUNT_KEY_OVERHEAD_BYTES;
        self.map.offer(key, (), weight).map(|_| ())
    }

    /// The number of keys that the set holds.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// True when the set holds no key.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Gives the keys in byte order. They are the rows of the query: the source sends the commands of `get` for
    /// each one.
    pub fn into_keys(self) -> Vec<Key> {
        self.map.into_sorted().into_iter().map(|(k, ())| k).collect()
    }
}

/// The different keys of the walk of a query `count` (7.85). The size of the set is the sum of the lengths of
/// the keys, plus 64 bytes for each key.
#[derive(Debug)]
pub struct CountSet<'a> {
    lists: &'a KeyLists,
    pattern: KeyPattern,
    max_bytes: u64,
    keys: HashSet<Vec<u8>>,
    size: u64,
}

impl<'a> CountSet<'a> {
    /// Makes the set. `max_result_bytes` is the cap of the size.
    pub fn new(lists: &'a KeyLists, pattern: &KeyPattern, max_result_bytes: u64) -> CountSet<'a> {
        CountSet { lists, pattern: pattern.clone(), max_bytes: max_result_bytes, keys: HashSet::new(), size: 0 }
    }

    /// Gives one key of a reply of SCAN.
    ///
    /// # Errors
    ///
    /// [`BuildFault::BadReply`] for a key outside the prefix. [`BuildFault::DecodeFault`] for a key that is not
    /// valid UTF-8 or longer than `MAX_KEY_BYTES`. [`BuildFault::ByteLimit`] when the size is above
    /// `max_result_bytes`.
    pub fn offer(&mut self, key: Vec<u8>) -> Result<(), BuildFault> {
        let admitted = admit(self.lists, &self.pattern, key, "count")?;
        let bytes = admitted.as_bytes();
        if self.keys.contains(bytes) {
            return Ok(());
        }
        self.size = self.size.saturating_add(bytes.len() as u64 + COUNT_KEY_OVERHEAD_BYTES);
        if self.size > self.max_bytes {
            return Err(BuildFault::ByteLimit);
        }
        self.keys.insert(bytes.to_vec());
        Ok(())
    }

    /// The number of different keys that the set holds.
    pub fn count(&self) -> u64 {
        self.keys.len() as u64
    }

    /// The size of the set in bytes.
    pub fn size(&self) -> u64 {
        self.size
    }
}

// ---- The fields of hash and the members of set ----

/// Builds the frame of a query `hash` with no `fields` (7.86) from a walk of HSCAN. The frame has the columns
/// `field` (`text`) and `value` (the type of the mode), with one row for each field in byte order.
#[derive(Debug)]
pub struct HashScanBuilder {
    mode: ValueMode,
    key: String,
    caps: FrameCaps,
    map: WalkMap<Vec<u8>, Vec<u8>>,
}

impl HashScanBuilder {
    /// Makes a builder for the key and the member `limit`.
    pub fn new(key: &Key, limit: u64, mode: ValueMode, caps: FrameCaps) -> HashScanBuilder {
        HashScanBuilder {
            mode,
            key: key_text(key).into_owned(),
            caps,
            map: WalkMap::new(limit, caps, Some(caps.max_result_bytes)),
        }
    }

    /// Gives one pair of a reply of HSCAN.
    ///
    /// # Errors
    ///
    /// [`BuildFault::DecodeFault`] for a field name that is not valid UTF-8, and for a value that is not valid
    /// UTF-8 in the mode `text`. A pair of a field that the set already holds is not read again. The row
    /// `R + 1` and the count of bytes give their faults.
    pub fn offer(&mut self, field: Vec<u8>, value: Vec<u8>) -> Result<(), BuildFault> {
        if self.map.entries.contains_key(&field) {
            return Ok(());
        }
        let Ok(field_text) = std::str::from_utf8(&field) else {
            return Err(BuildFault::decode(format!(
                "A field name of the key {} is not valid UTF-8 in the query hash.",
                self.key
            )));
        };
        // The field comes from the server: the message names the key of the query only (7.88).
        let Some(value_cell) = decode(&value, self.mode) else {
            return Err(BuildFault::decode(format!(
                "A value of a field of the key {} is not valid UTF-8 in the query hash; use the mode base64.",
                self.key
            )));
        };
        let weight = ROW_OVERHEAD_BYTES + Cell::Text(field_text).len() + 1 + value_cell.len() + 1;
        self.map.offer(field, value, weight).map(|_| ())
    }

    /// Makes the frame.
    ///
    /// # Errors
    ///
    /// [`BuildFault::BadReply`] when the frame check refuses a cell. The builder makes each cell itself, so this
    /// is a guard.
    pub fn finish(self, query_id: String, stats: FrameStats) -> Result<Frame, BuildFault> {
        let mut rows = Rows::new(self.caps);
        for (field, value) in &self.map.into_sorted() {
            let f = std::str::from_utf8(field).unwrap_or("");
            let v = decode(value, self.mode).unwrap_or(Cell::Null);
            rows.push(&[Cell::Text(f), v])?;
        }
        finish_rows(
            rows,
            vec!["field".to_owned(), "value".to_owned()],
            &[Ty::Text, mode_ty(self.mode)],
            query_id,
            stats,
        )
    }
}

/// Builds the frame of a query `set` (7.86) from a walk of SSCAN. The frame has the column `member` (the type
/// of the mode), with one row for each member in byte order.
#[derive(Debug)]
pub struct SetBuilder {
    mode: ValueMode,
    key: String,
    caps: FrameCaps,
    map: WalkMap<Vec<u8>, ()>,
}

impl SetBuilder {
    /// Makes a builder for the key and the member `limit`.
    pub fn new(key: &Key, limit: u64, mode: ValueMode, caps: FrameCaps) -> SetBuilder {
        SetBuilder {
            mode,
            key: key_text(key).into_owned(),
            caps,
            map: WalkMap::new(limit, caps, Some(caps.max_result_bytes)),
        }
    }

    /// Gives one member of a reply of SSCAN.
    ///
    /// # Errors
    ///
    /// [`BuildFault::DecodeFault`] for a member that is not valid UTF-8 in the mode `text`. The row `R + 1` and
    /// the count of bytes give their faults.
    pub fn offer(&mut self, member: Vec<u8>) -> Result<(), BuildFault> {
        let Some(cell) = decode(&member, self.mode) else {
            return Err(BuildFault::decode(format!(
                "A member of the key {} is not valid UTF-8 in the query set; use the mode base64.",
                self.key
            )));
        };
        let weight = ROW_OVERHEAD_BYTES + cell.len() + 1;
        self.map.offer(member, (), weight).map(|_| ())
    }

    /// Makes the frame.
    ///
    /// # Errors
    ///
    /// [`BuildFault::BadReply`] when the frame check refuses a cell. This is a guard.
    pub fn finish(self, query_id: String, stats: FrameStats) -> Result<Frame, BuildFault> {
        let mut rows = Rows::new(self.caps);
        for (member, ()) in &self.map.into_sorted() {
            rows.push(&[decode(member, self.mode).unwrap_or(Cell::Plain(Cow::Borrowed("null")))])?;
        }
        finish_rows(rows, vec!["member".to_owned()], &[mode_ty(self.mode)], query_id, stats)
    }
}
