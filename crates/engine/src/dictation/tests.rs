use std::time::Duration;

use alpaa_memory::prompt::Features;
use futures::FutureExt;

use super::*;
use crate::config::{ConnectorConfig, Paths};
use crate::{Factory, Options};

fn engine(dir: &std::path::Path) -> Engine {
    let factory: Factory = Arc::new(|_: &ConnectorConfig, _: &crate::Build| None);
    let (engine, _rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir),
            factory,
            pricer: Arc::new(|_, _| 0),
            features: Features::default(),
        },
    );
    engine
}

/// A file served from memory, in three pieces.
struct Served(Vec<u8>);

impl store::Source for Served {
    fn get<'a>(
        &'a self,
        _: &'a str,
        each: &'a mut (dyn FnMut(&[u8]) -> Result<(), String> + Send),
    ) -> futures::future::BoxFuture<'a, Result<(), String>> {
        async move {
            for piece in self.0.chunks(self.0.len().div_ceil(3).max(1)) {
                each(piece)?;
            }
            Ok(())
        }
        .boxed()
    }
}

fn model(bytes: &[u8]) -> Model {
    use sha2::{Digest, Sha256};
    let sha: String = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Model {
        id: "test/tiny".into(),
        rev: "0".into(),
        name: "Tiny".into(),
        about: String::new(),
        file: "tiny.gguf".into(),
        size: bytes.len() as u64,
        sha256: sha,
        license: "mit".into(),
        langs: vec!["fr".into()],
        acc: Default::default(),
        secs: None,
        rec: true,
        stream: false,
        detect: false,
    }
}

#[tokio::test]
async fn a_model_file_is_kept_only_whole_and_as_pinned() {
    let dir = tempfile::tempdir().unwrap();
    let m = model(b"weights of a model");
    let mut told = Vec::new();
    store::fetch(
        dir.path(),
        &m,
        &Served(b"weights of a model".to_vec()),
        |got| told.push(got),
        || false,
    )
    .await
    .unwrap();
    assert!(store::here(dir.path(), &m));
    assert_eq!(told.first(), Some(&0));
    assert_eq!(told.last(), Some(&m.size));
    store::remove(dir.path(), &m).unwrap();
    // Other bytes, of the same length or longer: nothing kept, not even a part.
    for wrong in [&b"weights of a modem"[..], b"weights of a model, and more"] {
        let got = store::fetch(dir.path(), &m, &Served(wrong.to_vec()), |_| {}, || false).await;
        assert_eq!(got, Err(store::FetchError::Fingerprint));
        assert!(!store::here(dir.path(), &m));
    }
    let stopped = store::fetch(
        dir.path(),
        &m,
        &Served(b"weights of a model".to_vec()),
        |_| {},
        || true,
    )
    .await;
    assert_eq!(stopped, Err(store::FetchError::Stopped));
    let left: Vec<_> = std::fs::read_dir(store::dir(dir.path())).unwrap().collect();
    assert!(left.is_empty());
}

struct NoMic;

impl mic::Mic for NoMic {
    fn open(&self) -> Result<Box<dyn mic::Listening>, mic::MicError> {
        Err(mic::MicError::None)
    }
}

fn seams(mic: Box<dyn mic::Mic>, heard: &str) -> Seams {
    Seams {
        mic,
        ear: Arc::new(run::Scripted(heard.into())),
        source: Arc::new(Served(Vec::new())),
        chosen_here: false,
    }
}

