use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use parking_lot::Mutex;

use super::*;

/// An engine in a thread, on pipes as a worker process is: it says what it was asked. Asked to
/// hear `stop` or `dies`, its answer pipe breaks (as when the process dies); `once` does so the
/// first time only; `slow` waits for the test, or for the end; loading `dies` breaks it too,
/// and `metal` only off the processor alone.
struct Fake {
    answers: Answers,
    cpu: bool,
    /// Shared by every worker: `once` has made one die.
    died_once: Arc<AtomicBool>,
    slow: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
}

impl Ear for Fake {
    fn load(&self, file: &Path) -> Result<(), Fault> {
        if file.ends_with("bad.gguf") {
            return Err(Fault::Said("not a model".into()));
        }
        if file.ends_with("dies.gguf") || (file.ends_with("metal.gguf") && !self.cpu) {
            self.answers.break_now();
        }
        Ok(())
    }

    fn hear(&self, file: &Path, pcm: &[f32], ask: &Ask<'_>) -> Result<String, Fault> {
        if file.ends_with("stop.gguf")
            || file.ends_with("dies.gguf")
            || (file.ends_with("once.gguf") && !self.died_once.swap(true, Ordering::SeqCst))
        {
            self.answers.break_now();
        }
        if file.ends_with("slow.gguf")
            && let Some((inside, go)) = &*self.slow.lock()
        {
            inside.send(()).unwrap();
            let _ = go.recv_timeout(Duration::from_secs(10));
        }
        Ok(format!(
            "{} {:?} {:?} {:?} {} {}",
            file.display(),
            ask.silence,
            ask.lang,
            ask.hints,
            pcm.len(),
            pcm.iter().sum::<f32>()
        ))
    }

    fn unload(&self, _: Option<&Path>) {}
}

/// The answer pipe, which breaks when the engine dies or is killed: its end closes, and the
/// client reads the end of its pipe.
#[derive(Clone)]
struct Answers(Arc<Mutex<Option<io::PipeWriter>>>);

impl Answers {
    fn break_now(&self) {
        self.0.lock().take();
    }
}

impl Write for Answers {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        match self.0.lock().as_mut() {
            Some(to) => to.write(b),
            None => Err(io::Error::other("died")),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.0.lock().as_mut() {
            Some(to) => to.flush(),
            None => Err(io::Error::other("died")),
        }
    }
}

#[derive(Default)]
struct Seen {
    /// Whether each start was on the processor alone.
    starts: Mutex<Vec<bool>>,
    ends: AtomicUsize,
}

type Slow = Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>;

fn worker(seen: &Arc<Seen>, slow: Arc<Slow>) -> Worker {
    let seen = Arc::clone(seen);
    let died_once = Arc::new(AtomicBool::new(false));
    Worker::new(Box::new(move |cpu| {
        seen.starts.lock().push(cpu);
        let (asks, to) = io::pipe()?;
        let (from, answers) = io::pipe()?;
        let answers = Answers(Arc::new(Mutex::new(Some(answers))));
        let ear = Fake {
            answers: answers.clone(),
            cpu,
            died_once: Arc::clone(&died_once),
            slow: Mutex::new(slow.lock().take()),
        };
        let killed = answers.clone();
        std::thread::spawn(move || {
            let _ = serve(&ear, asks, answers);
        });
        let seen = Arc::clone(&seen);
        Ok(Proc {
            to: Box::new(to),
            from: Box::new(from),
            kill: Arc::new(move || killed.break_now()),
            end: Box::new(move || {
                seen.ends.fetch_add(1, Ordering::SeqCst);
            }),
            said: Arc::new(Mutex::new(VecDeque::new())),
        })
    }))
}

fn none() -> Ask<'static> {
    ticket(0)
}

fn ticket(n: u64) -> Ask<'static> {
    Ask {
        lang: None,
        hints: &[],
        silence: None,
        ticket: n,
    }
}

