use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

#[derive(Clone, Default)]
pub struct Cancellation(Arc<AtomicBool>);

impl Cancellation {
    pub(crate) fn flag(&self) -> &AtomicBool {
        &self.0
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub fn check(&self) -> Result<(), String> {
        if self.is_cancelled() {
            Err("task cancelled".into())
        } else {
            Ok(())
        }
    }
}

pub struct Job<T> {
    cancel: Cancellation,
    thread: Option<JoinHandle<T>>,
}

impl<T: Send + 'static> Job<T> {
    pub fn spawn(
        name: &str,
        work: impl FnOnce(&Cancellation) -> T + Send + 'static,
    ) -> io::Result<Self> {
        let cancel = Cancellation::default();
        let worker_cancel = cancel.clone();
        let thread = thread::Builder::new()
            .name(name.into())
            .spawn(move || work(&worker_cancel))?;
        Ok(Self {
            cancel,
            thread: Some(thread),
        })
    }

    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    pub fn finish(mut self) -> Option<Result<T, String>> {
        if self.is_cancelled() {
            return None;
        }
        Some(
            self.thread
                .take()?
                .join()
                .map_err(|_| "background worker stopped unexpectedly".into()),
        )
    }
}

impl<T> Job<T> {
    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    pub fn cancel_and_wait(mut self) {
        self.cancel();
        if let Some(worker) = self.thread.take() {
            let _ = worker.join();
        }
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.cancel();
    }
}
