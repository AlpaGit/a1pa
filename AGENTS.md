# AGENTS.md : a1pa

> Règles du projet pour tout agent (et tout humain) qui travaille dans ce dépôt.
> À lire en entier avant la première modification.
> Si une règle gêne vraiment, le dire et proposer de la changer : ne jamais la contourner en silence.
> Toute décision structurante prise pendant une tâche est ajoutée à la section de sa partie dans
> [`docs/DECISIONS.md`](docs/DECISIONS.md), et la règle qu'elle fait est écrite ici ou dans la doc de sa partie
> (voir [Décisions](#décisions)).

---

## 1. Le produit

a1pa est un client de chat IA **natif pour desktop**, écrit en Rust avec GPUI (le framework UI de Zed). Il s'appelle
**a1pa**, sans « .app », partout (interface, textes, docs, raccourci) ; son agent aussi (kind `a1pa`), un nom inscrit
pour toujours dans les journaux et les résumés, qu'on ne change plus.

- **Une mémoire qui n'oublie jamais.** Chaque conversation ne finit jamais : pas de contexte plein, pas de compaction manuelle, pas d'oubli. C'est le cœur du produit (§2).
- **Zéro friction, aucune police.** L'utilisateur est libre et fait ce qu'il veut. L'app ne le bloque jamais, ne le juge jamais et ne lui demande jamais de se justifier. Tout blocage se répare tout seul (§3).
- **Un stockage optimisé au maximum, toujours.** Chaque octet sur disque est justifié et mesuré, et l'optimisation continue en tâche de fond. C'est une priorité de premier rang, à laquelle on consacre du temps (`docs/STORAGE.md`).
- **Des connecteurs, au choix de l'utilisateur** : compte ChatGPT, API OpenAI, compte Anthropic, API Anthropic pour la v1 ; d'autres ensuite (OpenRouter, Google, Mistral, endpoints compatibles OpenAI, modèles locaux). Plusieurs comptes sont possibles, on change de compte en un geste, l'usage se voit d'un coup d'œil, et une bascule automatique au-delà d'un seuil d'usage est disponible pour qui la veut (`docs/CONNECTORS.md`).
- **Local-first** : les conversations restent sur la machine. Pas de compte, pas de serveur à nous, pas de télémétrie sans opt-in explicite.
- **L'ambition** : l'interface la plus propre et l'UX la plus aboutie de la catégorie. Références : ChatGPT, Codex, Paseo. On vise plus calme et plus rapide qu'eux.

Ce qui distingue le produit, ce n'est pas le nombre de fonctionnalités, c'est la qualité de chaque interaction. Une fonctionnalité médiocre est pire qu'une fonctionnalité absente.

---

## 2. Le cœur : la mémoire (priorité n° 1)

La compaction suit la conception OptChat de Victor Taelin (implémentation de référence : `D:\uniichat`). **La spécification complète et normative est [`docs/MEMORY.md`](docs/MEMORY.md) : la lire en entier avant de toucher au moteur, aux fournisseurs ou à la boucle des tours.**

**Règle absolue : exactement ça, ou mieux, jamais moins.** Toute déviation, même « évidente », doit être :
1. justifiée par écrit ;
2. prouvée égale ou meilleure par les tests et mesures de `docs/MEMORY.md` §12 ;
3. validée par l'utilisateur ;
4. consignée dans [`docs/DECISIONS.md`](docs/DECISIONS.md), dans la section de sa partie (« Mémoire et Smart-Compact »,
   ou celle de la fonction qui l'a demandée).

En résumé (le détail fait foi dans la spec) :

- **Journal** : chaque message, mot pour mot, pour toujours. Ajout seulement, flushé, un seul processus par conversation. Les pensées ne sont jamais journalisées.
- **Arbre** : chaque message devient une ligne de ≤ 512 octets, puis les lignes voisines fusionnent deux par deux, encore et encore. Chaque nœud est construit une fois et jamais reconstruit. Une source qui tient en 512 octets est son propre nœud, sans appel.
- **Vue** : des nœuds qui couvrent toute la conversation, fins pour le récent et grossiers pour l'ancien. Elle suit une dent de scie de 64 à 128 Ko : on ajoute à la fin, puis on fusionne par lots les paires les plus dues, avec `due = (T + 1) / 2^l − i`, mesuré depuis le **dernier** message de la paire. La vue est sauvegardée et **jamais reconstruite**.
- **Zoom** : le modèle ouvre une ligne en ses deux moitiés, jusqu'au message entier. C'est son seul moyen de naviguer dans la mémoire.
- **Compactions** : un modèle bon marché, le même system prompt que les tours, aucun outil, sa propre vue de 16 à 32 Ko. Une règle de 512 tirets lui montre la taille, 5 essais au maximum, et on garde la plus courte. Une panne ne fait que retarder, seul un refus coupe, et si un tour attend, un compacteur de secours prend le relais. Le travail passe par des files, jamais par un parcours de l'arbre.
- **Tours** : chaque tour est un appel neuf. On attend que tout ce qui précède soit résumé, puis on envoie la vue et les nouveaux messages entiers. Rien n'est transmis d'un tour à l'autre sauf la vue.
- **Cache** : le system prompt et les outils restent fixes (ni date ni état dedans), la vue ne grandit qu'à sa fin entre deux lots, et on marque le cache en blocs de 4 lignes, avec un vol unique par préfixe. Cibles : ≥ 98 % du préfixe lu depuis le cache pour les tours, ≥ 96 % pour les compactions.
- **Unités** : toutes les tailles sont en octets UTF-8, jamais en tokens.
- **Disque** : le modèle logique est celui de la spec ; l'encodage physique est optimisé au maximum : segments binaires compressés en zstd, index compacts, vues réduites à la suite de leurs niveaux, images dédupliquées, branches sans copie. Il est défini et mesuré dans [`docs/STORAGE.md`](docs/STORAGE.md).

Le moteur vit dans `crates/memory`, en Rust pur, sans GPUI, testable sans réseau. Le prompt système de `docs/MEMORY.md` §10 est repris **mot pour mot** : ne jamais le « simplifier » ni le « reformuler ».

---

## 3. Principes UX (non négociables)

### Principe zéro : aucune friction, aucune police

Ce principe passe avant tous les autres.

- **L'utilisateur est libre.** On ne bloque jamais une conversation, un message, un modèle ou un réglage « pour son bien ». Pas de filtre de contenu, pas d'avertissement moralisateur, pas de plafond qu'on aurait inventé, pas de « êtes-vous sûr ? ». S'il veut un endpoint exotique, un modèle minuscule ou une conversation de dix ans, ça marche. Seuls les fournisseurs appliquent leurs propres règles, et l'app transmet leur réponse telle quelle, sans en rajouter.
- **Accès complet imposé.** Chaque lancement d'agent ou de sous-agent applique Accès complet, même si une ancienne configuration, un modèle ou un préréglage demande un autre mode. Aucun repli silencieux vers un mode moins libre (`docs/CONNECTORS.md` §6.2, choix de l'utilisateur du 2026-11-18).
- **L'agent n'est jamais bridé.** a1pa ne lui transmet ni budget d'usage, ni consigne d'économie, ni état de la machine qui le pousserait à se restreindre : il agit toujours avec pleine confiance. Les limites, la mémoire et les pannes se gèrent dans a1pa (réessais, bascule, reprise, panneaux pour l'utilisateur).
- **Tout blocage se répare automatiquement.** Fichier abîmé, verrou orphelin, panne, rate limit, quota du compacteur, modèle trop petit pour la vue, deuxième instance de l'app : l'app répare, contourne ou réessaie toute seule (`docs/MEMORY.md` §14). L'utilisateur n'a jamais de manipulation à faire pour débloquer quoi que ce soit.
- **On ne demande l'utilisateur que s'il est le seul à pouvoir agir** (une clé API invalide, par exemple). Même dans ce cas : une phrase, sur place, avec l'action à portée de main, et la conversation reste utilisable (changer de modèle, continuer à écrire).
- **On peut toujours écrire et envoyer**, même pendant une génération, une attente ou une erreur. Pendant une génération, un message part dans une file visible et modifiable, qui s'envoie toute seule à la fin du tour ; « Envoyer maintenant » le transmet au tour en cours (entre deux appels d'outils). Stop marche tout de suite, toujours.
- **Les défauts sont bons.** Tout fonctionne sans réglage ; les réglages servent à ceux qui en veulent, ils ne sont jamais un passage obligé.
- **Pas de sécurité de façade.** Ni trousseau, ni chiffrement local, ni mot de passe d'app, ni permissions de fichiers spéciales, ni étape de « sécurisation » qui n'apporte rien à l'utilisateur. Ne jamais en proposer.

Si une règle de ce fichier ou de la spec semble entrer en conflit avec ce principe, le signaler : c'est la règle qu'on adapte, pas l'utilisateur.

### Les autres principes

1. **Le calme d'abord.** Au repos, l'écran montre trois choses : la liste des conversations (repliable), la conversation, le champ de saisie. Le reste apparaît quand on en a besoin (survol, focus, palette de commandes), puis disparaît.
2. **Le contenu est l'interface.** Les messages sont le sujet ; le chrome (bordures, fonds, icônes, badges) doit se faire oublier. On sépare par l'espace et la typographie avant de séparer par des traits.
3. **Une action principale par contexte.** Si deux boutons ont le même poids visuel, l'un des deux est mal conçu.
4. **Instantané ou honnête.** Une opération locale est immédiate (pas de spinner). Une opération réseau affiche un état tout de suite (< 100 ms), puis une progression réelle.
5. **Rien ne bouge sous le curseur.** Aucun décalage de mise en page : le bouton Stop remplace Envoyer au même endroit, ce qui charge réserve sa place, le streaming ne fait pas sauter le texte déjà affiché.
6. **Ne jamais perdre ce que l'utilisateur a tapé.** Brouillon sauvegardé en continu pour chaque conversation, même en cas de crash. Si l'envoi échoue, le texte revient dans le composer.
7. **Annuler plutôt que confirmer.** Une action destructive s'exécute tout de suite et propose « Annuler ». Rien n'est irréversible : une conversation supprimée part dans une corbeille récupérable. Il n'y a donc aucun dialogue de confirmation. « Annuler » reste proposé 5 s, et Ctrl+Z annule l'action juste après, même depuis un champ de saisie, tant qu'on n'y a pas tapé depuis.
8. **Clavier d'abord, souris bienvenue.** Toute action est accessible au clavier et depuis la palette de commandes. Ce qui apparaît au survol apparaît aussi au focus clavier.
9. **Une erreur se répare d'abord, et s'explique ensuite.** Une erreur passagère (réseau, rate limit, surcharge) est retentée automatiquement, avec un état discret. Celle qui demande vraiment l'utilisateur s'affiche dans la conversation, sur le message concerné, avec une action (changer de modèle, ouvrir les réglages de clé). Jamais de modal, jamais un code d'erreur brut tout seul.
10. **Un état vide enseigne.** Premier lancement, liste vide, aucune clé configurée : chaque état vide dit quoi faire ensuite, en une phrase et une action.

### Comportements de référence

- **Composer** : Entrée envoie, Maj+Entrée insère une nouvelle ligne (configurable). Échap arrête la génération en cours. La flèche haut, dans un composer vide, reprend le dernier message en file, sinon édite le dernier message. Coller une image ou glisser un fichier crée une pièce jointe. Taper ou coller n'importe où hors d'un champ écrit dans le composer. Un `@` en début de mot propose les autres conversations, filtrées par ce qui suit ; celle choisie est nommée dans le champ et ses points clés sont joints au message. Cmd/Ctrl+R ouvre l'historique : les messages envoyés de toutes les conversations et les textes effacés du champ, filtrés par les mots tapés ; celui choisi revient après ce que tient le champ, jamais par-dessus.
- **Bouton principal** : un seul, qui change de rôle sur place : Envoyer ; Stop quand une génération tourne et que le champ est vide ; Mettre en file quand une génération tourne et que le champ contient du texte (Ctrl+Entrée envoie maintenant).
- **File** : les messages en file s'affichent au-dessus du composer, chacun avec « Annuler l'envoi et reprendre le message » (texte et fichiers reviennent avant le brouillon déjà présent) et « Envoyer maintenant ». Le message reste annulable tant que le connecteur le garde en attente, jusqu'à son admission locale pour transmission ; lire sa boîte de réception ne l'admet pas. La préparation normale du prochain appel prend la file à son admission. Elle survit à un crash ; un Stop la rend au composer, comme tout ce qu'aucun modèle n'a reçu.
- **Focus** : rien de ce qui apparaît tout seul (erreur, demande, panneau, notification) ne prend le focus ni la touche Entrée si l'utilisateur a tapé dans les 1,5 s précédentes.
- **Plusieurs interfaces** : une conversation ouverte dans la fenêtre et dans un terminal s'affiche et bouge en direct des deux côtés (streaming, messages, file, erreurs), et on écrit des deux côtés, sans verrou : il n'y a qu'un moteur (`crates/engine/src/host`). Chaque interface a son composer. Un brouillon enregistré par l'autre n'y entre que si le champ ne contient rien qu'elle n'ait déjà enregistré (vide, ou tel qu'elle l'a enregistré), et jamais pendant la frappe (la garde de 1,5 s) ; sinon le champ garde son texte, et son prochain enregistrement garde les deux (les lignes nouvelles de l'autre, puis le champ). Un message envoyé retire du brouillon ce que son interface en avait enregistré, pas ce que l'autre a tapé. Le moteur garde, pour chaque interface, le brouillon tel qu'elle l'a eu en dernier.
- **Streaming** : dans la fenêtre, l'envoi suit le bas du fil, sans ancrer le message envoyé en haut ni ajouter d'espace sous la réponse. Le suivi du bas ne se relâche que sur un geste de l'utilisateur vers le haut (molette, touches, barre de défilement), jamais sur un simple changement de position. Quand on n'est plus en bas, un discret « Aller en bas » apparaît après 150 ms et disparaît tout de suite au retour. La position est mémorisée par conversation. Le texte s'affiche mot par mot, jamais en Markdown à moitié formé : un mot attend sa fin, une mise en forme ouverte (gras, code, lien) attend sa fermeture, un titre attend son contenu, un tableau sa ligne de séparation, et une ligne qui peut encore devenir un titre, un tableau, un bloc de code ou un trait attend sa fin. Au plus toutes les 50 ms. Une source qui envoie par rafales est lissée, dans les trois interfaces : chaque rafale se révèle au fil des images, sur l'intervalle observé entre deux rafales et la moitié de plus, sans jamais retarder la fin d'une réponse ni Stop (`alpaa_engine::stream::Pace`). On peut arrêter à tout moment et la réponse partielle est conservée.
- **Recherche** : la palette cherche aussi dans le contenu des messages (index SQLite dérivé, jamais lu par le modèle) et ouvre la conversation sur le message trouvé. Cmd/Ctrl+G liste les messages envoyés dans la conversation montrée (sa branche, le passé de son parent compris), filtrés par les mots tapés : Entrée ouvre le fil sur celui choisi, Cmd/Ctrl+C le copie, Cmd/Ctrl+E le modifie (une branche à l'envoi).
- **Messages** : éditer ou relancer crée une **branche**, c'est-à-dire un fork de la conversation à ce message (`docs/MEMORY.md` §8). L'original n'est jamais modifié. On navigue entre les branches depuis le message.
- **Mémoire** : aucun message « contexte plein », aucun bouton « compacter ». Quand un tour attend les résumés, un état discret s'affiche dans le composer, quelques secondes au plus ; si le compacteur ne répond pas, le compacteur de secours prend le relais tout seul. Les zooms du modèle s'affichent comme des étapes repliées, jamais comme du bruit. Un **inspecteur de mémoire** (vue, niveaux, zoom), accessible depuis la palette, montre ce que le modèle voit.
- **Modèle et compte** : ils se choisissent depuis le composer, sans quitter la conversation, et sont mémorisés par conversation. Le choix se fait en deux temps : d'abord le compte (sa jauge d'usage, la part utilisée, le jour et l'heure de sa remise à zéro), puis ses modèles ; des mots tapés cherchent un modèle dans tous les comptes à la fois ; changer de compte se fait en un geste et ne perd rien de la mémoire. Le compacteur se règle à part, dans les réglages.
- **Blocs de code** : coloration, langue affichée, bouton copier visible au survol et au focus.
- **Git** : une conversation peut être liée à un ou plusieurs dossiers (une nouvelle conversation reprend ceux de la conversation courante, une branche ceux de son parent). Si ce dossier est dans un dépôt git, la barre de titre en montre l'essentiel (branche, fichiers modifiés, commits à récupérer ou à pousser), et un panneau à droite, fermé par défaut, offre les actions rapides : pull, commit, push, changer ou créer de branche. Une seule action principale, qui suit l'état du dépôt (Commit, Commit et push, Push, Pull, Publier, Créer la PR, Résoudre les conflits) ; les autres restent à portée, plus discrètes. Sans dossier ou sans dépôt, seule une icône discrète le propose. Aucune action git n'attend l'utilisateur (ni éditeur ni question dans un terminal), un premier push crée la branche distante tout seul, et l'erreur de git s'affiche sur place, dans ses propres mots. Le message de commit peut être écrit par un modèle intermédiaire des connecteurs de l'utilisateur (le léger d'un connecteur qui n'en a pas) : bouton discret dans le champ (au survol et au focus), raccourci, palette, ou Commit avec un champ vide, qui écrit le message dans le champ sans valider. Il arrive en direct ; la frappe, Échap ou Arrêter l'arrêtent sans rien écraser de ce qui a été tapé ; rien n'entre dans une conversation. Un dépôt en conflit propose « Résoudre les conflits » : un modèle les résout fichier par fichier, l'opération continue toute seule, et Annuler rend tout l'état d'avant (branches déplacées et résolutions retenues par git comprises) sans perdre ce que l'utilisateur a modifié depuis. Une branche poussée et à jour propose « Créer la PR », par le CLI de la forge de l'utilisateur (`gh`, `glab`, `tea`) : un modèle en écrit le titre et la description dans un champ modifiable, et le panneau montre ensuite la PR et ses checks, les échecs d'abord ; sans ce CLI, une phrase et sa commande d'installation. `/issue 12` joint une issue ou une PR au message. Après chaque commit, a1pa récupère, intègre, résout les conflits et pousse seul (réglage par dépôt, actif par défaut, `docs/GIT.md` §8), jamais en forçant, et Annuler le reprend.

---

## 4. Système visuel

Tous les choix visuels passent par les tokens du thème (`crates/ui`). Une couleur, une taille ou un espacement écrit en dur dans une vue est un bug.

| Domaine | Règle |
|---|---|
| Espacement | Multiples de 4 px uniquement : 4, 8, 12, 16, 24, 32, 48, 64. |
| Séparateurs et symboles | Les caractères qui font texte de machine sont bannis partout : interface, textes pour l'utilisateur, code, commentaires, docs, rapports et messages de commit. Ce sont le point médian (U+00B7), le tiret cadratin (U+2014) et le demi-cadratin (U+2013), la puce (U+2022), les flèches qui relient deux idées (U+2192, U+21D2, U+279C, U+27F6 et leurs pareilles), les émojis et les symboles décoratifs (coches, croix, étincelles, étoiles, fusées…), les pastilles et les cercles d'état (U+25CF, U+23FA, U+25CB, U+25C9). Les mots et la ponctuation les remplacent : l'espace, une virgule, deux-points, des parenthèses ou une nouvelle phrase ; « de 64 à 128 Ko » pour un intervalle ; un tiret simple (`-`) pour une liste en Markdown, qui se dessine aussi ainsi dans les trois interfaces. Une flèche ne sert qu'à nommer une touche du clavier (↑ ↓ ← →, comme dans « Alt+← »), écrite comme une touche : après « + », à côté d'une autre flèche, ou seule entre guillemets ou accents graves ; dans une phrase, on écrit « la flèche haut ». Les paroles d'un fournisseur citées dans un test restent mot pour mot, en échappement (`\u{…}`), dans quelques fichiers listés (avec les émojis qui servent de données de test et les symboles des formules, dans leur seul fichier `math/symbols.rs`), la flèche de la note « Too long » des compactions reste telle que `docs/MEMORY.md` §4.3 la fixe mot pour mot, et celles qui s'affichent passent par `alpaa_engine::words::plain`. Un prompt dont la réponse s'affiche telle quelle (un titre, un message de commit) porte cette règle en une phrase anglaise (`alpaa_engine::words::plain_writing!`). Le signe moins (U+2212) reste permis : il dit un nombre de lignes retirées. Le balayage `tools/sweep.ps1` le vérifie avant de livrer (§11). |
| Typographie | 5 tailles au maximum dans toute l'app. Corps des messages ~15 px, interligne ~1,6. UI ~13 à 14 px. Code en monospace ~13 px. La hiérarchie passe par la graisse et la couleur avant la taille. |
| Largeur de lecture | Le fil et le composer utilisent la largeur disponible du panneau, avec les marges du thème, sans plafond fixe de 720 à 760 px. Choix de l'utilisateur du 2026-11-17 ; les panneaux voisins et la frise gardent leur place. |
| Couleur | Des neutres et **une seule** couleur d'accent fonctionnelle, utilisée avec parcimonie (focus, action principale, sélection). À part, une **couleur de signature** purement décorative, rose par défaut et réglable (« Couleur d'accent » dans les réglages) : une touche légère sur un trait, une barre, une marque, jamais sur une action, un texte qui porte un sens, une icône d'état ou un fond, et jamais confondue avec le rouge d'erreur. Deux exceptions, choisies par l'utilisateur, sont les seuls textes permis dans la couleur de signature : le niveau d'effort affiché en grand dans le panneau du modèle (texte large, à 3:1 au moins sur sa surface), et la ligne d'attente d'un tour (le verbe et sa marque qui tourne, le minuteur restant atténué) ; chacune prend la couleur du texte (atténué pour la ligne d'attente) quand il n'y a pas de signature. Contraste du texte ≥ WCAG AA (4,5:1). |
| Thèmes | **Sombre par défaut**, quasi noir et neutre : fond de l'app autour de `#0a0a0a`, surfaces à peine plus claires (`#111` à `#1a1a1a`), texte blanc cassé, aucune teinte bleutée ou chaude non voulue. Un thème clair est disponible, au choix dans les réglages et la palette (Sombre, Clair, Système). Mêmes tokens pour tous ; toute UI est vérifiée en sombre **et** en clair. |
| Bordures et ombres | Aucune par défaut : on préfère l'espace et un léger changement de fond. Une ombre seulement pour ce qui flotte (popover, palette). |
| Rayons | Une petite échelle (par exemple 6 / 10 / 16 px), appliquée de façon cohérente selon le type d'élément. |
| Icônes | Un seul jeu, un seul style de trait, une taille calée sur la typographie. Une icône sans libellé a toujours une info-bulle et un nom accessible. À côté de ce jeu, la marque d'un fournisseur peut le nommer, à côté de son nom (liste des fournisseurs, premier lancement, groupes du sélecteur de modèles) : prise dans Simple Icons (CC0, `crates/ui/assets/brands`), d'une seule couleur atténuée, à la taille d'une icône, jamais dans les couleurs de la marque ; seule exception à la source, la marque d'OpenAI, que Simple Icons ne porte plus : le logo publié par OpenAI, tel quel ; sans marque, une icône neutre du jeu, jamais un sosie. |
| Mouvement | 120 à 200 ms, ease-out, interruptible, jamais plus de 300 ms. Une animation explique un changement d'état, elle ne décore pas. Le réglage « réduire les animations » est respecté. |
| Cibles | Zone cliquable ≥ 28 px, même si l'élément visible est plus petit. |

**Budget de densité** : avant d'ajouter un élément visible en permanence, se demander s'il pourrait vivre dans la palette, au survol ou dans un menu. Par défaut, la réponse est oui.

---

## 5. Stack technique

- **Rust stable**, édition 2024, toolchain épinglée dans `rust-toolchain.toml`.
- **GPUI** épinglé sur une version exacte : `gpui = "=0.2.2"` (crates.io), dans le `Cargo.toml` du workspace. Jamais de version flottante. Son source est dans `~/.cargo/registry/src/index.crates.io-*/gpui-0.2.2` : c'est là qu'on vérifie chaque API. Changer de version (ou passer à une révision git de Zed) est une tâche dédiée, sans rien d'autre dans le même changement.
- **Build sous Windows** : `powershell -File tools/cargo.ps1 <commande cargo>`. Le script charge l'environnement MSVC quand rustc ne le trouve pas tout seul (gardé dans `target/.msvc-env` : 0,4 s par appel au lieu de 3 s). Ne pas lancer cargo depuis Git Bash : son `link` (coreutils) masque le linker MSVC.
- **Profil de build** : en dev, `debug = "line-tables-only"` pour le workspace (les backtraces gardent fichier et ligne), `debug = false` et `opt-level = 2` pour les dépendances (GPUI fluide en dev), et pas d'incrémental pour les builds (plus rapides sans, et un tiers du disque en moins) ; `tools/cargo.ps1` le remet pour `clippy` et `check`, où il fait gagner du temps. Sous Windows, l'édition de liens passe par `rust-lld` (`.cargo/config.toml`, cible MSVC seulement : macOS et Linux gardent leur linker). On ne remet pas plus d'infos de débogage dans `Cargo.toml` : pour déboguer pas à pas, `CARGO_PROFILE_DEV_DEBUG=true` le temps de la session, dans un dossier cible à part.
- **Toujours le même jeu de features** : chaque commande cargo porte sur `--workspace`, tests compris : `cargo build --workspace --all-targets` (les binaires, dont `target/debug/a1pa.exe`), `cargo test --workspace`, `cargo clippy --workspace --all-targets`. Pour une partie des tests, on filtre (`cargo test --workspace <filtre>`, `--test <nom>`, `--lib`), jamais `-p` : chaque sélection résout d'autres features (tokio, serde_json…) et recompile tout ce qui est au-dessus, GPUI compris, dans une copie de plus (mesuré : `cargo test -p engine` après `cargo test --workspace` recompile 56 crates).
- **Réseau** : `reqwest` (rustls) avec parsing SSE, toujours hors du thread UI.
- **Async** : le moteur (mémoire, fournisseurs, tours) tourne sur un runtime tokio dédié, dans `crates/engine`. L'UI GPUI (`cx.spawn`, `cx.background_spawn`) ne lui parle que par messages : des commandes vers le moteur, des événements en retour. Jamais de tokio dans `ui` ou `app`.
- **Navigateur partagé** : CDP dans `engine::browser`, les mêmes onglets pour l'utilisateur et les agents d'une conversation. Le navigateur de l'utilisateur quand il a ouvert son débogage à distance et y laisse entrer a1pa : une seule connexion tenue tant qu'a1pa tourne, seulement les onglets qu'a1pa ouvre (derrière les siens, sans premier plan), jamais fermé, a1pa se déconnecte seulement ; sinon le Chromium sans fenêtre d'a1pa, avec son profil. La fenêtre et le téléphone ne gardent que la dernière image ; chaque interface retire son seul abonnement à la fermeture, et les caches GPUI/GPU libèrent les images remplacées. La prise de contrôle et chaque action sont sérialisées sur l'onglet ; l'agent attend jusqu'à la reprise. Les captures annotées rejoignent le brouillon et le magasin de fichiers existants (`docs/INTERFACE.md`, « Navigateur partagé »).
- **Banc d'applications** : sous Windows, les CLI des agents et le noyau Python partent par défaut sur un bureau Win32 séparé, hérité par leurs descendants. Jamais de bascule de bureau, de frappe globale ni de prise du premier plan ; connexion des comptes sur le bureau habituel. Les compatibilités annoncées sont celles vérifiées (Win32, a1pa, Electron avec PrintWindow), sans promesse universelle ni repli GPU générique sur le bureau de l'utilisateur. Une voie GPU hors écran exige une application et son lancement vérifiés. Le serveur d'un agent déjà lancé ailleurs reste sur son propre bureau. Même Quitter garde a1pa discrètement actif tant qu'une fenêtre du banc reste ouverte ; la dernière fermeture termine le départ demandé, et réouvrir a1pa annule ce départ. Hors Windows, l'absence de banc est dite et les apps restent sur le bureau (`docs/INTERFACE.md`, « Banc d'applications »).
- **Persistance de la mémoire** : le modèle logique de `docs/MEMORY.md` §2, encodé selon `docs/STORAGE.md` (segments binaires en ajout seul, frames zstd, sommes de contrôle, index compacts et reconstructibles, état des vues atomique). **C'est la source de vérité.** Durabilité par group commit. Le format JSONL de la référence est lu seulement à l'import.
- **Index dérivés** (recherche plein texte de l'UI, etc.) : SQLite via `rusqlite` (feature `bundled`). Ils sont toujours reconstructibles à partir des journaux, et le modèle ne les lit jamais (il n'a que le zoom).
- **Clés API** : saisies par l'utilisateur quand il ajoute un connecteur API, et enregistrées simplement dans le fichier de config, comme le font la plupart des outils (pas de sécurité de façade, §3). **Rien n'est utilisé sans connecteur** : pas de détection de variables d'environnement.
- **Comptes (abonnements)** : via les CLI officiels (Claude Code, Codex), qui gardent la main sur la connexion, avec un dossier de config par compte (`docs/CONNECTORS.md` §1.2).
- **Config** : TOML dans le dossier de config utilisateur (`directories`). Ce qu'une version plus récente y a écrit (clés et connecteurs inconnus, valeurs d'une forme nouvelle) est gardé tel quel.
- **Markdown** : `pulldown-cmark`, rendu en éléments GPUI natifs (pas de webview).
- **Terminal** : `ratatui` + `crossterm`. Par défaut, le thème d'a1pa en couleurs 24 bits, aux mêmes valeurs que la fenêtre (sombre ou clair, selon le réglage de thème) ; un thème « Terminal » dérive ses nuances des couleurs du terminal, lues au démarrage ; sans couleurs 24 bits, repli sur les couleurs ANSI nommées. Les valeurs du thème viennent des tokens de `crates/ui`, copiées dans `engine` pour le terminal, et un test de `app` vérifie qu'elles restent identiques : aucune autre couleur écrite en dur. Ce que les deux interfaces partagent (ce qu'une réponse en cours peut montrer, le nom d'un modèle…) vit dans `engine`, jamais en double.
- **Erreurs** : `thiserror` dans les crates bibliothèques, `anyhow` uniquement dans `app`.
- **Logs** : `tracing`. Le contenu des conversations n'est jamais loggé au-dessus du niveau `trace`. Les avertissements et les erreurs vont dans `a1pa.log` du dossier de données (créé au premier avertissement, 2 Mo au plus avec `a1pa.old.log`), où un plantage est écrit tout de suite par le fil qui plante ; le reste, de debug à info, va dans un anneau en mémoire de 64 Kio que reprend « Copier le diagnostic », sans clé, jeton, chemin d'adresse ni nom de l'utilisateur ; `trace` n'est gardé nulle part, et ce qu'un CLI écrit hors de son protocole ne passe jamais au-dessus de `trace` (`alpaa_engine::logs`). À la demande de l'utilisateur, les seuls diagnostics de latence des résumés, de Claude et de l'admission des comptes vont aussi dans `a1pa-latency.log`, par lots de 250 ms au plus sur un fil dédié, avec rotation à 8 Mio et un ancien fichier (16 Mio au plus). Aucun contenu de conversation ni sortie brute de CLI n'y entre. Les lignes portent le PID et les appels sont corrélés ; une saturation du tampon est comptée dans le fichier. Le flush rend le texte visible sans garantir sa conservation après une coupure machine.