#[test]
fn a_worker_answers_on_its_pipes_and_one_that_stops_is_started_again() {
    let seen = Arc::new(Seen::default());
    let w = worker(&seen, Arc::default());
    let hints = ["Kubernetes".to_string(), "a1pa".to_string()];
    let file = Path::new("modèles/petit.gguf");
    w.load(file).unwrap();
    // Everything asked comes through: the path, the silences model, the language, the hints,
    // the sound.
    let ask = Ask {
        lang: Some("fr"),
        hints: &hints,
        silence: Some(Path::new("silero.gguf")),
        ticket: 1,
    };
    let text = w.hear(file, &[0.25, -0.5, 1.0], &ask).unwrap();
    assert_eq!(
        text,
        format!(
            "{} Some(\"silero.gguf\") Some(\"fr\") [\"Kubernetes\", \"a1pa\"] 3 0.75",
            file.display()
        )
    );
    assert!(
        w.hear(file, &[0.5], &none())
            .unwrap()
            .ends_with("None None [] 1 0.5")
    );
    // The engine's words for a model it cannot load.
    assert_eq!(
        w.load(Path::new("bad.gguf")),
        Err(Fault::Said("not a model".into()))
    );
    assert_eq!(*seen.starts.lock(), [false]);
    // It dies once while it hears: a new one hears it all the same, without the silences
    // model (whatever failed is not asked again as it was).
    let heard = w.hear(Path::new("once.gguf"), &[0.1], &ask).unwrap();
    assert!(heard.contains(" None "), "{heard}");
    assert_eq!(*seen.starts.lock(), [false, false]);
    assert_eq!(seen.ends.load(Ordering::SeqCst), 1);
    // It dies again on the same sound without the silences model: said, ended.
    assert_eq!(
        w.hear(Path::new("stop.gguf"), &[0.1], &ask),
        Err(Fault::Stopped)
    );
    assert_eq!(seen.ends.load(Ordering::SeqCst), 3);
    // Asked without the silences model already: nothing else to ask, so it is asked once.
    assert_eq!(
        w.hear(Path::new("stop.gguf"), &[0.1], &none()),
        Err(Fault::Stopped)
    );
    assert_eq!(seen.ends.load(Ordering::SeqCst), 4);
    // The next request starts another.
    assert!(w.hear(file, &[0.5], &none()).is_ok());
    assert_eq!(seen.starts.lock().len(), 5);
    // A model whose load stopped its worker: its transcription is asked once, not twice.
    assert_eq!(w.load(Path::new("dies.gguf")), Err(Fault::Stopped));
    let starts = seen.starts.lock().len();
    assert_eq!(
        w.hear(Path::new("dies.gguf"), &[0.1], &ask),
        Err(Fault::Stopped)
    );
    assert_eq!(seen.starts.lock().len(), starts + 1);
    // Letting another model go leaves this one; letting this one go ends the worker.
    assert!(w.hear(file, &[0.5], &none()).is_ok());
    let ends = seen.ends.load(Ordering::SeqCst);
    w.unload(Some(Path::new("autre.gguf")));
    assert_eq!(seen.ends.load(Ordering::SeqCst), ends);
    w.unload(Some(file));
    assert_eq!(seen.ends.load(Ordering::SeqCst), ends + 1);
    drop(w);
    assert_eq!(seen.ends.load(Ordering::SeqCst), ends + 1);
}

#[test]
fn letting_the_model_go_while_it_hears_waits_for_the_answer() {
    let seen = Arc::new(Seen::default());
    let (inside, entered) = mpsc::channel();
    let (go, wait) = mpsc::channel();
    let w = Arc::new(worker(&seen, Arc::new(Mutex::new(Some((inside, wait))))));
    let file = Path::new("slow.gguf");
    // Its answer, from the thread that hears: awaited 20 s at most, never joined for ever.
    let (heard, hearing) = mpsc::channel();
    {
        let w = Arc::clone(&w);
        std::thread::spawn(move || heard.send(w.hear(file, &[0.5], &none())));
    }
    entered.recv_timeout(Duration::from_secs(20)).unwrap();
    // Asked while it hears: nothing ends yet, and the caller is not held.
    w.unload(Some(file));
    assert_eq!(seen.ends.load(Ordering::SeqCst), 0);
    go.send(()).unwrap();
    let answer = hearing.recv_timeout(Duration::from_secs(20));
    assert!(answer.expect("the answer in time").is_ok());
    // Answered, then let go.
    assert_eq!(seen.ends.load(Ordering::SeqCst), 1);
}

