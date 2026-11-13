# Git, copies de travail et éditeurs

> Le dépôt git des dossiers d'une conversation : le panneau Git, ce qu'un modèle y écrit, les pull requests, les
> copies de travail et l'ouverture dans un éditeur. À lire avant toute tâche qui touche la crate `git`, le panneau Git,
> les copies (`crates/engine/src/copies`), la forge (`alpaa_engine::forge`) ou les éditeurs
> (`alpaa_engine::editors`). Les comportements de référence sont au §3 d'`AGENTS.md` (« Git ») ; le pourquoi et les
> mesures de chaque choix sont dans [`DECISIONS.md`](DECISIONS.md). Les scripts et services du projet, montrés au pied
> du panneau, sont au §7.11 de [`MEMORY.md`](MEMORY.md), ce qui reste à faire au §7.12.

---

## 1. Le CLI git de l'utilisateur

- Tout passe par le CLI `git` installé, avec la config, les identifiants et les crochets de l'utilisateur, sans
  dépendance, dans la crate `git` (aucune crate interne). Sous Windows, sans git dans le PATH, c'est celui qu'a1pa a
  installé pour les agents (`CONNECTORS.md` §6.10).
- Un fetch automatique ne tourne que quand le panneau est ouvert, à l'ouverture puis toutes les 5 min. Il n'ouvre
  jamais de fenêtre (gestionnaire d'identifiants et askpass coupés, SSH en mode batch) et ne lance jamais de gc. Pull,
  Push et « Rafraîchir », demandés par l'utilisateur, gardent ses identifiants et ses fenêtres.
- Le premier push part par refspec et écrit l'upstream lui-même (`push -u` sort en succès sans upstream quand la
  config est verrouillée).
- Sous Windows, le git du PATH (celui de l'utilisateur) est appelé directement (le `git.exe` de Git for Windows, avec
  ce que pose son lanceur `cmd\git.exe`), seulement pour un lanceur de la forme connue, sans autre disposition à côté
  ni `MSYS` ou `MSYSTEM` déjà posés ; à la moindre différence, et pour un git réglé par a1pa, le lanceur reste
  (`crates/git/src/runner.rs`).

## 2. Le panneau

- Une action principale calculée depuis l'état du dépôt (Commit et push quand la branche est suivie, Commit puis
  Publier pour une branche pas encore sur le distant, Pull d'abord quand on est en retard sans modifications,
  Intégrer, Créer la PR, Résoudre les conflits), les autres dans un menu. Plusieurs dossiers vivent derrière un
  sélecteur compact en tête du panneau, qui reste identique avec un ou cinq dossiers ; rien n'apparaît sans geste de
  l'utilisateur.
- Pendant un commit, un push ou un pull, le bouton dit l'étape et la dernière ligne de git ou d'un crochet s'affiche
  juste au-dessus de lui : le bloc des actions grandit vers le haut, et le bouton pressé ne bouge pas
  (`Button::busy`).
- Une branche créée s'annule (retour à la branche d'avant, branche supprimée si rien n'y a été commité). Dans le
  sélecteur de branches, celles qui correspondent passent d'abord, « Créer » en dernier.
- Les lignes d'un fichier (`alpaa_git::file_diff`, lu hors du fil de l'interface, sans couleur ni outil externe, 256
  Kio au plus) : « +N » dans le vert de `success`, « −N » dans le rouge de `danger`, puis comme `git diff`, dans une
  page à gauche du panneau, sans fond teinté.
- Au-dessus des actions, les blocs du pied (ce qui reste à faire, les fichiers lourds, les scripts, le commit
  inhabituel) gardent chacun leur hauteur ; quand le panneau en manque, ils cèdent la place les premiers (les actions
  et trois fichiers modifiés restent) et défilent ensemble, tenus à leur bas (un bloc qui s'ouvre grandit vers le
  haut, sa tête ne bouge pas) : un bloc n'est coupé qu'au bord de leur colonne, et ce bord s'efface en fondu tant
  qu'il y a plus au-delà. La liste d'un bloc qui défile seule garde la molette jusqu'à son bout dans le sens du
  geste ; le clavier qui atteint un bloc caché, ou une de ses lignes, le montre, hors des fondus.