async fn next(rx: &mut UnboundedReceiver<Heard>) -> Heard {
    tokio::time::timeout(Duration::from_secs(20), rx.recv())
        .await
        .expect("the dictation's next state in time")
        .expect("the dictation still there")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_said_comes_written_the_users_way_once_a_model_is_here() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    // The smallest English model of the catalog, so that its stand-in file is small.
    let tiny = catalog::all()
        .iter()
        .filter(|m| m.speaks("en"))
        .min_by_key(|m| m.size)
        .unwrap();
    engine.set_config(|c| {
        c.dictation.model = Some(tiny.id.clone());
        c.dictation.language = Some("en".into());
        c.dictation.words = vec!["Kubernetes: kubernetis".into()];
    });
    let sound = || Box::new(mic::Recorded(vec![0.2; 16_000]));
    let (d, _rx) = Dictation::new(&engine, seams(sound(), "um deploy kubernetis now"));
    // No model here: nothing listens, the model to fetch is said.
    assert_eq!(d.start(), Start::NeedsModel(tiny));
    assert!(!d.is_listening());
    let file = store::file(&Paths::in_dir(dir.path()).data, tiny);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::File::create(&file)
        .unwrap()
        .set_len(tiny.size)
        .unwrap();
    // What a killed fetch left is taken away when a dictation is made.
    let part = file.with_extension("gguf.4242.part");
    std::fs::write(&part, b"half").unwrap();
    // Left an hour ago: no fetch's any more (a part written to lately may be one under way).
    let fresh = file.with_extension("other.gguf.part");
    std::fs::write(&fresh, b"half").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&part)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
    // A dictation made now finds it, read off its caller's thread.
    let (d, mut rx) = Dictation::new(&engine, seams(sound(), "um deploy kubernetis now"));
    let here = Heard::Model {
        id: tiny.id.clone(),
        state: ModelState::Here,
    };
    assert_eq!(next(&mut rx).await, here);
    assert!(!part.exists());
    assert!(fresh.exists());
    assert_eq!(d.state(tiny), ModelState::Here);
    // None chosen: the model here that speaks the language is used, not one to fetch.
    engine.set_config(|c| c.dictation.model = None);
    assert_eq!(d.model(), Some((tiny, true)));
    assert_eq!(d.start(), Start::Listening(1));
    assert!(d.is_listening());
    // Started again while it listens: the same dictation.
    assert_eq!(d.start(), Start::Listening(1));
    // Finished at once, while the microphone may still open: written all the same.
    d.finish(Vec::new());
    assert_eq!(next(&mut rx).await, Heard::Listening(1));
    assert_eq!(next(&mut rx).await, Heard::Writing(1));
    assert_eq!(
        next(&mut rx).await,
        Heard::Text(1, "deploy Kubernetes now".into())
    );
    assert!(!d.is_listening());
    // While it listens, how loud the sound is; cancelled, nothing is written, and it is quiet.
    assert_eq!(d.start(), Start::Listening(2));
    assert_eq!(next(&mut rx).await, Heard::Listening(2));
    assert!((d.level() - 0.2).abs() < 1e-4, "{}", d.level());
    d.cancel();
    assert!(!d.is_listening());
    assert_eq!(d.level(), 0.0);
    // Silence: nothing is said, and the model is not asked (it may write words nobody said).
    let (d, mut rx) = Dictation::new(
        &engine,
        seams(
            Box::new(mic::Recorded(vec![0.0; 16_000])),
            "Thanks for watching",
        ),
    );
    assert_eq!(next(&mut rx).await, here);
    assert_eq!(d.start(), Start::Listening(1));
    d.finish(Vec::new());
    assert_eq!(next(&mut rx).await, Heard::Listening(1));
    assert_eq!(next(&mut rx).await, Heard::Writing(1));
    assert_eq!(next(&mut rx).await, Heard::Text(1, String::new()));
    // No microphone: said, nothing listens.
    let (d, mut rx) = Dictation::new(&engine, seams(Box::new(NoMic), ""));
    assert_eq!(next(&mut rx).await, here);
    assert_eq!(d.start(), Start::Listening(1));
    assert_eq!(next(&mut rx).await, Heard::Failed(1, Failure::NoMicrophone));
    assert!(!d.is_listening());
    engine.shutdown();
}

/// A microphone whose opens wait for the test, each its own turn, and say when they began.
struct Gated {
    began: std::sync::mpsc::Sender<usize>,
    gates: Mutex<Vec<std::sync::mpsc::Receiver<()>>>,
    opens: std::sync::atomic::AtomicUsize,
}

impl mic::Mic for Gated {
    fn open(&self) -> Result<Box<dyn mic::Listening>, mic::MicError> {
        let k = self.opens.fetch_add(1, Ordering::SeqCst);
        let gate = self.gates.lock().remove(0);
        self.began.send(k).unwrap();
        gate.recv().unwrap();
        mic::Recorded(vec![0.2; 1_600]).open()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dictation_cancelled_while_its_microphone_opens_leaves_the_next_one_alone() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    engine.set_config(|c| c.dictation.model = Some(catalog::all()[0].id.clone()));
    let (began, opened) = std::sync::mpsc::channel();
    let gates: Vec<_> = (0..4).map(|_| std::sync::mpsc::channel()).collect();
    let (opens, waits): (Vec<_>, Vec<_>) = gates.into_iter().unzip();
    let gated = Gated {
        began,
        gates: Mutex::new(waits),
        opens: Default::default(),
    };
    let mut seams = seams(Box::new(gated), "les mots");
    seams.chosen_here = true;
    let (d, mut rx) = Dictation::new(&engine, seams);
    assert_eq!(d.start(), Start::Listening(1));
    assert_eq!(opened.recv_timeout(Duration::from_secs(20)).unwrap(), 0);
    d.cancel();
    assert_eq!(d.start(), Start::Listening(2));
    assert_eq!(opened.recv_timeout(Duration::from_secs(20)).unwrap(), 1);
    // The first open ends after the second dictation began: it leaves it listening.
    opens[0].send(()).unwrap();
    opens[1].send(()).unwrap();
    assert_eq!(next(&mut rx).await, Heard::Listening(2));
    d.finish(Vec::new());
    assert_eq!(next(&mut rx).await, Heard::Writing(2));
    assert_eq!(next(&mut rx).await, Heard::Text(2, "les mots".into()));
    // Finished while its microphone still opens, then another begins at once: a new dictation,
    // and the first is written once its microphone has opened.
    assert_eq!(d.start(), Start::Listening(3));
    assert_eq!(opened.recv_timeout(Duration::from_secs(20)).unwrap(), 2);
    d.finish(Vec::new());
    assert_eq!(d.start(), Start::Listening(4));
    assert_eq!(opened.recv_timeout(Duration::from_secs(20)).unwrap(), 3);
    opens[2].send(()).unwrap();
    assert_eq!(next(&mut rx).await, Heard::Listening(3));
    assert_eq!(next(&mut rx).await, Heard::Writing(3));
    assert_eq!(next(&mut rx).await, Heard::Text(3, "les mots".into()));
    opens[3].send(()).unwrap();
    assert_eq!(next(&mut rx).await, Heard::Listening(4));
    assert!(d.is_listening());
    engine.shutdown();
}
