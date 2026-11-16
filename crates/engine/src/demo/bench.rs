//! A real, explicitly supplied disposable window for visual checks of the private desktop.

use crate::Engine;

pub(super) fn bench(engine: &Engine) {
    let meta = engine.create();
    // Owned demo title: held by the conversation independently of this startup callback.
    engine.rename(&meta.id, crate::bench::said::title().to_owned());
    let Some(program) = std::env::var_os("A1PA_BENCH_FIXTURE") else {
        return;
    };
    // A demo never launches an unrequested fixture, an agent account or a program on the input
    // desktop. The supplied executable must itself be a disposable fixture, with its own data.
    if !alpaa_connectors::bench::configured() {
        return;
    }
    let result = alpaa_connectors::bench::prepare(std::path::Path::new(&program), &meta.id)
        .and_then(|command| {
            command
                .into_std()
                .arg("worker")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
        });
    match result {
        Ok(child) => {
            alpaa_connectors::guard_process_for(&child, Some(&meta.id));
            // The app's guard owns the live process handle and ends it when this demo exits.
        }
        Err(error) => tracing::warn!("the bench fixture did not start: {error}"),
    }
}
