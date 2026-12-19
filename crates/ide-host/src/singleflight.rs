//! Per-project singleflight coalescing for expensive background scans (`vcs_status`).
//!
//! At most one scan per project runs at a time. Concurrent callers observing the same
//! state key share the active scan's result; if state is invalidated mid-flight, waiting
//! callers wait for the running scan to finish and coalesce into a single fresh rerun.

use parking_lot::{Condvar, Mutex};
use std::sync::Arc;

/// Blocking singleflight coalescer with epoch-based invalidation and panic safety.
pub(crate) struct Singleflight<K, V> {
    state: Mutex<State<K, V>>,
    done: Condvar,
}

struct State<K, V> {
    epoch: u64,
    running: Option<Arc<Flight<K, V>>>,
}

struct Flight<K, V> {
    key: K,
    result: Mutex<Option<V>>,
}

impl<K, V> Default for Singleflight<K, V> {
    fn default() -> Self {
        Self { state: Mutex::new(State { epoch: 0, running: None }), done: Condvar::new() }
    }
}

impl<K: Eq, V: Clone> Singleflight<K, V> {
    pub(crate) fn invalidate(&self) {
        let mut state = self.state.lock();
        state.epoch = state.epoch.wrapping_add(1);
    }

    pub(crate) fn epoch(&self) -> u64 {
        self.state.lock().epoch
    }

    /// Runs `f` or joins an active flight with the same key computed from `key_fn(epoch)`.
    ///
    /// `key_fn` runs outside the internal mutex so filesystem stamps never block invalidation.
    /// At most one `f` executes concurrently; if `invalidate()` fires mid-flight, subsequent
    /// callers wait for the active run to finish before coalescing into a single fresh rerun.
    pub(crate) fn run<F>(&self, key_fn: impl Fn(u64) -> K, f: F) -> V
    where
        F: FnOnce() -> V,
    {
        let mut f = Some(f);
        loop {
            let observed_epoch = self.epoch();
            let key = key_fn(observed_epoch);
            let mut state = self.state.lock();
            if state.epoch != observed_epoch {
                drop(state);
                continue;
            }
            if let Some(flight) = state.running.clone() {
                let matching = flight.key == key;
                while state.running.as_ref().is_some_and(|r| Arc::ptr_eq(r, &flight)) {
                    self.done.wait(&mut state);
                }
                drop(state);
                if matching && let Some(value) = flight.result.lock().clone() {
                    return value;
                }
                continue;
            }
            let flight = Arc::new(Flight { key, result: Mutex::new(None) });
            state.running = Some(flight.clone());
            drop(state);

            let guard = LeaderGuard { sf: self, flight: &flight };
            let value = f.take().expect("leader runs at most once")();
            *flight.result.lock() = Some(value.clone());
            drop(guard);
            return value;
        }
    }
}

struct LeaderGuard<'a, K, V> {
    sf: &'a Singleflight<K, V>,
    flight: &'a Arc<Flight<K, V>>,
}

impl<K, V> Drop for LeaderGuard<'_, K, V> {
    fn drop(&mut self) {
        let mut state = self.sf.state.lock();
        if state.running.as_ref().is_some_and(|r| Arc::ptr_eq(r, self.flight)) {
            state.running = None;
        }
        self.sf.done.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[test]
    fn coalesces_concurrent_callers_with_same_key() {
        let sf: Singleflight<u64, usize> = Singleflight::default();
        let calls = AtomicUsize::new(0);
        let active = AtomicUsize::new(0);
        let max_active = AtomicUsize::new(0);
        let entered = Barrier::new(2);

        std::thread::scope(|s| {
            let leader = s.spawn(|| {
                sf.run(
                    |epoch| epoch,
                    || {
                        let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                        max_active.fetch_max(now, Ordering::SeqCst);
                        entered.wait();
                        std::thread::sleep(Duration::from_millis(30));
                        active.fetch_sub(1, Ordering::SeqCst);
                        calls.fetch_add(1, Ordering::SeqCst) + 1
                    },
                )
            });
            entered.wait();
            let waiters: Vec<_> = (0..6).map(|_| s.spawn(|| sf.run(|epoch| epoch, || 999))).collect();
            assert_eq!(leader.join().unwrap(), 1);
            for w in waiters {
                assert_eq!(w.join().unwrap(), 1);
            }
        });
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(max_active.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn invalidation_serializes_into_one_trailing_rerun() {
        let sf: Singleflight<u64, usize> = Singleflight::default();
        let calls = AtomicUsize::new(0);
        let active = AtomicUsize::new(0);
        let max_active = AtomicUsize::new(0);
        let started = Barrier::new(2);
        let release = Barrier::new(2);

        std::thread::scope(|s| {
            let first = s.spawn(|| {
                sf.run(
                    |epoch| epoch,
                    || {
                        let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                        max_active.fetch_max(now, Ordering::SeqCst);
                        started.wait();
                        release.wait();
                        let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
                        active.fetch_sub(1, Ordering::SeqCst);
                        n
                    },
                )
            });
            started.wait();
            sf.invalidate();
            let trailing: Vec<_> = (0..4)
                .map(|_| {
                    s.spawn(|| {
                        sf.run(
                            |epoch| epoch,
                            || {
                                let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                                max_active.fetch_max(now, Ordering::SeqCst);
                                std::thread::sleep(Duration::from_millis(20));
                                let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
                                active.fetch_sub(1, Ordering::SeqCst);
                                n
                            },
                        )
                    })
                })
                .collect();
            std::thread::sleep(Duration::from_millis(15));
            release.wait();
            assert_eq!(first.join().unwrap(), 1);
            for w in trailing {
                assert_eq!(w.join().unwrap(), 2);
            }
        });
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(max_active.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn leader_panic_wakes_waiters_and_recovers() {
        let sf: Singleflight<u64, usize> = Singleflight::default();
        let started = Barrier::new(2);
        let release = Barrier::new(2);

        std::thread::scope(|s| {
            let panicking = s.spawn(|| {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    sf.run(
                        |epoch| epoch,
                        || {
                            started.wait();
                            release.wait();
                            panic!("boom");
                        },
                    )
                }))
            });
            started.wait();
            let waiter = s.spawn(|| sf.run(|epoch| epoch, || 42));
            std::thread::sleep(Duration::from_millis(10));
            release.wait();
            assert!(panicking.join().unwrap().is_err());
            assert_eq!(waiter.join().unwrap(), 42);
        });
    }
}
