//! A call that waits for its answer, asked again after a lost link: as it was to the same host
//! run (it runs a call once by its number, and one lost on the way runs then), as sent again to
//! another (`wire::Call::again`).

use std::io::BufReader;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use super::super::seat::{Claim, Who, claim};
use super::super::wire::{self, Answer, Knock, Out};
use super::{LinkState, WAIT, data, front};
use crate::EngineEvent;

#[test]
fn a_call_goes_again_as_it_was_to_the_same_host_and_as_sent_again_to_another() {
    let dir = tempfile::tempdir().unwrap();
    let Claim::Host(mut seat) = claim(&data(dir.path()), Who::Terminal) else {
        panic!("the fake host must hold the folder");
    };
    let listener = seat.listener.take().expect("a port");
    // The runs the host says it is, one per link: the same twice, then another.
    let runs = Arc::new(Mutex::new(vec![6u64, 5, 5]));
    let (tx, calls) = mpsc::channel::<serde_json::Value>();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let Some(run) = runs.lock().unwrap().pop() else {
                return;
            };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let _: Option<Knock> = wire::recv(&mut reader, wire::KNOCK_MAX).ok().flatten();
            let welcome = Answer::Welcome {
                config: Box::default(),
                engine: run,
            };
            let _ = wire::send(&mut stream, &welcome);
            let _ = wire::send(&mut stream, &Out::List(Vec::new()));
            let _ = wire::send(
                &mut stream,
                &Out::Event(EngineEvent::Connectors(Vec::new())),
            );
            // The call read, never answered: the link drops on the way back.
            if let Ok(Some(line)) = wire::read_line(&mut reader, wire::LINE_MAX)
                && let Ok(v) = serde_json::from_slice(&line)
            {
                let _ = tx.send(v);
            }
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    });
    let (t, tev) = front(dir.path(), 0);
    tev.link(LinkState::Connected);
    t.send_queued("c".into(), 3);
    let first = calls.recv_timeout(WAIT).expect("the call");
    let same = calls
        .recv_timeout(WAIT)
        .expect("asked again of the same run");
    let other = calls
        .recv_timeout(WAIT)
        .expect("asked again of another run");
    assert_eq!(first["n"], same["n"]);
    assert!(first.get("again").is_none());
    assert!(
        same.get("again").is_none(),
        "the same run: as it was, {same}"
    );
    assert!(
        other["again"].is_i64(),
        "another run: as sent again, {other}"
    );
    t.quit();
    drop(seat);
}
