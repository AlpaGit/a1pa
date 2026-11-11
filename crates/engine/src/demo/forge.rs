//! A pull request's title and description, as the quick model writes them for the git panel
//! (`forge::write`), for the screenshots: the first commit's subject for the title, then each
//! commit as a line, streamed a word at a time.

use alpaa_core::{Ask, End, Event, Usage};
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

use super::pause;

pub(super) async fn demo_pr(
    ask: &Ask,
    events: &UnboundedSender<Event>,
    pace: std::time::Duration,
    stop: &CancellationToken,
) -> End {
    let request = ask.blocks.last().map(|b| b.text.as_str()).unwrap_or("");
    let commits = request
        .split("<commits>\n")
        .nth(1)
        .and_then(|rest| rest.split("</commits>").next())
        .unwrap_or("");
    // Each commit's subject, oldest first (the request separates them by `---`); collected, the
    // title is the first and the body lists them all.
    let subjects: Vec<&str> = commits
        .split("\n---\n")
        .filter_map(|c| c.lines().find(|l| !l.trim().is_empty()))
        .map(str::trim)
        .collect();
    let title = subjects.first().copied().unwrap_or("Update the project");
    // Allocated: the message streamed, once per demo pull request.
    let mut message = format!("<message>\n{title}\n\n");
    for s in &subjects {
        message.push_str("- ");
        message.push_str(s);
        message.push('\n');
    }
    message.push_str("\nChecked with the tests of the branch.\n</message>");
    // Allocated: what was streamed, the call's answer.
    let mut written = String::new();
    for piece in message.split_inclusive(' ') {
        tokio::select! {
            _ = pause(pace * 8) => {}
            _ = stop.cancelled() => return End::failed(alpaa_core::Stop::Lost, "Stopped."),
        }
        written.push_str(piece);
        // Owned: each piece goes out as its own event.
        let _ = events.send(Event::Text(piece.to_string()));
    }
    let _ = events.send(Event::Usage(Usage {
        input: request.len() as u64 / 4,
        output: written.len() as u64 / 4,
        ..Default::default()
    }));
    End::ok(written)
}
