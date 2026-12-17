//! Technical rewrite of a staff request draft using a fast side model (`Inner::writer_picks`),
//! without touching any conversation's memory or tools.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use alpaa_core::{Ask, Block, Pick};
use tokio_util::sync::CancellationToken;

use super::RephraseUpdate;
use crate::{EngineEvent, Inner};

const SYSTEM: &str = concat!(
    "Tu reformules une demande du staff ou un rapport F11 en consigne technique claire et \
     actionnable pour un orchestrateur de developpement. ",
    crate::words::plain_writing!(),
    " Ecris en francais. Garde strictement le numero de demande, la ligne finale 'Suivi: <id>', \
     les numeros de rapports F11, les liens Discord et le modele conseille s'ils sont presents. \
     Structure en quelques lignes courtes : objectif, comportement attendu, pistes ou zones a \
     verifier. Aucun bloc de code inutile, aucune phrase d'introduction."
);

const CONTEXT_BUDGET: usize = 2_000;

/// Starts a streaming rewrite for `project`, cancelling any previous one on the same project.
pub(super) fn start(
    inner: &Arc<Inner>,
    project: PathBuf,
    id: i64,
    draft: String,
    target_pick: Option<Pick>,
) -> u64 {
    let cancel = CancellationToken::new();
    let seq = inner.requests.start_rephrase(&project, cancel.clone());
    // Shared with the async rewrite task.
    let shared = Arc::clone(inner);
    inner.rt.spawn(async move {
        let send = |update: RephraseUpdate| {
            shared.emit(EngineEvent::RequestRephrase {
                // Owned: event carries the project key.
                project: project.clone(),
                seq,
                update,
            });
        };
        send(RephraseUpdate::Working);
        let outcome = tokio::select! {
            res = run(&shared, &project, id, &draft, target_pick, &send) => res,
            _ = cancel.cancelled() => RephraseUpdate::Stopped,
        };
        send(outcome);
        shared.requests.finish_rephrase(&project, seq);
    });
    seq
}

async fn run(
    inner: &Arc<Inner>,
    project: &Path,
    id: i64,
    draft: &str,
    target_pick: Option<Pick>,
    send: &impl Fn(RephraseUpdate),
) -> RephraseUpdate {
    let orch = inner.projects.get().state(project).orchestrator;
    let picks = inner.writer_picks(orch.as_deref(), target_pick);
    if picks.is_empty() {
        return RephraseUpdate::Failed("Aucun modele disponible pour reformuler.".to_string());
    }
    let prompt = build_prompt(project, id, draft);
    let mut last_err = "Impossible de reformuler la demande.".to_string();
    for pick in picks {
        let ask = Ask {
            pick,
            // Owned: provider ask owns system prompt and block.
            system: SYSTEM.into(),
            blocks: vec![Block::new(&prompt, false)],
            imgs: Vec::new(),
            tools: None,
            foreground: true,
        };
        match crate::commit_msg::ask_once(inner, ask, None, None, &|chunk| {
            if let Some(text) = chunk {
                // Owned: streamed snapshot for the draft field.
                send(RephraseUpdate::Text(text.to_string()));
            }
        })
        .await
        {
            Ok(text) => {
                let cleaned = ensure_trailer(text.trim(), id);
                if !cleaned.is_empty() {
                    return RephraseUpdate::Done(cleaned);
                }
            }
            Err(failure) => {
                last_err = format!("{failure:?}");
            }
        }
    }
    RephraseUpdate::Failed(last_err)
}

fn build_prompt(project: &Path, id: i64, draft: &str) -> String {
    // Allocated: prompt sent once to the side model.
    let mut out = String::new();
    if let Some(head) = read_agents_head(project) {
        out.push_str("Contexte du projet (extrait de AGENTS.md) :\n");
        out.push_str(&head);
        out.push_str("\n\n");
    }
    out.push_str(&format!("Demande #{id} a reformuler techniquement :\n"));
    out.push_str(draft.trim());
    out.push_str(&format!(
        "\n\nReponds uniquement par la consigne reformulee, terminee par : Suivi: {id}"
    ));
    out
}

fn read_agents_head(project: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(project.join("AGENTS.md")).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let end = trimmed
        .char_indices()
        .take_while(|(i, _)| *i < CONTEXT_BUDGET)
        .last()
        .map_or(0, |(i, c)| i + c.len_utf8());
    // Owned: bounded slice of AGENTS.md for prompt context.
    Some(trimmed[..end].to_string())
}

fn ensure_trailer(text: &str, id: i64) -> String {
    let trailer = format!("Suivi: {id}");
    if text.contains(&trailer) {
        // Owned: final rewritten text.
        text.to_string()
    } else if text.is_empty() {
        String::new()
    } else {
        format!("{text}\n\nFinis le message de commit par : {trailer}")
    }
}
