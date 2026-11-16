//! phone-demo: an engine on a folder of its own with demo conversations (the demo connector
//! answers), hosting it, its local route on loopback and the pairing open. It prints the address
//! the pairing QR code opens, for a browser on this machine (docs/MOBILE.md §7.1, end to end),
//! and a new one each time a phone used the last. Stops with Ctrl+C.
//!
//! Usage:
//!   phone-demo [folder] [scenario] [--relay [wss://address]] [--light]
//!
//! The folder defaults to a new temporary one; the scenario to `chat` (`alpaa_engine::demo`).
//! `--relay` turns the relay on (`wss://relay.noalpa.com` unless an address follows): the code
//! then opens the web app on the relay's host when it serves this build's (docs/MOBILE.md §2.1).
//! `--light`: the light theme (the phone follows the PC's).

use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Pick, Usage};
use alpaa_engine::config::Paths;
use alpaa_engine::host::{self, Claim, Who};
use alpaa_engine::{Engine, EngineEvent, Options, demo};

fn main() {
    // The disposable bench scenario uses the same inherited desktop launcher as the app.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == alpaa_engine::bench::ARG)
    {
        std::process::exit(alpaa_engine::bench::launch());
    }
    alpaa_engine::bench::serve();
    // The flag and its address taken out; what is left is positional.
    let mut all: Vec<String> = std::env::args().skip(1).collect();
    let relay = all.iter().position(|a| a == "--relay").map(|at| {
        all.remove(at);
        match all.get(at) {
            Some(a) if a.starts_with("ws") => Some(all.remove(at)),
            _ => None,
        }
    });
    let light = all
        .iter()
        .position(|a| a == "--light")
        .map(|at| all.remove(at))
        .is_some();
    let mut args = all.into_iter();
    let folder = args
        .next()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::env::temp_dir().join(format!("a1pa-phone-demo-{}", std::process::id()))
        });
    let scenario = args.next().unwrap_or_else(|| "chat".to_string());
    let paths = Paths::in_dir(&folder);
    let Claim::Host(seat) = host::claim(&paths.data, Who::Window) else {
        eprintln!("phone-demo: {} is in use by another a1pa", folder.display());
        std::process::exit(1);
    };
    let options = Options {
        paths,
        // A reply streams at a pace a screenshot can catch.
        factory: demo::factory(Duration::from_millis(40), None),
        pricer: Arc::new(|_: &Pick, _: &Usage| 0),
        features: Default::default(),
    };
    let (engine, mut events) = match Engine::start(options) {
        Ok(started) => started,
        Err(e) => {
            eprintln!("phone-demo: the engine did not start: {e}");
            std::process::exit(1);
        }
    };
    demo::seed(&engine, &scenario);
    engine.set_config(|c| {
        c.phone.listen = Some("127.0.0.1".into());
        if light {
            c.theme = alpaa_engine::config::ThemeChoice::Light;
        }
        if let Some(address) = relay {
            c.phone.relay = true;
            c.phone.relay_address = address;
        }
    });
    let engine = Arc::new(engine);
    let _serving = seat.serve(Arc::clone(&engine), Who::Window, |_| {});
    engine.open_pairing();
    println!("phone-demo: data in {}", folder.display());
    let mut shown = None;
    while let Some(event) = events.blocking_recv() {
        let EngineEvent::Phones(view) = event else {
            continue;
        };
        if view.paired_now.is_some() {
            println!("phone-demo: a phone paired");
            // A new code for the next browser profile.
            engine.open_pairing();
            continue;
        }
        if let Some(url) = view.pairing
            && shown.as_ref() != Some(&url)
        {
            println!("{url}");
            let _ = std::io::stdout().flush();
            shown = Some(url);
        }
    }
}
