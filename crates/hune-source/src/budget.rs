// SPDX-License-Identifier: MIT OR Apache-2.0
//! The memory budget of the results in flight (8.4, 8.8, 12.16).

use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// The largest reservation that one query can take, in bytes.
pub(crate) const MAX_RESERVATION: u64 = u32::MAX as u64;

/// The budget `server.max_result_memory_bytes`. All sources share one budget.
///
/// A clone shares the same budget. A query reserves `2 x max_result_bytes` before it runs.
/// It keeps the reservation until its frame is complete, it fails or the client leaves.
#[derive(Debug, Clone)]
pub struct ResultMemoryBudget {
    total: u64,
    semaphore: Arc<Semaphore>,
}

/// A reservation of the budget. The drop gives the bytes back.
#[derive(Debug)]
pub struct MemoryReservation {
    _permit: OwnedSemaphorePermit,
    bytes: u64,
}

impl MemoryReservation {
    /// Gives the reserved bytes.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

/// The memory that a lookup B adds to its admission, and the cell that keeps its reservation (7.93, 7.96, 8.8).
///
/// The admission of B reserves `2 × max_result_bytes` of its source plus `extra` in one reservation, after its
/// permits, as each query does. It puts this reservation in the cell, so the reservation stays after B. The caller
/// keeps a clone, takes the reservation after B and drops it after it builds the text of the answer. A clone shares
/// the cell. When no clone holds the reservation, its bytes go back to the budget.
#[derive(Debug, Clone)]
pub struct KeptMemory {
    extra: u64,
    cell: Arc<Mutex<Option<MemoryReservation>>>,
}

impl KeptMemory {
    /// Makes an empty cell for a query that adds `extra` bytes to its reservation.
    pub fn new(extra: u64) -> KeptMemory {
        KeptMemory { extra, cell: Arc::new(Mutex::new(None)) }
    }

    /// Gives the bytes that the query adds to its reservation.
    pub fn extra(&self) -> u64 {
        self.extra
    }

    /// Takes the reservation out of the cell, or gives `None` when the admission did not reserve.
    pub fn take(&self) -> Option<MemoryReservation> {
        self.cell.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// Puts the reservation of the admission in the cell.
    pub(crate) fn put(&self, reservation: MemoryReservation) {
        *self.cell.lock().unwrap_or_else(PoisonError::into_inner) = Some(reservation);
    }
}

impl ResultMemoryBudget {
    /// Makes a budget of `total_bytes`. The value is at most `usize::MAX >> 3`.
    pub fn new(total_bytes: u64) -> ResultMemoryBudget {
        let capped = total_bytes.min((usize::MAX >> 3) as u64);
        ResultMemoryBudget { total: capped, semaphore: Arc::new(Semaphore::new(capped as usize)) }
    }

    /// Gives the size of the budget.
    pub fn total(&self) -> u64 {
        self.total
    }

    /// Gives the bytes that no query reserves now.
    pub fn available(&self) -> u64 {
        self.semaphore.available_permits() as u64
    }

    /// Gives the bytes that the queries reserve now.
    pub fn in_use(&self) -> u64 {
        self.total - self.available()
    }

    /// Tells if a reservation of `bytes` can succeed one day.
    pub fn can_hold(&self, bytes: u64) -> bool {
        bytes <= self.total && bytes <= MAX_RESERVATION
    }

    /// Takes a reservation at once, or gives `None`.
    pub fn try_reserve(&self, bytes: u64) -> Option<MemoryReservation> {
        if !self.can_hold(bytes) {
            return None;
        }
        let permit = Arc::clone(&self.semaphore).try_acquire_many_owned(bytes as u32).ok()?;
        Some(MemoryReservation { _permit: permit, bytes })
    }

    /// Waits for a reservation. The caller bounds the wait. The wait is fair: the order of
    /// arrival decides. The future is safe to drop.
    ///
    /// The result is `None` when the budget can never hold `bytes`.
    pub(crate) async fn reserve(&self, bytes: u64) -> Option<MemoryReservation> {
        if !self.can_hold(bytes) {
            return None;
        }
        let permit = Arc::clone(&self.semaphore).acquire_many_owned(bytes as u32).await.ok()?;
        Some(MemoryReservation { _permit: permit, bytes })
    }

