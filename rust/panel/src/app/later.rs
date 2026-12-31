//! Things that are to happen after a while.
use std::{
    collections::BTreeMap,
    sync::{Arc, Condvar, LazyLock, Mutex},
    time::{Duration, Instant},
};

type Job = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Waiting {
    all: BTreeMap<(Instant, u64), Job>,
    last: u64,
}

static WAITING: LazyLock<Arc<(Mutex<Waiting>, Condvar)>> = LazyLock::new(|| {
    let w: Arc<(Mutex<Waiting>, Condvar)> = Arc::default();
    let own = w.clone();
    std::thread::spawn(move || {
        let (lock, woken) = &*own;
        let mut w = lock.lock().unwrap();
        loop {
            let now = Instant::now();
            match w.all.first_key_value().map(|(k, _)| k.0) {
                None => w = woken.wait(w).unwrap(),
                Some(at) if at > now => w = woken.wait_timeout(w, at - now).unwrap().0,
                Some(_) => {
                    let job = w.all.pop_first();
                    drop(w);
                    if let Some((_, job)) = job {
                        // None of them may hold up the others.
                        std::thread::spawn(job);
                    }
                    w = lock.lock().unwrap();
                }
            }
        }
    });
    w
});

/// It does not happen when this is dropped.
#[must_use]
pub struct Later((Instant, u64));

pub fn after(ms: u64, f: impl FnOnce() + Send + 'static) -> Later {
    let (lock, woken) = &**WAITING;
    let mut w = lock.lock().unwrap();
    w.last += 1;
    let key = (Instant::now() + Duration::from_millis(ms), w.last);
    w.all.insert(key, Box::new(f));
    woken.notify_one();
    Later(key)
}

impl Later {
    /// It happens in any case.
    pub fn surely(self) {
        std::mem::forget(self);
    }
}

impl Drop for Later {
    fn drop(&mut self) {
        let job = WAITING.0.lock().unwrap().all.remove(&self.0);
        drop(job);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_soonest_comes_first_and_a_dropped_one_never() {
        let (tx, rx) = std::sync::mpsc::channel();
        let say = |n: i32| {
            let tx = tx.clone();
            move || {
                let _ = tx.send(n);
            }
        };
        let (_b, c, _a) = (after(120, say(2)), after(60, say(3)), after(10, say(1)));
        drop(c);
        assert_eq!((rx.recv(), rx.recv()), (Ok(1), Ok(2)));
        assert!(rx.try_recv().is_err());
    }
}
