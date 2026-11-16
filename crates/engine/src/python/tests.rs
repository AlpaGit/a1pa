use std::sync::Arc;

use alpaa_core::{Kind, Mode};
use alpaa_memory::NewMsg;

use super::*;
use crate::config::Paths;
use crate::{Engine, Options};

#[test]
fn python_words_have_both_languages_and_matching_placeholders() {
    fn holes(text: &str) -> Vec<&str> {
        text.split('{')
            .skip(1)
            .filter_map(|s| s.split_once('}').map(|(h, _)| h))
            .collect()
    }
    for (name, fr, en) in said::ALL {
        assert!(!fr.is_empty() && !en.is_empty(), "{name}");
        assert_eq!(holes(fr), holes(en), "{name}");
    }
}

#[tokio::test]
async fn switching_preserves_the_original_journal_and_forks_a_fresh_runtime() {
    crate::tests_without_disk_flush();
    let dir = tempfile::tempdir().unwrap();
    let (engine, _events) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    engine.tests_without_search_index();
    engine.set_smart_compact(false);
    let original = engine.create().id;
    let chat = engine.inner.chat(&original).await.unwrap();
    let empty = engine.continue_with_python(&original, true).unwrap();
    assert_eq!(empty.id, original, "an empty chat needs no branch");
    assert_eq!(engine.inner.mode_of(&original), Mode::Full);
    assert!(
        engine.inner.compacts(&original),
        "Python memory ignores a global native-mode default"
    );
    chat.logged(|m| {
        m.push(vec![NewMsg::new(
            Kind::User,
            "Remember exactly this decision.",
        )])
    })
    .unwrap();
    let before = chat.mem.message(0).unwrap();
    engine.inner.convs.lock().update(&original, |m| {
        m.review = Some(false);
        m.profile = Some(("agent".into(), "spec".into()));
        m.wakes.push(crate::wake::Wake {
            name: "later".into(),
            every: crate::wake::Every::Minutes(60),
            text: "Continue this work".into(),
            left: Some(2),
            until: None,
            next: i64::MAX,
            waiting: true,
            late: false,
        });
    });
    let usual = engine.continue_with_python(&original, false).unwrap();
    assert_ne!(usual.id, original);
    assert_eq!(usual.prompt, conversations::PROMPT);
    assert_eq!(
        usual.parent.as_ref().map(|p| (p.id.as_str(), p.at)),
        Some((original.as_str(), 1))
    );
    assert_eq!(usual.review, Some(false));
    assert_eq!(usual.profile, Some(("agent".into(), "spec".into())));
    assert_eq!(usual.wakes.len(), 1);
    assert_eq!(usual.wakes[0].name, "later");
    assert!(!usual.wakes[0].waiting);
    assert!(
        engine
            .inner
            .convs
            .lock()
            .get(&original)
            .unwrap()
            .wakes
            .is_empty()
    );
    assert!(engine.inner.python_only(&original));
    let fork = engine.inner.chat(&usual.id).await.unwrap();
    assert_eq!(fork.mem.message(0).unwrap(), before);
    assert_eq!(
        chat.mem.message(0).unwrap(),
        before,
        "the original remains exact"
    );
    let again = engine.continue_with_python(&usual.id, true).unwrap();
    assert_ne!(again.id, usual.id);
    assert!(engine.inner.python_only(&again.id));
    assert_eq!(again.wakes.len(), 1);
    assert!(
        engine
            .inner
            .convs
            .lock()
            .get(&usual.id)
            .unwrap()
            .wakes
            .is_empty()
    );
    assert!(
        engine.inner.python.slots.lock().is_empty(),
        "switching never launches or copies a kernel"
    );
    let slot = Arc::new(Slot {
        halt: tokio_util::sync::CancellationToken::new(),
        kernel: tokio::sync::Mutex::new(None),
    });
    engine
        .inner
        .python
        .slots
        .lock()
        .insert(again.id.clone(), Arc::clone(&slot));
    let held = slot.kernel.lock().await;
    let code = json!({"code":"raise RuntimeError('this cell must never begin')"});
    let pending = engine.inner.python_call(&again.id, &code);
    tokio::pin!(pending);
    assert!(futures::poll!(pending.as_mut()).is_pending());
    engine.stop(&again.id);
    assert!(
        slot.halt.is_cancelled(),
        "Stop invalidates even a launch still holding its slot"
    );
    assert!(pending.await.text.contains("user stopped"));
    assert!(held.is_none(), "no interpreter was launched after Stop");
    drop(held);
    engine.shutdown();
}

#[tokio::test]
async fn python_memory_helpers_open_the_original_words() {
    crate::tests_without_disk_flush();
    let dir = tempfile::tempdir().unwrap();
    let (engine, _events) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    engine.tests_without_search_index();
    let id = engine.create().id;
    let chat = engine.inner.chat(&id).await.unwrap();
    chat.logged(|m| {
        m.push(vec![NewMsg::new(
            Kind::User,
            "The exact old password was never a summary.",
        )])
    })
    .unwrap();
    let said = bridge::call(&engine.inner, &id, "zoom", &json!({"id":0})).await;
    assert!(
        said.text
            .contains("The exact old password was never a summary.")
    );
    let when = bridge::call(&engine.inner, &id, "date", &json!({"id":0})).await;
    assert_eq!(when.text, chat.mem.date(0));
    assert_eq!(specs().len(), 1);
    assert_eq!(specs()[0].name, "python");
    engine.shutdown();
}

