//! What keeps a1pa working once its window is closed (docs/DECISIONS.md, point 8 of the third
//! list of reprises): a turn at work or messages waiting in a queue, a turn waiting to ask again
//! on its own (a usage limit, an outage), a wake-up or a scheduled task that will run, a project's
//! service at work (`scripts`), a paired phone that reaches this PC. While any of these holds, closing the window leaves the engine
//! hosting in the background, shown by a sign the user sees and stops (the notification area's
//! icon: Open, Quit); with none of them, closing quits as it always did, and a window closed
//! earlier lets the process go once the last of them is over. What waits on the user alone (an
//! approval, a question, messages parked until a key or a sign-in is fixed) keeps nothing: it
//! would wait for ever, and the next start brings it back as it was (`waits`, `resume`).

use crate::{Engine, Inner};

/// What keeps a1pa working in the background, counted.
// Copy: six small numbers and a flag, compared and told as they are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Background {
    /// Conversations at work: a turn running, messages being logged or queued behind it, a
    /// goal's reviewer reading the turn, reports on their way to the conversation.
    pub working: usize,
    /// Conversations whose turn waits to ask again on its own (a usage limit, an outage).
    pub waiting: usize,
    /// Wake-ups that will run, in conversations not in the trash.
    pub wakes: usize,
    /// Scheduled tasks that will run.
    pub tasks: usize,
    /// Conversations whose coding agent runs work in the background (a command left running,
    /// `jobs`): it lives as long as a1pa does, or is told of only while it runs (`longrun`).
    pub jobs: usize,
    /// A project's services at work (`scripts`): a dev server lives as long as a1pa does.
    pub services: usize,
    /// A phone is paired with this PC: it reaches it only while a1pa runs.
    pub phones: bool,
    /// Conversations that wait for the user's answer (an approval, a CLI's question) while a
    /// command of the command line waits on them (`command_line::AWAITED`): it shows the request,
    /// and is answered through a1pa, which must still run.
    pub awaited: usize,
}

impl Background {
    /// Whether anything keeps a1pa working.
    pub fn any(&self) -> bool {
        self.working
            + self.waiting
            + self.wakes
            + self.tasks
            + self.jobs
            + self.services
            + self.awaited
            > 0
            || self.phones
    }

    /// What the sign says, in the interface's language: the work first, then what waits.
    /// Allocated: one line, drawn where it is made, made only when what it counts changed.
    pub fn line(&self) -> String {
        let mut what = String::new();
        let mut part = |one: &str, many: &str, n: usize| {
            if n == 0 {
                return;
            }
            if !what.is_empty() {
                what.push_str(", ");
            }
            match n {
                1 => what.push_str(one),
                n => what.push_str(&many.replace("{n}", &n.to_string())),
            }
        };
        part(
            said::bg_working_one(),
            said::bg_working_many(),
            self.working,
        );
        part(
            said::bg_waiting_one(),
            said::bg_waiting_many(),
            self.waiting,
        );
        part(said::bg_asks_one(), said::bg_asks_many(), self.awaited);
        part(said::bg_jobs_one(), said::bg_jobs_many(), self.jobs);
        part(
            said::bg_service_one(),
            said::bg_services_many(),
            self.services,
        );
        part(said::bg_task_one(), said::bg_tasks_many(), self.tasks);
        part(said::bg_wake_one(), said::bg_wakes_many(), self.wakes);
        if what.is_empty() {
            return match self.phones {
                true => said::bg_phone().to_string(),
                false => String::new(),
            };
        }
        let head = match self.working + self.services {
            0 => said::bg_waits(),
            _ => said::bg_works(),
        };
        head.replace("{what}", &what)
    }
}

/// What one conversation brings to `Background`, read under the list's lock.
struct Seen {
    id: String,
    queued: bool,
    asks: bool,
}

