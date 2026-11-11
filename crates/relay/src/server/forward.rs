//! The three kinds of socket: the PC's control socket, a phone, and the PC's data socket of one
//! phone. Binary frames pass between a phone and its PC data socket untouched; the relay's own
//! words are text; every end is passed on to the other side so that both reconnect cleanly.

use tokio::time::{Instant, sleep_until};
use tokio_tungstenite::tungstenite::Message;

use super::State;
use super::socket::{self, Ended, Outbox, SendError, Ws};
use crate::wire::{SessionId, close};

/// Which way a frame goes (seen by the tests' tap).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dir {
    PhoneToPc,
    PcToPhone,
}

/// Queues a frame towards `to`, waiting for room up to the send timeout.
async fn forward(state: &State, to: &Outbox, message: Message, _dir: Dir) -> Result<(), SendError> {
    #[cfg(test)]
    if let (Some(tap), Message::Binary(bytes)) = (&state.config.tap, &message) {
        match (tap.0)(_dir, bytes) {
            super::tests_tap::Act::Pass => {}
            super::tests_tap::Act::Duplicate => {
                to.send(message.clone(), state.config.send_timeout).await?;
            }
            super::tests_tap::Act::Drop => return Ok(()),
        }
    }
    to.send(message, state.config.send_timeout).await
}

enum Step {
    Go,
    Stop,
}

/// What a phone sent before its PC joined: only the hello is expected, so a few frames and a
/// couple of KiB at most, each frame counted with its overhead.
#[derive(Default)]
struct Pending {
    frames: Vec<Message>,
    cost: usize,
}

impl Pending {
    fn push(&mut self, state: &State, message: Message) -> bool {
        self.cost += socket::cost(message.len());
        self.frames.push(message);
        self.frames.len() <= state.config.pending_frames && self.cost <= state.config.pending_bytes
    }
}

pub(crate) async fn phone(state: &State, ws: Ws, session: SessionId) {
    let cfg = &state.config;
    let (out, mut rx) = socket::start(ws, state);
    let mut ended = None;
    let max = cfg.max_phones_per_session;
    let Some(entry) = state.hub.add_phone(&session, out.clone(), max) else {
        out.close(close::SESSION_FULL, "too many phones on this session");
        socket::linger(&mut rx, ended).await;
        return;
    };
    tracing::debug!(?session, conn = %entry.conn, "phone joined");
    let conn = entry.conn;
    let mut attached = entry.attached;
    let mut pc: Option<Outbox> = None;
    let mut pending = Pending::default();
    let mut heard = false;
    let mut idle_until = Instant::now() + cfg.idle_timeout;
    let mut stuck_check = Instant::now() + cfg.attach_timeout;
    let wait_until = Instant::now() + cfg.wait_timeout;
    loop {
        let step = tokio::select! {
            _ = state.shutdown.cancelled() => {
                out.close(close::GOING_AWAY, "relay restarting");
                Step::Stop
            }
            _ = out.closing().cancelled() => Step::Stop,
            got = &mut attached, if pc.is_none() => match got {
                Ok(joined) => {
                    let mut step = Step::Go;
                    for message in pending.frames.drain(..) {
                        if forward(state, &joined, message, Dir::PhoneToPc).await.is_err() {
                            step = Step::Stop;
                            break;
                        }
                    }
                    pc = Some(joined);
                    step
                }
                // The slot went away before the PC joined (evicted, or the relay is stopping).
                Err(_) => Step::Stop,
            },
            _ = sleep_until(stuck_check), if pc.is_none() => {
                state.hub.reset_if_stuck(&session, &conn, cfg.attach_timeout);
                stuck_check = Instant::now() + cfg.attach_timeout;
                Step::Go
            }
            _ = sleep_until(wait_until), if pc.is_none() => {
                out.close(close::WAIT_TIMEOUT, "the PC did not come back");
                Step::Stop
            }
            frame = socket::next(&mut rx, idle_until) => {
                idle_until = Instant::now() + cfg.idle_timeout;
                match frame {
                    Ok(Message::Binary(bytes)) => {
                        if !heard {
                            heard = true;
                            state.hub.heard(&session, &conn);
                        }
                        match &pc {
                            Some(to) => {
                                let sent = forward(state, to, Message::Binary(bytes), Dir::PhoneToPc);
                                match sent.await {
                                    Ok(()) => Step::Go,
                                    Err(e) => {
                                        if e == SendError::Slow {
                                            to.close(close::TRY_LATER, "too slow");
                                        }
                                        out.close(close::PC_GONE, "the PC's side ended");
                                        Step::Stop
                                    }
                                }
                            }
                            None if pending.push(state, Message::Binary(bytes)) => Step::Go,
                            None => {
                                out.close(close::POLICY, "too much before the PC joined");
                                Step::Stop
                            }
                        }
                    }
                    Ok(Message::Text(_)) => {
                        out.close(close::UNSUPPORTED, "binary frames only");
                        Step::Stop
                    }
                    Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_)) => Step::Go,
                    Ok(Message::Close(_)) => Step::Stop,
                    Err(e) => {
                        e.tell(&out);
                        ended = Some(e);
                        Step::Stop
                    }
                }
            }
        };
        if let Step::Stop = step {
            break;
        }
    }
    let joined = state.hub.remove_phone(&session, &conn, out.id()).or(pc);
    if let Some(to) = joined {
        to.close(close::PHONE_GONE, "the phone left");
    }
    tracing::debug!(?session, %conn, "phone left");
    out.close(close::NORMAL, "");
    socket::linger(&mut rx, ended).await;
}

