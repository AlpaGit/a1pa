# Cahier des charges : a1pa v1

> Ce document découpe la v1 en **lots** livrables, chacun avec ses critères d'acceptation.
> Les règles et les specs font foi : `AGENTS.md`, `docs/MEMORY.md`, `docs/STORAGE.md`,
> `docs/CONNECTORS.md`, `docs/INTERFACE.md`, `docs/GIT.md`, `docs/MOBILE.md` ; le pourquoi de chaque choix est dans
> `docs/DECISIONS.md`. Ce cahier ne les répète pas, il dit **quoi livrer, dans quel ordre, et comment
> on sait que c'est fini**.

---

## 1. Objet

Un client de chat IA natif pour desktop (Rust + GPUI) :

- chaque conversation garde son journal local et peut se poursuivre sur une autre session ou un autre modèle,
- les modèles sont atteints par des connecteurs (comptes ou API) entre lesquels on bascule en un geste, avec un usage visible ;
- le stockage disque est optimisé au maximum ;
- l'interface est la plus calme et la plus propre possible ;
- l'utilisateur n'est jamais bloqué.

## 2. Périmètre v1

**Dans la v1**

- Plusieurs conversations, chacune infinie : créer, renommer, supprimer (corbeille avec annulation), restaurer, faire une branche.
- Envoi de messages avec streaming, Stop, file d'attente des messages envoyés pendant une génération, brouillons persistants.
- Journal, reprise de session, historique récent pour les API et lecture par pages avec `recall` (`MEMORY.md`).
- Le stockage de `STORAGE.md`, en version provisoire v0, avec son banc de mesures.
- Les quatre connecteurs de `CONNECTORS.md` : API Anthropic, API OpenAI, compte Anthropic (CLI Claude Code), compte ChatGPT (CLI Codex). Plusieurs comptes, sélecteur, usage, bascule automatique optionnelle, gestion des sessions et des déconnexions.
- L'UI : barre latérale, fil de messages en Markdown, composer, sélecteur modèle/compte, palette de commandes, réglages des connecteurs, thèmes clair et sombre.

**Après la v1**

- Import des messages de ChatGPT, Claude, Claude Code, Codex, Antigravity et des journaux JSONL.
- Images en pièces jointes (magasin global dédupliqué).
- Coloration syntaxique.
- Autres connecteurs (OpenRouter, Google, Mistral, compatibles OpenAI, modèles locaux).
- Sous-agents, outils d'appareil, synchronisation.

## 3. Exigences transverses (vérifiées à chaque lot)

| Réf. | Exigence |
|---|---|
| T1 | Zéro friction : aucune action bloquée ; tout blocage se répare tout seul (`MEMORY.md` §14, `CONNECTORS.md` §5). |
| T2 | Aucune IO bloquante sur le thread UI ; 60 fps pendant le streaming. |
| T3 | `cargo fmt`, `cargo clippy -D warnings` et `cargo test` propres. |
| T4 | Chaque lot passe une **revue adversariale** faite par un agent neuf, et chaque point relevé est corrigé ou réfuté preuve à l'appui. |
| T5 | Chaque changement d'UI est **vérifié visuellement** par des captures, en clair et en sombre, à la taille normale et minimale, dans chaque état touché. |
| T6 | Aucun test n'appelle une vraie API : des fixtures et de faux fournisseurs, déterministes. |

## 4. Lots

### L0 : Fondations
- Workspace Cargo (`core`, `memory`, `connectors`, `engine`, `ui`, `app`), toolchain épinglée, GPUI épinglé.
- `tools/screenshot.ps1` : lance l'app sur un scénario et un thème donnés, capture la fenêtre, enregistre un PNG.
- Un mode démo de l'app (`A1PA_DATA`, `A1PA_THEME`, `A1PA_SCENARIO`) pour produire des états reproductibles.

**Acceptation** : l'app s'ouvre et une capture s'affiche correctement.

### L1 : `core`
- Les types partagés : `Kind`, `Block { text, mark }`, la requête et les événements de modèle, les catégories d'erreur (`Down`, `Fail`, `Lost`, `Auth`, `Limit`), l'usage, les capacités.
- Le trait `Provider`.

**Acceptation** : documenté, sans IO, sans GPUI.

