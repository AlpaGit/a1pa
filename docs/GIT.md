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
- Le dépôt d'un dossier (son haut et son dossier git) se demande à git une fois, puis se garde tant que la réponse
  tient : son dossier git toujours là, et aucun `.git` venu entre le dossier et le haut (un dépôt fait dedans) ; sinon,
  ou pour un chemin qui ne se lit pas sous ce haut, git est redemandé (`crates/git/src/found.rs`).
- Le regard du panneau lit ensemble l'état (`git status`), les distants (`git remote`) et les branches
  (`git for-each-ref`) ; les lignes ajoutées et retirées sont comptées juste après l'état, et seulement quand des
  fichiers suivis ont changé. Ce qui ne lit que HEAD ou les fichiers indexés (le début d'un tour, le message de commit)
  passe par un seul `git status`, sans chercher les fichiers que git ne suit pas.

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
  et trois fichiers modifiés restent ; pendant une opération, ou qu'un modèle ou une synchronisation
  travaille, une seule ligne des modifications est gardée, et le champ de commit laisse sa place tant que des
  fichiers sont en conflit ou qu'une synchronisation travaille) et défilent ensemble, tenus à leur bas (un bloc qui
  s'ouvre grandit vers le haut, sa tête ne bouge pas) : un bloc n'est coupé qu'au bord de leur colonne, et ce bord s'efface en fondu tant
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
  d'où elle vient, sur sa branche de base. Cette fusion utilise les mêmes sauvegardes, relevés, résolveur,
  arrêt et Annuler que la synchronisation du §8, puis synchronise le dépôt principal si son réglage le permet.
  Un binaire indécidable garde la version du dépôt à sa place et celle de la copie à côté (`nom.copy.ext`).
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
- Les lectures d'a1pa ne réécrivent jamais l'index : sous Windows, un git qui l'ouvre pendant qu'un autre le remplace
  échoue (« index file open failed »). Un `git diff` de l'arbre de travail le réécrit pour rafraîchir un fichier
  touché sans changement, `GIT_OPTIONAL_LOCKS` ou non : ceux qui lisent des correctifs ou des comptes de lignes (le
  regard du panneau, le diff d'un fichier, l'entrée d'un message de commit) passent `-c diff.autoRefreshIndex=false`
  (`run::KEEP_INDEX`), même sortie ; un diff qui liste des noms, qui compterait ce fichier, s'exécute seul, jamais à
  côté d'un autre git d'a1pa dans le dépôt.
- Un fetch par tour (et un pour le distant de push s'il est autre ; aucun au tour qui suit la résolution des
  conflits du tour d'avant, dont le fetch vaut encore : un push refusé parce que le distant a bougé en refait un), sans fenêtre (`Mode::Background`, SSH en mode batch) ; l'intégration suit le dépôt :
  `branch.<nom>.rebase`, sinon `pull.rebase` (rebase, `--rebase-merges` pour `merges`), sinon un merge, avec
  `pull.ff` (jamais `rebase.updateRefs` : seule la branche courante bouge, celle que l'Annuler reprend). Le push porte
  la branche seule (`refs/heads/<nom>`, quel que soit `push.default`), sauf sous des refspecs de push du distant où il va
  (`remote.<nom>.push`), qui disent seules où elle va (`HEAD:refs/for/main` d'une revue : la branche seule, à chacune
  de ses destinations, jamais une autre branche qu'elles pousseraient aussi, jamais de force), et va à la branche du
  même nom chez le distant : une branche qui en suit une d'un autre nom
  (`switch -c feature origin/main`) est publiée sous le sien, jamais poussée sur l'autre ; un distant de push ou des
  refspecs de l'utilisateur (`pushRemote`, `remote.pushDefault`, `remote.<nom>.push`) décident à sa place ; la
  première publication d'une branche va au `pushRemote` de la branche, sinon au `remote.pushDefault`, sinon au
  distant qu'elle nomme, sinon au premier (celui que le tour récupère), sous les refspecs de ce distant quand il en a
  (toutes celles qui la nomment, le premier motif qui la prend hors de ce qu'un `^` exclut, `:` seulement là où le
  distant l'a déjà ; rien de poussé ni de dit quand aucune ne la prend), et la
  branche ne suit que celle où elles l'envoient sous son nom. Une branche que le distant a déjà sous ce nom (faite
  ailleurs, `--no-track`) n'est pas publiée par ce push : son Annuler la ramène où elle était ; un distant dont le
  fetch ne montre pas la branche (un clone d'une seule branche) n'en dit rien et n'offre pas d'Annuler. Un distant de push autre que celui qu'elle suit est récupéré à chaque tour aussi : ce qu'il a
  dit où sa branche était avant le push, et si un push arrêté l'a atteint (l'Annuler le récupère aussi). Un push
  refusé parce que le distant a avancé recommence au fetch tant que chaque fetch apporte du neuf, sans plafond
  inventé. Jamais de push forcé de lui-même.
- Avant toute intégration, HEAD est gardé sous `refs/a1pa/before-<moment>` (les 20 dernières gardées ; le nom vit
  dans une seule constante, `alpaa_git::KEPT`). Rien n'est intégré sous des modifications de fichiers suivis (un
  agent au travail, l'édition de l'utilisateur) : la ligne le dit, et la synchronisation reprend au regard où
  l'arbre est propre. Une branche que l'utilisateur a réécrite depuis qu'elle est sur le distant (la pointe du
  distant dans son reflog), quand elle va à la branche qu'elle suit (son propre nom, sur ce distant, que le distant
  de push de l'utilisateur soit celui-là ou que ses refspecs y gardent son nom), n'est ni
  intégrée ni poussée : « Pousser par-dessus » devient l'action principale du panneau et pousse, sur son geste, à
  cette branche seulement, jamais à une branche d'un autre nom, avec `--force-with-lease` sur la pointe vue. Un dépôt qui signe ses commits
  (`commit.gpgSign`) n'intègre pas seul (gpg ouvrirait sa fenêtre) : la ligne propose Pull. Un dernier commit
  inhabituel (`unusual`, §7), pesé avant toute intégration, n'est pas poussé avant que l'utilisateur l'ait vu : la
  ligne propose Push.
- Les conflits de sa propre intégration passent au résolveur du panneau (§3), le modèle de la conversation d'abord
  (ceux d'un pull de l'utilisateur restent les siens) ; ce qu'aucun modèle ne tranche (deux binaires, un fichier
  supprimé d'un côté, un fichier laissé ou refusé) est gardé des deux côtés : la version locale à sa place, la
  distante à côté (`nom.origin.ext`, un numéro si la place est prise), les deux ajoutés même sous une règle
  d'ignorés, et la ligne le dit (un fichier supprimé d'un côté est gardé tel que l'autre l'a, et la ligne le dit
  ainsi) ; jamais par-dessus un fichier écrit depuis que git l'a laissé en conflit. Ce n'est ni un agent de code ni
  un tour (choix de l'utilisateur : un modèle sans outil, dont chaque écriture est vérifiée).
- Dès que son intégration s'arrête (des conflits, une fusion qu'un crochet refuse de valider), et de nouveau à
  chaque arrêt suivant (un rebase sur son commit suivant), dans le même verrou, elle en prend le relevé
  (`alpaa_git::record`) : sa marque (le `MERGE_HEAD` et l'heure où git l'a écrit, ou un fichier `a1pa-sync` dans
  le dossier du rebase, que git retire avec lui), HEAD, les entrées d'index qui diffèrent de HEAD, l'empreinte de
  chaque fichier en conflit, puis chaque fichier qu'a1pa écrit (les résolutions, les versions gardées des deux
  côtés) avec l'entrée d'index qu'il leur a posée : un chemin qu'un autre indexe ensuite n'est jamais pris pour le
  sien. Un arrêt de nouveau sur le même commit (une fusion qu'un crochet refuse de valider) garde le relevé qu'il a.
  Le relevé vit avec la note de la synchronisation, dans le dossier de données. Quelqu'un qui indexe un chemin, ou
  modifie un fichier qu'un rebase prendrait, pendant la résolution fait abandonner l'intégration, son travail
  gardé tel quel : la synchronisation reprend une fois l'arbre propre, et la ligne le dit.
- Un modèle qui demande l'utilisateur, un fichier laissé ou le Stop de l'utilisateur défont l'intégration sans
  rien perdre (`alpaa_git::take_back`) : seulement sa propre opération (partie de la référence gardée, à sa marque ;
  une autre est celle de l'utilisateur et le reste) ; chaque chemin dont l'entrée d'index ou les octets ne sont
  plus ceux du relevé, hors des écritures d'a1pa encore telles quelles, est lu, remis comme l'opération l'a laissé
  pour que git accepte d'abandonner, l'opération abandonnée, puis réécrit et réindexé tel qu'il l'était (jamais une
  entrée qu'a1pa a posée) ; un fichier que git ne suit pas à un chemin du commit gardé (recréé où l'autre côté l'avait
  supprimé ; git le dit, jamais un fichier de l'opération sous une autre casse) attend pendant ce temps. Ce qui est
  gardé attend sur le disque, jamais en mémoire seulement : listé dans le dossier git (`a1pa-sync-held`) avant que
  l'arbre soit touché, puis chaque fichier déplacé là tel quel (copié seulement s'il ne se déplace pas : le dossier
  git sur un autre disque, un programme qui le tient), retiré une fois tout réécrit ; un échec ou une fermeture
  d'a1pa le laisse là, et le prochain abandon ou la reprise le réécrit d'abord.
  Une copie attend sous un nom provisoire jusqu'à sa fin ; seul le nom publié est repris. Un reçu posé avant de
  rendre un fichier permet de finir son index après une coupure, sans prendre une copie jamais commencée pour un
  fichier déjà rendu. Un checkout qui dépasse son délai laisse immédiatement la garde attendre sa fin.
  Sa liste dit, pour chaque chemin, ce
  que chaque étape y laisse, su avant l'étape (sa place vide, la version de l'index remise, puis ce que l'abandon
  écrit) : les chemins sont remis par git juste après, seulement là où rien n'est venu depuis (un fichier déplacé
  laisse sa place vide, et git n'écrit pas par-dessus ce que quelqu'un y écrit entre-temps ; une copie gardée n'est
  réécrite que si le fichier est encore tel que copié, sinon l'intégration reste en cours ; un absent est écrit
  seulement s'il l'est encore), et l'abandon n'écrit
  sur rien que l'opération n'a pas touché (un rebase revient à son commit de départ par `reset --merge`, qui refuse
  plutôt qu'écrire sur une modification, puis est quitté, sa branche reprise, là où `rebase --abort` réécrirait
  chaque fichier ; un abandon coupé après ce reset est fini au regard suivant, d'après sa marque dans le dossier du
  rebase) ; la version gardée n'est réécrite que par-dessus l'une d'elles, jamais par-dessus ce que quelqu'un a écrit depuis (a1pa fermé à moitié, puis un éditeur a enregistré le
  fichier), qui reste, la version gardée allant à côté (`nom.kept.ext`), et la ligne le dit ; un fichier qui ne se
  réécrit pas (tenu par un autre programme) est nommé sur la ligne, sa version gardée attendant dans `.git/a1pa-sync-held`
  jusqu'au regard suivant. Git y va jusqu'au bout quoi qu'il arrive à a1pa, comme l'intégration et sa suite (ni
  tube ni arrêt à la chute : son entrée, sa sortie et ses mots passent par des fichiers du dossier git). Quand abandonner perdrait quelque chose (un conflit résolu à la
  main, indexé ou non, un fichier illisible, un dossier fait d'un fichier ou l'inverse, un fichier écrit pendant qu'il
  est gardé, HEAD qui a bougé, aucun relevé) ou que git refuse, rien n'est forcé
  (choix de l'utilisateur) :
  l'intégration reste en cours, la ligne le dit (« Intégration laissée en cours, pour ne rien perdre de ce qui a été
  écrit depuis. », les mots de git au détail), sans Annuler, et rien ne réessaie tant que l'opération est là, même
  après un redémarrage (la note le garde) ; l'utilisateur la finit ou l'abandonne depuis le panneau, la ligne s'en
  va, et un commit qu'il fait part comme un autre, sauf s'il porte des marques de conflit (une intégration conclue
  telle quelle) : la ligne le dit et propose Push ; les marques se lisent dans ce qui partirait, contre ce que le
  distant en a (une ligne qui ouvre un conflit et une qui le ferme, ajoutées au même fichier), jamais dans l'histoire
  plus ancienne. Une opération que l'utilisateur a abandonnée puis relancée (une autre marque) est la sienne : rien
  n'y est résolu ni continué, et la pause prend fin au regard suivant, sa ligne avec. Une
  résolution lancée par l'utilisateur n'est jamais coupée : la synchronisation attend qu'elle finisse. Une panne de
  modèle ou une limite d'usage ne fait que retarder (nouvel essai 5 min plus tard), comme le réseau : un fetch ou un
  push qui n'a pas eu de réponse est un retard quels que soient les mots de git et leur langue, sauf une demande de
  connexion. Une synchronisation coupée par la fermeture d'a1pa (la note le dit, avec la référence gardée écrite
  avant d'être posée) reprend au regard suivant : son intégration à moitié est défaite comme ci-dessus, puis elle
  recommence, sauf si le réglage a été coupé entre-temps. La fermeture ne tue jamais git au milieu d'une
  intégration ou de sa suite : il finit seul, et a1pa attend qu'elle soit relevée, et un abandon qu'il soit fini,
  quelques secondes au plus ; au-delà, ou a1pa planté, la reprise ne fait rien tant que ce git travaille (ses fichiers
  dans le dossier git le disent) : elle laisse le verrou du dépôt et réessaie au regard suivant. Un git qui dépasse
  son temps n'est jamais pris de vitesse : rien n'est abandonné, réécrit, relevé ni relancé sous lui (ni une étape
  essayée de nouveau, ni une synchronisation ou un Annuler qui commence), la note reste, et rien n'est dit tant
  qu'il travaille, dix minutes au plus (au-delà, un crochet qui attend sans fin : la ligne le dit) : la
  synchronisation reprend une fois git fini ; une intégration qui a dépassé son temps est relevée par ce regard
  d'après ce que git a laissé. Un git ordinaire qui dépasse son temps (le status d'un très grand dépôt) est arrêté,
  dit (« git a mis trop de temps à répondre ») et réessayé plus tard. Une étape de l'abandon d'un rebase que git
  refuse après son reset (un verrou tenu, un crochet qui dit non) le laisse en cours, dit avec les mots de git, et ce
  qui était gardé revient aussitôt ; une branche que quelqu'un a déplacée pendant la résolution reste la sienne, le
  rebase gardé tel quel. Une marque illisible un instant n'est jamais prise pour l'opération de l'utilisateur. Coupée entre l'arrêt de git et son relevé (a1pa
  planté), une fusion est relevée de nouveau d'après ce que git a laissé (la même fusion refaite à part, `merge-tree`, qui ne touche ni l'arbre ni
  l'index), puis défaite comme ci-dessus ; un rebase reste alors en cours, dit, et seule l'opération partie de la
  référence gardée, qui porte désormais la marque de la synchronisation, reste sa pause (un rebase que l'utilisateur
  relance du même commit n'est pas le sien). Une pause d'avant un redémarrage dont l'opération est finie ou abandonnée prend fin
  sans rien dire. Une erreur de git pendant la reprise (un index qu'un autre programme tient un instant) est dite, la
  note gardée pour le regard suivant ; seule l'opération de l'utilisateur est laissée à lui. Un Annuler attend
  qu'une synchronisation au travail finisse, ou qu'une synchronisation coupée soit reprise (« un autre git travaille
  dans ce dépôt »), jamais par-dessus sa note.
  Au début de chaque synchronisation, un verrou de référence ou de `packed-refs` vieux de plus de
  10 minutes (laissé par un fetch ou un push coupé à la fermeture) est retiré : un git ne le tient qu'un instant, et
  celui-là refuserait tous les suivants.
- Un crochet de l'utilisateur qui refuse se reconnaît au journal trace2 de git (`GIT_TRACE2_EVENT` vers un fichier neuf
  du dossier git, lu puis retiré : un enfant de la classe `hook` sorti avec un autre code que 0, parmi ceux qui peuvent
  arrêter git : `pre-push`, `reference-transaction`, `pre-merge-commit`, `pre-rebase`, `pre-commit`,
  `prepare-commit-msg`, `commit-msg`, `pre-applypatch`, `applypatch-msg` ; celui de git lui-même d'abord, sinon celui
  d'un git qu'il a lancé, le commit d'un rebase ; `reference-transaction` hors de ses états `committed` et `aborted`, dont
  git ignore le code), quelle que soit la langue des mots de git (choix de l'utilisateur) ;
  des conflits passent avant tout crochet. Il repart à l'agent de la conversation dont le commit est suivi (celle dont
  le tour finit sur un autre commit que celui où il a commencé, ou dont le panneau a commité ; sinon la plus récente du
  dossier, hors corbeille), comme un message de l'utilisateur, en anglais, avec les mots du crochet : il corrige et
  commite, et la synchronisation repart après ce commit. Seul un agent qui lance des commandes le reçoit, jamais deux
  fois les mêmes mots ni plus de 3 fois sans un push entre deux, jamais pour un `pre-rebase` (aucun commit ne le
  corrige) ; sinon la ligne le dit.
- Discret : au repos rien ne s'affiche. Pendant, le bouton principal du panneau dit l'étape (récupération,
  intégration, résolution d'un fichier, envoi), avec « Arrêter la synchronisation » au-dessus pendant toute la
  synchronisation (sa place gardée, désactivé pendant l'intégration elle-même et la suite de l'opération ; la palette ;
  Échap pendant sa résolution seulement et panneau ouvert, Échap étant aussi le Stop du composer) : entre deux étapes,
  ou en arrêtant git pendant qu'il joint le distant (sous Unix prié de finir, il retire ses verrous ; sinon terminé ;
  attendu, puis les verrous qu'il a laissés depuis son départ retirés ; le crochet qu'il a lancé finit seul), jamais
  au milieu d'une intégration ; un push arrêté que le distant avait déjà reçu en entier reste incertain, et son
  Annuler récupère d'abord pour défaire d'après ce que le distant a vraiment ; une intégration en conflit est défaite comme
  ci-dessus, une intégration déjà validée reste, avec son Annuler. Après, une ligne au pied du panneau, au-dessus des
  actions (« Intégré et poussé, 2 conflits résolus »), le détail au clic ou au clavier (le modèle et les fichiers qu'il
  a résolus, qui s'ouvrent contre l'état d'avant, puis les fichiers gardés des deux côtés et les mots de git ou du
  crochet), replié pour chaque nouvelle fin, et ce qui agit dessus : « Annuler la synchronisation », Push quand le
  distant demande une connexion (les identifiants et les fenêtres de l'utilisateur), Réglages quand aucun modèle n'a pu
  résoudre. Une synchronisation qui n'a rien fait ne dit rien et laisse la ligne d'avant. L'état du dépôt est relu à son
  arrêt sur des conflits et à sa fin, et le panneau de chaque dossier du dépôt la montre. La même ligne sous le composer
  des conversations du dépôt, dans la fenêtre et le terminal (`EngineEvent::Synced`), sauf l'arrêt de l'utilisateur,
  que le panneau seul dit ; dans la fenêtre, une ligne qui
  demande quelque chose ouvre le panneau Git au clic ; un simple push n'en dit pas et retire celle d'avant. Le Push ou
  le Pull que la ligne propose, passé, la retire.
- Annuler (sur le geste de l'utilisateur, ses identifiants) : tant que rien n'est parti, la branche revient sur la
  référence gardée (`reset --keep` : une modification faite depuis reste, une qu'il écraserait fait tout refuser) ;
  une fois poussé, un commit par-dessus ramène les fichiers à ce que la branche du distant avait juste avant le push
  (ce que le push y a mis en est retiré, l'info-bulle le dit), poussé à son tour, jamais une réécriture, et s'il ne
  part pas, l'erreur le dit ; une branche publiée repart du distant seulement s'il l'a encore là où elle a été mise
  (`--force-with-lease`). Une branche qui a bougé depuis n'est pas touchée. Un Annuler qui intègre de nouveau (son
  commit poussé par-dessus les nouveaux commits du distant) est noté comme une synchronisation, et la fermeture
  l'attend : coupé, il est repris au regard suivant, rien laissé à moitié. Un Annuler passé efface le nouvel essai
  prévu : seul le commit suivant relance. Une première publication part vers le distant de push de la branche,
  sinon celui du dépôt, sinon le premier, et son Annuler l'en retire, là même, avec l'intégration qui l'a précédée
  (une branche en retard sur celle qu'elle suit).
- « Intégrer » une copie commence par sa fusion dans le dépôt principal, puis suit ce même chemin de
  synchronisation. Cette fusion ne récupère rien : la synchronisation qui la suit récupère avant de pousser, et
  aucun push que le distant refuserait ne part (ni le crochet `pre-push` de l'utilisateur pour rien). Son panneau garde le dossier principal dans le résultat, en mémoire seulement : ouvrir un
  fichier résolu, Annuler, Push ou Pull visent ce dépôt, et leur progression revient aussi au panneau de la copie.
  Le réglage coupé garde la fusion demandée et sa résolution, sans joindre le distant ; un tour au travail dans
  le dépôt principal reporte ses seules étapes distantes à sa fin. Une copie n'est rangée qu'une fois son HEAD
  intégré ; la réussite de cette fusion est retenue avant un éventuel rebase distant, qui peut réécrire ses
  commits. Un commit nouveau dans la copie, une fusion défaite ou laissée en cours garde la copie entière.
  La demande garde la révision de la copie qu'elle doit intégrer, avant d'attendre un autre travail Git.
  Après une coupure, le relevé habituel rend d'abord la fusion interrompue sans perdre les écritures venues
  depuis, puis la demande reprend sur cette même révision. Une copie dont HEAD a changé pendant l'attente
  ou depuis la coupure n'est pas intégrée implicitement : le résultat l'explique, et un nouvel Intégrer
  prend son nouvel état. Un regard sur la copie suffit à réveiller cette reprise dans le principal.
  Une fusion entièrement achevée avant son dernier relevé retrouve sa sauvegarde et son Annuler initial
  seulement si la dernière transition du reflog porte la marque de cette fusion et part du commit gardé.
  Cette preuve couvre l'avance rapide et la fusion achevée par la commande initiale. Une continuation
  résolue dont le commit a fini sans cette marque, un amend ou un reflog changé gardent le travail ;
  la reprise ne leur invente pas un Annuler initial.
  La révision fusionnée reste la même même si un commit est créé pendant que le modèle résout un conflit ;
  la réussite de l'intégration ne dépend pas du rangement, qui vérifie encore cette révision avant de retirer
  la copie et après son nettoyage.
  Le résultat conservé dans la copie offre les mêmes actions depuis le clavier et la palette. Elles visent
  le principal et attendent aussi ses actions en cours. Si une intégration y reste en cours, « Ouvrir le dépôt
  principal » montre son panneau Git normal ; le menu des dossiers revient à la copie. Cette navigation est
  transitoire, sans ajouter le principal aux dossiers de travail de la conversation ni déplacer son agent.
