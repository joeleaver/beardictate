//! The thread a load runs on. It frees the models there were and then loads
//! the next, so the engine waits for neither, and there's one copy at a time.

use std::io;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread::{self, JoinHandle};

use bd_pipeline::Pipeline;
use crossbeam_channel::{Receiver, bounded};

use super::Loaded;

/// A load under way, and first the freeing of the models there were.
///
/// Dropping it calls off a load that hasn't begun, and then waits for that
/// freeing: at quit, the process mustn't end with those models still at work.
/// A load that has begun has nothing left to free, and isn't waited for; what
/// one that has ended loaded is freed.
pub(super) struct Load {
    pub done: Receiver<Result<Loaded, String>>,
    next: Arc<OnceLock<Next>>,
    thread: Option<JoinHandle<()>>,
    /// What there was no thread to free: for the next load to.
    pub unfreed: Option<Pipeline>,
}

/// What follows the freeing, decided once: by the thread when it's done, or
/// before that by whoever calls the load off.
#[derive(Clone, Copy, PartialEq)]
enum Next {
    Load,
    Quit,
}

impl Load {
    /// Frees `old`, then runs `load`, on a thread of its own. Nobody gets the
    /// old pipeline's events any more: their receiver is in it.
    ///
    /// With no thread to be had it's a load that failed, and `old` is kept
    /// ([`Self::unfreed`]): freeing it here could hold up the engine.
    pub fn spawn(old: Option<Pipeline>, load: impl FnOnce() -> Result<Loaded, String> + Send + 'static) -> Load {
        let (tx, done) = bounded(1);
        let next = Arc::new(OnceLock::new());
        let decided = next.clone();
        // Shared, as a thread that doesn't start takes what it was given with it.
        let old = Arc::new(Mutex::new(old));
        let frees = old.clone();
        let thread = start(move || {
            // Waits for the cleanup model if it's on a job.
            drop(take(&frees));
            if *decided.get_or_init(|| Next::Load) == Next::Load {
                let _ = tx.send(load());
            }
        });
        match thread {
            Ok(thread) => Load { done, next, thread: Some(thread), unfreed: None },
            Err(e) => {
                tracing::error!("starting the loader: {e}");
                let (tx, done) = bounded(1);
                let _ = tx.send(Err(format!("the models can\u{2019}t be loaded just now ({e})")));
                Load { done, next, thread: None, unfreed: take(&old) }
            }
        }
    }

    /// One with no thread, which never ends by itself.
    #[cfg(test)]
    pub fn never() -> Load {
        Load { done: crossbeam_channel::never(), next: Arc::default(), thread: None, unfreed: None }
    }

    /// One that has ended, with what it sent waiting in `done`.
    #[cfg(test)]
    pub fn ended(done: Receiver<Result<Loaded, String>>) -> Load {
        Load { done, next: Arc::new(OnceLock::from(Next::Load)), thread: None, unfreed: None }
    }

    /// Calls the load off; false if it had begun.
    pub fn cancel(&self) -> bool {
        *self.next.get_or_init(|| Next::Quit) == Next::Quit
    }
}

/// The pipeline in there, if it hasn't been taken. (Taken before it's dropped:
/// nobody waits for this lock while it's freed.)
fn take(pipeline: &Mutex<Option<Pipeline>>) -> Option<Pipeline> {
    pipeline.lock().unwrap_or_else(PoisonError::into_inner).take()
}

fn start(run: impl FnOnce() + Send + 'static) -> io::Result<JoinHandle<()>> {
    #[cfg(test)]
    if testing::refused() {
        return Err(io::ErrorKind::WouldBlock.into());
    }
    thread::Builder::new().name("bd-load".into()).spawn(run)
}

impl Drop for Load {
    fn drop(&mut self) {
        if self.cancel()
            && let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            tracing::error!("the loader panicked");
        }
        // What it loaded, not taken in, is freed here and now: left in the
        // channel, it's freed by whichever side of that goes last, which can
        // be the loader's thread, after this.
        drop(self.done.try_recv());
    }
}

#[cfg(test)]
pub(super) mod testing {
    use std::cell::Cell;

    thread_local! {
        static REFUSED: Cell<bool> = const { Cell::new(false) };
    }

    /// Whether the loaders this thread starts get no thread.
    pub fn refuse(refuse: bool) {
        REFUSED.set(refuse);
    }

    pub fn refused() -> bool {
        REFUSED.get()
    }
}
