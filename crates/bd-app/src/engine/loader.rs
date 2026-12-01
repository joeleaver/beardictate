//! The thread a load runs on. It frees the models there were and then loads
//! the next, so the engine waits for neither, and there's one copy at a time.

use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};

use bd_pipeline::Pipeline;
use crossbeam_channel::{Receiver, bounded};

use super::Loaded;

/// A load under way, and first the freeing of the models there were.
///
/// Dropping it calls off a load that hasn't begun, and then waits for that
/// freeing: at quit, the process mustn't end with those models still at work.
/// A load that has begun has nothing left to free, and isn't waited for.
pub(super) struct Load {
    pub done: Receiver<Result<Loaded, String>>,
    next: Arc<OnceLock<Next>>,
    thread: Option<JoinHandle<()>>,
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
    pub fn spawn(old: Option<Pipeline>, load: impl FnOnce() -> Result<Loaded, String> + Send + 'static) -> Load {
        let (tx, done) = bounded(1);
        let next = Arc::new(OnceLock::new());
        let decided = next.clone();
        let thread = thread::Builder::new()
            .name("bd-load".into())
            .spawn(move || {
                // Waits for the cleanup model if it's on a job.
                drop(old);
                if *decided.get_or_init(|| Next::Load) == Next::Load {
                    let _ = tx.send(load());
                }
            })
            .expect("spawning the loader");
        Load { done, next, thread: Some(thread) }
    }

    /// One with no thread, which never ends by itself.
    #[cfg(test)]
    pub fn never() -> Load {
        Load { done: crossbeam_channel::never(), next: Arc::default(), thread: None }
    }

    /// Calls the load off; false if it had begun.
    pub fn cancel(&self) -> bool {
        *self.next.get_or_init(|| Next::Quit) == Next::Quit
    }
}

impl Drop for Load {
    fn drop(&mut self) {
        if self.cancel()
            && let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            tracing::error!("the loader panicked");
        }
    }
}
