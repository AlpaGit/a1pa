//! The native shared browser's words in both interface languages.

macro_rules! words {
    ($($name:ident { fr: $fr:expr, en: $en:expr })*) => {
        $(pub fn $name() -> &'static str {
            match crate::lang::current() { crate::lang::Lang::Fr => $fr, crate::lang::Lang::En => $en }
        })*
        pub const WORDS: &[(&str,&str,&str)] = &[$((stringify!($name),$fr,$en)),*];
    };
}

words! {
    browser_import { fr: "Importer des cookies", en: "Import cookies" }
    browser_import_hint { fr: "Profil a1pa séparé. Choisis un profil installé pour reprendre ses connexions compatibles.", en: "Separate a1pa profile. Choose an installed profile to reuse its compatible sign-ins." }
    browser_import_choose { fr: "Choisir un profil", en: "Choose a profile" }
    browser_import_find { fr: "Rechercher les profils", en: "Find profiles" }
    browser_import_none { fr: "Aucun profil compatible trouvé. Connecte-toi directement dans le navigateur d'a1pa.", en: "No compatible profile found. Sign in directly in a1pa's browser." }
    browser_import_read { fr: "Ce profil ne se lit pas. Ferme son navigateur puis réessaie, ou connecte-toi dans a1pa.", en: "This profile could not be read. Close its browser and retry, or sign in in a1pa." }
    browser_import_missing { fr: "Ce profil n'existe plus. Recherche les profils de nouveau.", en: "This profile is no longer available. Find profiles again." }
    browser_import_browser { fr: "Le navigateur n'a pas terminé l'import. Réessaie pour reprendre les cookies manquants.", en: "The browser did not finish importing. Retry to import the remaining cookies." }
    browser_import_wait { fr: "Import des cookies", en: "Importing cookies" }
    browser_imported { fr: "Cookies importés", en: "Cookies imported" }
    browser_import_protected { fr: "Protégés par le navigateur source", en: "Protected by the source browser" }
    browser_import_partitioned { fr: "Sessions séparées conservées à la source", en: "Separate sessions kept in the source" }
    browser_import_rejected { fr: "Cookies incompatibles", en: "Incompatible cookies" }
    browser_import_expired { fr: "Cookies expirés", en: "Expired cookies" }
    browser_import_sign_in { fr: " Connecte-toi dans a1pa pour les sites dont les cookies restent protégés.", en: " Sign in in a1pa for sites whose cookies remain protected." }
    browser_import_open { fr: "Ouvrir le navigateur d'a1pa", en: "Open a1pa's browser" }
    browser_import_keys { fr: "I : importer des cookies. Flèches : choisir un profil. Entrée : importer. Échap : revenir.", en: "I: import cookies. Arrows: choose a profile. Enter: import. Escape: back." }
    browser_platform { fr: "Aucun navigateur compatible trouvé pour cette plateforme.", en: "No compatible browser was found for this platform." }
    browser_package { fr: "Le navigateur téléchargé est incomplet. Le téléchargement sera repris.", en: "The downloaded browser is incomplete. The download will be retried." }
    browser_title { fr: "Navigateur", en: "Browser" }
    browser_toggle { fr: "Ouvrir ou fermer le navigateur", en: "Toggle browser panel" }
    browser_address { fr: "Adresse ou recherche", en: "Address or search" }
    browser_type { fr: "Écrire dans la page", en: "Type into the page" }
    browser_more { fr: "Plus d'actions", en: "More actions" }
    browser_unavailable { fr: "Le PC ne répond pas encore. Le navigateur revient avec la connexion.", en: "The PC is not responding yet. The browser returns with the connection." }
    browser_empty { fr: "Ouvre une adresse pour naviguer avec ton agent.", en: "Open an address to browse with your agent." }
    browser_back { fr: "Page précédente", en: "Back" }
    browser_forward { fr: "Page suivante", en: "Forward" }
    browser_reload { fr: "Recharger la page", en: "Reload page" }
    browser_new { fr: "Nouvel onglet", en: "New tab" }
    browser_close_tab { fr: "Fermer cet onglet", en: "Close this tab" }
    browser_take { fr: "Prendre la main", en: "Take control" }
    browser_release { fr: "Rendre la main", en: "Give control back" }
    browser_user { fr: "Tu as la main. L'agent attend.", en: "You have control. The agent waits." }
    browser_shared { fr: "Partagé avec l'agent", en: "Shared with the agent" }
    browser_loading { fr: "Chargement de la page", en: "Loading page" }
    browser_wait { fr: "Le navigateur démarre", en: "Starting browser" }
    browser_zoom_in { fr: "Agrandir la page", en: "Zoom in" }
    browser_zoom_out { fr: "Réduire la page", en: "Zoom out" }
    browser_zoom_reset { fr: "Zoom à 100 %", en: "Reset zoom" }
    browser_normal_zoom { fr: "100 %", en: "100%" }
    browser_appearance { fr: "Changer l'apparence de la page", en: "Change page appearance" }
    browser_system { fr: "Système", en: "System" }
    browser_light { fr: "Clair", en: "Light" }
    browser_dark { fr: "Sombre", en: "Dark" }
    browser_agents { fr: "Accès des agents au navigateur", en: "Agent browser access" }
    browser_agents_hint { fr: "Les agents et toi partagent les mêmes onglets.", en: "You and your agents share the same tabs." }
    browser_preview_project { fr: "Aperçu du projet", en: "Project preview" }
    browser_links { fr: "Ouvrir les liens dans", en: "Open links in" }
    browser_external { fr: "Navigateur du système", en: "System browser" }
    browser_search { fr: "Moteur de recherche", en: "Search engine" }
    browser_zoom { fr: "Zoom des nouvelles pages", en: "New page zoom" }
    browser_page_appearance { fr: "Apparence des nouvelles pages", en: "New page appearance" }
    browser_annotate { fr: "Annoter une zone", en: "Annotate a region" }
    browser_record { fr: "Enregistrer", en: "Record" }
    browser_record_stop { fr: "Terminer la vidéo", en: "Finish recording" }
    browser_frame_rate { fr: "Cadence de la vidéo", en: "Recording frame rate" }
    browser_record_clicks { fr: "Montrer les clics dans la vidéo", en: "Show clicks in recordings" }
    browser_record_keys { fr: "Montrer les touches dans la vidéo", en: "Show keys in recordings" }
    browser_downloading { fr: "Téléchargement du navigateur", en: "Downloading browser" }
    browser_unpacking { fr: "Installation du navigateur", en: "Installing browser" }
    browser_megabytes { fr: "Mo", en: "MB" }
    browser_annotation_note { fr: "Ta remarque pour l'agent", en: "Your note for the agent" }
    browser_annotation_hint { fr: "Trace une zone sur la page, ou garde la vue entière.", en: "Draw a region on the page, or keep the full view." }
    browser_annotation_attach { fr: "Joindre au message", en: "Attach to message" }
    browser_integrated_hint { fr: "Les liens des messages s'ouvrent dans a1pa quand ce choix est actif.", en: "Message links open in a1pa when this is on." }
    browser_viewport { fr: "Taille d'affichage", en: "Viewport size" }
    browser_fill { fr: "Remplir le panneau", en: "Fill panel" }
    browser_fixed { fr: "Taille fixe", en: "Fixed size" }
    browser_width { fr: "Largeur fixe", en: "Fixed width" }
    browser_height { fr: "Hauteur fixe", en: "Fixed height" }
    browser_zoom_hint { fr: "De 0,25 à 5. Entrée applique la valeur.", en: "From 0.25 to 5. Enter applies the value." }
    browser_custom_search { fr: "Adresse de recherche personnalisée", en: "Custom search address" }
    browser_search_hint { fr: "L'adresse contient %s à la place de la recherche. Entrée l'applique.", en: "Use %s for the search query. Enter applies the address." }
    browser_yours { fr: "Ton {browser}", en: "Your {browser}" }
    browser_yours_detail { fr: "Tes connexions", en: "Your sign-ins" }
    browser_own { fr: "Celui d'a1pa", en: "a1pa's own" }
    browser_own_detail { fr: "Un profil à part", en: "A separate profile" }
    browser_asking { fr: "{browser} demande ton accord : autorise a1pa dans sa fenêtre.", en: "{browser} asks for your approval: allow a1pa in its window." }
    browser_import_user { fr: "Ton navigateur sert déjà aux agents, avec tes connexions : rien à importer.", en: "Your own browser already serves the agents, with your sign-ins: nothing to import." }
}