- Les commentaires de revue sur un diff (`alpaa_engine::feedback`) sont le brouillon de la conversation dont le
  panneau montre le fichier (`feedback.json`) ; ils partent en un seul message de l'utilisateur, un fichier texte du
  magasin. Un envoi raté garde tout ; le brouillon du destinataire n'est jamais touché.

## 3. Ce qu'un modèle écrit

- **Message de commit, titre et description d'une PR** : le modèle du palier intermédiaire que déclare le catalogue
  (`middle` : Sonnet, Terra ; le léger d'un connecteur qui n'en offre pas), jamais choisi par le nom du fournisseur,
  dans cet ordre : le « Modèle des messages de commit » des réglages (automatique par défaut), le connecteur de la
  conversation, les compacteurs, les autres connecteurs, puis le modèle de la conversation. Il lit ce qu'un commit
  prendrait (coupé à un budget, tête et queue gardées), les 20 derniers sujets et les règles de commit du dépôt
  (`AGENTS.md`, `CONTRIBUTING.md`, `CLAUDE.md`). Ce n'est ni un tour ni un message journalisé ; l'usage et les limites
  sont comptés. Une panne est réessayée en silence trois fois ; ce qui demande l'utilisateur se dit en une ligne
  au-dessus du champ, qui reste à lui. Son prompt porte la règle d'écriture (`alpaa_engine::words::plain_writing!`).
- **Conflits** : « Résoudre les conflits » garde d'abord le dépôt (`alpaa_git::snapshot`). Un fichier n'est écrit et
  ajouté que si plus aucune marque n'y reste, qu'il contient encore ce qui a été lu et que git le dit encore en
  conflit ; sinon il reste tel quel. Le modèle de la conversation, à vitesse normale, puis l'ordre du message de
  commit. Ce n'est pas un tour : rien n'est journalisé, l'usage est compté. Le verrou du dépôt n'est tenu que pendant
  les lectures et écritures de git, jamais pendant qu'un modèle réfléchit ; tout résolu, l'opération continue seule.
  Annuler rend tout ce que la résolution a changé, et seulement cela (décision de l'utilisateur : rien n'est
  irréversible), sans toucher à ce que l'utilisateur a modifié depuis ; un dépôt qui a bougé depuis fait refuser
  l'annulation avant tout changement, en une phrase.

## 4. Pull requests

La forge se lit dans l'adresse du distant (GitHub et GitHub Enterprise, GitLab, Gitea, Forgejo, Codeberg) et se joint
par son CLI (`gh`, `glab`, `tea`), celui de l'utilisateur avec ses identifiants : des appels réseau vers sa forge,
décidés par l'utilisateur. Sans ce CLI, une phrase et sa commande d'installation ; rien n'est installé tout seul. La
PR de la branche et ses checks (les échecs d'abord) sont regardés avec chaque fetch du panneau, sur Rafraîchir et après
un push, jamais pour la branche par défaut, une branche que le distant ne suit pas ou sans commit au-delà de la
branche par défaut. `/issue <n>` joint une issue ou une PR comme un fichier texte.

## 5. Copies de travail

- « Travailler dans une copie » est offert, jamais coché, avant le premier message d'une conversation liée à un
  dossier. C'est un `git worktree` dans le dossier de données de la machine (`copies/`, jamais itinérant), sur une
  branche `a1pa/<deux mots tirés au hasard>` qui ne suit rien, depuis la branche par défaut du distant (récupérée en
  silence) ou celle du dépôt ; ou bien une branche qui existe, ou la tête d'une PR. Un dépôt qui est le dossier
  personnel n'est jamais copié.
- `.worktreeinclude` nomme les fichiers non suivis à copier (sans rien écraser, sans suivre de lien, 2 000 fichiers et
  256 Mio au plus) ; `.a1pa/worktree.toml`, lu au commit de la base, tient `setup`, `teardown` et les scripts.
- Le code d'un inconnu ne tourne jamais sans le geste de l'utilisateur : la copie d'une PR venue d'un fork attend «
  Préparer », et ne fait lire ni ses serveurs MCP ni les réglages et crochets de son dossier.
- Rien n'est rangé ni retiré tant qu'un tour, un travail en arrière-plan, un script ou la préparation y tournent, ni
  tant qu'une conversation vivante y a un dossier ; une copie ne part que si sa branche garde tout ce qu'elle tient
  (git refuse lui-même une copie qui tient du travail), et sa branche reste toujours ; seul le rangement après une
  fusion retire une branche, et seulement celle que git dit fusionnée (`branch -d`). « Ranger une copie après sa
  fusion » est coupé par défaut (`tidy_copies`). Annuler refait une copie partie.
- « Intégrer dans <base> » ne compte que les commits de la copie depuis son départ et ne fusionne que dans le dossier
  d'où elle vient, sur sa branche de base ; sur des conflits, la fusion est défaite : rien n'est laissé à moitié.
- Une sous-conversation travaille dans le dossier de sa parente ; elle n'a sa propre copie que si les instructions de
  l'utilisateur le demandent (choix de l'utilisateur).
