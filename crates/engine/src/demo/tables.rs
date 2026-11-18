//! Long and narrow cells reproduce native Markdown column sizing without a model account.

use crate::Engine;
use alpaa_core::Kind;
use alpaa_memory::NewMsg;

pub(super) fn seed(engine: &Engine) {
    let meta = engine.create();
    // The fixture owns its title and messages once; no per-frame or real-account work.
    engine.rename(&meta.id, "Résultats des relectures".into());
    engine.seed(&meta.id, vec![
        NewMsg::new(Kind::User, "Présente les résultats et les actions dans un tableau."),
        NewMsg::new(Kind::Agent, "## Ce qu'ont trouvé les relectures\n\n| Relecture | Résultat | Correction |\n|---|---|---|\n| B1 et décor e252 | Les interfaces et les collections restent cohérentes après la reprise. | Les abonnements sont relancés seulement lorsque leur état le demande. |\n| Inventaire l2a | Un dossier ou un nom de fichier peut contenir un mot extrêmement long : src/generated/inventory/network_dispatch_initialization_and_reconciliation_handler.rs. | Les trois colonnes doivent rester accessibles et les lignes garder les mêmes limites. |\n| W1 et B1r | Le travail lourd ne doit pas bloquer le thread de l'interface pendant la génération. | Une réponse contient **du gras**, `du code` et un [lien](https://example.com). |\n| Reprise l2a-r | Les modifications déjà écrites sont conservées. | Les messages en file restent modifiables. |\n\n### Plusieurs colonnes\n\n| A | B | C | D | E | F |\n|---|---|---|---|---|---|\n| Première | Deuxième | Troisième | Quatrième | Cinquième | Dernière |\n\nFin du relevé."),
    ]);
}
