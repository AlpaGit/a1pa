//! A room, for the screenshots (`rooms`): three conversations put in it by the user (one
//! disconnected), the user's words that name two of them, and their posts. `member`: one of its
//! members is shown, a post that named it and the user's words from the room in its thread.

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use crate::Engine;
use crate::rooms::{Change, prompt};

pub(super) fn rooms(engine: &Engine, member: bool) {
    let review = engine.create();
    let refactor = engine.create();
    let plan = engine.create();
    let (v, r, p) = (review.id.as_str(), refactor.id.as_str(), plan.id.as_str());
    const PLAN: &str = "Plan de migration vers Postgres";
    const REFACTOR: &str = "Refactor du paiement";
    engine.rename(p, PLAN.into());
    engine.rename(r, REFACTOR.into());
    engine.rename(v, "Revue du parser".into());
    // A moment apart: the members' order (by age) is the same on every run.
    let now = crate::conversations::now_ms();
    for (k, id) in [p, r, v].into_iter().enumerate() {
        engine
            .inner
            .convs
            .lock()
            .update(id, |x| x.created = now + k as i64);
    }
    for (id, first) in [
        (v, "Relis `src/parse.rs` avant la v2 de la grammaire."),
        (p, "On migre la base SQLite vers Postgres sans coupure."),
    ] {
        engine.seed(id, vec![NewMsg::new(Kind::User, first)]);
    }
    // Owned: the room keeps who is in it (a demo, once at start).
    let room = engine.room_new("Salon équipe".into(), vec![p.into(), r.into(), v.into()]);
    engine.room_change(
        &room,
        Change::Connect {
            id: v.into(),
            on: false,
        },
    );
    let asks = "@refactor-du-paiement je passe les montants en `NUMERIC(12, 2)` : ça te va pour le module de paiement ?";
    let answers = "@plan-de-migration oui : je garde des centimes en entier dans le code et je convertis à la frontière, dans `payment/amount.rs`.";
    let user = "@plan-de-migration et @refactor-du-paiement, mettez-vous d'accord sur le format des montants avant de toucher au schéma.";
    engine.seed(
        &room,
        vec![
            NewMsg::new(Kind::User, user),
            NewMsg::new(Kind::Work, prompt::says(PLAN, p, asks)),
            NewMsg::new(Kind::Work, prompt::says(REFACTOR, r, answers)),
            NewMsg::new(
                Kind::Work,
                prompt::says(PLAN, p, "Parfait : la migration 0042 suit ce format."),
            ),
        ],
    );
    engine.seed(
        r,
        vec![
            NewMsg::new(
                Kind::User,
                "Découpe le module de paiement : la logique d'un côté, l'IO de l'autre.",
            ),
            NewMsg::new(
                Kind::Agent,
                "Je sépare `payment/logic.rs` et `payment/io.rs`, sans changer l'API publique.",
            ),
            NewMsg::new(Kind::Work, prompt::user_wrote("Salon équipe", &room, user)),
            NewMsg::new(Kind::Work, prompt::mentions(PLAN, p, asks)),
            NewMsg::new(
                Kind::Tool,
                // Allocated: the call as a coding agent logs it.
                format!("room_post {}", serde_json::json!({ "text": answers })),
            ),
            NewMsg::new(
                Kind::Echo,
                prompt::posted("Salon équipe", &["plan-de-migration"], &[]),
            ),
            NewMsg::new(
                Kind::Agent,
                "C'est réglé avec la migration : les montants restent en centimes dans le code, convertis à la frontière.",
            ),
        ],
    );
    // The one shown is the most recent of the list: the room, or its member.
    let shown = if member { r } else { room.as_str() };
    for (k, id) in [v, p, r, room.as_str(), shown].into_iter().enumerate() {
        engine
            .inner
            .convs
            .lock()
            .update(id, |x| x.updated = now + k as i64);
    }
    engine.inner.emit_conversations();
}