impl Inner {
    /// What keeps a1pa working now.
    pub(crate) fn background(&self) -> Background {
        let mut b = Background::default();
        // Read under the list's lock, without copying a meta: each conversation's state is looked
        // at once it is let go (the turns take their locks in another order).
        // Allocated: a few ids, those that may count.
        let seen: Vec<Seen> = {
            let convs = self.convs.lock();
            convs
                .iter()
                .filter(|m| m.trashed.is_none())
                .map(|m| {
                    // A paused wake-up wakes nothing: it keeps nothing open.
                    b.wakes += m.wakes.iter().filter(|w| !w.paused).count();
                    Seen {
                        // Owned: looked at past the lock.
                        id: m.id.clone(),
                        queued: !m.queue.is_empty() || !m.mail.is_empty(),
                        asks: crate::questions::waits_for_user(m),
                    }
                })
                .collect()
        };
        for s in &seen {
            // Copied out of the map's lock: the conversation's state is taken alone.
            let chat = self.chats.lock().get(&s.id).cloned();
            let (busy, asking, judging) = chat.map_or((false, false, false), |c| {
                let st = c.st.lock();
                (st.busy, st.asking.is_some(), st.judge.is_some())
            });
            if s.asks || asking || self.approvals.waits(&s.id) {
                // Waiting for the user keeps nothing, unless a command waits on it.
                if self.awaited(&s.id) {
                    b.awaited += 1;
                }
                continue;
            }
            let logging = self.lanes.lock().get(&s.id).is_some_and(|l| !l.is_empty());
            if busy || logging || judging || s.queued {
                b.working += 1;
            } else if self.began.lock().contains_key(&s.id) {
                // Not idle, not calling: waiting to ask again at its time.
                b.waiting += 1;
            }
        }
        b.tasks = self.schedules.running();
        b.jobs = self.jobs.any();
        b.services = self.services_running();
        b.phones = self.phones.any_paired();
        b
    }
}

impl Engine {
    /// What keeps a1pa working now, if its window closes (`Background`).
    pub fn background(&self) -> Background {
        self.inner.background()
    }
}