- Sous Windows, `core.longpaths` ne vaut que dans les copies, jamais dans les dépôts de l'utilisateur.
- Ce qu'une copie fait sans que personne l'ait demandé (une préparation relancée, une copie qui n'a pas pu être
  refaite) se dit sous le composer de ses conversations, dans les trois interfaces.

## 6. Éditeurs

Un éditeur est trouvé par sa commande sur le PATH du shell de connexion (attendu avant de chercher), sinon là où son
installateur le met ; jamais un `zed` d'un dossier `sbin` (le démon de ZFS), et Xcode seulement avec son paquet. Le
dernier éditeur choisi dans un projet est gardé (`ProjectState::editor`, écrit seulement quand il change, une fois
l'éditeur démarré) et proposé d'abord. Un scénario, un script ou une capture ne montre ni ne lance aucun éditeur de la
machine. Un éditeur qui ne démarre pas se dit par la notice, dans les mots du système. Le gestionnaire de fichiers
reste « Ouvrir le dossier » et « Voir dans le dossier ».

## 7. Ce que les tours laissent de lourd

- Le panneau Git montre, au pied, sous « Fichiers lourds (N) », replié d'abord, ce que git ne suit pas et qui pèse
  (`alpaa_git::heavy`, `alpaa_engine::heavy`) : 100 Mo et plus, ou à partir de 1 Mo une entrée d'un genre qu'un tour
  laisse (archive, dump, trace de plantage, journal, copie de sauvegarde, copie d'un dépôt à sa racine), ignorée ou
  non ; ce que git liste deux fois (un fichier ignoré dans un dossier non suivi) compte une fois. Les dossiers de
  build et de dépendances qu'un projet attend (`target`, `node_modules`, un environnement Python, le dossier d'un
  IDE…) restent de côté, où qu'ils soient dans le chemin. Un dossier est pesé par une marche qui ne suit aucun lien
  (50 000 entrées par dossier, 200 000 par regard ; au-delà, « au moins ») ; son genre est celui de la majorité de
  ses octets. Le plus lourd d'abord, 50 lignes au plus. Les tailles se comptent en unités décimales, comme elles
  s'affichent.
- Chaque ligne dit sa taille, ce qu'elle est, son âge (son fichier le plus récent pour un dossier) et, seulement sur
  preuve, la conversation qui l'a laissée : une conversation dont un dossier est le dépôt ou un de ses dossiers, et
  dont un appel journalisé nomme l'entrée comme un chemin entier, depuis la racine du dépôt ou avec elle devant (le
  plus ancien de ces appels l'emporte ; les 12 conversations les plus récentes, 10 000 pages chacune au plus ; une
  fois par entrée). Sans appel, rien n'est dit.