pub(crate) async fn pc_data(state: &State, ws: Ws, session: SessionId, conn: String) {
    let cfg = &state.config;
    let (out, mut rx) = socket::start(ws, state);
    let mut ended: Option<Ended> = None;
    let phone = match state.hub.attach(&session, &conn, out.clone()) {
        Ok(phone) => phone,
        Err(_) => {
            out.close(close::PHONE_GONE, "the phone left");
            socket::linger(&mut rx, ended).await;
            return;
        }
    };
    // What the phone hears when this side ends: the PC's own code when it set one for the
    // phone (4100 to 4199), else "the PC's side ended".
    let mut pass_on = (close::PC_GONE, String::from("the PC's side ended"));
    let mut idle_until = Instant::now() + cfg.idle_timeout;
    loop {
        let step = tokio::select! {
            _ = state.shutdown.cancelled() => {
                out.close(close::GOING_AWAY, "relay restarting");
                pass_on = (close::GOING_AWAY, "relay restarting".into());
                Step::Stop
            }
            _ = out.closing().cancelled() => Step::Stop,
            frame = socket::next(&mut rx, idle_until) => {
                idle_until = Instant::now() + cfg.idle_timeout;
                match frame {
                    Ok(Message::Binary(bytes)) => {
                        let sent = forward(state, &phone, Message::Binary(bytes), Dir::PcToPhone);
                        match sent.await {
                            Ok(()) => Step::Go,
                            Err(e) => {
                                if e == SendError::Slow {
                                    phone.close(close::TRY_LATER, "too slow");
                                }
                                out.close(close::PHONE_GONE, "the phone's side ended");
                                Step::Stop
                            }
                        }
                    }
                    Ok(Message::Text(_)) => {
                        out.close(close::UNSUPPORTED, "binary frames only");
                        Step::Stop
                    }
                    Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_)) => Step::Go,
                    Ok(Message::Close(frame)) => {
                        if let Some(f) = frame {
                            let code = u16::from(f.code);
                            if close::PEER_RANGE.contains(&code) {
                                pass_on = (code, f.reason.to_string());
                            }
                        }
                        Step::Stop
                    }
                    Err(e) => {
                        e.tell(&out);
                        ended = Some(e);
                        Step::Stop
                    }
                }
            }
        };
        if let Step::Stop = step {
            break;
        }
    }
    state.hub.detach_pc(&session, &conn, out.id());
    phone.close(pass_on.0, pass_on.1);
    out.close(close::NORMAL, "");
    socket::linger(&mut rx, ended).await;
}

pub(crate) async fn pc_control(state: &State, ws: Ws, session: SessionId) {
    let cfg = &state.config;
    let (out, mut rx) = socket::start(ws, state);
    let mut ended = None;
    state.hub.set_control(&session, out.clone());
    tracing::debug!(?session, "PC online");
    let mut idle_until = Instant::now() + cfg.idle_timeout;
    loop {
        let step = tokio::select! {
            _ = state.shutdown.cancelled() => {
                out.close(close::GOING_AWAY, "relay restarting");
                Step::Stop
            }
            _ = out.closing().cancelled() => Step::Stop,
            frame = socket::next(&mut rx, idle_until) => {
                idle_until = Instant::now() + cfg.idle_timeout;
                match frame {
                    Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_)) => Step::Go,
                    Ok(Message::Binary(_) | Message::Text(_)) => {
                        out.close(close::POLICY, "the control socket only listens");
                        Step::Stop
                    }
                    Ok(Message::Close(_)) => Step::Stop,
                    Err(e) => {
                        e.tell(&out);
                        ended = Some(e);
                        Step::Stop
                    }
                }
            }
        };
        if let Step::Stop = step {
            break;
        }
    }
    state.hub.remove_control(&session, out.id());
    tracing::debug!(?session, "PC offline");
    out.close(close::NORMAL, "");
    socket::linger(&mut rx, ended).await;
}