#[test]
fn a_transcription_abandoned_or_too_long_ends_its_worker_and_is_not_asked_again() {
    // Abandoned while it hears.
    let seen = Arc::new(Seen::default());
    let (inside, entered) = mpsc::channel();
    let (_go, wait) = mpsc::channel::<()>();
    let w = Arc::new(worker(&seen, Arc::new(Mutex::new(Some((inside, wait))))));
    // As above: its answer awaited 20 s at most.
    let (heard, hearing) = mpsc::channel();
    {
        let w = Arc::clone(&w);
        std::thread::spawn(move || heard.send(w.hear(Path::new("slow.gguf"), &[0.5], &ticket(7))));
    }
    entered.recv_timeout(Duration::from_secs(20)).unwrap();
    // Another dictation abandoned: this one goes on.
    w.interrupt(8);
    assert_eq!(seen.ends.load(Ordering::SeqCst), 0);
    w.interrupt(7);
    assert_eq!(
        hearing.recv_timeout(Duration::from_secs(20)),
        Ok(Err(Fault::Stopped)),
        "stopped in time"
    );
    assert_eq!(*seen.starts.lock(), [false], "not asked again");
    assert_eq!(seen.ends.load(Ordering::SeqCst), 1);
    // The dictation abandoned before its turn asks nothing at all.
    assert_eq!(
        w.hear(Path::new("x.gguf"), &[0.5], &ticket(8)),
        Err(Fault::Stopped)
    );
    assert_eq!(*seen.starts.lock(), [false]);
    // Taking far longer than it can: ended, said as stopped, not asked again.
    let seen = Arc::new(Seen::default());
    let (inside, _entered) = mpsc::channel();
    let (_go, wait) = mpsc::channel::<()>();
    let mut w = worker(&seen, Arc::new(Mutex::new(Some((inside, wait)))));
    w.patience = Patience {
        load: Duration::ZERO,
        hear: Duration::ZERO,
        per_second: Duration::ZERO,
    };
    assert_eq!(
        w.hear(Path::new("slow.gguf"), &[0.5], &none()),
        Err(Fault::Stopped)
    );
    assert_eq!(*seen.starts.lock(), [false]);
    // The next request starts another.
    w.patience = Patience::default();
    assert!(w.hear(Path::new("x.gguf"), &[0.5], &none()).is_ok());
}

#[test]
fn a_load_that_stops_goes_once_more_on_the_processor_alone_where_graphics_may_be_to_blame() {
    let seen = Arc::new(Seen::default());
    let mut w = worker(&seen, Arc::default());
    w.graphics = true;
    // A model the engine refuses is refused on the processor too: no second try.
    assert!(w.load(Path::new("bad.gguf")).is_err());
    assert_eq!(*seen.starts.lock(), [false]);
    // Stopped on the graphics device, loaded on the processor: kept so.
    assert_eq!(w.load(Path::new("metal.gguf")), Ok(()));
    assert_eq!(*seen.starts.lock(), [false, true]);
    assert!(w.hear(Path::new("x.gguf"), &[0.5], &none()).is_ok());
    assert_eq!(*seen.starts.lock(), [false, true]);
    // A load that stops on the processor too leaves the next worker free to try a device.
    let seen = Arc::new(Seen::default());
    let mut w = worker(&seen, Arc::default());
    w.graphics = true;
    assert_eq!(w.load(Path::new("dies.gguf")), Err(Fault::Stopped));
    assert_eq!(*seen.starts.lock(), [false, true]);
    assert!(w.load(Path::new("x.gguf")).is_ok());
    assert_eq!(*seen.starts.lock(), [false, true, false]);
    // Without a graphics backend, a stop is said at once.
    let seen = Arc::new(Seen::default());
    let w = worker(&seen, Arc::default());
    assert_eq!(w.load(Path::new("dies.gguf")), Err(Fault::Stopped));
    assert_eq!(*seen.starts.lock(), [false]);
}
