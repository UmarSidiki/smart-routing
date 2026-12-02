//! Installing a route plan: run the `ip` commands under one lock, and never lose a request that
//! arrives while a run is in progress.
//!
//! Every caller marks "work pending" first, then tries the lock. The holder re-checks the mark after
//! unlocking and goes around again, so an event that slips in between its last look and its unlock
//! still gets a fresh run.

use std::fs::{self, File};
use std::io;
use std::path::PathBuf;
use std::process::Command;

use rustix::fs::{flock, FlockOperation};

const MAX_ROUNDS: usize = 5;

pub trait IpRunner {
    fn run(&self, args: &[String]) -> Result<(), String>;
}

pub struct SystemIp;

impl IpRunner for SystemIp {
    fn run(&self, args: &[String]) -> Result<(), String> {
        let out = Command::new("ip")
            .args(args)
            .output()
            .map_err(|e| format!("ip: {e}"))?;
        if out.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        // Deleting a route or adapter that is already gone is the desired end state.
        if args.iter().any(|a| a == "del")
            && (stderr.contains("No such file or directory") || stderr.contains("No such process"))
        {
            return Ok(());
        }
        Err(format!("ip {} failed: {}", args.join(" "), stderr.trim()))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Ran,
    /// Another run holds the lock and will pick our request up.
    LockHeld,
}

pub struct Coalescer {
    pub lock: PathBuf,
    pub dirty: PathBuf,
}

impl Coalescer {
    pub fn system() -> Self {
        Self {
            lock: "/run/smart-routing/apply.lock".into(),
            dirty: "/run/smart-routing/apply.dirty".into(),
        }
    }

    pub fn run(&self, mut once: impl FnMut()) -> io::Result<Outcome> {
        if let Some(dir) = self.lock.parent() {
            fs::create_dir_all(dir)?;
        }
        let _ = File::create(&self.dirty);
        let mut ran = false;
        for _ in 0..MAX_ROUNDS {
            let lock = File::create(&self.lock)?;
            if flock(&lock, FlockOperation::NonBlockingLockExclusive).is_err() {
                return Ok(if ran { Outcome::Ran } else { Outcome::LockHeld });
            }
            let _ = fs::remove_file(&self.dirty);
            once();
            ran = true;
            drop(lock);
            if !self.dirty.exists() {
                break;
            }
        }
        Ok(Outcome::Ran)
    }
}

/// Run each command in order; stop at the first failure and report it.
pub fn apply(runner: &dyn IpRunner, commands: &[Vec<String>]) -> Result<(), String> {
    commands.iter().try_for_each(|c| runner.run(c))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    struct Fake(RefCell<Vec<String>>, bool);
    impl IpRunner for Fake {
        fn run(&self, args: &[String]) -> Result<(), String> {
            self.0.borrow_mut().push(args.join(" "));
            if self.1 {
                Err("boom".into())
            } else {
                Ok(())
            }
        }
    }

    fn coalescer(tag: &str) -> Coalescer {
        let d = std::env::temp_dir().join(format!("sr-apply-{tag}-{}", std::process::id()));
        Coalescer {
            lock: d.with_extension("lock"),
            dirty: d.with_extension("dirty"),
        }
    }

    #[test]
    fn runs_once_when_nothing_arrives_meanwhile() {
        let c = coalescer("once");
        let mut n = 0;
        assert_eq!(c.run(|| n += 1).unwrap(), Outcome::Ran);
        assert_eq!(n, 1);
    }

    #[test]
    fn request_arriving_during_a_run_triggers_another_round() {
        let c = coalescer("again");
        let mut n = 0;
        c.run(|| {
            n += 1;
            if n == 1 {
                File::create(&c.dirty).unwrap();
            }
        })
        .unwrap();
        assert_eq!(n, 2);
    }

    #[test]
    fn held_lock_is_reported_not_blocked_on() {
        let c = coalescer("held");
        let held = File::create(&c.lock).unwrap();
        flock(&held, FlockOperation::NonBlockingLockExclusive).unwrap();
        let mut n = 0;
        assert_eq!(c.run(|| n += 1).unwrap(), Outcome::LockHeld);
        assert_eq!(n, 0);
        assert!(c.dirty.exists(), "mark left for the holder");
    }

    #[test]
    fn apply_stops_at_first_failure() {
        let f = Fake(RefCell::new(vec![]), true);
        let cmds = vec![vec!["a".to_owned()], vec!["b".to_owned()]];
        assert_eq!(apply(&f, &cmds), Err("boom".into()));
        assert_eq!(f.0.borrow().len(), 1);
    }
}