/// Which browser serves, in a few words ("Ton Brave", "Celui d'a1pa"); None: none has yet.
pub fn serving(serving: super::Serving) -> Option<String> {
    // Owned by the front end, made when what serves changes, never at each draw.
    match serving {
        super::Serving::Idle => None,
        super::Serving::Asking(browser) | super::Serving::User(browser) => Some(yours(browser)),
        super::Serving::Own(_) => Some(browser_own().to_owned()),
    }
}

/// The user's own browser, by its name: "Ton Brave".
pub fn yours(browser: super::Installed) -> String {
    // Owned label, as `serving`.
    browser_yours().replace("{browser}", browser.name())
}

/// What the user's browser waits for, while it asks them to let a1pa in.
pub fn asking(browser: super::Installed) -> String {
    // Owned sentence, as `serving`.
    browser_asking().replace("{browser}", browser.name())
}

pub fn installation(progress: super::download::Progress) -> String {
    // Owned status belongs to the front end after its snapshot lock is released.
    match progress {
        super::download::Progress::Fetching { got, total } => format!(
            "{}: {} / {} {}",
            browser_downloading(),
            got / (1024 * 1024),
            total / (1024 * 1024),
            browser_megabytes()
        ),
        super::download::Progress::Unpacking => browser_unpacking().to_owned(),
    }
}

pub fn zoom_percent(zoom: f64) -> String {
    // A control owns its localized label until the next shared tab snapshot.
    match crate::lang::current() {
        crate::lang::Lang::Fr => format!("{:.0} %", zoom * 100.),
        crate::lang::Lang::En => format!("{:.0}%", zoom * 100.),
    }
}
