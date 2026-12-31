//! Breaking off: whatever takes time looks here whether it is still wanted.
use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

type Told = Vec<(u64, Box<dyn FnOnce() + Send>)>;

#[derive(Default)]
struct Inner {
    is: AtomicBool,
    next: AtomicU64,
    told: Mutex<Told>,
    woken: Condvar,
}

/// Belongs to one turn of a task. Once cut it stays cut.
#[derive(Clone, Default)]
pub struct Cut(Arc<Inner>);

/// It was cut. What was going on ends here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Broken;

impl Cut {
    pub fn is(&self) -> bool {
        self.0.is.load(Ordering::SeqCst)
    }

    pub fn check(&self) -> Result<(), Broken> {
        if self.is() { Err(Broken) } else { Ok(()) }
    }

    pub fn cut(&self) {
        let told = {
            let mut told = self.0.told.lock().unwrap();
            self.0.is.store(true, Ordering::SeqCst);
            std::mem::take(&mut *told)
        };
        self.0.woken.notify_all();
        for (_, f) in told {
            f();
        }
    }

    /// Calls this when it is cut, at once if it is already. Nobody is told anymore when the answer is dropped.
    pub fn tell(&self, f: impl FnOnce() + Send + 'static) -> Telling {
        let n = self.0.next.fetch_add(1, Ordering::Relaxed);
        let mut told = self.0.told.lock().unwrap();
        if self.is() {
            drop(told);
            f();
        } else {
            told.push((n, Box::new(f)));
        }
        Telling(self.clone(), n)
    }

    pub fn sleep(&self, ms: u64) -> Result<(), Broken> {
        let end = Instant::now() + Duration::from_millis(ms);
        let mut told = self.0.told.lock().unwrap();
        loop {
            self.check()?;
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            told = self.0.woken.wait_timeout(told, left).unwrap().0;
        }
    }
}

pub struct Telling(Cut, u64);

impl Drop for Telling {
    fn drop(&mut self) {
        self.0.0.told.lock().unwrap().retain(|t| t.0 != self.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sleep_ends_when_it_is_cut() {
        let (cut, begun) = (Cut::default(), Instant::now());
        assert_eq!(cut.sleep(5), Ok(()));
        let other = cut.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            other.cut();
        });
        assert_eq!(cut.sleep(20_000), Err(Broken));
        assert!(begun.elapsed().as_secs() < 10);
        t.join().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        drop(cut.tell(move || tx.send(1).unwrap()));
        assert_eq!(rx.recv(), Ok(1));
    }

    #[test]
    fn whoever_has_gone_is_not_told() {
        let cut = Cut::default();
        let (tx, rx) = std::sync::mpsc::channel::<i32>();
        drop(cut.tell(move || tx.send(1).unwrap()));
        cut.cut();
        assert!(rx.recv().is_err());
    }
}