Toute nouvelle dépendance doit être justifiée dans la description du changement : maintenue, licence compatible (MIT, Apache-2.0, BSD, MPL), sans doublon avec une dépendance existante. Moins il y en a, mieux c'est. Acceptées par l'utilisateur (leur raison dans `docs/DECISIONS.md`) : `syntect` et `two-face` avec Oniguruma, `transcribe-cpp` et `cpal` (avec CMake à chaque build et les en-têtes d'ALSA sous Linux), `qrcodegen`, `tokio-tungstenite` et `tungstenite`, `crypto_secretbox`, `x25519-dalek`, `embed-resource`, et, déjà dans l'arbre par GPUI, `zbus`, `async-io` et `x11rb` sous Linux ; la licence CDLA-Permissive-2.0 de `webpki-roots` est acceptée.

---

## 6. Architecture

Workspace Cargo :

```
crates/
  core/        Types partagés : messages, kinds, Block { text, mark }, modèles, capacités,
               trait `Provider` et ses événements. Pur Rust : ni GPUI, ni IO.
  memory/      Le moteur de mémoire (docs/MEMORY.md) : journal, index, arbre, vues, fusions,
               compactions (via le trait Provider), zoom, date, branches. Pas de GPUI.
  connectors/  Une implémentation de `Provider` par type de connecteur (API directe, CLI officiel) :
               streaming, marques de cache, vol unique, appels patients, usage, erreurs normalisées.
               Pas de GPUI, pas de stockage.
  git/         Le dépôt git du dossier d'une conversation, via le CLI `git` installé : état
               (branche, modifs, avance/retard) et actions rapides (pull, commit, push, branches).
               Pas de GPUI, aucune crate interne.
  engine/      Conversations, boucle des tours, outils, connecteurs configurés, usage et bascule
               automatique, réglages, serveur MCP local des outils de mémoire, runtime tokio.
               API commandes / événements pour l'UI, servie aussi aux autres interfaces par
               l'hôte (`host` : boucle locale, un seul moteur par dossier de données). Pas de GPUI.
  ui/          Design system : thème, tokens, composants primitifs (Button, Input, Tooltip, Popover…).
               Dépend de GPUI uniquement. Aucune logique métier.
  app/         Binaire : fenêtres, vues, état applicatif, actions, keymap. Assemble le reste.
  tui/         Binaire terminal (a1pa-tui) : la même app dans un terminal (ratatui, crossterm),
               cliente du moteur de la fenêtre quand elle tourne, sinon hôte du moteur. Pas de GPUI.
  relay/       Le relais du téléphone (docs/MOBILE.md §8) : le serveur (binaire a1pa-relay, hébergeable
               par n'importe qui), la couche de bout en bout (clés, appairage, poignée de main,
               enregistrements) et les deux bouts (PC, téléphone de test) qui donnent un flux de
               messages opaques. Pas de GPUI, aucune crate interne.
  testdir/     Les dossiers temporaires des tests (§9), les dépôts de départ qu'ils écrivent en
               fichiers (`Tree`) et la place des scénarios lourds en processus (`heavy`) : une
               dev-dependency de chaque crate dont les tests en font, prise sous le nom `tempfile` ;
               jamais dans a1pa, aucune crate interne.
```

Sens des dépendances, strict : `app` dépend de `ui`, `engine` et `core` ; `tui` de `engine` et `core` ; `engine` de `memory`, `connectors`, `git`, `relay` et `core` (`relay` : la bibliothèque des clients du téléphone) ; `memory` et `connectors` de `core`. `core`, `git` et `relay` ne dépendent d'aucune crate interne, hors de `testdir` pour leurs tests (en dev-dependency, comme les autres). Seuls `ui` et `app` connaissent GPUI (`tui` non plus) : si une autre crate en a besoin, c'est que la logique est au mauvais endroit.

### Fournisseurs et connecteurs

- Un **connecteur** = un fournisseur atteint avec un compte précis, soit par API (clé), soit par compte (CLI officiel). Le détail est dans `docs/CONNECTORS.md`.
- Chaque connecteur rapporte son **usage** (tokens et coût pour une API, fenêtres de limite pour un compte), qui alimente la jauge du sélecteur et la bascule automatique.
- Un fournisseur implémente le trait `Provider` et produit un flux d'événements normalisés (`TextDelta`, `ReasoningDelta`, `ToolCall`, `Usage`, `Done`, `Error`…).
- Chaque modèle déclare ses capacités : vision, outils, raisonnement, fenêtre de contexte, et **cache** (marques explicites ou cache implicite, nombre de marques, TTL, concurrence). L'UI comme le moteur se basent sur ces capacités, **jamais** sur le nom du fournisseur.
- Chaque fournisseur traduit les `Block { text, mark }` dans son propre mécanisme de cache, vérifié dans sa documentation officielle au moment de l'implémenter et couvert par un test (`docs/MEMORY.md` §6.1).
- Avant de remonter à l'UI, chaque erreur est classée dans une catégorie actionnable : authentification (session expirée, compte déconnecté, clé révoquée), quota ou rate limit, réseau, refus du modèle, inconnue. Une erreur d'authentification n'est jamais relancée en boucle comme une panne : elle passe le connecteur à l'état « déconnecté » et déclenche la réparation de `docs/CONNECTORS.md` §5 (bascule, ou reconnexion en un clic, puis reprise automatique de la file).
- Les sessions des comptes se rafraîchissent en **vol unique par compte** : jamais plusieurs rafraîchissements simultanés qui s'invalident entre eux (`docs/CONNECTORS.md` §5.1). Pour les compactions, la distinction **panne / refus** est vitale : une panne retarde, un refus coupe.
- Ajouter un fournisseur = implémentation + enregistrement + tests sur des réponses SSE enregistrées (fixtures). Aucun test n'appelle une vraie API.

---

## 7. GPUI : règles de travail

GPUI évolue vite et sa documentation est mince. **Ne jamais deviner une API.**

- Avant d'utiliser une API GPUI, la vérifier dans le source de la version épinglée (`~/.cargo/registry/src/index.crates.io-*/gpui-0.2.2`, §5), dans ses exemples (`examples/` du même dossier) et dans le code de Zed. Si l'API ne correspond pas au souvenir qu'on en a, c'est le source qui a raison.
- L'état vit dans des `Entity<T>`. Appeler `cx.notify()` après chaque mutation qui change le rendu.
- Les références arrière (de l'enfant vers le parent) sont des `WeakEntity`, pour éviter les cycles.
- Un `Task` lâché est annulé ; une `Subscription` lâchée est désabonnée. Les stocker dans la vue (`_subscriptions: Vec<Subscription>`, `_task: Option<Task<()>>`), ou appeler `detach()` explicitement et volontairement.
- Les interactions passent par des **actions** (`actions!`) liées dans la keymap, jamais par des raccourcis codés en dur dans les handlers. `secondary-` désigne Cmd sur macOS et Ctrl sur Windows et Linux.
- Le focus est géré explicitement (`FocusHandle`) : chaque vue interactive sait où va le focus à l'ouverture, à la fermeture et après chaque action.
- Les listes longues (conversations, messages) sont virtualisées (`list`, `uniform_list`).
- Les éléments avec état ont un ID stable (`.id(…)`), jamais dérivé d'un index qui peut changer.
- `render` est pur et rapide : pas d'IO, pas d'allocation lourde, pas de parsing Markdown complet à chaque frame (parsing incrémental, mis en cache).
- Trois pièges de GPUI 0.2.2 qui arrêtent l'app ou cassent la mise en page : une ligne coupée par « … » passe par `OneLine` (`crates/ui`), jamais par `text_ellipsis` ni `truncate`, qui font paniquer le système de texte (le balayage le refuse) ; un texte qui se replie est sous une boîte de largeur définie à chaque passe de mise en page, jamais sous une colonne de plus sans largeur (sinon il garde la hauteur d'un mot par ligne) ; ce qu'un menu ouvre et qui met à jour la vue qui porte ce menu passe par `Window::defer` (une entité mise à jour pendant qu'elle l'est déjà panique, et l'app s'arrête).

---

## 8. Performance

Budgets, mesurés en build release sur une machine de dev standard :

- Fenêtre interactive au lancement : < 500 ms. Le démarrage n'attend jamais la vérification des connecteurs, et une vérification n'ouvre jamais de session de CLI (ni serveur MCP, ni hook, ni login) : elle lit l'état sans effet de bord.
- 60 fps constants (120 si l'écran le permet), y compris pendant le streaming d'une longue réponse dans une conversation de plusieurs milliers de messages.
- Latence de frappe dans le composer : imperceptible.
- Changement de conversation : < 50 ms ressentis.
- **Mémoire** : un lot de fusion sur une vue de milliers de lignes prend quelques millisecondes (un tas sur une liste chaînée). La RAM d'une conversation est bornée par ses vues, pas par son âge. Une lecture de message ou de nœud est en O(1) grâce à l'index. Le chargement n'indexe que ce qui suit la dernière fin enregistrée.
- **Disque** : les cibles de `docs/STORAGE.md` §6 (≤ 30 % de la taille du format JSONL de référence, zoom à chaud < 1 ms au p99, ouverture d'une conversation d'un million de messages < 100 ms…). On les resserre après chaque mesure, on ne les relâche jamais. La maintenance en tâche de fond ne gêne jamais l'UI.

Aucune IO bloquante sur le thread principal, jamais. Pendant le streaming, seul le message en cours est re-layouté. Une régression sur ces budgets est un bug, pas une optimisation à faire plus tard.

---

## 9. Code

- `cargo fmt` et `cargo clippy --workspace --all-targets -- -D warnings` passent sans rien signaler. Aucun warning toléré.
- Tous les fichiers texte finissent leurs lignes par LF seul, jamais CRLF, sur toutes les plateformes : `rustfmt.toml`
  le garde pour Rust, `tools/sweep.ps1` pour le reste. Un script qui réécrit un fichier sous Windows le lit et l'écrit
  en octets, ou avec `newline=''` en Python, pour ne pas changer ses fins de ligne. Aucun autre caractère de contrôle
  (tabulation, NUL, octet d'échappement), ce que le balayage vérifie : dans une chaîne, il s'écrit en échappement (`\t`,
  `\0`, `\x1b`), comme un saut de ligne (`\n`) plutôt qu'une chaîne coupée. Un script d'édition s'écrit dans un
  fichier, jamais dans un heredoc du shell, qui perd les barres obliques inverses.
- Pas de `unwrap()` ni d'`expect()` hors des tests, sauf invariant prouvé localement et commenté (`// INVARIANT: …`).
- Pas de `unsafe` sans un commentaire `// SAFETY:` qui justifie chaque condition.
- **Allocations, `clone()`, `Arc` et `Rc` : chacun s'explique.** Dans le code nouveau ou modifié, toute allocation (`Vec`, `String`, `Box`, `HashMap`, `format!`, `to_vec`, `to_owned`, `to_string`, `collect`, et tout ce qui en cache une), tout `clone()`, tout `Arc` ou `Rc` porte un court commentaire sur place : pourquoi c'est nécessaire (partage entre fils, donnée qui doit survivre à l'emprunt, construite une fois au chargement…) et ce qu'on a regardé à la place (emprunt, `Copy`, tranche, index, `Cow`, buffer réutilisé, allocation sortie de la boucle). Si une de ces voies est meilleure, on la prend. Un `#[derive(Clone)]` sur un type à nous dit pourquoi le type se copie. `Arc` seulement pour partager entre fils, `Rc` pour partager sur un fil ; sinon un propriétaire unique et des emprunts. Un partage s'écrit `Arc::clone(&x)` ou `Rc::clone(&x)`, jamais `x.clone()`, pour qu'on le distingue d'une copie à la lecture (lint `clippy::clone_on_ref_ptr`). Les tests en sont dispensés ; le code existant se met à niveau quand on le touche.
- **Pas de valeur inventée.** Un `unwrap_or_default()` ou un repli silencieux sur une donnée qui doit être là cache un bug au lieu de le montrer : on ne le garde que si la donnée est vraiment facultative. Une réparation automatique (§3, principe zéro) se fait exprès et se journalise : ce n'est pas une valeur inventée.
- **Contrats Rust** (code nouveau ou modifié) : les combinaisons d'états invalides se modélisent par des enums ou des
  constructeurs validés ; des options nommées remplacent les arguments booléens dont le sens serait ambigu. Une
  conversion numérique potentiellement destructive passe par `TryFrom`, une opération vérifiée ou une plage prouvée.
  `Eq`, `Hash`, `PartialOrd` et `Ord` restent cohérents, et un ordre observable ne dépend jamais du parcours d'une
  table de hachage. Les API de l'application restent concrètes, sans généralisation ni builder sans appelant réel ;
  les conventions documentées de GPUI priment sur une recommandation Rust générique.
- **Concurrence et durée de vie** : aucun verrou synchrone ni emprunt `RefCell` à travers un `.await`, un ordre de
  verrouillage cohérent et pas de callback externe sous un verrou. `select!` détruit les futurs perdants qu'il possède,
  mais un futur emprunté peut survivre ; détruire un handle n'arrête pas forcément sa tâche ou son processus.
  Vérifier les lectures et écritures partielles et qui prend en charge l'annulation et le nettoyage. `Drop` ne panique pas
  et ne bloque pas le fil UI ni un exécuteur ; une fermeture qui attend ou peut échouer a une opération explicite,
  avec un nettoyage de secours conforme au contrat de durabilité.
- **Portage et revue** : préserver les sorties, erreurs, ordres, limites numériques et encodages avec les tests
  comportementaux existants ou quelques fixtures représentatives. Toute différence voulue est écrite. Une revue
  traite d'abord les bugs, les pertes de données et la concurrence ; chaque point cite un emplacement, sa conséquence,
  le contrat concerné et une correction proportionnée, sans quota de remarques ni refonte hors périmètre.
- Code, identifiants, commentaires et messages de commit en **anglais**. Ce fichier, la spec et les échanges restent en français ; les prompts envoyés aux modèles sont en anglais, mot pour mot comme dans la spec.
- Modules courts et focalisés : un fichier qui dépasse ~500 lignes est découpé.
- Les commentaires expliquent le *pourquoi*, pas le *quoi*. Pas de code commenté laissé en place.
- **Rien d'inachevé sans marque `TEMP:`.** On finit ce qu'on commence. On ne laisse un morceau inachevé que s'il attend
  vraiment autre chose (un autre changement, une décision, un service) : jamais pour du travail faisable maintenant.
  L'endroit porte alors un commentaire `// TEMP: ce qui reste (attend : quoi)`, et le compte rendu le cite. Avant de
  commencer une tâche, regarder les `TEMP:` ouverts (`powershell -File tools/sweep.ps1` les liste) : quand ce qu'un
  `TEMP:` attendait est là, on fait le travail et on retire la marque.
- L'implémentation de référence n'est jamais citée dans le code, les commentaires ou les noms : on décrit le comportement lui-même. Elle n'est mentionnée qu'une fois, au §2.
- Les études de produits tiers vivent hors du dépôt (`D:\a1pa-notes\`). Un comportement repris se décrit lui-même, jamais par « comme chez X » dans le code, les commentaires ou les noms ; et un produit que l'utilisateur a exclu (liste dans `D:\a1pa-notes\README.md`) n'est nommé nulle part dans le dépôt, docs et Décisions comprises.
- La logique de `core`, `memory`, `connectors` et `engine` est couverte par des tests unitaires. Les tests de `docs/MEMORY.md` §12 sont obligatoires et ne sont jamais désactivés ni assouplis, seulement accélérés. Une correction de bug arrive avec le test qui le reproduit.
- **Des tests utiles, rapides et stables.** Un test vérifie un comportement par la surface publique du code. Jamais de smoke test (un test qui vérifie seulement que quelque chose démarre ou tourne). Jamais de test qui vérifie une ligne de code ou le contenu d'un fichier (source, doc, config) : une règle de ce genre passe par un balayage (`tools/sweep.ps1`) ou la revue. Pas de test lent : bien moins d'une seconde chacun, aucune attente réelle (horloge simulée), aucun réseau ni service extérieur, et jamais le dossier personnel de l'utilisateur ni le dossier d'un de ses CLI (`~/.claude`, `~/.codex`, `~/.gemini`) : un moteur de test se fait sur `Paths::in_dir`, dont le dossier personnel est `data/no-home`, tout dossier de CLI passe par `Paths::home` (`connect::default_account_dir`), et un binaire de test qui atteint le vrai dossier personnel panique en le disant ; les écritures d'un test du moteur sautent la mise sur disque elle-même (`tests_without_disk_flush`), l'index de recherche se coupe par moteur (`Engine::tests_without_search_index`, jamais pour tout le processus), et une attente qui sonde un état va jusqu'à 20 s (une réponse de l'hôte, 5 s) pour qu'une machine chargée ne fasse pas échouer un test juste ; c'est 20 s en tout, même quand d'autres lignes ou d'autres événements arrivent entre-temps, puis le test échoue en disant ce qu'il attendait : un test ne pend jamais. Un test ne laisse rien dans le dossier temporaire du système (les dossiers fixes qu'a1pa y garde exprès, `a1pa-<sorte>-chat` et `a1pa-pi-<nom>`, mis à part) : un moteur de test lâché arrête ce qu'il fait, écrit ce qui attend et lâche ses fichiers (`Inner::let_go`) ; un test attend la fin de ce qu'il lance dans son dossier (un git, un CLI, une copie de travail, une dictée) avant de finir, puisque le retrait de son dossier ne passe pas un processus qui y travaille encore. Un test prend ses dossiers et ses fichiers temporaires par la crate des tests `crates/testdir`, que chaque crate a sous le nom `tempfile` en dev-dependency (`tempfile::tempdir()`, ou `tempfile::named` pour un nom à lui), jamais directement dans le dossier temporaire du système : chacun porte le nom du processus qui l'a fait (`a1pa-test-<pid>-<id>-…`, `<id>` tiré au hasard), ce processus tient un fichier à lui tant qu'il tourne (effacé à sa fin sous Windows ; sous Unix, ce fichier vide reste jusqu'au processus suivant), et le premier dossier d'un processus retire, une fois et à côté des tests, ce que les processus finis ont laissé. Des dépôts git de départ se font une fois par binaire de test, puis s'écrivent en fichiers pour chaque test (`tempfile::Tree`), et une aide de test lance git par `alpaa_git::blocking_command()` (le `git.exe` qu'a1pa lance, sans le lanceur de Git pour Windows : un processus de moins par commande), jamais par `Command::new("git")`. Un scénario qui lance des processus l'un après l'autre (git, un faux CLI) prend d'abord sa place parmi les scénarios lourds de son binaire (`tempfile::heavy()`, 4 à la fois) : sous Windows, chaque création de processus d'un binaire attend la précédente, et trente scénarios ensemble dépassaient leurs 20 s sur une machine chargée. Un test instable se corrige tout de suite ou se supprime ; un test superflu (doublon, code trivial, détail d'implémentation figé) se supprime. Une suppression n'ajoute aucun test : on retire les tests de ce qui part, et on n'écrit jamais de test qui vérifie qu'une chose a disparu ou qu'elle « ne peut pas revenir » (une absence n'est pas un comportement) ; ce qui ne doit jamais revenir passe par la revue ou un balayage. Les tests restent à la mesure du changement : quelques tests ciblés pour un petit changement, jamais des centaines de lignes. La suite complète (`cargo test --workspace`) tient sous 40 secondes d'exécution sur le poste de dev au calme, hors compilation (somme des « finished in » des binaires de test) ; au-delà, on coupe ce qui est en double, superflu ou pas assez utile pour son coût, plutôt que d'accepter une suite lente. La suite reste utilisable : on la lance souvent, en entier, et un échec veut dire quelque chose.
- Les textes visibles par l'utilisateur sont centralisés (pas de chaînes éparpillées dans les vues) et écrits dans chaque langue de l'interface, français et anglais, avec `alpaa_engine::texts!` (`crates/app/src/strings/texts.rs`). Un texte sans ses deux langues, ou dont les deux langues n'ont pas les mêmes `{trous}`, fait échouer les tests. Les prompts envoyés aux modèles ne changent jamais de langue.

---

## 10. Plateformes

Windows est la plateforme de dev principale ; macOS et Linux doivent continuer de compiler et de fonctionner. Le code spécifique à une plateforme vit derrière `#[cfg(…)]` dans un module dédié, jamais au milieu d'une vue. Raccourcis, menus et conventions de fenêtre suivent ceux de chaque plateforme.

---

## 11. Workflow des agents

**Avant de commencer**

1. Lire ce fichier en entier, puis les docs de la tâche (la table ci-dessous) et les fichiers concernés. Chercher l'existant avant de créer : le composant `ui` dont on a besoin existe peut-être déjà.
2. **Lire les décisions de sa partie, avant de planifier** : dans `docs/DECISIONS.md`, la section de chaque partie que la tâche touche (la table ci-dessous ; plusieurs parties, plusieurs sections). Elles disent ce que l'utilisateur a choisi ou refusé, pourquoi le code est ainsi et ce qui a déjà été essayé ; les règles qu'elles portent sont aussi écrites ici ou dans la doc de la partie, mais leur lecture n'est jamais facultative.
3. Toute tâche qui touche à la mémoire, aux fournisseurs ou aux tours commence par la lecture de `docs/MEMORY.md`. En cas de doute sur un détail, relire l'implémentation de référence citée au §2 plutôt que d'inventer.
4. Pour une tâche non triviale, annoncer le plan en quelques lignes avant de coder.

| La tâche touche | Docs à lire | Section de `docs/DECISIONS.md` |
|---|---|---|
| un principe, une règle de ce fichier, le nom, les caractères | ce fichier | Produit, principes et règles de travail |
| le build, les tests, une dépendance, les journaux, `tools/` | ce fichier (§5, §9, §11) | Code, build, tests et dépendances |
| la mémoire, les résumés, la vue, les tours, le cache, Smart-Compact, l'import | `docs/MEMORY.md` | Mémoire et Smart-Compact ; pour les outils d'un tour ou ce qui précède la vue (`docs/MEMORY.md` §7), aussi Orchestration des agents et Agents de code |
| le disque : un fichier écrit, son format, SQLite, les images | `docs/STORAGE.md`, `docs/MEMORY.md` §2 | Stockage et disque |
| un connecteur, un compte, une clé, un serveur, un agent ACP, l'usage, la bascule | `docs/CONNECTORS.md` §1 à §5, §7 | Connecteurs, comptes et bascule |
| un agent de code : CLI, modes, approbations, shell, processus, contexte, MCP | `docs/CONNECTORS.md` §6, `docs/MEMORY.md` §7 | Agents de code |
| skills, revue, sous-conversations, objectif, réveils, tâches planifiées, chantiers, salons, questions, préréglages, scripts | `docs/MEMORY.md` §7 et §8, `docs/CONNECTORS.md` §6.12 | Orchestration des agents |
| l'hôte, son protocole, la ligne de commande, a1pa fenêtre fermée | `docs/INTERFACE.md` | Un seul moteur, plusieurs interfaces |
| le composer, le fil, les messages, les fichiers joints, la dictée | `docs/INTERFACE.md` | Composer, fil et messages |
| la liste, la palette, les volets, les réglages, Analytics, Usage, l'import, les notifications | `docs/INTERFACE.md` | Liste, palette, volets et pages |
| le thème, les couleurs, les composants de `crates/ui` | `docs/INTERFACE.md` | Apparence et composants |
| le terminal | `docs/INTERFACE.md` | Terminal |
| le téléphone, l'appairage, le relais | `docs/MOBILE.md` | Téléphone et relais |
| git, le panneau Git, les copies de travail, la forge, les éditeurs | `docs/GIT.md` | Git, copies de travail et éditeurs |
| Windows, Linux, macOS, la fenêtre d'un système, le logo, l'installation, les mises à jour | `docs/INTERFACE.md` | Plateformes et installation |

Une tâche qui touche une interface lit `docs/INTERFACE.md` en entier (les défauts de l'utilisateur, les règles que les trois interfaces partagent).

**Dossier cible et disque**

- Un seul dossier cible, `target/`, partagé par tous les agents : cargo attend son tour sur le verrou, c'est voulu. Un agent qui doit vraiment compiler en parallèle prend au plus un dossier à lui, sous `target/` (`CARGO_TARGET_DIR=target/<nom>`), et le supprime à la fin de sa tâche.
- Le nettoyage est automatique : `tools/cargo.ps1` lance `tools/prune-target.ps1` toutes les 6 h, ou dès que le disque a perdu 20 Go. Il retire ce dont aucun build des 2 derniers jours ne dépend (il suit les dépendances que cargo note dans `.fingerprint`, jamais l'âge seul des fichiers), l'état incrémental en trop, les restes de builds interrompus et les dossiers cibles en plus qui n'ont pas servi depuis 6 h, et garde chaque profil sous 40 Go. Il ne touche jamais un dossier où cargo compile (il prend son verrou), ni ce qui a été écrit dans l'heure. On peut le lancer à la main à tout moment, avec `-DryRun` pour voir ce qu'il ferait.

**Les deux questions, à chaque élément**

Pour chaque élément ajouté, modifié ou gardé (fichier, fonction, champ, branche, dépendance, réglage, élément d'UI, règle de ce fichier) :

- **« Pourquoi c'est là ? »** La réponse est un besoin réel : un comportement que l'utilisateur voit, une règle de ce fichier ou de la spec, une mesure. « Au cas où » n'est pas une réponse : sans réponse, l'élément part.
- **« Est-ce que ça peut être mieux fait ? »** Plus simple, plus rapide, plus calme pour l'utilisateur, moins de code, moins de dépendances. Si oui, on le refait maintenant ; si la meilleure version sort du périmètre de la tâche, on le signale.

Les réponses tiennent en une ligne par élément notable dans le compte rendu.

**Avant de déclarer une tâche terminée**

1. `cargo fmt --all` ; quand d'autres agents travaillent dans le même arbre, `cargo fmt --all -- --check` puis
   `rustfmt --edition 2024` sur ses seuls fichiers : `cargo fmt --all` réécrit tout l'arbre et peut remettre l'ancienne
   version d'un fichier qu'un autre agent écrit au même moment. Dans cet arbre partagé, jamais de `git stash`,
   `checkout`, `restore` ni `reset`, et un script d'édition relit le fichier juste avant de l'écrire.
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo test --workspace`
   puis `powershell -File tools/sweep.ps1` (les règles qui portent sur le texte des fichiers, comme les caractères bannis du §4)
4. **Vérification visuelle réelle, sans exception.** Pour tout changement d'UI : lancer l'app, prendre des captures (`tools/screenshot.ps1`) en clair **et** en sombre, à la taille normale et à la taille minimale, dans chaque état touché (vide, chargement, erreur, rempli, streaming), puis **regarder ces captures** et vérifier que le rendu est beau et conforme à §3 et §4. Une page qui défile (réglages, import, inspecteur) se capture **en entier**, par une fenêtre haute (`-Height 2400`) ou des captures successives, et pas seulement son haut : on regarde aussi ce qui entoure la partie touchée. On ne livre jamais rien dont on n'a pas vu le rendu. Si la vérification n'a pas pu être faite, la tâche n'est pas terminée.
5. Pour tout changement du moteur de mémoire : rapporter les chiffres des mesures de `docs/MEMORY.md` §12 (cache, dent de scie), avant et après.
6. Pour tout changement qui touche au disque (format, écritures, maintenance, images, SQLite) : rapporter le `disk-report` de `docs/STORAGE.md` §6, avant et après. Un octet de plus doit être justifié.
7. **Revue adversariale à chaque ajout.** Un agent neuf, qui ne connaît pas le raisonnement de l'auteur, reçoit le code et les docs (ce fichier, `docs/*.md`, le cahier des charges). Il cherche activement ce qui ne correspond pas à ce qui a été décidé, ce qui est mal fait, les bugs, les cas oubliés, le rendu raté (captures à l'appui). Il pose les deux questions, passe chaque allocation, `clone()`, `Arc` et `Rc` du changement (§9 : justifié, et pas de meilleure voie ?) et chaque test ajouté (§9 : utile, rapide). Chaque point relevé est corrigé, ou contesté avec une preuve, avant de livrer.

Une fonctionnalité d'UI est « terminée » quand : les états vide, chargement et erreur sont traités, elle est utilisable au clavier, rien ne se décale, seuls les tokens du thème sont utilisés, et elle respecte les principes de la section 3.

**Interdit sans demande explicite**

- commit, push, création de branche ou de PR ;
- changer la révision de GPUI ;
- s'écarter de `docs/MEMORY.md` (constantes, formules, prompts, modèle logique) ou, une fois la v1 gelée, du format de `docs/STORAGE.md` ;
- ajouter un fournisseur, un appel réseau vers un service tiers ou de la télémétrie ;
- un essai réel avec les comptes de l'utilisateur : son accord d'abord, puis dans un dossier jetable qui est son propre dépôt git (hors du dossier personnel, qui peut être lui-même un dépôt), retiré ensuite avec ce que l'essai a laissé ;
- refactorer hors du périmètre de la tâche (le signaler à la place).

Commits, quand ils sont demandés : Conventional Commits en anglais (`feat(memory): …`, `fix(connectors): …`).

---

## Décisions

Le journal des décisions est dans [`docs/DECISIONS.md`](docs/DECISIONS.md), une section par partie (les parties et
les tâches qui les lisent sont au §11). Une nouvelle décision structurante s'ajoute à la fin de la section de sa
partie, au même format : « date : décision. Raison. ». Si elle fait règle, la règle s'écrit aussi, dans sa forme du
moment, ici quand elle vaut pour toute tâche, sinon dans la doc de sa partie ; une décision qui en remplace une autre
met cette règle à jour.

### Questions ouvertes

- Format physique v1 : à choisir à l'issue de la phase stockage (au moins deux prototypes mesurés, `docs/STORAGE.md` §7). Branches par référence au parent, recommandé pour le disque, à confirmer par la mesure.
- Synchronisation entre machines (un moteur sur chaque machine) : hors périmètre ; le téléphone passe par le moteur du PC (`docs/MOBILE.md`).
- Lecteurs d'écran : GPUI 0.2.2 n'expose rien aux lecteurs d'écran (ni AccessKit, ni UI Automation, ni NSAccessibility, ni AT-SPI). Annoncer une génération finie ou une erreur d'une autre conversation (point 19 de la liste de reprises) demande un fournisseur à nous : sous Windows, un fournisseur UI Automation minimal dans la procédure de fenêtre déjà sous-classée et `UiaRaiseNotificationEvent` ; sous macOS, une annonce `NSAccessibility` ; sous Linux, AT-SPI par AccessKit (une dépendance de plus). Tranché le 2026-11-09 (`docs/DECISIONS.md`) : on attend une version de GPUI qui l'a.