/// A real local interpreter, no provider or account. Kept out of the fast deterministic suite
/// because it measures process startup and forced interruption on the developer's machine.
#[tokio::test]
#[ignore = "a local runtime measure, run by hand"]
async fn python_kernel_lifecycle_measure() {
    crate::tests_without_disk_flush();
    let started = std::time::Instant::now();
    let dir = tempfile::tempdir().unwrap();
    let (engine, _events) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    engine.tests_without_search_index();
    let a = engine.create().id;
    std::fs::write(
        dir.path().join("socket.py"),
        "raise RuntimeError('project module must never replace the kernel protocol')\n",
    )
    .unwrap();
    let b = engine.create_in(vec![dir.path().to_path_buf()]).id;
    for id in [&a, &b] {
        engine.inner.chat(id).await.unwrap();
        engine.continue_with_python(id, true).unwrap();
    }
    let first = engine
        .inner
        .python_call(&a, &json!({"code":"answer = 42\nanswer"}))
        .await;
    assert!(
        first.text.contains("Fresh Python kernel") && first.text.contains("42"),
        "{}",
        first.text
    );
    let next = engine
        .inner
        .python_call(&a, &json!({"code":"answer + 1"}))
        .await;
    assert_eq!(next.text.trim(), "43");
    let isolated = engine
        .inner
        .python_call(&b, &json!({"code":"'answer' in globals()"}))
        .await;
    assert!(isolated.text.ends_with("False\n"), "{}", isolated.text);
    let processes = tokio::task::spawn_blocking(alpaa_connectors::machine::processes)
        .await
        .unwrap();
    assert!(
        processes
            .iter()
            .any(|(owner, ps)| owner == &a && !ps.is_empty()),
        "the kernel is attributed to its conversation"
    );
    engine.stop(&a);
    let stopped_idle = engine
        .inner
        .python_call(&a, &json!({"code":"'answer' in globals()"}))
        .await;
    assert!(
        stopped_idle.text.contains("Fresh Python kernel") && stopped_idle.text.ends_with("False\n"),
        "Stop between cells also resets the namespace: {}",
        stopped_idle.text
    );
    let job = engine.inner.python_call(&a, &json!({"code":"import sys\njob = background([sys.executable, '-c', 'import time; print(123, flush=True); time.sleep(3600)'])\njob"})).await;
    let job = job.text.trim().trim_matches('\'');
    let owner = Arc::clone(engine.inner.python.slots.lock().get(&a).unwrap());
    let kernel = Arc::clone(owner.kernel.lock().await.as_ref().unwrap());
    let stop_code = json!({"code":"stop_job(job)"});
    let stopping = engine.inner.python_call(&a, &stop_code);
    let reading = async {
        use alpaa_core::JobControl;
        for _ in 0..20 {
            let _ = kernel.output(job).await;
        }
    };
    let (stopped, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(stopping, reading)
    })
    .await
    .expect("job output remains responsive during a stop RPC");
    assert!(
        stopped.text.contains("Stop sent") || stopped.text.contains("already ended"),
        "{}",
        stopped.text
    );
    let corrupt = engine
        .inner
        .python_call(
            &a,
            &json!({"code":"import os\nos.write(1,b'{bad protocol}\\n')\n'control is intact'"}),
        )
        .await;
    assert!(
        corrupt.text.contains("control is intact"),
        "{}",
        corrupt.text
    );
    let huge = engine
        .inner
        .python_call(&a, &json!({"code":"print('x' * 1000000)"}))
        .await;
    assert!(huge.text.len() < 32000 && huge.text.contains("output clipped"));
    let path = dir.path().join("effect.txt");
    let quoted = serde_json::to_string(&path.to_string_lossy()).unwrap();
    let write = format!(
        "answer = 42\nfrom pathlib import Path\np = Path({quoted})\np.write_text(str(int(p.read_text()) + 1) if p.exists() else '1')\nwhile True: pass"
    );
    let stop_at = std::time::Instant::now();
    let interrupted = tokio::time::timeout(
        std::time::Duration::from_millis(100),
        engine.inner.python_call(&a, &json!({"code":write})),
    )
    .await;
    assert!(interrupted.is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "1");
    let restarted = engine
        .inner
        .python_call(&a, &json!({"code":"'answer' in globals()"}))
        .await;
    assert!(restarted.text.contains("Fresh Python kernel") && restarted.text.ends_with("False\n"));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "1",
        "effects are never replayed"
    );
    println!(
        "Python lifecycle: two isolated kernels, namespace persistence, raw descriptor/protocol separation, 1MB output clipped, forced Stop and no replay; stop plus fresh call {:?}, all {:?}",
        stop_at.elapsed(),
        started.elapsed()
    );
    engine.shutdown();
}