### L2 : Stockage (`memory::store`)
- Flux en segments binaires (`varint len + crc32c + charge utile`), segment actif en ajout seul, scellement en frames zstd avec table des frames et vérification avant renommage.
- Index du journal reconstructible et écriture atomique de l’état de la conversation (`state.bin`).
- Group commit (flusher), verrou par conversation avec reprise d'un verrou orphelin, réparation d'une fin tronquée.
- Banc `disk-report` comparé au format JSONL de référence.

**Acceptation** : tests de crash, de réparation et d'aller-retour octet pour octet ; rapport disque produit.

### L3 : Moteur de mémoire (`memory`)
- Écriture et lecture des pages, sélection de messages entiers, reprise après une interruption et création de branches.

**Acceptation** : les vérifications du journal, des pages et des branches de `MEMORY.md` §12 passent.

### L4 : Connecteurs (`connectors`)
- API Anthropic (Messages, SSE, `cache_control`, outils, raisonnement) et API OpenAI (Responses, SSE, cache du préfixe).
- CLI Claude Code et Codex avec reprise de la session native, MCP local, environnement nettoyé et un dossier de config par compte.
- Vol unique du cache, vol unique d'authentification, appels patients, classification des erreurs, usage (tokens, coût, en-têtes de rate limit).

**Acceptation** : les tests sur fixtures SSE et les tests de cache et de reprise des sessions passent hors réseau.

### L5 : Moteur applicatif (`engine`)
- Conversations : liste, création, renommage, corbeille, restauration, branches.
- Boucle des tours, transmission des messages entre deux appels d’outils, outil `recall`, serveur MCP local.
- Config TOML (connecteurs, clés, défauts), suivi de l’usage et bascule automatique.
- API par commandes et événements, sur un runtime tokio dédié.

**Acceptation** : avec des fournisseurs simulés, vérifier les échanges de bout en bout, le changement de compte, la reconnexion, la reprise de session et le nouvel essai après dépassement de contexte.

### L6 : Design system (`ui`)
- Tokens de thème clairs et sombres (espacements multiples de 4, ≤ 5 tailles de texte, un accent, rayons), composants : bouton, bouton icône, info-bulle, popover, toast, champ multi-ligne (sélection, IME, presse-papiers), zone de défilement, jauge.
- Rendu Markdown natif (paragraphes, titres, listes, citations, code en ligne et en bloc, liens, tableaux simples).

**Acceptation** : une galerie de composants capturée en clair et en sombre, puis relue.

### L7 : Application (`app`)
- Fenêtre, barre latérale virtualisée, fil virtualisé avec streaming et auto-défilement conditionnel, composer, Stop qui prend la place d'Envoyer.
- Sélecteur modèle/compte avec jauges, palette de commandes, réglages des connecteurs (ajouter une clé, se connecter à un compte), usage détaillé, navigation entre branches, corbeille avec annulation, états vides.
- Raccourcis clavier pour tout.

**Acceptation** : captures de chaque écran et de chaque état, en clair et en sombre, à la taille normale et minimale, relues ; revue adversariale.

## 5. Vérification

- **Tests** : `cargo test --workspace`.
- **Disque** : `powershell -File tools/cargo.ps1 run --release --bin disk-report`, depuis la racine du workspace et sans `-p` (`AGENTS.md` §5 ; `cargo run` n'a pas d'option `--workspace`).
- **Visuel** : `powershell -File tools/screenshot.ps1 -Scenario <nom> -Theme <light|dark>`. Les captures vont dans `target/screenshots/` et sont relues avant toute livraison.
- **Revue** : un agent neuf par lot, à qui l'on donne le code et les docs, jamais les conclusions de l'auteur.

## 6. Risques et points à vérifier

- **GPUI 0.2.2** (crates.io) : l'API se vérifie dans le source local (`~/.cargo/registry/src/*/gpui-0.2.2`). Il n'y a pas de champ multi-ligne fourni : on le construit à partir de l'exemple `input.rs`.
- **CLI** : les flags et les formats de flux de Claude Code (2.1.x) et de Codex (0.166) se vérifient avec `--help` et à l'exécution ; l'usage qu'ils exposent est à découvrir.
- **API** : on vérifie les champs et les formats dans la documentation du fournisseur.
- **Stockage** : la v0 est provisoire ; le gel de la v1 se fera après comparaison de deux variantes mesurées (`STORAGE.md` §7).