pub mod said {
    crate::texts! {
        /// The sign's words: what a1pa does while its window is closed.
        bg_works { fr: "a1pa travaille : {what}", en: "a1pa is working: {what}" }
        bg_waits { fr: "a1pa reste prêt : {what}", en: "a1pa stays ready: {what}" }
        bg_phone { fr: "a1pa reste prêt pour ton téléphone", en: "a1pa stays ready for your phone" }
        /// Started by the command line, the minute nothing else keeps it (`command_line::hosted`).
        bg_command_line {
            fr: "a1pa reste prêt pour la ligne de commande",
            en: "a1pa stays ready for the command line"
        }
        bg_working_one { fr: "1 conversation", en: "1 conversation" }
        bg_working_many { fr: "{n} conversations", en: "{n} conversations" }
        bg_waiting_one { fr: "1 conversation en attente", en: "1 conversation waiting" }
        bg_waiting_many { fr: "{n} conversations en attente", en: "{n} conversations waiting" }
        bg_asks_one { fr: "1 conversation attend ta réponse", en: "1 conversation waits for your answer" }
        bg_asks_many { fr: "{n} conversations attendent ta réponse", en: "{n} conversations wait for your answer" }
        bg_jobs_one {
            fr: "1 conversation avec du travail en arrière-plan",
            en: "1 conversation with work in the background"
        }
        bg_jobs_many {
            fr: "{n} conversations avec du travail en arrière-plan",
            en: "{n} conversations with work in the background"
        }
        bg_service_one { fr: "1 service", en: "1 service" }
        bg_services_many { fr: "{n} services", en: "{n} services" }
        bg_task_one { fr: "1 tâche planifiée", en: "1 scheduled task" }
        bg_tasks_many { fr: "{n} tâches planifiées", en: "{n} scheduled tasks" }
        bg_wake_one { fr: "1 réveil", en: "1 wake-up" }
        bg_wakes_many { fr: "{n} réveils", en: "{n} wake-ups" }
        /// The sign's menu.
        bg_open { fr: "Ouvrir a1pa", en: "Open a1pa" }
        bg_quit { fr: "Quitter", en: "Quit" }
        /// Said once a run, the first time the window closes while a1pa goes on: where it is.
        bg_first_title { fr: "a1pa continue en arrière-plan", en: "a1pa keeps going in the background" }
        bg_first_body {
            fr: "{what}. Son icône, près de l'horloge, le rouvre ou le quitte.",
            en: "{what}. Its icon, by the clock, opens or quits it."
        }
        /// The same on Linux, where the tray is wherever the desktop puts it.
        bg_first_body_tray {
            fr: "{what}. Son icône, dans la barre du bureau, le rouvre ou le quitte.",
            en: "{what}. Its icon, in the desktop's bar, opens or quits it."
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    /// A queue waiting, a turn waiting to ask again, a wake-up and a scheduled task that will run
    /// each keep a1pa working; what waits on the user alone (an approval, parked messages), a
    /// task without its instruction, or a conversation in the trash, does not.
    #[test]
    fn what_keeps_a1pa_working_is_counted() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (e, _rx) = crate::Engine::start_on(
            rt.handle().clone(),
            crate::Options {
                paths: crate::config::Paths::in_dir(dir.path()),
                factory: Arc::new(|_, _| None),
                pricer: Arc::new(|_, _| 0),
            },
        );
        e.add_connector(crate::demo::connector());
        assert!(!e.background().any());
        let id = e.create().id;
        let task = e.new_schedule(Some(&id));
        assert_eq!(e.background().tasks, 0, "no instruction yet");
        e.edit_schedule(&task.id, crate::schedules::Edit::Text("Look.".into()));
        let set = serde_json::json!({ "name": "ci", "every": "10m", "instruction": "Look." });
        e.inner.wake_tool(&id, crate::wake::prompt::SET, &set);
        e.inner.convs.lock().update(&id, |m| {
            m.queue.push(crate::conversations::Queued::sent_by(
                crate::conversations::Out::text("next".into()),
                None,
            ))
        });
        assert_eq!(
            e.background(),
            Background {
                working: 1,
                waiting: 0,
                wakes: 1,
                tasks: 1,
                jobs: 0,
                services: 0,
                phones: false,
                awaited: 0,
            }
        );
        // A turn waiting to ask again at its time (a usage limit): waiting, not working.
        let held = e.create().id;
        e.inner.began.lock().insert(
            held.clone(),
            crate::chat::Began {
                at: 0,
                opener: None,
            },
        );
        assert_eq!((e.background().working, e.background().waiting), (1, 1));
        // The same conversation waiting on the user's answer to an approval: nothing.
        let approval = alpaa_core::Approval {
            id: "p1".into(),
            need: alpaa_core::Need::Command,
            tool: "Bash".into(),
            what: "ls".into(),
            why: None,
            input: serde_json::Value::Null,
            covers: Default::default(),
        };
        let tell: crate::approvals::Tell = Arc::new(|_| {});
        let asked = e.inner.approvals.ask(&held, None, approval, tell);
        assert_eq!(e.background().waiting, 0, "waits on the user alone");
        drop(asked);
        e.inner.began.lock().remove(&held);
        // In the trash: its queue and its wake-up keep nothing; the user's task still runs.
        e.trash(&id);
        assert_eq!(
            e.background(),
            Background {
                tasks: 1,
                ..Default::default()
            }
        );
    }

    /// The sign says the work first, then what waits, and a phone alone; nothing keeps a1pa
    /// when nothing counts.
    #[test]
    fn the_sign_says_what_keeps_a1pa_working() {
        crate::lang::set(crate::lang::Lang::En);
        assert!(!Background::default().any());
        let b = Background {
            working: 2,
            wakes: 1,
            ..Default::default()
        };
        assert_eq!(b.line(), "a1pa is working: 2 conversations, 1 wake-up");
        let b = Background {
            waiting: 1,
            tasks: 3,
            phones: true,
            ..Default::default()
        };
        assert_eq!(
            b.line(),
            "a1pa stays ready: 1 conversation waiting, 3 scheduled tasks"
        );
        let b = Background {
            phones: true,
            ..Default::default()
        };
        assert!(b.any());
        assert_eq!(b.line(), "a1pa stays ready for your phone");
        for (name, fr, en) in said::ALL {
            let holes = |s: &'static str| -> Vec<&'static str> {
                s.split('{')
                    .skip(1)
                    .filter_map(|r| r.split('}').next())
                    .collect()
            };
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
