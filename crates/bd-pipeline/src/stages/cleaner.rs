//! The cleanup model on a thread of its own, so the finisher can go on
//! showing or typing words while a sentence is cleaned: for the Bear Pad,
//! and for text typed as it's spoken and tidied in place.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use bd_core::{Cleanup, CleanupRequest, Style};
use crossbeam_channel::{Receiver, Sender, unbounded};

use super::Finisher;
use crate::{Event, Stage};

pub(super) type Cleaned = (Result<String, String>, Duration, Option<bd_core::CleanupReport>);

/// Context, raw text, style and special words for one clean.
pub(super) type Job = (String, String, Style, Vec<String>);

/// The cleanup model on its own thread.
///
/// Dropping it waits for the job the thread is on, if any, and frees the
/// model: whichever way its owner ends (a panic too), the model is gone by
/// the end of the owner's thread, which [`crate::Pipeline`]'s drop joins. The
/// thread can't hold that up for longer: closing `jobs` ends it, and its
/// answers go to a channel that never fills.
pub(super) struct Cleaner {
    /// `None` only once it's being stopped.
    jobs: Option<Sender<Job>>,
    /// Closed when the thread has gone, which before it's stopped is only
    /// when the model panicked: no answer comes then for the job it was on
    /// or any other (see [`Finisher::cleaner_stop`]).
    pub results: Receiver<Cleaned>,
    /// Jobs not started are skipped: nobody is going to read their answers.
    stopping: Arc<AtomicBool>,
    thread: Option<JoinHandle<Box<dyn Cleanup>>>,
}

impl Cleaner {
    pub fn spawn(mut engine: Box<dyn Cleanup>) -> Option<Cleaner> {
        let (jobs, job_rx) = unbounded::<Job>();
        let (result_tx, results) = unbounded();
        let stopping = Arc::new(AtomicBool::new(false));
        let stopped = stopping.clone();
        let thread = thread::Builder::new()
            .name("bd-clean".into())
            .spawn(move || {
                for (context, raw, style, names) in job_rx {
                    if stopped.load(Ordering::Relaxed) {
                        break;
                    }
                    let started = Instant::now();
                    let request = CleanupRequest { context: &context, raw: &raw, style: &style, names: &names };
                    let result = engine
                        .clean(&request)
                        .map(|text| bd_vocab::respell(&text, style.spelling, &names))
                        .map_err(|e| e.to_string());
                    let _ = result_tx.send((result, started.elapsed(), engine.last_report()));
                }
                engine
            })
            .map_err(|e| tracing::error!("starting the cleanup thread: {e}"))
            .ok()?;
        Some(Cleaner { jobs: Some(jobs), results, stopping, thread: Some(thread) })
    }

    /// Gives the thread a job; false when it has gone.
    pub fn send(&self, job: Job) -> bool {
        self.jobs.as_ref().is_some_and(|jobs| jobs.send(job).is_ok())
    }

    /// Stops the thread (after the job it's on) and hands the model back.
    pub fn stop(mut self) -> Option<Box<dyn Cleanup>> {
        self.join()
    }

    fn join(&mut self) -> Option<Box<dyn Cleanup>> {
        self.stopping.store(true, Ordering::Relaxed);
        drop(self.jobs.take());
        self.thread.take()?.join().map_err(|_| tracing::error!("the cleanup thread panicked")).ok()
    }
}

impl Drop for Cleaner {
    fn drop(&mut self) {
        drop(self.join());
    }
}

impl Finisher {
    /// Stops `cleaner` and has its model back, or goes on with none if it
    /// panicked, and says so, as of a sentence it failed on: what it had
    /// stays as dictated. Its owner gets here too on finding it has gone
    /// (no answer, or it can't be given a job).
    pub(super) fn cleaner_stop(&mut self, cleaner: Cleaner) {
        self.cleanup = cleaner.stop();
        if self.cleanup.is_none() {
            self.say_crashed();
        }
    }

    pub(super) fn say_crashed(&self) {
        let message = "The model crashed, so what you dictate isn't tidied until it's loaded again.".into();
        self.emit(Event::Error { stage: Stage::Cleanup, message });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Holds each job until the cleaner is being stopped, and counts them.
    struct Held {
        started: Sender<()>,
        stopping: Receiver<Arc<AtomicBool>>,
    }

    impl Cleanup for Held {
        fn clean(&mut self, request: &CleanupRequest<'_>) -> Result<String, bd_core::BoxError> {
            self.started.send(())?;
            let stopping = self.stopping.recv_timeout(Duration::from_secs(10))?;
            let deadline = Instant::now() + Duration::from_secs(10);
            while !stopping.load(Ordering::Relaxed) && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(1));
            }
            Ok(request.raw.to_string())
        }
    }

    /// The jobs run, of three given before it's stopped by `stop` while on
    /// the first.
    fn jobs_run(stop: fn(Cleaner)) -> usize {
        let (started, starts) = unbounded();
        let (flag, stopping) = unbounded();
        let cleaner = Cleaner::spawn(Box::new(Held { started, stopping })).unwrap();
        for _ in 0..3 {
            assert!(cleaner.send((String::new(), "words".into(), Style::default(), Vec::new())));
            flag.send(cleaner.stopping.clone()).unwrap();
        }
        starts.recv_timeout(Duration::from_secs(10)).expect("the first job starts");
        stop(cleaner);
        1 + starts.try_iter().count()
    }

    #[test]
    fn stopping_waits_for_one_job_and_skips_those_queued_behind_it() {
        assert_eq!(jobs_run(drop), 1, "dropped");
        assert_eq!(jobs_run(|cleaner| assert!(cleaner.stop().is_some())), 1, "stopped");
    }
}
