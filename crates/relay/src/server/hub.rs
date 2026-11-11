//! Who is connected to which session: one control socket of the PC, and the phones, each with
//! the PC data socket it is joined to once the PC opened it. Topology only, never a frame.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use tokio::sync::oneshot;

use super::Lock;
use super::socket::Outbox;
use crate::wire::{Notice, SessionId, close};

#[derive(Default)]
pub(crate) struct Hub {
    sessions: Lock<HashMap<SessionId, Session>>,
}

#[derive(Default)]
struct Session {
    control: Option<Outbox>,
    phones: HashMap<String, Slot>,
}

impl Session {
    fn is_empty(&self) -> bool {
        self.control.is_none() && self.phones.is_empty()
    }
}

struct Slot {
    phone: Outbox,
    /// Hands the PC's data socket to the phone's reader when it arrives.
    attach: Option<oneshot::Sender<Outbox>>,
    pc: Option<Outbox>,
    /// When the current control socket was told about this phone.
    notified: Option<Instant>,
    /// When it came, and whether it said anything yet (a real phone says hello at once).
    since: Instant,
    heard: bool,
}

impl Slot {
    /// Ends this phone's place: its socket, and its PC side or the control's notice.
    fn evict(self, conn: &str, control: Option<&Outbox>) {
        self.phone
            .close(close::SESSION_FULL, "too many phones on this session");
        match (&self.pc, control) {
            (Some(pc), _) => pc.close(close::PHONE_GONE, "the phone left"),
            (None, Some(control)) => control.notice(&Notice::Gone {
                conn: conn.to_string(),
            }),
            (None, None) => {}
        }
    }
}

/// A phone just registered.
pub(crate) struct PhoneEntry {
    pub conn: String,
    pub attached: oneshot::Receiver<Outbox>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AttachError {
    /// No such phone (it left, or never was).
    Missing,
    /// That phone already has its PC socket.
    Taken,
}

impl Hub {
    /// Registers a phone. A full session makes room by dropping its oldest phone that never
    /// said anything (someone holding places without a hello); `None` if every phone talks.
    pub fn add_phone(&self, session: &SessionId, phone: Outbox, max: usize) -> Option<PhoneEntry> {
        let mut sessions = self.sessions.lock();
        let s = sessions.entry(session.clone()).or_default();
        if s.phones.len() >= max {
            let silent = s
                .phones
                .iter()
                .filter(|(_, slot)| !slot.heard)
                .min_by_key(|(_, slot)| slot.since)
                .map(|(conn, _)| conn.clone());
            let Some(conn) = silent else {
                if s.is_empty() {
                    sessions.remove(session);
                }
                return None;
            };
            if let Some(slot) = s.phones.remove(&conn) {
                slot.evict(&conn, s.control.as_ref());
            }
        }
        let conn = loop {
            let id = new_conn_id();
            if !s.phones.contains_key(&id) {
                break id;
            }
        };
        let (tx, rx) = oneshot::channel();
        // Told here, under the lock, so that a PC arriving at the same moment cannot be
        // announced as away after the fact.
        match &s.control {
            Some(control) => control.notice(&Notice::Open { conn: conn.clone() }),
            None => phone.notice(&Notice::Wait),
        }
        s.phones.insert(
            conn.clone(),
            Slot {
                phone,
                attach: Some(tx),
                pc: None,
                notified: s.control.is_some().then(Instant::now),
                since: Instant::now(),
                heard: false,
            },
        );
        Some(PhoneEntry { conn, attached: rx })
    }

    /// The phone said something (its hello): it is no longer a candidate for eviction.
    pub fn heard(&self, session: &SessionId, conn: &str) {
        if let Some(slot) = self
            .sessions
            .lock()
            .get_mut(session)
            .and_then(|s| s.phones.get_mut(conn))
        {
            slot.heard = true;
        }
    }

    /// The phone's socket ended: returns its PC socket to close, or tells the control socket.
    pub fn remove_phone(&self, session: &SessionId, conn: &str, id: u64) -> Option<Outbox> {
        let mut sessions = self.sessions.lock();
        let s = sessions.get_mut(session)?;
        if s.phones.get(conn).is_none_or(|slot| slot.phone.id() != id) {
            return None;
        }
        let slot = s.phones.remove(conn)?;
        if slot.pc.is_none()
            && let Some(control) = &s.control
        {
            control.notice(&Notice::Gone {
                conn: conn.to_string(),
            });
        }
        if s.is_empty() {
            sessions.remove(session);
        }
        slot.pc
    }

