//! Parallel workers share one prompt and one
//! "skip all" decision for the lifetime of this job. The dialog never waits for a lookup.
mod owners;
pub(super) use owners::Owner;

use std::{
    path::{Path, PathBuf},
    sync::{Mutex, atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}, mpsc},
    time::{Duration, Instant},
};
use windows::Win32::UI::Shell::{COPYENGINE_E_SHARING_VIOLATION_DEST, COPYENGINE_E_SHARING_VIOLATION_SRC};
use windows_sys::Win32::Foundation::{ERROR_CLOUD_FILE_IN_USE, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION, ERROR_USER_MAPPED_FILE};

const LIMIT: Duration = Duration::from_millis(2500);

pub(super) fn locked(code: i32) -> bool {
    if matches!(windows::core::HRESULT(code), COPYENGINE_E_SHARING_VIOLATION_SRC | COPYENGINE_E_SHARING_VIOLATION_DEST) {
        return true;
    }
    [ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION, ERROR_USER_MAPPED_FILE, ERROR_CLOUD_FILE_IN_USE].into_iter()
        .any(|e| code == e as i32 || code == windows::core::HRESULT::from_win32(e).0)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice { Retry, Skip, SkipAll }

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Notice {
    pub id: u64,
    pub path: PathBuf,
    pub owners: Option<Vec<Owner>>, // None during lookup, empty when unidentified
}

pub(super) struct Lookup {
    results: mpsc::Receiver<Vec<Owner>>,
    deadline: Instant,
}

impl Lookup {
    pub fn start(path: &Path) -> Self {
        let deadline = Instant::now() + LIMIT;
        Self { results: owners::lookup(path, deadline), deadline }
    }

    pub fn poll(&self) -> Option<Vec<Owner>> {
        match self.results.try_recv() {
            Ok(owners) => Some(owners),
            Err(mpsc::TryRecvError::Empty) if Instant::now() < self.deadline => None,
            Err(_) => Some(Vec::new()),
        }
    }
}

struct Question {
    notice: Notice,
    answer: mpsc::Sender<Choice>,
    lookup: Lookup,
}

#[derive(Default)]
pub(super) struct Conflicts {
    skip_all: Mutex<bool>, // held by one worker across the question, never acquired by the UI
    pending: Mutex<Option<Question>>,
    pub waiting: AtomicBool,
}

impl Conflicts {
    #[cfg(test)]
    pub fn skip_all_for_test(&self) { *self.skip_all.lock().unwrap() = true; }

    pub fn notice(&self) -> Option<Notice> {
        let mut pending = self.pending.lock().unwrap();
        let q = pending.as_mut()?;
        if q.notice.owners.is_none() { q.notice.owners = q.lookup.poll(); }
        Some(q.notice.clone())
    }

    pub fn answer(&self, id: u64, choice: Choice) {
        let mut pending = self.pending.lock().unwrap();
        if let Some(q) = pending.take_if(|q| q.notice.id == id) {
            let _ = q.answer.send(choice);
        }
    }

    pub fn retry(&self, path: &Path, cancel: &AtomicBool) -> bool {
        self.ask(path, cancel, Lookup::start)
    }

    fn ask(&self, path: &Path, cancel: &AtomicBool, lookup: impl FnOnce(&Path) -> Lookup) -> bool {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let mut skip_all = self.skip_all.lock().unwrap();
        if *skip_all || cancel.load(Relaxed) { return false; }
        let notice = Notice { id: NEXT.fetch_add(1, Relaxed), path: path.to_owned(), owners: None };
        let (answer, rx) = mpsc::channel();
        self.waiting.store(true, Relaxed);
        let question = Question { notice, answer, lookup: lookup(path) };
        *self.pending.lock().unwrap() = Some(question);
        let retry = loop {
            match rx.recv_timeout(Duration::from_millis(40)) {
                Ok(choice) => {
                    *skip_all = choice == Choice::SkipAll;
                    break choice == Choice::Retry && !cancel.load(Relaxed);
                }
                Err(mpsc::RecvTimeoutError::Timeout) if !cancel.load(Relaxed) => {}
                _ => {
                    self.pending.lock().unwrap().take();
                    break false;
                }
            }
        };
        self.waiting.store(false, Relaxed);
        retry
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sharing_errors_interrupt_the_queue() {
        for e in [32, 33, 1224] {
            assert!(locked(e));
            assert!(locked(windows::core::HRESULT::from_win32(e as u32).0));
        }
        assert!(locked(COPYENGINE_E_SHARING_VIOLATION_SRC.0));
        assert!(locked(COPYENGINE_E_SHARING_VIOLATION_DEST.0));
        for code in [0, 5, 80, 1223, windows::Win32::Foundation::E_ACCESSDENIED.0] { assert!(!locked(code)); }
    }

    #[test]
    fn cancelling_wakes_the_worker_even_if_the_lookup_never_replies() {
        let job = Conflicts::default();
        let cancel = AtomicBool::new(false);
        let (_tx, results) = mpsc::channel();
        std::thread::scope(|s| {
            let worker = s.spawn(|| job.ask(Path::new("busy"), &cancel, |_| Lookup { results, deadline: Instant::now() }));
            let start = Instant::now();
            while job.notice().is_none() && start.elapsed() < Duration::from_secs(2) { std::thread::yield_now(); }
            let unknown = job.notice().is_some_and(|n| n.owners.is_some_and(|owners| owners.is_empty()));
            cancel.store(true, Relaxed);
            assert!(!worker.join().unwrap());
            assert!(unknown && job.notice().is_none() && !job.waiting.load(Relaxed));
        });
    }

    #[test]
    fn decisions_are_scoped_to_one_prompt_and_one_job() {
        let job = Conflicts::default();
        let cancel = AtomicBool::new(false);
        let path = Path::new("busy.txt");
        std::thread::scope(|s| {
            for choice in [Choice::Retry, Choice::Skip, Choice::SkipAll] {
                let worker = s.spawn(|| job.ask(path, &cancel, |_| Lookup { results: mpsc::channel().1, deadline: Instant::now() }));
                let start = Instant::now();
                let q = loop {
                    if let Some(q) = job.notice() { break q; }
                    assert!(start.elapsed() < Duration::from_secs(2));
                    std::thread::yield_now();
                };
                job.answer(q.id - 1, Choice::SkipAll);
                assert!(job.notice().is_some());
                job.answer(q.id, choice);
                assert_eq!(worker.join().unwrap(), choice == Choice::Retry);
                assert!(job.notice().is_none());
            }
        });
        assert!(!job.retry(path, &cancel));
        assert!(!*Conflicts::default().skip_all.lock().unwrap());
    }
}
