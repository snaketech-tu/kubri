//! Locking a mutex without a panic: a thread that panicked while holding the lock leaves data
//! that is still usable here, because every lock in Kubri guards plain values, not invariants
//! spread over several fields.

use std::sync::{Mutex, MutexGuard, PoisonError};

pub trait Locked<T> {
    /// The lock's guard, also after a panic in another holder.
    fn locked(&self) -> MutexGuard<'_, T>;
}

impl<T> Locked<T> for Mutex<T> {
    fn locked(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