    /// The PC's control socket arrived: it replaces any older one, and hears of every phone
    /// still waiting.
    pub fn set_control(&self, session: &SessionId, control: Outbox) {
        let mut sessions = self.sessions.lock();
        let s = sessions.entry(session.clone()).or_default();
        if let Some(old) = s.control.replace(control.clone()) {
            old.close(close::REPLACED, "replaced by a newer connection");
        }
        for (conn, slot) in &mut s.phones {
            if slot.pc.is_none() {
                control.notice(&Notice::Open { conn: conn.clone() });
                slot.notified = Some(Instant::now());
            }
        }
    }

    /// The control socket ended: waiting phones hear that the PC is away.
    pub fn remove_control(&self, session: &SessionId, id: u64) {
        let mut sessions = self.sessions.lock();
        let Some(s) = sessions.get_mut(session) else {
            return;
        };
        if s.control.as_ref().is_none_or(|c| c.id() != id) {
            return;
        }
        s.control = None;
        for slot in s.phones.values_mut() {
            slot.notified = None;
            if slot.pc.is_none() {
                slot.phone.notice(&Notice::Wait);
            }
        }
        if s.is_empty() {
            sessions.remove(session);
        }
    }

    /// A waiting phone got no PC socket `after` its control socket heard of it: that socket
    /// looks stuck (a half-open connection). Close it so that the PC reconnects and hears of
    /// the phone again.
    pub fn reset_if_stuck(&self, session: &SessionId, conn: &str, after: Duration) -> bool {
        let sessions = self.sessions.lock();
        let Some(s) = sessions.get(session) else {
            return false;
        };
        let stuck = s.phones.get(conn).is_some_and(|slot| {
            slot.pc.is_none() && slot.notified.is_some_and(|t| t.elapsed() >= after)
        });
        match (&s.control, stuck) {
            (Some(control), true) => {
                control.close(close::UNRESPONSIVE, "no answer to a waiting phone");
                true
            }
            _ => false,
        }
    }

    /// Whether a PC data socket for `conn` could join now (checked before the upgrade).
    pub fn can_attach(&self, session: &SessionId, conn: &str) -> Result<(), AttachError> {
        let sessions = self.sessions.lock();
        match sessions.get(session).and_then(|s| s.phones.get(conn)) {
            None => Err(AttachError::Missing),
            Some(slot) if slot.pc.is_some() => Err(AttachError::Taken),
            Some(_) => Ok(()),
        }
    }

    /// Joins the PC's data socket to its phone; returns the phone's outbox.
    pub fn attach(
        &self,
        session: &SessionId,
        conn: &str,
        pc: Outbox,
    ) -> Result<Outbox, AttachError> {
        let mut sessions = self.sessions.lock();
        let slot = sessions
            .get_mut(session)
            .and_then(|s| s.phones.get_mut(conn))
            .ok_or(AttachError::Missing)?;
        if slot.pc.is_some() {
            return Err(AttachError::Taken);
        }
        let tx = slot.attach.take().ok_or(AttachError::Taken)?;
        tx.send(pc.clone()).map_err(|_| AttachError::Missing)?;
        slot.pc = Some(pc);
        Ok(slot.phone.clone())
    }

    /// The PC's data socket ended: the phone is unjoined (it will be closed by the caller).
    pub fn detach_pc(&self, session: &SessionId, conn: &str, id: u64) {
        let mut sessions = self.sessions.lock();
        let Some(s) = sessions.get_mut(session) else {
            return;
        };
        if s.phones
            .get(conn)
            .is_some_and(|slot| slot.pc.as_ref().is_some_and(|pc| pc.id() == id))
        {
            s.phones.remove(conn);
        }
        if s.is_empty() {
            sessions.remove(session);
        }
    }

    pub fn sessions(&self) -> usize {
        self.sessions.lock().len()
    }
}

fn new_conn_id() -> String {
    // A connection id only has to be unique within its session (checked by the caller); the
    // owner proof, not the id, keeps strangers off the PC's side. So a counter will do if the
    // random source ever fails.
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let mut bytes = [0u8; 8];
    if getrandom::fill(&mut bytes).is_err() {
        bytes = COUNTER.fetch_add(1, Ordering::Relaxed).to_le_bytes();
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
