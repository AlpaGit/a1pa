# Cahier des charges : a1pa v1

> Ce document découpe la v1 en **lots** livrables, chacun avec ses critères d'acceptation.
> Les règles et les specs font foi : `AGENTS.md`, `docs/MEMORY.md`, `docs/STORAGE.md`,
> `docs/CONNECTORS.md`, `docs/INTERFACE.md`, `docs/GIT.md`, `docs/MOBILE.md` ; le pourquoi de chaque choix est dans
> `docs/DECISIONS.md`. Ce cahier ne les répète pas, il dit **quoi livrer, dans quel ordre, et comment
> on sait que c'est fini**.

---

## 1. Objet

Un client de chat IA natif pour desktop (Rust + GPUI) :

- chaque conversation ne finit jamais, grâce à la mémoire en arbre ;
- les modèles sont atteints par des connecteurs (comptes ou API) entre lesquels on bascule en un geste, avec un usage visible ;
- le stockage disque est optimisé au maximum ;
- l'interface est la plus calme et la plus propre possible ;
- l'utilisateur n'est jamais bloqué.

## 2. Périmètre v1

**Dans la v1**

- Plusieurs conversations, chacune infinie : créer, renommer, supprimer (corbeille avec annulation), restaurer, faire une branche.
- Envoi de messages avec streaming, Stop, file d'attente des messages envoyés pendant une génération, brouillons persistants.
- La mémoire complète de `MEMORY.md` : journal, arbre, compactions, deux vues, zoom, date, cache, compacteur de secours.
- Le stockage de `STORAGE.md`, en version provisoire v0, avec son banc de mesures.
- Les quatre connecteurs de `CONNECTORS.md` : API Anthropic, API OpenAI, compte Anthropic (CLI Claude Code), compte ChatGPT (CLI Codex). Plusieurs comptes, sélecteur, usage, bascule automatique optionnelle, gestion des sessions et des déconnexions.
- L'UI : barre latérale, fil de messages en Markdown, composer, sélecteur modèle/compte, palette de commandes, réglages des connecteurs, inspecteur de mémoire, thèmes clair et sombre.

**Après la v1**

- Import (ChatGPT, Claude, Claude Code, Codex, JSONL de référence), qui forme le côté 1 de l'arbre.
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
- Les types partagés : `Kind`, `Part`, `Block { text, mark }`, la requête et les événements de modèle, les catégories d'erreur (`Down`, `Fail`, `Lost`, `Auth`, `Limit`), l'usage, les capacités.
- Le trait `Provider`.

**Acceptation** : documenté, sans IO, sans GPUI.

### L2 : Stockage (`memory::store`)
- Flux en segments binaires (`varint len + crc32c + charge utile`), segment actif en ajout seul, scellement en frames zstd avec table des frames et vérification avant renommage.
- Index compacts reconstructibles (main et tree), état des vues `view.bin` (suite des niveaux), écriture atomique.
- Group commit (flusher), verrou par conversation avec reprise d'un verrou orphelin, réparation d'une fin tronquée.
- Banc `disk-report` comparé au format JSONL de référence.

**Acceptation** : tests de crash, de réparation et d'aller-retour octet pour octet ; rapport disque produit.

### L3 : Moteur de mémoire (`memory`)
- Port fidèle de l'implémentation de référence : pages, arbre, files `ready`, `pump`/`starts`, compaction (tâches mot pour mot, règle graduée, 5 essais, note « Too long », plus courte gardée, appel patient, source coupée sur un refus), compacteur de secours, deux vues, `fit`/`merge` (tas sur liste chaînée, `due = (T + 1)/2^l − i`), `reach`, `held`, rendu en blocs, `zoom`, `date`, `whole`, `settle`, branches (vue dérivée du parent).

**Acceptation** : tous les tests de `MEMORY.md` §12 qui ne dépendent pas d'un connecteur réel passent (équivalence avec push sur t = 0..20 000, dent de scie sur 30 000 messages, tailles, fail-safe, ordre, crash, mémoire constante, pages, branches, auto-réparation).

### L4 : Connecteurs (`connectors`)
- API Anthropic (Messages, SSE, `cache_control`, outils, raisonnement), API OpenAI (Responses, SSE, points d'arrêt de cache), alignées sur les formats éprouvés de la référence.
- CLI Claude Code et CLI Codex : session neuve à chaque appel, MCP local, environnement nettoyé, un dossier de config par compte.
- Vol unique du cache, vol unique d'authentification, appels patients, classification des erreurs, usage (tokens, coût, en-têtes de rate limit).

**Acceptation** : tests sur fixtures SSE, et test de cache par rejeu de ≥ 3 000 messages contre un faux Anthropic (tours ≥ 98 %, compactions ≥ 96 %).

### L5 : Moteur applicatif (`engine`)
- Conversations : liste, création, renommage, corbeille, restauration, branches.
- Boucle des tours (`take`, `call`, `settle`, messages transmis entre deux appels d'outils), outils `zoom` et `date`, serveur MCP local.
- Config TOML (connecteurs, clés, défauts), suivi de l'usage, bascule automatique, compacteur et compacteur de secours.
- API par commandes et événements, sur un runtime tokio dédié.

**Acceptation** : tests de bout en bout avec un faux fournisseur (une conversation de bout en bout, bascule de compte, déconnexion puis reconnexion, panne du compacteur pendant un tour).

### L6 : Design system (`ui`)
- Tokens de thème clairs et sombres (espacements multiples de 4, ≤ 5 tailles de texte, un accent, rayons), composants : bouton, bouton icône, info-bulle, popover, toast, champ multi-ligne (sélection, IME, presse-papiers), zone de défilement, jauge.
- Rendu Markdown natif (paragraphes, titres, listes, citations, code en ligne et en bloc, liens, tableaux simples).

**Acceptation** : une galerie de composants capturée en clair et en sombre, puis relue.

### L7 : Application (`app`)
- Fenêtre, barre latérale virtualisée, fil virtualisé avec streaming et auto-défilement conditionnel, composer, Stop qui prend la place d'Envoyer.
- Sélecteur modèle/compte avec jauges, palette de commandes, réglages des connecteurs (ajouter une clé, se connecter à un compte), usage détaillé, inspecteur de mémoire, navigation entre branches, corbeille avec annulation, états vides.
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
- **API** : on suit les formats éprouvés de l'implémentation de référence, sans inventer de champ.
- **Stockage** : la v0 est provisoire ; le gel de la v1 se fera après comparaison de deux variantes mesurées (`STORAGE.md` §7).
