//! Main-thread tasks wait in a priority queue that the activity's looper drains, background
//! tasks run on worker threads, and delayed tasks sit in one timer thread's heap.

use std::collections::BTreeMap;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use android_activity::AndroidAppWaker;
use gpui::{PlatformDispatcher, Priority, PriorityQueueReceiver, PriorityQueueSender, RunnableVariant};

pub struct AndroidDispatcher {
    main_sender: PriorityQueueSender<RunnableVariant>,
    main_receiver: Mutex<PriorityQueueReceiver<RunnableVariant>>,
    background_sender: PriorityQueueSender<RunnableVariant>,
    timer_sender: mpsc::Sender<(Instant, RunnableVariant)>,
    waker: AndroidAppWaker,
    main_thread: thread::ThreadId,
}

impl AndroidDispatcher {
    /// Must be called on the thread that will run the event loop.
    pub fn new(waker: AndroidAppWaker) -> Arc<Self> {
        let (main_sender, main_receiver) = PriorityQueueReceiver::new();
        let (background_sender, background_receiver) =
            PriorityQueueReceiver::<RunnableVariant>::new();
        let workers = thread::available_parallelism().map_or(2, |count| count.get().max(2));
        for index in 0..workers {
            let receiver = background_receiver.clone();
            thread::Builder::new()
                .name(format!("Worker-{index}"))
                .spawn(move || {
                    for runnable in receiver.iter() {
                        runnable.run();
                    }
                })
                .expect("cannot start a worker thread");
        }

        let (timer_sender, timer_receiver) = mpsc::channel::<(Instant, RunnableVariant)>();
        thread::Builder::new()
            .name("Timer".into())
            .spawn(move || {
                // The sequence number keeps two timers with one deadline apart.
                let mut timers = BTreeMap::new();
                let mut sequence = 0u64;
                loop {
                    let wait = timers
                        .keys()
                        .next()
                        .map_or(Duration::from_secs(3600), |(deadline, _): &(Instant, u64)| {
                            deadline.saturating_duration_since(Instant::now())
                        });
                    match timer_receiver.recv_timeout(wait) {
                        Ok((deadline, runnable)) => {
                            timers.insert((deadline, sequence), runnable);
                            sequence += 1;
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    while timers
                        .keys()
                        .next()
                        .is_some_and(|(deadline, _)| *deadline <= Instant::now())
                    {
                        if let Some((_, runnable)) = timers.pop_first() {
                            RunnableVariant::run(runnable);
                        }
                    }
                }
            })
            .expect("cannot start the timer thread");

        Arc::new(Self {
            main_sender,
            main_receiver: Mutex::new(main_receiver),
            background_sender,
            timer_sender,
            waker,
            main_thread: thread::current().id(),
        })
    }

    /// Runs the main-thread tasks queued so far. A task that queues another one waits for the
    /// next turn of the loop only after `LIMIT` tasks, so input and frames are not starved.
    pub fn run_main_tasks(&self) {
        const LIMIT: usize = 256;
        for _ in 0..LIMIT {
            let runnable = match self.main_receiver.lock() {
                Ok(mut receiver) => receiver.try_pop(),
                Err(_) => return,
            };
            match runnable {
                Ok(Some(runnable)) => {
                    runnable.run();
                }
                _ => return,
            }
        }
        self.waker.wake();
    }
}

impl PlatformDispatcher for AndroidDispatcher {
    fn is_main_thread(&self) -> bool {
        thread::current().id() == self.main_thread
    }

    fn dispatch(&self, runnable: RunnableVariant, priority: Priority) {
        if let Err(error) = self.background_sender.send(priority, runnable) {
            std::mem::forget(error);
        }
    }

    fn dispatch_on_main_thread(&self, runnable: RunnableVariant, priority: Priority) {
        match self.main_sender.send(priority, runnable) {
            Ok(()) => self.waker.wake(),
            // The loop is gone; a !Send future must not be dropped on this thread.
            Err(error) => std::mem::forget(error),
        }
    }

    fn dispatch_after(&self, duration: Duration, runnable: RunnableVariant) {
        if let Err(error) = self.timer_sender.send((Instant::now() + duration, runnable)) {
            std::mem::forget(error);
        }
    }

    fn spawn_realtime(&self, f: Box<dyn FnOnce() + Send>) {
        thread::spawn(f);
    }
}
