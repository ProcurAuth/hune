// SPDX-License-Identifier: MIT OR Apache-2.0
//! The idle connections of one source (8f.10).
//!
//! The pool keeps at most `max_idle` connections, which is `max_concurrent`. It closes a connection that was
//! idle for [`IDLE_CLOSE`], and a connection that the peer closed. The pool gets only connections that went
//! through a good request: a connection of a cancelled, dropped or failed request is dropped before it comes
//! here (8f.8).

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// The time after which a pool closes an idle connection (8f.10).
pub const IDLE_CLOSE: Duration = Duration::from_secs(60);

/// A thing that a pool can keep: it tells if it can still serve. The check can read what waits on the item.
pub(crate) trait Poolable {
    fn is_usable(&mut self) -> bool;
}

/// A pool of idle items, newest last.
pub(crate) struct Pool<T> {
    idle: Mutex<VecDeque<(T, Instant)>>,
    max_idle: usize,
}

impl<T: Poolable> Pool<T> {
    pub(crate) fn new(max_idle: usize) -> Pool<T> {
        Pool { idle: Mutex::new(VecDeque::new()), max_idle }
    }

    fn lock(&self) -> MutexGuard<'_, VecDeque<(T, Instant)>> {
        self.idle.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes the newest idle item that is still usable. The others that it meets are closed.
    pub(crate) fn take(&self, now: Instant) -> Option<T> {
        let mut idle = self.lock();
        while let Some((mut item, since)) = idle.pop_back() {
            if now.saturating_duration_since(since) < IDLE_CLOSE && item.is_usable() {
                return Some(item);
            }
        }
        None
    }

    /// Keeps an item that went through a good request. The pool drops the oldest item above `max_idle`.
    pub(crate) fn put(&self, mut item: T, now: Instant) {
        if !item.is_usable() {
            return;
        }
        let mut idle = self.lock();
        idle.push_back((item, now));
        while idle.len() > self.max_idle {
            idle.pop_front();
        }
    }

    /// Closes the items that were idle for [`IDLE_CLOSE`] and the items that are not usable.
    pub(crate) fn reap(&self, now: Instant) {
        self.lock().retain_mut(|(item, since)| now.saturating_duration_since(*since) < IDLE_CLOSE && item.is_usable());
    }

    /// Closes each idle item.
    pub(crate) fn clear(&self) {
        self.lock().clear();
    }

    /// The count of idle items.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.lock().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// A test item: `alive` is its state, and a drop counts in `dropped`.
    struct Item {
        id: usize,
        alive: Arc<AtomicBool>,
        dropped: Arc<AtomicUsize>,
    }

    impl Poolable for Item {
        fn is_usable(&mut self) -> bool {
            self.alive.load(Ordering::SeqCst)
        }
    }

    impl Drop for Item {
        fn drop(&mut self) {
            self.dropped.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn item(id: usize, dropped: &Arc<AtomicUsize>) -> (Item, Arc<AtomicBool>) {
        let alive = Arc::new(AtomicBool::new(true));
        (Item { id, alive: alive.clone(), dropped: dropped.clone() }, alive)
    }

    #[test]
    fn the_pool_keeps_at_most_max_idle_and_drops_the_oldest() {
        let dropped = Arc::new(AtomicUsize::new(0));
        let pool = Pool::new(2);
        let t0 = Instant::now();
        for id in 1..=3 {
            pool.put(item(id, &dropped).0, t0);
        }
        assert_eq!(pool.len(), 2);
        assert_eq!(dropped.load(Ordering::SeqCst), 1);
        // The newest item comes first.
        assert_eq!(pool.take(t0).map(|i| i.id), Some(3));
        assert_eq!(pool.take(t0).map(|i| i.id), Some(2));
        assert!(pool.take(t0).is_none());
    }

    #[test]
    fn an_item_idle_for_60_seconds_is_closed() {
        let dropped = Arc::new(AtomicUsize::new(0));
        let pool = Pool::new(4);
        let t0 = Instant::now();
        pool.put(item(1, &dropped).0, t0);
        pool.put(item(2, &dropped).0, t0 + Duration::from_secs(30));
        // At 59 s both items still serve.
        pool.reap(t0 + Duration::from_secs(59));
        assert_eq!(pool.len(), 2);
        // At 70 s the item put at 0 s is too old; the item put at 30 s stays.
        pool.reap(t0 + Duration::from_secs(70));
        assert_eq!(pool.len(), 1);
        assert_eq!(pool.take(t0 + Duration::from_secs(70)).map(|i| i.id), Some(2));
        pool.put(item(4, &dropped).0, t0);
        assert!(pool.take(t0 + IDLE_CLOSE).is_none(), "an item idle for exactly 60 s is closed");
    }

    #[test]
    fn an_item_that_the_peer_closed_is_never_given_out() {
        let dropped = Arc::new(AtomicUsize::new(0));
        let pool = Pool::new(4);
        let t0 = Instant::now();
        let (a, alive_a) = item(1, &dropped);
        let (b, _alive_b) = item(2, &dropped);
        pool.put(a, t0);
        pool.put(b, t0);
        alive_a.store(false, Ordering::SeqCst);
        // The newest item is good and goes out; the dead one stays until the reaper or the next take.
        assert_eq!(pool.take(t0).map(|i| i.id), Some(2));
        assert!(pool.take(t0).is_none());
        assert_eq!(dropped.load(Ordering::SeqCst), 2, "the dead item and the taken item are dropped");
        // A dead item is not kept at all.
        let (c, alive_c) = item(3, &dropped);
        alive_c.store(false, Ordering::SeqCst);
        pool.put(c, t0);
        assert_eq!(pool.len(), 0);
    }

    #[test]
    fn clear_closes_each_idle_item() {
        let dropped = Arc::new(AtomicUsize::new(0));
        let pool = Pool::new(4);
        let t0 = Instant::now();
        pool.put(item(1, &dropped).0, t0);
        pool.put(item(2, &dropped).0, t0);
        pool.clear();
        assert_eq!(pool.len(), 0);
        assert_eq!(dropped.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_pool_of_zero_keeps_nothing() {
        let dropped = Arc::new(AtomicUsize::new(0));
        let pool = Pool::new(0);
        pool.put(item(1, &dropped).0, Instant::now());
        assert_eq!(pool.len(), 0);
    }
}
