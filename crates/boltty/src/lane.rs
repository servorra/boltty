//! A thread of its own for work that comes back again and again and builds large lists. The background executor would
//! run each round on whichever of its many threads is free, and every one of them keeps the memory of the largest
//! round it ever ran.

use std::sync::mpsc;

type Job = Box<dyn FnOnce() + Send>;

/// One thread that runs what it is given, in order. It ends when the lane is dropped, after the job it is running.
#[derive(Clone)]
pub struct Lane {
    jobs: mpsc::Sender<Job>,
}

impl Lane {
    /// Starts the thread, named `name`. Without one (the system refused it) every [`Lane::run`] gives None.
    pub fn start(name: &str) -> Self {
        let (jobs, waiting) = mpsc::channel::<Job>();
        let started = std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                for job in waiting {
                    job();
                }
            });
        if let Err(error) = started {
            eprintln!("boltty: the thread {name} did not start: {error}");
        }
        Self { jobs }
    }

    /// Runs `job` on the thread; nobody waits for it.
    pub fn send(&self, job: impl FnOnce() + Send + 'static) {
        // A lane without its thread drops the job.
        let _ = self.jobs.send(Box::new(job));
    }

    /// Runs `job` on the thread and gives its result; None when the thread is gone.
    pub async fn run<T: Send + 'static>(
        &self,
        job: impl FnOnce() -> T + Send + 'static,
    ) -> Option<T> {
        let (done, result) = async_channel::bounded(1);
        self.send(move || {
            let _ = done.try_send(job());
        });
        result.recv().await.ok()
    }
}