- Un clic montre l'entrée dans son dossier ; « Mettre à la corbeille » (au survol, au curseur, Suppr, ou
  Cmd+Retour arrière sous macOS) la range à
  l'instant dans le dossier git commun du dépôt (`a1pa-trash`, un renommage, invisible de `git status`, que le
  retrait d'une copie liée n'emporte pas ; pour une copie de travail d'a1pa, dont le dépôt peut être sur un autre
  volume, à côté des copies, `a1pa-trash/<groupe>/<copie>` du dossier de données), et la notice offre Annuler ; une
  minute plus tard, elle passe à la corbeille du système. Un seul envoi à la fois là où attendent les entrées d'un
  dépôt, quel que soit celui de ses dossiers qui regarde (aucun regard ne déplace une entrée pendant un envoi, ni ne
  l'envoie deux fois, ni ne range ce dossier) ; une action d'a1pa n'attend jamais un envoi. Sous Windows,
  seulement si la Corbeille de son lecteur la prend (allumée, par ses réglages comme par les règles du poste,
  l'entrée dans sa taille d'après ses réglages, aucun chemin trop long pour elle) : Windows n'a jamais à demander de
  l'effacer pour de bon ; l'entrée part de là où elle attend (jamais remise, même un instant, dans la copie de
  travail, où un commit ou le shell d'un agent pourrait la prendre), marquée : la Corbeille la restaure là, et un regard la remet à
  sa place. Sous
  macOS `~/.Trash`, sous Linux la corbeille freedesktop.org avec sa place d'origine. Jamais rien n'est effacé pour
  de bon : ce que la corbeille refuse (trop gros, coupée, sur un autre volume) reste là où il attend, marqué, et
  une ligne du bloc le dit (« 2 restés de côté, 1,9 Go, hors de la corbeille »), qui ouvre le dossier ; un autre
  échec (un fichier tenu un instant par un autre programme) est retenté à un regard suivant, et la ligne compte ce
  qui est en retard sans être parti. Ce qu'a1pa y a laissé en quittant y passe à un regard, cinq minutes après son
  Annuler. Des marques à côté de chaque entrée disent d'où elle vient, qu'elle est partie de là où elle attendait
  (seule place où la corbeille du système la remettrait), gardée (avec son poids, pesé une fois), ou mise de côté
  par une démo : une entrée que l'utilisateur restaure depuis la corbeille du système là où elle attendait revient
  à sa place, dans la copie de travail d'où elle vient, jusqu'à 30 jours après son envoi (les marques d'une entrée
  partie de là restent ce temps, quelques octets), si elle est libre et toujours dans une copie de travail ; sinon elle reste, comptée dans la ligne. Une entrée sans marque d'origine n'est jamais envoyée : elle
  reste, comptée. Une entrée n'est jamais renommée par-dessus une autre. Une entrée que git suit, un lien, ou une
  copie liée que git connaît (un agent peut y travailler ; déplacée, git l'élaguerait), n'est jamais déplacée ni
  proposée. Une copie de travail d'a1pa retirée laisse son dossier d'attente tel quel. Aucun regard sur un dépôt qui est le dossier personnel ou la racine d'un lecteur. Une démo, un script
  ou une capture ne touche jamais la corbeille de l'utilisateur : ce qu'elle met de côté est marqué tout de suite,
  et la prochaine exécution de l'utilisateur le remet à sa place.
- Le dernier commit d'une branche, quand il est récent (moins d'un jour) et ajoute ou change 1 000 fichiers, ou
  apporte 50 Mo (un fichier ajouté entier, un fichier changé de ce qu'il a grandi), se dit en une ligne au-dessus
  des actions (« Dernier commit : 1 240 fichiers, 68 Mo. »), avec « Annuler le commit » : tant qu'aucun
  distant ne l'a, il quitte la branche et ses fichiers restent, non ajoutés (le premier commit laisse la branche à
  naître), ce que l'utilisateur a ajouté d'autre restant ajouté ; sinon un nouveau commit le défait, sans jamais
  réécrire ce qui est poussé. La notice offre de le remettre. Rien n'est dit ni fait pendant une fusion, un
  rebase…, ni sur une HEAD détachée, et un revert n'est jamais dit (il rapporte ce qui était là). La branche ne
  bouge que si elle tient encore le commit lu (`update-ref` avec son ancienne valeur : un commit fait depuis n'est
  jamais touché), l'index par les seuls chemins du commit (`update-index --index-info`, d'un seul passage), et une
  étape qui échoue remet la branche : rien n'est laissé à moitié. Une ligne fermée, ou d'un commit annulé, ne
  revient pas pour ce commit tant que la fenêtre tourne (en mémoire seulement).
- Le regard se fait hors du fil de l'interface quand le panneau regarde, toutes les deux minutes au plus, et après
  chaque action de l'utilisateur ; le dernier commit n'est pesé qu'une fois par son id. Un dossier est lu sur 2 000
  entrées au moins, même passé le budget du regard ; un dossier de build qu'il contient n'est pas parcouru, mais la
  corbeille l'emporterait aussi : sa taille se dit alors « au moins ».

## 8. Synchroniser sans geste

- Après chaque commit vu dans le dépôt d'une conversation (celui du panneau, et HEAD qui avance sur sa branche à un
  regard ou à la fin d'un tour, noté au début du tour : le commit d'un agent), a1pa récupère, intègre et pousse seul
  (`alpaa_git::sync`, `alpaa_engine::git_sync`). Réglage par dépôt, actif par défaut, rien d'écrit tant qu'il l'est
  (`ProjectState::sync_off`, sous la clé du projet du dossier) : « Synchroniser après chaque commit » dans le menu
  des dossiers du panneau et dans la palette (de la fenêtre et du terminal), là seulement où il agit. Un HEAD qui
  recule ou change d'histoire (reset, amend, rebase) n'est pas un commit vu.
