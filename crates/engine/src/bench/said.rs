//! Shared words for the application's bench in all three interfaces.

macro_rules! words {
    ($($name:ident { fr: $fr:expr, en: $en:expr })*) => {
        $(pub fn $name() -> &'static str {
            match crate::lang::current() {crate::lang::Lang::Fr=>$fr,crate::lang::Lang::En=>$en}
        })*
        pub const WORDS: &[(&str,&str,&str)] = &[$((stringify!($name),$fr,$en)),*];
    };
}
words! {
    title { fr: "Banc", en: "App bench" }
    open { fr: "Ouvrir le banc", en: "Open app bench" }
    empty { fr: "Les apps lancées par les agents apparaîtront ici.", en: "Apps started by agents will appear here." }
    unavailable { fr: "Le banc n'est pas encore disponible sur ce système. Les apps s'ouvrent sur ton bureau.", en: "The app bench is not available on this system yet. Apps open on your desktop." }
    compatibility { fr: "Win32, a1pa et Electron vérifiés. Certains rendus GPU ne se capturent pas sur ce bureau.", en: "Verified with Win32, a1pa and Electron. Some GPU rendering cannot be captured on this desktop." }
    waiting { fr: "Une fenêtre du banc attend", en: "A bench window is waiting" }
    keeps_open { fr: "Le banc d'applications reste disponible.", en: "The app bench stays available." }
    terminal_keeps_open { fr: "a1pa reste actif pour les apps du banc. Pour y revenir, lance a1pa-tui dans un autre terminal avec le même dossier de données.", en: "a1pa stays active for its bench apps. To return, run a1pa-tui in another terminal with the same data folder." }
    transfer_wait { fr: "Une app du banc garde l'hôte du terminal ouvert. Ferme ses fenêtres depuis a1pa-tui ou le téléphone ; cette fenêtre prendra ensuite la main.", en: "A bench app keeps the terminal host open. Close its windows from a1pa-tui or the phone; this window will then take over." }
    apps { fr: "Apps lancées par les agents", en: "Apps started by agents" }
    in_bench { fr: "Dans le banc", en: "In the app bench" }
    on_desktop { fr: "Sur mon bureau", en: "On my desktop" }
    refresh { fr: "Actualiser", en: "Refresh" }
    close_window { fr: "Fermer cette fenêtre", en: "Close this window" }
    close_panel { fr: "Fermer le banc", en: "Close app bench" }
    loading { fr: "Lecture des fenêtres du banc", en: "Reading bench windows" }
    text { fr: "Texte à taper", en: "Text to type" }
    type_text { fr: "Taper", en: "Type" }
    missing_chat { fr: "Cette conversation n'est plus disponible.", en: "This conversation is no longer available." }
    untitled { fr: "Fenêtre sans titre", en: "Untitled window" }
    key { fr: "Touche à envoyer (par exemple Ctrl+A)", en: "Key to send (for example Ctrl+A)" }
    send_key { fr: "Envoyer la touche", en: "Send key" }
    click { fr: "Cliquer aux coordonnées", en: "Click at coordinates" }
    coordinates { fr: "Coordonnées dans l'image x,y", en: "Image coordinates x,y" }
    coordinates_invalid { fr: "Écris deux nombres positifs ou nuls, séparés par une virgule.", en: "Enter two nonnegative numbers separated by a comma." }
    terminal_hint { fr: "Flèches : fenêtre. T : taper. K : touche. C : clic. Suppr : fermer. R : actualiser.", en: "Arrows: window. T: type. K: key. C: click. Delete: close. R: refresh." }
    terminal_view { fr: "Les images du banc sont visibles dans la fenêtre et sur le téléphone.", en: "App bench images are visible in the desktop window and on the phone." }
    offline { fr: "Le PC ne répond pas encore. Le banc revient avec la connexion.", en: "The PC is not responding yet. The app bench returns with the connection." }
    enter_sends { fr: "Entrée envoie. Échap revient aux fenêtres.", en: "Enter sends. Escape returns to windows." }
    key_unsupported { fr: "Maj+Tab n'est pas disponible pour cette app. Utilise Tab ou clique sur le contrôle précédent.", en: "Shift+Tab is not available for this app. Use Tab or click the preceding control." }
    focus_pending { fr: "La fenêtre n'a pas encore pris le focus demandé. Attends ou clique à nouveau sur le contrôle voulu avant de taper.", en: "The window has not acknowledged the focus change yet. Wait or click the intended control again before typing." }
}

#[cfg(test)]
mod tests {
    #[test]
    fn both_languages_have_the_same_fields() {
        fn fields(text: &str) -> Vec<&str> {
            text.split('{')
                .skip(1)
                .filter_map(|s| s.split('}').next())
                .collect()
        }
        for (name, fr, en) in super::WORDS {
            assert!(!fr.is_empty() && !en.is_empty(), "{name}");
            assert_eq!(fields(fr), fields(en), "{name}");
        }
    }
}