    /// Waits for a reservation until `deadline`. The server does not call it: a request waits for budget bytes only in
    /// the admission of 8.8 (7.93, 7.96). The tests of the server use it to fill the budget. The wait is fair, as for
    /// `reserve`, and the future is safe to drop.
    ///
    /// The result is `None` when the deadline comes first. It is `None` at once when the budget can never hold
    /// `bytes`. The drop of the reservation gives the bytes back.
    pub async fn reserve_until(&self, bytes: u64, deadline: tokio::time::Instant) -> Option<MemoryReservation> {
        if !self.can_hold(bytes) {
            return None;
        }
        tokio::time::timeout_at(deadline, self.reserve(bytes)).await.ok().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reservations_add_up_and_return() {
        let b = ResultMemoryBudget::new(100);
        let a = b.try_reserve(60).unwrap();
        assert_eq!(b.in_use(), 60);
        assert_eq!(b.available(), 40);
        assert!(b.try_reserve(50).is_none());
        let c = b.try_reserve(40).unwrap();
        assert_eq!(b.available(), 0);
        drop(a);
        assert_eq!(b.available(), 60);
        drop(c);
        assert_eq!(b.in_use(), 0);
    }

    #[test]
    fn clones_share_the_budget() {
        let b = ResultMemoryBudget::new(10);
        let b2 = b.clone();
        let _r = b.try_reserve(10).unwrap();
        assert!(b2.try_reserve(1).is_none());
        assert_eq!(b2.total(), 10);
    }

    #[test]
    fn a_reservation_above_the_total_never_succeeds() {
        let b = ResultMemoryBudget::new(10);
        assert!(!b.can_hold(11));
        assert!(b.try_reserve(11).is_none());
    }

    #[tokio::test]
    async fn a_waiter_gets_the_bytes_when_they_come_back() {
        let b = ResultMemoryBudget::new(10);
        let r = b.try_reserve(10).unwrap();
        let b2 = b.clone();
        let waiter = tokio::spawn(async move { b2.reserve(5).await.map(|r| r.bytes()) });
        tokio::task::yield_now().await;
        assert!(!waiter.is_finished());
        drop(r);
        assert_eq!(waiter.await.unwrap(), Some(5));
    }

    // LJ29: the hold of a lookup waits, gives the bytes back on drop, and stops at the deadline.
    #[tokio::test]
    async fn lj29_reserve_until_waits_for_the_bytes_and_gives_them_back_on_drop() {
        let b = ResultMemoryBudget::new(10);
        let first = b.try_reserve(8).unwrap();
        let b2 = b.clone();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
        let waiter = tokio::spawn(async move { b2.reserve_until(6, deadline).await });
        tokio::task::yield_now().await;
        assert!(!waiter.is_finished(), "the hold waits while the budget is full");
        drop(first);
        let held = waiter.await.unwrap().expect("the bytes came back before the deadline");
        assert_eq!((held.bytes(), b.in_use()), (6, 6));
        drop(held);
        assert_eq!(b.in_use(), 0);
    }

    #[tokio::test]
    async fn lj29_reserve_until_gives_none_at_the_deadline_and_holds_nothing() {
        let b = ResultMemoryBudget::new(10);
        let first = b.try_reserve(8).unwrap();
        let started = tokio::time::Instant::now();
        let deadline = started + std::time::Duration::from_millis(50);
        assert!(b.reserve_until(6, deadline).await.is_none());
        assert!(started.elapsed() >= std::time::Duration::from_millis(50));
        assert_eq!(b.in_use(), 8, "the refused hold takes no byte");
        drop(first);
        assert_eq!(b.in_use(), 0);
    }

    #[tokio::test]
    async fn lj29_a_hold_above_the_whole_budget_gives_none_at_once() {
        let b = ResultMemoryBudget::new(10);
        let started = std::time::Instant::now();
        let far = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
        assert!(b.reserve_until(11, far).await.is_none());
        assert!(b.reserve_until(MAX_RESERVATION + 1, far).await.is_none());
        assert!(started.elapsed() < std::time::Duration::from_secs(5), "no wait");
        // A hold of 0 bytes passes at once and takes nothing.
        let zero = b.reserve_until(0, far).await.unwrap();
        assert_eq!((zero.bytes(), b.in_use()), (0, 0));
    }
}