- Jamais pendant un tour d'une conversation du dépôt ou d'un dossier qui le contient (la fin du tour le relance),
  jamais dans une copie de travail d'a1pa (son travail passe par Intégrer), jamais dans un dépôt qui est le dossier
  personnel (comparé partie par partie). Un à la fois par dépôt, sous le verrou du dépôt, que les actions du panneau
  prennent aussi depuis n'importe lequel de ses dossiers.
- Un seul fetch par tour, sans fenêtre (`Mode::Background`, SSH en mode batch) ; l'intégration suit le dépôt :
  `branch.<nom>.rebase`, sinon `pull.rebase` (rebase, `--rebase-merges` pour `merges`), sinon un merge, avec
  `pull.ff`. Le push va à la branche du même nom chez le distant : une branche qui en suit une d'un autre nom
  (`switch -c feature origin/main`) est publiée sous le sien, jamais poussée sur l'autre ; un distant de push ou des
  refspecs de l'utilisateur (`pushRemote`, `remote.pushDefault`, `remote.<nom>.push`) décident à sa place. Un push
  refusé parce que le distant a avancé recommence au fetch tant que chaque fetch apporte du neuf, sans plafond
  inventé. Jamais de push forcé de lui-même.
- Avant toute intégration, HEAD est gardé sous `refs/a1pa/before-<moment>` (les 20 dernières gardées ; le nom vit
  dans une seule constante, `alpaa_git::KEPT`). Rien n'est intégré sous des modifications de fichiers suivis (un
  agent au travail, l'édition de l'utilisateur) : la ligne le dit, et la synchronisation reprend au regard où
  l'arbre est propre. Une branche que l'utilisateur a réécrite depuis qu'elle est sur le distant (la pointe du
  distant dans son reflog), quand elle va à la branche qu'elle suit (son propre nom, sur ce distant), n'est ni
  intégrée ni poussée : « Pousser par-dessus » devient l'action principale du panneau et pousse, sur son geste, à
  cette branche seulement, jamais à une branche d'un autre nom, avec `--force-with-lease` sur la pointe vue. Un dépôt qui signe ses commits
  (`commit.gpgSign`) n'intègre pas seul (gpg ouvrirait sa fenêtre) : la ligne propose Pull. Un dernier commit
  inhabituel (`unusual`, §7), pesé avant toute intégration, n'est pas poussé avant que l'utilisateur l'ait vu : la
  ligne propose Push.
