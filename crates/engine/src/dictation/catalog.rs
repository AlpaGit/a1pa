//! The speech models dictation can run: the models of the transcription engine (transcribe.cpp,
//! GGUF files its authors publish on Hugging Face), each pinned to a revision with its file's size
//! and SHA-256, with what it was measured to do (its languages, its error rate in each, its speed)
//! and whether it is recommended. The data is `models.json`, built in: nothing is read from the
//! network to list them.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

/// The model offered when no recommended one transcribes the language asked: the engine's best
/// all-around English model.
pub const DEFAULT: &str = "handy-computer/parakeet-unified-en-0.6b-gguf";

/// A model of the catalog.
#[derive(Debug, PartialEq, Deserialize)]
pub struct Model {
    /// Its Hugging Face repository.
    pub id: String,
    /// The revision its file is pinned to.
    pub rev: String,
    pub name: String,
    /// What its authors say of it (their words, in English).
    pub about: String,
    pub file: String,
    pub size: u64,
    pub sha256: String,
    pub license: String,
    /// The languages it transcribes (ISO codes).
    pub langs: Vec<String>,
    /// Per language, its grade and its word error rate in percent.
    pub acc: BTreeMap<String, (String, f64)>,
    /// Seconds to transcribe 30 s of speech on the reference machine.
    pub secs: Option<f64>,
    /// Recommended: among the best for its languages.
    pub rec: bool,
    /// It writes as one speaks.
    pub stream: bool,
    /// It finds the language on its own.
    pub detect: bool,
}

#[derive(Deserialize)]
struct Catalog {
    models: Vec<Model>,
}

/// Every model, in the catalog's order. Parsed once, at the first use.
pub fn all() -> &'static [Model] {
    static ALL: OnceLock<Vec<Model>> = OnceLock::new();
    ALL.get_or_init(|| {
        match serde_json::from_str::<Catalog>(include_str!("models.json")) {
            Ok(c) => c.models,
            Err(e) => {
                // Built in and checked by a test: only a broken build reaches this.
                tracing::error!("the speech models' catalog is unreadable: {e}");
                Vec::new()
            }
        }
    })
}

/// The model of id `id`.
pub fn get(id: &str) -> Option<&'static Model> {
    all().iter().find(|m| m.id == id)
}

/// The voice activity model (Silero VAD 6.2, MIT, 1.2 MB, published by the speech models'
/// publisher and pinned the same way): it takes the silences away before a model writes
/// (`silence`). Fetched with the first speech model; never listed among them.
pub fn silence() -> &'static Model {
    static SILENCE: OnceLock<Model> = OnceLock::new();
    // Owned: built once, kept for the app's run.
    SILENCE.get_or_init(|| Model {
        id: "handy-computer/silero-vad-v6.2-gguf".into(),
        rev: "97bbd75179f535e4708bccdf61e9278b8b60dfc7".into(),
        name: "Silero VAD".into(),
        about: String::new(),
        file: "silero-vad-v6.2-F32.gguf".into(),
        size: 1_241_056,
        sha256: "0d871a800c420fdd5d1b17a3aea4296d1c39608f0ff4a9295eb76457eb1c88e6".into(),
        license: "mit".into(),
        langs: Vec::new(),
        acc: BTreeMap::new(),
        secs: None,
        rec: false,
        stream: false,
        detect: false,
    })
}

impl Model {
    /// Where its file is fetched from: its revision, never a branch that moves.
    pub fn url(&self) -> String {
        format!(
            "https://huggingface.co/{}/resolve/{}/{}",
            self.id, self.rev, self.file
        )
    }

    /// Whether it transcribes language `lang`.
    pub fn speaks(&self, lang: &str) -> bool {
        self.langs.iter().any(|l| l == lang)
    }

    /// Its error rate in language `lang`, in percent, when measured.
    pub fn error_in(&self, lang: &str) -> Option<f64> {
        self.acc.get(lang).map(|(_, e)| *e)
    }

    /// Its grade in language `lang`, when measured.
    pub fn grade_in(&self, lang: &str) -> Option<&str> {
        self.acc.get(lang).map(|(g, _)| g.as_str())
    }
}

/// The model offered for language `lang`: the first recommended one that speaks it, in the
/// catalog's order (its authors put the all-around choices first), else the first that speaks it,
/// else the default one.
pub fn recommended_for(lang: &str) -> Option<&'static Model> {
    let speaking = || all().iter().filter(|m| m.speaks(lang));
    speaking()
        .find(|m| m.rec)
        .or_else(|| speaking().next())
        .or_else(|| get(DEFAULT))
}

/// The models that transcribe `lang` (every one for None), as the settings list them: the
/// recommended first, then by their error rate in it, the unmeasured last.
pub fn for_language(lang: Option<&str>) -> Vec<&'static Model> {
    // Owned: a list of references, sorted, made when the settings show it.
    let mut list: Vec<&Model> = all()
        .iter()
        .filter(|m| lang.is_none_or(|l| m.speaks(l)))
        .collect();
    // The one offered for the language first, as the offer names it; then the recommended
    // ones, then the fewest errors.
    let first = lang.and_then(recommended_for).map(|m| m.id.as_str());
    list.sort_by(|a, b| {
        let error = |m: &Model| lang.and_then(|l| m.error_in(l)).unwrap_or(f64::MAX);
        let offered = |m: &Model| Some(m.id.as_str()) == first;
        offered(b)
            .cmp(&offered(a))
            .then_with(|| b.rec.cmp(&a.rec))
            .then_with(|| error(a).total_cmp(&error(b)))
    });
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_reads_and_offers_the_first_recommended_model_per_language() {
        assert!(all().len() > 30);
        for m in all() {
            assert_eq!(m.sha256.len(), 64, "{}", m.id);
            assert!(m.size > 0 && !m.langs.is_empty(), "{}", m.id);
        }
        // The files share one folder: never two of one name.
        let files: std::collections::HashSet<_> = all().iter().map(|m| &m.file).collect();
        assert_eq!(files.len(), all().len());
        // English: the all-around English model; French: the first recommended one that speaks
        // it; a language only others speak: the first of those; none: the default one.
        assert_eq!(recommended_for("en").unwrap().id, DEFAULT);
        let fr = recommended_for("fr").unwrap();
        assert!(fr.rec && fr.speaks("fr"));
        let first = all().iter().find(|m| m.rec && m.speaks("fr")).unwrap();
        assert_eq!(fr.id, first.id);
        let ru = recommended_for("ru").unwrap();
        assert!(ru.speaks("ru"));
        assert_eq!(recommended_for("xx").unwrap().id, DEFAULT);
        let list = for_language(Some("fr"));
        assert!(list.iter().all(|m| m.speaks("fr")));
        assert!(list[0].rec);
        assert!(get(DEFAULT).unwrap().url().contains("/resolve/"));
    }
}