- Les conflits de sa propre intégration passent au résolveur du panneau (§3), le modèle de la conversation d'abord
  (ceux d'un pull de l'utilisateur restent les siens) ; ce qu'aucun modèle ne tranche (deux binaires, un fichier
  supprimé d'un côté, un fichier laissé ou refusé) est gardé des deux côtés : la version locale à sa place, la
  distante à côté (`nom.origin.ext`, un numéro si la place est prise), les deux ajoutés même sous une règle
  d'ignorés, et la ligne le dit ; jamais par-dessus un fichier écrit depuis que git l'a laissé en conflit. Un modèle
  qui demande l'utilisateur, un fichier laissé ou un arrêt défont l'intégration sans rien perdre
  (`alpaa_git::take_back` : seulement sa propre fusion ou son rebase, parti de la référence gardée ; ce qui a été
  écrit entre-temps, hors des conflits ou dans un conflit résolu à la main, est relu, remis comme l'opération l'a
  laissé pour que git accepte d'abandonner, l'opération abandonnée, puis tout est réécrit, ses dossiers recréés) ;
  rien n'est laissé à moitié. Une résolution lancée par l'utilisateur n'est jamais coupée : la synchronisation
  attend qu'elle finisse. Une panne de modèle ou une limite d'usage ne fait que retarder (nouvel essai
  5 min plus tard), comme le réseau : un fetch ou un push qui n'a pas eu de réponse est un retard quels que soient
  les mots de git et leur langue, sauf une demande de connexion. Une synchronisation coupée par la fermeture d'a1pa
  (une note dans le dossier de données le dit) reprend au regard suivant : son intégration à moitié est défaite comme
  ci-dessus (une opération de l'utilisateur reste la sienne), puis elle recommence, sauf si le réglage a été coupé
  entre-temps.
- Un crochet de l'utilisateur qui refuse (pre-push, pre-merge-commit, pre-rebase, et ceux d'un commit quand git
  n'a pas d'autre raison : identité connue, rien de non indexé) repart à l'agent de la conversation dont le commit
  est suivi (sinon la plus récente du dossier, hors corbeille), comme un message de l'utilisateur avec les mots du
  crochet : il corrige et commite, et la synchronisation repart après ce commit. Seul un agent qui lance des
  commandes le reçoit, jamais deux fois les mêmes mots ni plus de 3 fois sans un push entre deux ; sinon la ligne
  le dit.
- Discret : au repos rien ne s'affiche. Pendant, le bouton principal du panneau dit l'étape (récupération,
  résolution d'un fichier, envoi), avec Stop au-dessus pendant une résolution (et Échap, et la palette). Après, une
  ligne au pied du panneau, au-dessus des actions (« Intégré et poussé, 2 conflits résolus »), le détail au clic ou
  au clavier (le modèle et les fichiers qu'il a résolus, qui s'ouvrent contre l'état d'avant, puis les fichiers
  gardés des deux côtés et les mots de git ou du crochet), et ce qui agit dessus : « Annuler la synchronisation »,
  Push quand le distant demande une connexion (les identifiants et les fenêtres de l'utilisateur), Réglages quand
  aucun modèle n'a pu résoudre. Une synchronisation qui n'a rien fait ne dit rien et laisse la ligne d'avant. L'état
  du dépôt est relu à sa fin. La même ligne sous le composer des conversations du dépôt, dans la fenêtre et le
  terminal (`EngineEvent::Synced`) ; un simple push n'en dit pas et retire celle d'avant. Le Push ou le Pull que la
  ligne propose, passé, la retire.
- Annuler (sur le geste de l'utilisateur, ses identifiants) : tant que rien n'est parti, la branche revient sur la
  référence gardée (`reset --keep` : une modification faite depuis reste, une qu'il écraserait fait tout refuser) ;
  une fois poussé, un commit par-dessus ramène les fichiers à ce que la branche du distant avait juste avant le push
  (ce que le push y a mis en est retiré, l'info-bulle le dit), poussé à son tour, jamais une réécriture, et s'il ne
  part pas, l'erreur le dit ; une branche publiée repart du distant seulement s'il l'a encore là où elle a été mise
  (`--force-with-lease`). Une branche qui a bougé depuis n'est pas touchée. Un Annuler passé efface le nouvel essai
  prévu : seul le commit suivant relance. Un premier push vers un distant de push de l'utilisateur n'a pas
  d'Annuler (git a choisi où).
- La synchronisation du dépôt principal après « Intégrer » une copie n'est pas encore faite : elle attend le
  travail sur Intégrer lui-même (`TEMP:` dans `alpaa_engine::git`).
