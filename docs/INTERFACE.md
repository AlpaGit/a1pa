# Interface : défauts et comportements choisis

> Les règles de l'interface qui viennent des choix de l'utilisateur : la fenêtre, le terminal, et ce que la page du
> téléphone partage avec eux (le reste du téléphone est dans [`MOBILE.md`](MOBILE.md)). À lire avant toute tâche qui
> touche une interface ou ce qu'elle montre. Les principes (§3) et le système visuel (§4) d'`AGENTS.md` priment ; le
> pourquoi et les mesures de chaque choix sont dans [`DECISIONS.md`](DECISIONS.md). Le panneau Git, les copies de
> travail et les éditeurs sont dans [`GIT.md`](GIT.md).

---

## 1. Les défauts choisis par l'utilisateur

On ne les change pas sans sa demande. Un réglage resté à son défaut n'est pas écrit dans la config.

| Réglage | Défaut |
|---|---|
| Langue de l'interface | Celle du système (français si le système est en français, anglais sinon) ; Système, Français, English dans les réglages et la palette, appliqué tout de suite. Détection dans `crates/engine/src/lang.rs`, partagée par les interfaces. |
| Couleur de signature | Rose, `#f0609e` en sombre, `#c0266d` en clair, magenta clair sans couleurs 24 bits ; une config sans clé `signature` prend le rose (§5). |
| Notifications du système | Coupées (`notifications` absent ; `true` écrit quand on les allume). |
| Fil | « Complet » (`thread_view` absent) ; « Tours repliés » au choix. |
| Liste des conversations | Par projet (`list_grouping`) ; « Par état » au choix (`"flat"` se lit ainsi). |
| Taille du texte | 100 % (90, 100, 110 ou 125 %) : les cinq tailles suivent ensemble, les interlignes restent sur la grille de 4 px, espacements et contrôles inchangés. |
| Gros collage replié | À partir de 32 Kio. |
| Garder le modèle de dictée chargé | 15 min (non, 2, 5, 15 min, 1 h, toujours). |

Les défauts du moteur vivent dans leur doc : Smart-Compact actif pour tous les modèles (`MEMORY.md` §9 bis), la
reprise des tours après un redémarrage (`MEMORY.md` §7), l'accès complet et Bash pour les agents de code
(`CONNECTORS.md` §6.2 et §6.10), la revue adversariale active (`CONNECTORS.md` §6.12), les décisions auto coupées
(`MEMORY.md` §7.7), la bascule automatique désactivée (`CONNECTORS.md` §4), la recherche web proposée
(`CONNECTORS.md` §6.18), le modèle d'image automatique (`CONNECTORS.md` §6.19), le relais du téléphone désactivé
(`MOBILE.md` §3.1), le rangement des copies après fusion coupé (`GIT.md` §5).

## 2. Un seul moteur, plusieurs interfaces

- **Un seul moteur par dossier de données** (`crates/engine/src/host`). La fenêtre l'héberge quand elle tourne, sinon
  le premier terminal ou l'hôte sans écran de la ligne de commande. Le terminal, le serveur MCP des CLI lancés hors
  d'a1pa et la ligne de commande en sont des clients, par la boucle locale, admis par le jeton tiré au hasard dans
  `instance.port` (un appel sans ce jeton ne reçoit aucune réponse) ; le téléphone, admis par son appairage, passe par
  un pont du moteur qui frappe pour lui, et le jeton ne quitte jamais le PC (`MOBILE.md`). Jamais deux moteurs sur un
  dossier : une fenêtre qui démarre frappe jusqu'à héberger ou faire venir l'autre devant, reprend l'hébergement d'un
  terminal sans rien perdre, et si l'hôte part, un client reprend la main. Aucun verrou : on écrit des deux côtés (le
  brouillon suit `AGENTS.md` §3, « Plusieurs interfaces »).
- **Le protocole** : chaque message est une valeur JSON (une ligne sur la boucle locale, la même sur WebSocket pour le
  téléphone) ; les événements du moteur passent tels quels, une commande de plus coûte une ligne. Tout changement de
  sa forme relève sa version ; deux interfaces de versions différentes (de l'app ou du protocole) ne se parlent pas :
  le client le dit en une ligne, puis prend la place de l'hôte quand il part.
- **Diagnostic en direct** : `a1pa-tui debug --json` lit `debug_state` sur ce même canal local, avec le même jeton
  d'instance, sans port supplémentaire. La réponse porte le PID, la version du protocole, la date et les compteurs
  des conversations déjà ouvertes : tour occupé, appel en cours, réessai armé, messages en attente, âge du tour,
  frontière attendue par la mémoire, feuilles manquantes et compactions de feuilles et de fusions en cours.
  `call_running` inclut la préparation de l'appel et son attente d'admission ; les logs d'admission distinguent
  le temps en file du temps chez le fournisseur.
  Sans attente de mémoire, les feuilles manquantes comptent tout le travail du côté conversation. La file des nœuds
  inclut les nœuds en cours, les deux côtés compris. Les compteurs de mémoire sont pris ensemble ; l'activité et
  l'âge du tour sont lus séparément : le moteur peut avancer entre ces lectures. Aucun message, titre, dossier,
  clé ou jeton n'entre dans la réponse. La lecture n'ouvre aucune
  conversation, ne lance aucun fournisseur et ne lit pas le disque. Sans moteur joignable, la commande échoue sans
  en démarrer un. Sans `--json`, le même JSON est indenté pour être lu.
- **Rien de perdu, rien de fait deux fois** : une commande sans réponse est reposée au nouvel hôte sous le même nom et
  ne s'exécute qu'une fois ; un client relié de nouveau au même hôte (`Welcome.engine`, tiré à chaque démarrage de
  l'hôte) redemande tel quel ce qui attendait, et à un autre hôte comme renvoyé (`again`, le moment du premier envoi)
  ; un message qu'un client envoie porte le nom de son appel tant qu'il attend dans la file ou part vers le journal,
  et un appel renvoyé le retrouve par ce nom, jamais par ses mots ; ce qu'aucun hôte n'a pris est gardé dans
  `<data>/outbox`, montré en attente et pris par le prochain hôte ; les messages qui attendent une réponse passent au
  moteur suivant (`waits.json`).
- **Chacun reçoit ce qui le regarde** : une réponse (une page, une ouverture) ne va qu'à l'interface qui l'a demandée
  ; la liste passe par différences, dite dans l'ordre où elle a été prise ; un client qui rejoint reçoit la liste, les
  connecteurs et ce qui s'écrit ; un client qui ne suit plus est lâché, puis rejoint. Aucune clé d'API, aucune valeur
  de variable d'un connecteur et aucun en-tête ne part vers un client (les noms des variables, si).
- **Les mêmes règles partout** : ce que les interfaces partagent (règles, mots, sections de la liste, ligne d'attente,
  résumé des étapes) vit dans le moteur (`AGENTS.md` §5) ; la page du téléphone, qui ne peut pas le lire, en garde une
  copie fidèle aux mêmes cas de test (`web/sections.js`, `web/mention.js`, `web/track.js`…).
- **Fenêtre fermée** (`alpaa_engine::background`, `crates/app/src/background`) : fermer la fenêtre pendant qu'un tour
  travaille ou attend de redemander tout seul (limite, panne), qu'une file attend, qu'un réveil ou une tâche planifiée
  partira, qu'un travail en arrière-plan ou un service tourne, ou qu'un téléphone est appairé la cache au lieu de
  quitter : le moteur reste l'hôte, et un signe dit ce qui le garde, avec Ouvrir et Quitter (Windows : une icône de la
  zone de notification ; Linux : un StatusNotifierItem ; macOS : le Dock). Ce qui n'attend que l'utilisateur (une
  demande d'accord, une question, une clé à réparer) ne le garde pas. Dès que plus rien ne le garde, le processus se
  termine seul ; sans signe possible, fermer quitte comme avant. Ctrl+Q, la palette et Quitter quittent pour de bon,
  sauf tant qu'une fenêtre du banc reste ouverte : a1pa garde alors son hôte, son icône et sa réouverture jusqu'à
  la dernière fermeture du banc, puis termine le départ demandé. Réouvrir a1pa annule ce départ en attente ;
  fermer arrête la dictée, et aucun code d'appairage ne vit fenêtre cachée. La bulle sans son de la première fermeture
  d'un lancement reste, même notifications coupées : elle dit qu'a1pa tourne encore et où le retrouver, rien des
  conversations (choix de l'utilisateur). Sous macOS aussi, a1pa quitte quand sa dernière fenêtre se ferme et que rien
  ne le garde au travail, comme sous Windows et Linux (choix de l'utilisateur).
- **Ligne de commande** (`a1pa-tui run`, `send`, `ls`, `wait`, `logs`, `stop` : `CONNECTORS.md` §6.13) : sans moteur,
  `run`, `send`, `wait` et `stop` lancent le mode en arrière-plan d'a1pa (le programme de la fenêtre, sans fenêtre,
  `--a1pa-background`) : les règles d'une fenêtre fermée pour ce qui le garde, plus une minute pour la commande
  suivante, son signe (l'icône de la zone de notification, le plateau de Linux, le Dock de macOS) avec Ouvrir, qui
  montre la fenêtre dans le même processus, et Quitter. Sans programme de fenêtre à côté ni bureau (un serveur joint
  par SSH), l'hôte sans écran du terminal. `ls` et `logs` ne lancent rien : sans moteur, ils lisent le dossier de
  données tel qu'il est, sans rien écrire (`STORAGE.md`). Ctrl+C sur une commande qui attend n'arrête que l'attente.
  Rien n'est ajouté aux prompts des agents pour elle : `--help` l'explique. Aucune commande ne change le modèle des
  nouvelles conversations de la fenêtre : le modèle et le préréglage de `run` (`-m`, `-p`) ne valent que pour la
  conversation qu'il crée (choix de l'utilisateur). Un agent peut attendre une autre
  conversation (`run --wait`, `wait`), écart validé de `MEMORY.md` §7.2 (choix de l'utilisateur). Tant qu'une
  commande attend sa conversation, une demande d'accord ou une question en attente garde l'hôte (son signe le dit).
  Quitter exprès (le signe, Ctrl+Q, la palette, le Dock, le terminal qui héberge : tout départ qu'a1pa ne fait pas de
  lui-même quand plus rien ne le garde) le dit aux commandes qui attendent, qui l'écrivent et s'arrêtent sans relancer
  d'hôte. Les outils d'a1pa qui ne font que lire (`list_chats`, `read_chat`) ne demandent jamais d'accord, même
  en Plan. Sous Windows 11, l'icône du mode en arrière-plan va dans la zone cachée, sans bulle quand il vient de la
  ligne de commande (choix de l'utilisateur).

## 3. Composer, fil et messages

- **Images agrandies** : une image ouverte depuis le fil ou le brouillon tient entièrement dans la
  surface disponible de la fenêtre, marges comprises, en gardant ses proportions. Sa taille native
  ne détermine jamais la taille du panneau ; redimensionner la fenêtre ajuste l'image tout de suite.

- **Position après envoi dans la fenêtre** : l'envoi ramène au bas du fil et la réponse grandit à sa suite,
  sans espace artificiel sous le tour et sans remonter le message envoyé au haut de la fenêtre.
  Une lecture plus ancienne reste en place quand un message en file part automatiquement.

- **Largeur et virtualisation dans la fenêtre** : le fil et le composer occupent la largeur disponible de
  leur panneau, avec les marges du thème, sans plafond fixe sur les grands écrans. Chaque élément du tour
  reste une ligne de la liste virtuelle ; un tour courant ne regroupe jamais tout son contenu dans une seule
  ligne. Les éléments hors écran ne sont pas rendus. Le rendu interne d'un message reste celui de son Markdown.
- **Frise du fil** : une bande discrète à gauche rejoint toute la conversation, même hors des pages chargées.
  Elle tient la moitié de la hauteur du fil au plus, centrée, un trait tous les 8 px (moins pour une conversation
  courte, dont la frise est plus courte) ; la place lue est marquée plus longue et plus claire, celle que pointe
  la souris plus discrète ; une conversation qui tient entière à l'écran n'en a pas. Elle passe devant la
  poignée de la liste, la molette défilant toujours le fil.
  Ses repères expriment des positions dans le journal, pas un décompte des messages rédigés. Le survol montre
  un extrait court lu en arrière-plan après 150 ms ; le clic ouvre une fenêtre autour du passage. La frise ne
  charge jamais l'historique entier. Au clavier : Tab la rejoint, les flèches choisissent, Début et Fin
  atteignent les extrémités, Entrée ouvre. Ctrl+G garde la recherche des messages envoyés et la palette.

- **Questions de l'agent** : les cartes de décisions apparaissent dès la question, même pendant un tour en cours.
  Elles ne prennent ni le focus ni la place que le lecteur consulte. `ask` laisse l'agent continuer pendant que
  l'utilisateur répond ; attendre la fin du tour rendrait sa question invisible au moment où il l'annonce.
  Dans la fenêtre, chaque carte disparaît une fois répondue, sans ligne de décision permanente au bas du fil.
  Le bloc entier, son réglage Auto et sa proposition de suite disparaissent quand aucune question n'attend.
  Les réponses transmises restent dans l'historique ; « Toujours » reste accessible depuis la palette.

- **File** : pendant une génération, Entrée met le message en file (pas encore journalisé, donc modifiable ; la
  mémoire n'est pas touchée) ; « Envoyer maintenant » et Ctrl+Entrée le transmettent au tour en cours. Une file restée
  sur disque (arrêt, crash) part toute seule à l'ouverture de sa conversation, et au démarrage pour toute conversation
  qui en a une. Chaque message en file a un identifiant en mémoire seulement : sur disque, la file reste une liste de
  textes (rien quand elle est vide), plus le nom d'appel du message d'un client (§2) ; un geste cliqué deux fois
  n'agit qu'une fois. Pendant une attente entre deux appels, Entrée envoie (`CONNECTORS.md` §4) ; pendant une demande
  d'approbation, voir `CONNECTORS.md` §6.3.
  Dans la fenêtre, « Annuler l'envoi et reprendre le message » retire la ligne et rend son texte et ses pièces
  jointes au composer, avant le brouillon déjà présent. « Envoyer maintenant » conserve cette possibilité tant
  que le connecteur garde le message en attente : lire sa boîte de réception ne vaut pas admission. À sa prise
  pour transmission, le moteur retire la ligne et journalise le message. Si le tour finit sans le prendre, la
  préparation normale du prochain appel prend la file. Une transmission déjà admise ne peut pas être rappelée
  chez le fournisseur ; Stop rend au brouillon les entrées que le connecteur n'a pas transmises.
- **Ligne d'attente** : tant qu'un tour attend son premier mot, réfléchit ou attend entre deux étapes, là où la
  réponse va s'écrire, dans les trois interfaces, un verbe tiré pour le tour (`alpaa_engine::waiting::VERBS`, trente
  par langue, un participe présent en « -ant » en français, un gérondif en « -ing » en anglais, écrits chacun pour sa
  langue, jamais traduits l'un de l'autre ; le même tirage partout, par l'id de la conversation et le message qui a
  ouvert le tour) et un minuteur compté depuis le début du tour que dit le moteur (`Turn`, `Began`), redessiné
  seulement quand son texte change. Un tour commence chaque fois que le moteur se met à demander (un message, la file,
  un message redemandé après une limite, un refus ou un redémarrage) ; « Envoyer maintenant » et un nouvel essai après
  une panne le laissent tel quel. Le verbe et sa marque qui tourne sont dans la couleur de signature, le minuteur
  atténué (`AGENTS.md` §4), avec une bande plus claire qui va et vient (`waiting::shimmer_at`), immobile sous «
  réduire les animations » et sans couleurs 24 bits. Un tour de plus de 10 s garde sa durée, lue dans le journal, au
  bout des actions de la réponse qui le finit ; jamais pour un tour importé.
- **Étapes d'un tour** : une ligne (« 4 fichiers lus, 2 fichiers modifiés, 1 commande ») lue dans les appels
  journalisés (`alpaa_engine::activity`, la même règle pour chaque interface) ; dépliées, une ligne par appel, puis
  chaque fichier modifié (`alpaa_engine::changes`, lu dans les appels qui écrivent, sans lire un fichier ni lancer git
  ; 200 lignes par fichier et 400 par tour au plus). Un refus, un échec ou une interruption se disent ; un chemin se
  coupe par son début.
  Dans la fenêtre, les lignes d'un fichier modifié se sélectionnent, se copient et se citent comme le texte d'une
  réponse, un fichier à la fois ; le signe de chaque ligne (+, −) est dessiné dans une marge, hors de la sélection et
  de la copie. Une ligne plus large que le bloc ne se coupe pas à sa largeur : le bloc défile en travers, comme un
  bloc de code. Au-delà de 400 caractères elle reste coupée, marquée par « … », dans chaque interface (la ligne
  unique d'un fichier minifié ne se dessine pas entière) : ce qui se copie est ce qui se voit.
  Dans la fenêtre, les appels ordinaires sont ouverts par défaut et leurs détails sont repliés : l'entrée et la sortie
  réellement journalisées, pages jointes, se lisent, se sélectionnent et se copient après un clic sur Afficher les détails.
  Le bouton texte de chaque appel les masque ou les affiche ; la ligne de résumé replie le groupe entier. Les consultations de mémoire
  restent repliées par défaut, même au milieu d'autres outils. Les détails se lisent par références au journal,
  puis leur rendu est gardé tant que leurs pages sont chargées ; aucun contenu n'est ajouté au journal ou aux
  résumés pour l'interface. Ce qu'un fournisseur n'a pas transmis ou qu'une sortie journalisée a coupé ne se
  reconstruit pas.
- **Fichiers joints** (`CONNECTORS.md` §6.11, `STORAGE.md` §3.6) : coller n'enregistre rien d'abord ; une copie qui
  contient des mots est collée en mots ; un envoi attend le fichier qui s'ajoute ; les fichiers d'un message envoyé se
  montrent en puces comme ceux du brouillon, jamais en barrières de code (`alpaa_engine::sent_files`) ; un Stop les
  rend au brouillon tels qu'envoyés.
- **Gros collage** : un collage de 32 Kio au moins se replie en une pièce du champ (`alpaa_ui::Piece`), qui se
  comporte comme un seul caractère et se déplie en place. Copier, Couper et tout ce que lit le composer (envoi,
  brouillon, file) donnent le texte collé mot pour mot, jamais une étiquette à la place du texte. Après un
  redémarrage, un brouillon revient déplié (laissé tel quel par l'utilisateur). Le terminal et le téléphone collent en
  ligne.
- **Commandes `/`** : un seul registre dans le moteur (`alpaa_engine::slash`). Les commandes d'a1pa sont nommées en
  français et en anglais, sans accent, l'un ou l'autre nom quelle que soit la langue, jamais envoyées ni journalisées
  ; sans mots, elles ouvrent le choix qu'elles concernent. Les modèles de prompts de l'utilisateur (`commands/` à côté
  de la config, `.a1pa/commands` des dossiers de la conversation, celui du dossier l'emporte) sont relus à chaque
  usage, envoyés développés et journalisés tels qu'envoyés. Les commandes du CLI de la conversation ne sont proposées
  que Smart-Compact coupé. Jamais bloquant : une ligne qui ne nomme rien de connu part comme un message, une commande
  sans mots ne se lance que seule, `//` envoie un `/`.
- **`@` et le menu « + »** : le contexte d'une autre conversation (ses points clés, la vue des compactions, ou toute
  sa vue) est joint comme un fichier texte, un message de l'utilisateur comme un autre, sans écart à `MEMORY.md` ; que
  le modèle lise lui-même une autre conversation attend les mesures du §12 de `MEMORY.md` et l'accord de
  l'utilisateur. Le menu « + » ne montre que ce qui s'applique (`alpaa_engine::plus`) ; le bouton du mode ouvre un
  menu, il ne fait plus tourner les modes. Les commandes `!` : `MEMORY.md` §7.13.
- **`@` et les fichiers** (`alpaa_engine::plus::files`) : dans une conversation liée à des dossiers, `@` propose
  d'abord leurs fichiers (git les liste, sinon une marche qui saute les dossiers de build, 20 000 au plus ; par genre
  de correspondance, le nom tapé entier, puis le chemin, puis lettre à lettre, où la qualité de la correspondance
  passe ensuite avant le reste, `@mainrs` met `src/main.rs` en tête ; ceux nommés pendant ce lancement d'abord à
  égalité, puis les plus récents ; un fichier qui n'est plus sur le disque n'est pas proposé), au-dessus des
  conversations. `@src/main.rs#20-45` nomme des lignes. Pour un agent de code au travail dans les dossiers, la mention
  part telle quelle, par un chemin qu'il trouve (entier au-delà du premier de plusieurs dossiers) : il lit le fichier
  lui-même ; pour tout autre modèle, le fichier choisi est joint au brouillon comme un fichier texte nommé par son
  chemin et les lignes vraiment jointes (`src/main.rs:20-45`, `src/main.rs:7`), 256 Kio au plus, un fichier qui n'est
  pas du texte joint entier ; un fichier qui ne se joint pas le dit sous le composer. Une réponse ne se montre que si
  elle répond au début de ce qui est tapé, jamais une fois une espace après le mot (une mention faite le reste), et la
  ligne choisie reste sur ce qu'elle était quand les fichiers arrivent. Le choix est fait au moment du clic : un
  `@chemin` tapé en entier sans la liste n'est pas joint, un chemin qui contient une espace ne se nomme pas, et passer
  ensuite d'un agent de code à un modèle de chat ne joint pas le fichier après coup. Rien n'est écrit sur le disque
  pour la liste.
- **Modèle, effort et vitesse** : un seul bouton dit le modèle, l'effort et, pour une vitesse plus rapide, son éclair,
  et ouvre un panneau au-dessus du champ, jamais dessus. Il n'y a pas de niveau d'effort « par défaut » : une
  conversation montre et envoie toujours un vrai niveau (le sien si le modèle le prend, sinon le niveau par défaut du
  modèle, `Offering::default_effort`), envoyé par son nom par-dessus le réglage de l'utilisateur dans son CLI ou son
  agent ; Ctrl+Maj+E fait le tour des vrais niveaux. Le niveau en grand est dans la couleur de signature (`AGENTS.md`
  §4) et jamais plus petit que le grand texte (14 pt gras, 18,7 px), quelle que soit la taille du texte. La
  description d'un modèle est celle de son fournisseur (`Offering::about`), jamais un texte de nous à sa place. Sous
  le curseur des efforts, un modèle dont le catalogue sait à partir de quel effort il fouille de lui-même la mémoire
  d'une conversation le dit (`effort::recall_note`, `Model::recalls_from`), quel que soit l'effort choisi : rien ne
  bouge quand on change d'effort.
  Une carte du composer étroite (moins de 400 px, `COMPOSER_NARROW` : une fenêtre étroite, la liste ouverte) laisse
  l'effort au panneau et le bouton du mode hors de sa ligne (ses touches et la palette ouvrent toujours son menu) :
  le nom du modèle garde la place, et la ligne suit la largeur à l'image qui suit son changement (la largeur
  d'une carte n'est connue qu'une fois mise en page, après son rendu). Favoris et masqués dans la config (`favorite_models`, `hidden_models`, rien d'écrit sans eux) ; Alt+M passe au
  modèle récent (Ctrl+M sous macOS, où Option+M tape un caractère). La vitesse : `CONNECTORS.md` §7.
- **Un message vers plusieurs modèles** (Maj et un clic dans la liste des modèles) : la conversation répond sur son
  modèle, chaque autre modèle comme une relance sur une branche coupée après le message, une fois celui-ci journalisé
  (une seule fois). Dans des dossiers, les autres modèles travaillent en Plan et sans l'objectif ; le choix vit en
  mémoire seulement.
- **Markdown** : les réponses, les bulles des messages envoyés et le composer passent par le même analyseur et les
  mêmes options (pulldown-cmark). Une bulle montre ce qui a été tapé : une ligne tapée reste une ligne, une barre
  oblique inverse devant un signe reste, un dollar n'ouvre pas de formule, un message qui ne dessinerait rien se
  montre tel qu'écrit, et copier garde le texte tel qu'écrit. Le composer met le Markdown en forme pendant la frappe ;
  ses marques restent visibles, pâles, jamais cachées (`AGENTS.md` §3, principe 5). Formules et organigrammes Mermaid
  sont dessinés sans webview ni dépendance (`crates/ui/src/markdown/math`, `diagram`) ; ce que le lecteur ne lit pas
  s'affiche tel qu'écrit, et un prix reste un prix ; le terminal et le téléphone montrent la source. Le code est
  coloré par les grammaires de `bat` (`two-face`, Oniguruma), en six classes de jetons du thème, chacune à 4,5:1 sur
  `code_bg`, les chaînes, les types et les nombres séparés aussi par leur clarté (1,25 au moins entre eux et avec le
  texte) ; lu hors du fil de la fenêtre, une fois par bloc fermé ; un bloc en cours ou de plus de 256 Kio reste sans
  couleur.
- **Défilement** : la molette et le pavé tactile passent par l'écouteur du fil, au pixel (un cran glisse en 120 ms,
  tout de suite sous « réduire les animations ») ; ce qui tient dans la vue ne bouge jamais. Aucun espace
  artificiel n'est ajouté sous le tour ; « Aller en bas » se montre quand le lecteur quitte le bas du fil. Un message lointain (une recherche, « Aller
  à un message ») s'ouvre dans une fenêtre autour de lui, jamais en chargeant tout ce qui le sépare de la fin
  (`AGENTS.md` §8) ; le mot trouvé vient au tiers haut. L'anneau du curseur du fil ne se dessine qu'après le clavier.
- **Tours repliés** (`alpaa_engine::fold`) : un tour fini montre ce qui l'a ouvert et sa réponse finale ; un tour qui
  ne finit pas par sa réponse reste entier ; ce qui a été vu au travail reste entier jusqu'à ce que la conversation se
  montre de nouveau : rien ne bouge sous le lecteur.
- **Sélection et citation** : le texte des réponses et des bulles se sélectionne et se copie en texte brut ; « Citer »
  (Alt+Q, Ctrl+Q sous macOS) le met en Markdown à la place du curseur du composer, sans rien remplacer. De même
  dans les étapes d'un tour (les détails d'un appel, les lignes d'un fichier modifié), où un clic droit sur la
  sélection, Maj+F10 ou la touche Menu offrent Copier et Citer.
- **Historique** (Cmd/Ctrl+R) : les messages envoyés (trouvés par l'index, rien de gardé en plus ; ceux d'un CLI lancé
  hors d'a1pa compris) et les textes effacés du champ (`cleared.json`) ; celui choisi revient après ce que tient le
  champ, jamais par-dessus ; jamais un texte qu'a1pa a écrit pour un geste.
- **Commandes connues d'une réponse** : un clic les met dans le champ, jamais envoyées ; ce que tenait le champ est
  mis de côté d'abord.
- **Sélection de l'éditeur** (`alpaa_engine::editor`) : jointe sur un geste seulement (Ctrl+E, Cmd+E sous macOS),
  jamais d'elle-même. a1pa ne reste connecté à l'extension d'un éditeur que le temps de la lecture, jamais en tâche de
  fond, et ne lit jamais un éditeur dont l'extension a déjà un client (un `claude` de l'utilisateur) : sa session
  n'est jamais coupée (choix de l'utilisateur).
- **Dictée** (`alpaa_engine::dictation`) : locale, par `transcribe-cpp` et `cpal`. Un modèle (et Silero avec lui)
  n'est téléchargé que sur le geste de l'utilisateur, vérifié par sa taille et son SHA-256, gardé dans le dossier de
  données de la machine (`speech/`) ; ensuite rien ne quitte la machine, et le son n'est écrit nulle part. La
  transcription tourne dans un processus enfant (`--a1pa-dictation`) : un abandon du moteur n'emporte que lui. Alt+D
  (Ctrl+D sous macOS) ; Entrée écrit ce qui a été dit au curseur sans rien envoyer, Échap l'abandonne ; les mots vont
  au volet où la dictée a commencé, sans prendre le focus.
- **Question à côté** : `MEMORY.md` §8 bis ; ce qui est tapé et pas posé reste à la fenêtre, par conversation.

## 4. Liste, palette, volets et pages

- **Création globale** : le « + » de la liste et celui de la barre de titre ouvrent un dialogue avec
  Nouveau projet et Nouvelle conversation. Un projet demande d'abord un dossier et crée ensuite une conversation
  dans ce dossier. Annuler le sélecteur ne crée rien et revient au choix. Une conversation garde la création
  habituelle, avec les dossiers courants ; Ctrl+N reste son accès direct. Le choix se ferme par Échap ou un clic
  extérieur et rend le focus sans perdre les brouillons. La palette ouvre aussi ce dialogue.
- **Liste** : ses sections viennent du moteur (`alpaa_engine::sections`, ses mots dans `sections::said`), les mêmes
  dans les trois interfaces. Par projet : les projets dans l'ordre de leur création (la naissance de leur plus
  ancienne conversation, rangées et en veille comprises, puis leur chemin pour deux projets nés au même moment),
  si bien qu'un projet garde sa place quoi qu'il s'y passe, les épinglés d'abord ; les 7 conversations les plus récentes d'un projet, puis seulement ce qui
  travaille, attend, n'est pas vu et la conversation montrée, « Voir plus » pour le reste ; par état : À toi, Échecs,
  À relire, Au travail, Fini. Veille et rangement sont dans la méta (rien d'écrit au repos), effacés par un message de
  l'utilisateur ; ce qui attend l'utilisateur n'est jamais caché (ni en veille, ni rangé, ni replié), et ce qui
  travaille n'est jamais rangé pour son inactivité. Une ligne finit par son état (l'attente de l'utilisateur, seul
  état en couleur ; au travail ; échec ou fin pas vus, atténués), sinon par le moment de sa dernière activité (rien
  pendant sa première minute), dans une place de largeur fixe. Sa ligne d'infos ne dit que ce qui est propre à la
  conversation (sa copie de travail, sa branche, sa PR) ; la PR d'un dossier partagé par plusieurs conversations et
  les fichiers modifiés restent dans la carte (choix de l'utilisateur) ; sa carte vient après 500 ms de survol ou de
  curseur, sans prendre le focus. L'icône d'un projet est celle choisie (réduite à 64 px au moment du choix, un SVG
  gardé tel quel ; `STORAGE.md`), sinon celle de son dossier, sinon son initiale. Le pied de la liste est une rangée d'icônes (Importer, Analytics, Usage,
  Téléphone, Réglages) ; Importer ne se masque jamais (choix de l'utilisateur), et le code du téléphone ne vit que sur
  sa page. Dans la fenêtre, la liste se redimensionne par son bord droit, de 200 à 480 px (jamais au point de
  retirer à la page sa largeur minimale et, dans une fenêtre étroite, jamais au-delà de sa largeur d'origine), un
  double clic lui rend sa largeur ; Élargir et Rétrécir la liste sont dans la palette. La largeur demandée est
  gardée dans les réglages, pas celle qu'une fenêtre étroite lui laisse (`list_width`, rien d'écrit à sa largeur
  d'origine).
- **Piste des sous-conversations** (`alpaa_engine::subchats::track`, les mêmes règles partout) : les enfants d'une
  conversation vivent dans sa piste tant qu'ils ne sont pas détachés, et ce qui attend dans un enfant remonte à
  son parent. La fenêtre les affiche aussi en arborescence dans la liste de gauche, sous leur parent immédiat,
  petits-enfants compris, une ligne par famille de branches. Hors d'un arbre, une ligne sans enfants ne réserve
  aucun emplacement de chevron vide devant son titre. Un projet n'ajoute aucun retrait aux conversations : seuls
  les descendants et les copies de travail partagées sont indentés. Un petit raccord en angle droit,
  dessiné entre l'axe du chevron parent et celui de l'enfant, identifie les sous-agents. Les titres des enfants
  suivent la même colonne, qu'ils aient eux-mêmes des enfants ou non. Les traits continuent derrière
  les descendants jusqu'au dernier enfant. Leur hauteur suit la ligne,
  même lorsqu'une information secondaire est affichée.
  Le chevron reste proche du titre sans réduire sa cible de clic. Il replie ou déplie les enfants sans changer
  leur activité ; ils sont dépliés au défaut. Dans la liste, les touches flèche droite et flèche gauche ouvrent
  et replient l'arbre, puis passent au premier enfant ou au parent. La palette offre aussi le repli de l'arbre de
  la conversation courante. Ouvrir un enfant depuis ailleurs révèle ses ancêtres ; replier l'enfant sélectionné
  marque son plus proche ancêtre visible. Les choix de repli restent dans la fenêtre, sans écriture sur disque.
  L'ordre reste stable sous le pointeur, et un nouvel enfant attend son départ pour apparaître.
  Dans la fenêtre, le menu au-dessus du composer ne liste que le travail courant ou ce qui appelle
  l'utilisateur : les enfants au repos et terminés, et les sous-agents du CLI finis, n'y apparaissent pas.
  Une attente de reprise, un travail en arrière-plan ou un chemin vers un descendant actif reste visible,
  avec son état en mots. Ce filtre ne range, n'arrête ni ne supprime aucune conversation.
  « Ranger les finies » les range sans les détacher, « Tout arrêter » arrête comme un
  Stop sans rien jeter, « Détacher » s'annule. Une ligne de la piste ne montre pas le texte de la tâche, que le titre
  de l'enfant nomme (choix de l'utilisateur). Après les enfants, les sous-agents du CLI (`subchats::track::agents`,
  `CONNECTORS.md` §6.21) : ceux qui tournent puis ceux du dernier tour, sous le nom de leur CLI (« Sous-agents de
  Codex »), leur état d'abord et « en arrière-plan » ; un clic ouvre le fil en lecture seule, sans champ, en direct puis relu du
  fichier (un dialogue dans la fenêtre et le terminal, une feuille sur le téléphone). Un sous-agent en arrière-plan se
  montre là, jamais parmi les travaux en arrière-plan au-dessus du composer.
- **Limites des sous-agents** : dans Agents des Réglages, deux champs libres, « Au total » pour la famille et
  « Par agent » pour les enfants directs ; vides, Sans limite. « Déléguer par a1pa seulement » force les
  conversations avec leur mémoire même sans limite ; toute limite active coupe déjà les sous-agents propres au
  CLI pour garantir la famille. Le menu Agent, aussi sur une API, et la palette ouvrent les mêmes champs pour
  la conversation ; « Suivre le parent et les réglages » retire son choix. Elle peut resserrer une limite de ses
  parents, jamais l'élargir. Les valeurs saisies restent les siennes et les comptes indiquent la borne réellement
  applicable. Une borne active met les comptes dans la piste, jamais un compteur sans limite. La ligne nomme
  explicitement les sous-agents actifs et les enfants directs ; les conversations au repos ou terminées ne
  consomment pas de place. Les départs suivants
  suivent les nouveaux réglages ; un appel du CLI déjà ouvert finit avec ses outils. Terminal : dialogue des
  réglages et du mode, Entrée édite un nombre, un champ vide retire sa borne, L ouvre les limites depuis la piste.
  Téléphone : même feuille du menu Agent et de la piste ; le choix global est dans Usage, auprès des agents.
- **Compte dans le sélecteur de modèles** : le nom du compte reste en tête du groupe, avec l'identité
  connue (généralement l'adresse courriel) juste dessous, atténuée et coupée à la largeur disponible.
  Une identité encore inconnue ne réserve aucune ligne vide. Même règle dans les trois interfaces.
- **Sélecteur de modèles en deux temps** (fenêtre, `composer/pick_accounts.rs`) : il s'ouvre sur les comptes,
  un par ligne, dans l'ordre des réglages : la marque et le nom, l'identité, la jauge, puis la part utilisée et
  le jour et l'heure de la remise à zéro (« 42 % utilisés, réinitialisé jeudi 26 à 14:00 ») ou l'état du compte
  avec « Se reconnecter » ; celui de la conversation est coché et en surbrillance. Un clic, Entrée ou
  Cmd/Ctrl+chiffre ouvre ses modèles sous son en-tête (sa jauge et son rythme), et lit son catalogue s'il n'est
  pas encore arrivé ; Échap ou le chevron avant le filtre revient aux comptes, Cmd/Ctrl+Maj+haut et bas passent
  au compte d'avant ou d'après. Des mots tapés sur les comptes cherchent un modèle dans tous à la fois, celui de
  la conversation d'abord ; dans un compte, dans ses seuls modèles. Les préréglages restent en tête des comptes.
  Avec un seul connecteur, ses modèles s'affichent tout de suite.
- **Agent et permissions** : deux menus distincts dans le composer. Permissions garde uniquement Plan,
  Supervisé, Accepter les modifications, Auto, Accès complet et le retour au réglage global, selon les modes
  réellement disponibles, avec ou sans projet lié. Sans dossier choisi, l'agent utilise le dossier personnel
  sans l'associer comme projet. Agent contient les continuations Python seul et outils habituels, les limites des
  sous-agents et la revue adversariale quand elle s'applique. En Python seul, les permissions indiquent l'accès
  complet effectif ; changer les outils se fait depuis Agent. Chaque menu est accessible au clavier et dans la
  palette. Choix explicite de l'utilisateur du 16 novembre 2026.
- **Python seul** (`PYTHON.md`) : le menu Agent et la palette des trois interfaces proposent « Continuer avec
  Python seul », puis le retour aux outils habituels. Une conversation non vide ouvre la branche réellement
  renvoyée par le moteur ; une conversation vide garde son identifiant. Une demande répétée attend le premier
  résultat. Le choix explique l'accès complet, la mémoire Smart-Compact active et le noyau neuf sans rejeu.
  Les permissions Plan et Supervisé ne sont pas proposées pour ce noyau. Un compte ChatGPT affiche aussi
  l'exception exec et wait comme transport vers Python. Les textes français et anglais viennent de `python::said`.
- **États** (`alpaa_engine::unseen`) : au travail, fini pas vu, échec pas vu, les mêmes dans les trois interfaces, en
  mémoire seulement (zéro octet : après un redémarrage rien n'est « pas vu », validé par l'utilisateur) ; une
  conversation n'est « vue » que fenêtre active (validé). « Marquer comme non lue » ne notifie pas.
- **Volets** : jusqu'à quatre, une conversation ouverte une fois ; Alt+1 à 4 (Ctrl sous macOS) vont au volet N
  (validé), Ctrl+1 à 9 restant la N-ième conversation de la liste ; 360 px de large et 320 px de haut au moins par
  volet, sinon des onglets ; la disposition dans `panes.json`, rien pour un seul volet. Le terminal n'a pas de volets.
- **Salons** : un salon n'est jamais une ligne de la liste, dans aucune des trois interfaces (ni section, ni
  ligne : `alpaa_engine::sections` ne le place pas). On y entre par ses membres. Dans la fenêtre, la barre de titre
  d'une conversation qui est dans un salon porte un bouton (l'icône de groupe, absent tant que le salon n'existe
  pas) : il ouvre le salon dans un volet à droite, où l'on écrit ensuite, et referme ce volet, sans notice puisque
  le bouton le rouvre ; « Ouvrir le salon de cette conversation » et « Nouveau salon avec cette conversation » de
  la palette l'ouvrent de la même façon. Un salon montré seul n'a pas ce bouton. Le terminal, sans volets, l'ouvre
  depuis sa palette à la place de la conversation. Le téléphone, depuis les actions d'une conversation membre
  (`roomOf` de `web/state.js`, la même règle que `rooms::room_of`). Une conversation lancée par une autre est
  dans le salon de celle-ci (`docs/MEMORY.md` §7.8) : son bouton ouvre le salon de son coordinateur. Quand les
  quatre volets sont pris, le salon prend la place de la conversation montrée (la règle du cinquième volet), et
  le bouton la lui rend au lieu de fermer le volet. Précédent et suivant ne s'arrêtent jamais sur un salon. Un
  salon fusionné dans un autre ferme le volet qui le montrait encore, et Annuler le rouvre. Un salon où personne
  n'a écrit dit à quoi il sert (« Rien n'a encore été dit ici »), sans la question ni les dossiers d'une
  conversation neuve. La palette ouverte vide ne liste pas les salons, ni les gestes qui en comptent un par salon
  (« Mettre dans le salon », « Fusionner ce salon dans ») : on les trouve par leurs mots, dans la fenêtre comme
  dans le terminal.
- **Notice « Annuler »** : 5 s comptées fenêtre active, Cmd/Ctrl+Z annule même depuis un champ (`AGENTS.md` §3). Sur
  une conversation, elle flotte en bas à droite de la zone du fil, à l'écart de ce qui est mesuré sur son chemin,
  jamais déplacée sous le pointeur, sans prendre le focus ni Entrée ; sur une page sans composer (Réglages, Usage,
  Analytics…), une bande à son pied, sans ombre (validé par l'utilisateur).
- **Notifications du système** : coupées par défaut. Seulement quand la fenêtre n'est pas au premier plan, pour les
  conversations où cette fenêtre a envoyé un message pendant ce lancement, par une règle pure du moteur
  (`alpaa_engine::notify::told`), et seulement pour ce qui attend l'utilisateur : une question ou une demande
  d'accord ouverte, un échec que seul l'utilisateur répare, une réponse coupée à sa longueur maximale, un objectif
  bloqué sur sa réponse. Jamais pour un travail fini (une réponse, un objectif atteint), que disent les marques de la
  liste, ni pour une limite ou une panne. Une capture ou un script n'atteint
  jamais le système.
- **Badge de la barre des tâches** (`crates/app/src/badge`) : le bouton d'a1pa porte un nombre, compté parmi les
  conversations de la liste, jamais les sous-agents d'une piste (ce qui attend dans un enfant remonte à son parent),
  chacune une fois : combien attendent l'utilisateur, selon la règle des notifications (une question, que l'agent
  l'attende ou continue en attendant ; une demande d'accord ; un échec que seul l'utilisateur répare ou une réponse
  coupée ; un objectif bloqué), sur un disque de la couleur d'avertissement ; « 9+ » au-delà de 9 ; rien pour une
  conversation au travail, finie, en échec sans être vue, ni pour un échec qui se répare seul (une limite, une
  panne), que la marque de la liste dit (choix de l'utilisateur du 2026-11-19). Le détail est dans sa description,
  pour un lecteur d'écran. Le bouton ne clignote pas.
  Le badge est dessiné à l'échelle de l'écran de la fenêtre, et refait quand elle change d'écran ou d'échelle.
  Windows seulement pour l'instant ; une capture ou un script l'écrit dans son journal au lieu du système.
- **Palette** : chaque réglage y est trouvé par ses mots en français et en anglais (`alpaa_engine::setting_list`, un
  test garde chaque clé de la config couverte ou justifiée) ; ouverte vide, elle propose ce que le moment rend
  probable (`alpaa_engine::suggest`), et rien quand le moment n'a rien de particulier.
- **Clavier** : la liste est un arrêt de Tab avec un curseur ; F6 et Maj+F6 passent d'une zone à l'autre en gardant le
  focus de chacune ; Cmd/Ctrl tenu seul 200 ms montre les touches ; Alt+← et Alt+→ parcourent les conversations vues ;
  Ctrl+Z annule par groupe d'actions du même type. Les raccourcis se changent dans la section « Raccourcis » des
  Réglages (toutes les actions de la fenêtre, une liste fixe en cartes par sujet, chacune nommée par ce qu'elle fait
  quel que soit le moment, `actions::listed` ; ses touches à droite, comme elles s'appliquent ; un clic ou Entrée
  les écoute : les touches pressées ensuite les remplacent, une, ou deux à la suite quand la seconde suit en moins
  d'une seconde, chacune avec Ctrl, Alt, Cmd ou une touche F (une touche qui tape ou déplace n'est pas prise : une
  lettre, Entrée, Espace, une flèche, Début ou Page haut prendraient la frappe ou le déplacement des champs ; une
  action dont les touches d'a1pa sont ainsi, « Élément suivant » par exemple, retrouve les siennes par « Revenir au
  défaut »), Échap les laisse, Retour arrière ou Suppr les retire toutes, Tab passe, un clic ailleurs arrête ; une
  touche qu'une autre action a aussi le dit sous la ligne, et ne se montre plus sous celle qui l'a perdue, comme des
  touches qui commencent la suite d'une autre action ou commencent par sa touche (l'une attend alors un instant la
  seconde) et un changement que le fichier ne prend pas (un `keys.toml` qui n'est pas du texte, une écriture
  refusée, un Annuler qui n'a pas pu l'écrire, dit aussi dans la notice) ; chaque phrase part
  dès qu'elle n'est plus vraie (un Annuler, un fichier réparé) ; « Revenir au défaut » quand le fichier nomme l'action,
  qui y redevient la ligne commentée de départ ; chaque changement propose Annuler, et le fichier est écrit à côté puis
  mis en place, jamais à moitié) ou à la main dans `keys.toml`, qui ne
  tient que ce que l'utilisateur change et n'est écrit que par cette section ou au geste « Modifier les raccourcis
  clavier », écrit la première fois avec chaque action commentée sous son sujet ; une ligne qui ne s'applique pas est
  laissée seule de côté, et une touche sans Ctrl, Alt ni Cmd écrite à la main pour une action dont les touches d'a1pa
  en ont ne vaut pas dans un champ de texte. La fenêtre seule : le terminal garde ses touches.
- **Réglages** : une section à la fois (`setting_list::SECTIONS`, suivi aussi par les palettes), son nom en titre,
  dans une colonne de la largeur des messages. Fenêtre large : l'index prend la place de la liste des conversations,
  « Retour » en haut ; étroite (moins de 760 px), la liste des sections, puis la section avec « Retour ». Échap et
  Ctrl+, ramènent à la conversation. Un réglage est une ligne (son titre sur une ligne et son contrôle à droite :
  interrupteur, segment ou liste déroulante de `crates/ui` ; un indice court dessous, de la largeur de la carte), les
  lignes d'un sujet dans une carte sans bordure ; une liste ou un champ va sous ses mots. Les modèles des tâches de fond (commit, juge, revue, images) ont une ligne
  chacun (leur carte, la Bascule et leurs entrées de palette ne viennent qu'avec un connecteur) ; les modèles de dictée s'ouvrent dans une feuille ; la Bascule automatique est dans Connecteurs ; « À
  propos » dit la version, la mise à jour, le diagnostic et les journaux. Chaque réglage est joignable depuis la
  palette, qui ouvre sa section, amène sa carte en haut, puis sa ligne sous les yeux ; les cartes de chaque section
  viennent d'une table du moteur (`setting_list::held`). Les listes d'objets (préréglages, tâches planifiées, serveurs
  MCP, téléphones, sources d'import, skills, connecteurs de la Bascule) sont des lignes d'une carte, leur action à
  droite ; vide, une ligne dit ce qu'ils sont et porte le bouton qui en fait un (un serveur MCP s'écrit dans un
  fichier, que sa ligne nomme). Une carte amenée par la palette garde au-dessus d'elle l'écart de la page. Les
  agents tout faits (`MEMORY.md` §7.2, `ready`) ont leur carte dans Agents, une ligne chacun : son nom, sa note en
  indice (celle de l'utilisateur, sinon celle d'a1pa), à droite ce qu'il prendrait pour une nouvelle conversation
  (« Automatique : Haiku 5.5 », le modèle fixé, « Masqué aux agents »), qui ouvre la ligne sur place : son modèle
  (Automatique, ou un modèle des connecteurs), son effort (ceux que ce modèle prend), son mode (les quatre qui le
  bornent, ou « Celui de la conversation »), sa note (vide : celle d'a1pa), « Proposé aux agents », et « Revenir au
  défaut », toujours à sa place et actif une fois changé, avec Annuler (ce qu'une version plus récente a écrit
  reste) ; la palette a une entrée par agent, qui l'ouvre. Pas dans le sélecteur de
  modèle : il sert à la conversation montrée, eux aux conversations qu'elle lance. Les
  fournisseurs : `CONNECTORS.md` §1.6. Le terminal suit la même forme : « Réglages » de la palette (et `/reglages`)
  liste les sections où il a une ligne, Entrée en ouvre une, ses réglages un par ligne (titre, valeur à droite) ;
  Entrée change la ligne sur place ou ouvre son dialogue, dont Échap revient à la section ; Échap revient aux
  sections, puis ferme. La Bascule est dans Connecteurs, le modèle des messages de commit et le modèle d'image sur une
  ligne chacun (Entrée ouvre leurs choix dans la palette) ; le thème et la langue se changent sur leur ligne, et la
  fenêtre les suit aussitôt (comme tout terminal ouvert). Les lignes du terminal sont celles que
  `setting_list::ALL` lui donne (son drapeau `terminal`) : les modèles masqués et les instructions n'y sont pas. Les titres et valeurs partagés vivent dans le moteur (`setting_list::words`). Dans la
  palette du terminal, une action dont le nom commence par le premier mot tapé vient d'abord. Les agents tout faits y
  ont une ligne de la section Agents (et la palette) qui ouvre leur dialogue : une ligne chacun, ce qu'il prend pour une
  nouvelle conversation (`ready::for_new`), la note de celui sous le curseur ; Entrée en ouvre un, ses lignes comme
  dans la fenêtre (les modèles groupés par connecteur, trouvés par les mots tapés), Échap remonte d'un cran, « Revenir
  au défaut » s'annule par Ctrl+Z ; chaque agent a son entrée de palette. Le téléphone les liste dans sa feuille Usage
  (ses réglages, `MOBILE.md` §2), une feuille aux mêmes lignes par agent, Annuler après « Revenir au défaut » ; il ne
  résout rien lui-même : il demande au PC ce que chacun prend pour une nouvelle conversation (`ready_now`, à chaque
  ouverture et après chaque changement), le dit comme la fenêtre (« Automatique : Haiku 5.5 ») et offre les niveaux
  d'effort de ce modèle ; tant que le PC n'a pas répondu, « Automatique » seul, jamais un modèle deviné, et la règle
  parmi les choix du modèle. La réponse ne déplace rien : les mots changent sur place, et la ligne d'effort garde sa
  place (« Aucun » quand ce modèle n'en prend pas).

- **Analytics et Usage** : deux pages à elles, ouvertes depuis le pied de la liste et la palette, hors des réglages.
  Tout vient du relevé par jour (`crates/engine/src/tally`, `STORAGE.md` §8) : rien n'est estimé, rien ne quitte la
  machine, dessiné sur des canvas de GPUI sans dépendance de graphiques. L'économie du cache se calcule à la lecture,
  jamais sur le disque ; le temps des agents (cinq parts, `alpaa_engine::timing`) et les revues (lancées, points, «
  traités », jamais « corrigés ») se lisent dans le relevé ; ce qu'une conversation a consommé compte ses
  sous-conversations et ses relecteurs, chacun à part.
- **Import et export** : le dialogue d'import liste ce que l'import connaît sans rien importer (l'import de masse
  reste dans les réglages) ; un export, en Markdown ou en JSON, est écrit en entier ou pas du tout, jamais avec des
  pensées (a1pa n'en garde pas).
- **Le téléphone dans la fenêtre** : la carte d'un téléphone qui attend ne prend ni le focus ni Entrée ; liste
  repliée, elle flotte sous la barre de titre (un composer étroit serait dessous), liste ouverte, au-dessus de la
  rangée du pied. La page du téléphone offre « Activer le relais » d'un clic quand il est coupé ; les modules du QR
  code tombent sur des pixels entiers de l'écran (nets pour l'appareil photo). L'appairage : `MOBILE.md` §4.
- **Processus des agents** (`alpaa_engine::machine`, pour l'utilisateur seul : rien n'en va à un agent) : une page de
  la fenêtre et un dialogue du terminal, ouverts par la palette, montrent chaque conversation dont les agents ont lancé
  un processus (le CLI d'un agent de code et ce qu'il lance : un serveur, un build, un shell), en arbre, avec la mémoire de chacun et sa part d'un processeur
  depuis la lecture d'avant, relus toutes les 2 s tant qu'ils se montrent, jamais autrement. « Arrêter les processus »
  (et la palette, pour la conversation montrée) arrête son tour comme un Stop, puis tout ce que ses agents ont lancé ;
  sous Windows, ce qui montre une fenêtre reste. La mémoire de la machine, lue toutes les 5 s (fenêtre active), n'est
  dite sous le composer et sur la ligne d'état du terminal qu'à partir de 90 % (`machine::PRESSED`), après ce que la
  conversation dit d'elle-même ; un clic ouvre la page. Jamais un processus qu'a1pa n'a pas lancé pour une conversation.
- **Dossiers suggérés** : lus par le moteur au plus une fois par minute, dits à toutes les interfaces ; une démo ne
  lit jamais les sessions de l'utilisateur.

### Galerie d'avancement

Dans la fenêtre, Avancement (l'icône œil de la barre de titre, Ctrl+Alt+P ou la palette) montre les captures
des dossiers de la conversation : un aperçu des trois dernières à droite du fil, avec leur nom et leur date
locale. Un clic, Entrée ou Toutes les captures ouvre la galerie en grand : image choisie à gauche, liste
complète des captures à droite. La liste est virtuelle, les miniatures sont réduites hors du thread UI et
seules 24 restent chargées. Les flèches passent à la précédente ou la suivante et gardent sa miniature visible ;
Échap ferme l'agrandissement et revient à l'aperçu des trois dernières.
Tab et F6 rejoignent la galerie, les flèches choisissent une capture, Entrée l'ouvre.

Le dossier convenu est `.a1pa/screenshots/` dans le premier dossier de travail, avec des sous-dossiers libres
et des noms uniques descriptifs pour garder les étapes précédentes. La consigne accompagne les dossiers et
le mode après la vue de mémoire, à chaque appel qui dispose d'un dossier de travail ; le system prompt et
ses marques de cache restent fixes. La galerie cherche ce dossier en priorité, puis les anciens dossiers
ou noms de captures, preuves et artefacts, en laissant les ressources du jeu et les dépendances hors du
parcours large. Elle garde les 200 captures récentes trouvées, avec un parcours large borné à 50 000 entrées
et signalé quand il est partiel. Elle ne crée aucun dossier, index ni copie d'image.

Une vérification toutes les dix secondes, seulement galerie ouverte, signale de nouvelles captures dans
l'en-tête et le pied déjà en place. Actualiser les affiche : les miniatures que l'utilisateur regarde ne
changent pas de position sous son pointeur. La fermeture libère leurs images GPU. Une capture supprimée,
illisible ou invalide le dit dans sa place ; le projet et la conversation restent utilisables.

### Navigateur partagé

Le navigateur intégré utilise un Chromium sans fenêtre, piloté par CDP dans le moteur. Les onglets
appartiennent à une conversation et sont les mêmes pour l'utilisateur, les outils API et le serveur MCP.
La fenêtre montre sa dernière image dans le panneau droit ; le téléphone reçoit seulement la nouvelle
image de l'onglet choisi ; le terminal montre son adresse, son titre et son état. Une interface qui ferme
son aperçu retire son propre abonnement, sans interrompre une autre interface qui regarde la même page.
Les images intermédiaires ne sont jamais mises en file ni écrites sur disque.
Le lecteur CDP remplace directement l'image courante avant le bus des événements de texte : une
requête de titre lente ne conserve donc aucun historique de JPEG. Un abonnement visible est renouvelé
toutes les deux secondes et expire après quinze secondes sans nouvelles. Le dernier abonnement
retiré ou expiré arrête l'aperçu et rend la main ; quitter une fenêtre retire aussi son abonnement
immédiatement. Les onglets d'une connexion perdue disparaissent, avec leur image devenue périmée ;
une nouvelle ouverture relance le navigateur sans rejouer une action déjà envoyée.

Ctrl+Alt+J (Cmd+Option+J sur macOS) ouvre le panneau. Ctrl+L choisit l'adresse, Ctrl+R recharge,
Ctrl+plus, Ctrl+moins et Ctrl+0 règlent le zoom dans le panneau. « Question à côté » conserve
Ctrl+Maj+J, déjà attribué. Les raccourcis restent modifiables dans les réglages. Le menu « Ajouter »
et la palette donnent aussi accès au navigateur. Le panneau ferme les autres panneaux droits. Rien ne
flotte quand il est fermé : une page ouverte par un agent ou un serveur de projet trouvé attend dans le
panneau, où les serveurs sont proposés en haut.

« Prendre la main » attend la fin de l'action en cours, puis laisse l'agent en attente sur cet onglet.
« Rendre la main » reprend ses actions. Les touches et le collage passent par CDP ; les raccourcis
de l'app restent accessibles. Un panneau masqué ou une fenêtre inactive arrête son screencast. La
dernière image décodée remplace la précédente et libère sa place dans les caches GPUI et GPU.

La section Apparence des réglages contient les choix du navigateur : accès des agents,
liens des messages dans le système ou dans a1pa, taille remplie ou fixe, zoom de 0,25 à 5, apparence des
pages et moteur de recherche. Une adresse personnalisée contient `%s`, remplacé par la recherche
encodée en UTF-8. Ces choix conservent les clés et formes d'une version ultérieure du fichier TOML.
Le zoom et l'apparence courants appartiennent à chaque onglet et sont affichés à partir du même état
du moteur dans toutes les interfaces. Les boutons de zoom relatif et de changement d'apparence
s'exécutent sous le verrou de cet onglet, et leur état ne change qu'après la réussite de CDP.
Les dimensions fixes ne s'affichent qu'en mode fixe ; changer de mode dans les réglages reprend
les dimensions des champs, sans les réinitialiser pendant la saisie.
La cadence d'enregistrement se choisit entre 30 et 60 images par seconde. Les clics et les touches
peuvent apparaître dans la vidéo ; ces deux options sont inactives par défaut.

Le profil est celui d'a1pa, séparé des profils des navigateurs installés. « Importer des cookies »,
dans cette même carte, recherche seulement leurs métadonnées puis offre un import par profil.
Le terminal le propose par I dans le dialogue du navigateur, les flèches choisissent le profil
et Entrée l'importe ; le téléphone le propose dans « Plus d'actions ». Les valeurs des cookies
restent sur le PC, sans passer dans une conversation, les journaux de diagnostic ou le protocole
des interfaces. Le bilan compte les cookies importés, protégés, expirés, incompatibles et les
sessions séparées laissées à la source. Une connexion directe dans le navigateur d'a1pa reste
accessible. Fermer le navigateur source puis réessayer suffit quand il verrouille son fichier.
Comme le choix explicite du profil le demande, ses cookies remplacent ceux qui ont le même nom,
domaine et chemin dans a1pa ; les autres cookies d'a1pa restent en place.
L'import garde le processus partagé pendant ses appels, même si le dernier onglet ferme. À la fin
du dernier onglet ou d'un import resté seul, et à l'arrêt normal du moteur, Chromium ferme son
profil proprement avant le repli forcé réservé à un processus qui ne répond plus.
La fermeture normale masque la fenêtre et prépare ces sauvegardes hors du fil UI avant de quitter
GPUI. Les brouillons sont transmis au moteur avant ce travail. Une terminaison système qui évite
les actions de l'app utilise le hook final puis attend le worker au retour de la boucle sous Windows
et Linux ; une terminaison native macOS sans ce retour n'offre pas cette même garantie.

Firefox fournit les cookies de son profil ordinaire ; ses conteneurs, fenêtres privées et
partitions ne sont pas fusionnés. Chromium fournit ses cookies non partitionnés en clair et
ses anciens formats déchiffrables par l'utilisateur courant : DPAPI et AES-GCM v10 sous Windows,
AES-CBC v10 sous macOS, v10 et v11 sous Linux. Sur Linux, `secret-tool` donne la clé du stockage
Secret Service s'il est disponible ; son absence ne gêne pas les cookies sans cette clé.
La protection App-Bound v20 des Chromium Windows modernes reste dans le navigateur source :
aucune modification du système ni garantie de reprendre toutes ses connexions. Les profils
compatibles sont recherchés parmi Chrome, Edge, Brave, Chromium, Vivaldi, Opera et Firefox.

Un serveur de projet est proposé après une adresse locale annoncée dans la sortie d'une commande et
un port qui répond ; les services déclarés sont aussi proposés à leur premier état sain. Le fichier
`.a1pa/worktree.toml` accepte `previewUrl` (ou `preview_url`) à sa racine, avec `$A1PA_PORT` pour le
port attribué au service : cet aperçu s'ouvre automatiquement. Aucune exploration aveugle des autres
projets ou du réseau n'est faite. Les propositions restent en mémoire.

« Annoter une zone » ouvre un champ de remarque et permet de tracer la zone dans la page. Sans tracé,
la vue entière est retenue. « Joindre au message » ajoute une capture PNG de la zone et une pièce texte
contenant l'adresse, ses coordonnées et la remarque, au brouillon durable existant de la conversation.
L'envoi reste celui du composer. Ces pièces suivent le magasin adressé par contenu et la corbeille.
La sélection conserve la taille de la page pendant l'édition de la remarque, et sa capture tient compte
du défilement. Changer d'onglet ferme cette sélection pour éviter de joindre une autre page.

« Enregistrer » lance l'encodeur MP4 de Chromium sur l'onglet choisi. « Terminer la vidéo », la
fermeture de l'onglet ou l'arrêt du moteur termine le fichier puis le joint au brouillon de sa
conversation. Le moteur lit le flux par blocs de 64 Kio, le synchronise sur disque et l'adopte dans
le magasin partagé par renommage. Une sauvegarde échouée garde le flux ouvert pour une reprise.
Les indicateurs de touches vivent seulement dans la page, pendant la capture, et sont retirés à sa fin.
Chromium partage son capturer entre vidéo et screencast : pendant l'enregistrement, la vidéo reste à
la cadence choisie, et les interfaces visibles reçoivent un JPEG de la page au plus dix fois par seconde.
L'affichage reprend le screencast à la fin de la vidéo. Les interfaces masquées ne demandent aucune image.
Le téléphone montre ces mêmes onglets et peut cliquer, faire défiler, saisir, prendre la main,
enregistrer ou joindre une annotation de la page visible. Ses images JPEG utilisent des URL Blob
locales, retirées à leur remplacement et à la fermeture ; elles ne rejoignent aucun cache hors ligne.

Le panneau navigateur se redimensionne par sa séparation gauche. Un double clic rétablit sa largeur
initiale. Ctrl+Alt+Droite et Ctrl+Alt+Gauche, ou les actions Élargir et Rétrécir le navigateur dans la
palette, règlent aussi sa largeur. La fenêtre la garde pendant son ouverture ; elle reste bornée à
l'espace disponible pour laisser la conversation utilisable. En petite fenêtre le panneau reste superposé.

### Banc d'applications

Le banc montre les applications qu'un agent lance pour une conversation. Sous Windows, les CLI
des agents et le noyau Python sont créés sur un bureau Win32 séparé, que leurs descendants
héritent. Le bureau n'est jamais activé ; aucun clic, mouvement du pointeur ni raccourci global
n'est envoyé au bureau de l'utilisateur. Les connexions de comptes restent dans leur console
normale. Un serveur d'agent déjà lancé par l'utilisateur, joint en HTTP, garde son propre bureau.
Un seul bureau sert a1pa, sans ressource Windows ajoutée pour chaque conversation. Les jobs des
processus attribuent ses fenêtres à leur conversation, y compris après la fin de leur CLI. Toutes
les interfaces et les outils partagent la même file d'interactions ; un défaut d'attribution est
affiché plutôt que de présenter un banc vide ou les fenêtres d'un autre fil.

« Apps lancées par les agents », dans Agents, choisit le banc (défaut) ou le bureau habituel,
à partir du prochain appel. Le panneau est fermé par défaut. Sa liste nomme les fenêtres de la
conversation ; la fenêtre et le téléphone montrent la dernière capture de celle choisie, avec
clic et frappe ciblés. Le terminal en montre les titres et donne accès aux mêmes actions. Une
boîte modale ou une fenêtre désactivée par sa boîte est dite en attente. La liste peut être
relue fermée pour ce signal ; aucune image n'est demandée quand l'aperçu est masqué ou inactif.
Les captures remplacées sont libérées, jamais archivées sur disque par le banc.

Ctrl+Alt+B (Cmd+Option+B sur macOS) et la palette ouvrent le panneau ; Alt+B l'ouvre dans le
terminal. Le menu Ajouter du téléphone donne accès au même banc. La liste légère est relue
toutes les deux secondes, même panneau fermé, pour montrer l'attente sans prendre le focus.
Seul l'aperçu visible et actif demande une capture, au plus quatre fois par seconde, une
requête à la fois. Les interactions attendent leur tour. Les clics suivent les coordonnées
de la capture entière. Un champ de texte et un champ de touche (par exemple Ctrl+A)
permettent la saisie ciblée ; les touches de l'app restent à l'app. Le terminal liste les
fenêtres et propose T pour taper, K pour une touche, C pour un clic aux coordonnées de l'image,
Suppr pour fermer et R pour relire. Les images restent dans la fenêtre et sur le téléphone.

Fermer la fenêtre principale ou choisir Quitter garde a1pa discrètement actif tant qu'une fenêtre
du banc reste ouverte. Son icône et Ouvrir restent disponibles ; le moteur, l'hôte et le gardien
des processus continuent normalement. L'inventaire du bureau privé est lu hors du fil UI chaque
seconde ; seule une réponse vide confirmée permet la fermeture préparée. Une erreur d'inventaire
garde a1pa actif. Sans icône acceptée ni instance joignable par un second lancement, la fenêtre
principale revient au lieu de rester cachée ; l'échec d'ouverture se réessaie sans arrêter le banc.
Réouvrir sa fenêtre annule le départ en attente ; fermer ensuite une fenêtre du
banc ne coupe donc pas la conversation reprise. Aucun budget ni message d'économie n'est ajouté
aux agents pour cette attente.

Le terminal hôte garde lui aussi son processus tant qu'une fenêtre du banc reste ouverte.
Après Quitter, il rend son écran et dit comment revenir avec `a1pa-tui` dans un autre terminal
sur le même dossier de données. Les clients déjà reliés et le téléphone continuent de piloter
le même banc. L'hôte sans écran de la ligne de commande reste aussi actif pendant cette attente.
Une fenêtre native lancée sur ce dossier explique qu'une app du banc retient l'hôte du terminal ;
elle reprend l'hébergement après la fermeture de la dernière fenêtre du banc. Le bureau privé
et ses jobs restent attachés au processus qui les a créés : ce transfert natif est différé,
sans déplacement du bureau ni déconnexion des clients pendant l'attente.

Les compatibilités vérifiées sont les fenêtres Win32 classiques, a1pa (GPUI) et Electron,
capturées par PrintWindow. Un rendu GPU peut donner une image blanche même si la fenêtre
reçoit les touches : cela n'est pas une preuve de capture correcte. Le prototype Direct3D 11
a nécessité Windows.Graphics.Capture hors écran sur le bureau normal ; aucune application
utilisateur demandant cette voie n'est encore déclarée compatible. Il n'y a donc pas de repli
GPU général qui déplacerait une application tierce sur le bureau de l'utilisateur. Une telle
voie doit être vérifiée pour l'application et son lancement avant d'être proposée. macOS et
Linux disent que le banc n'est pas encore disponible, et ouvrent les apps sur le bureau.

`tools/screenshot.ps1` réutilise le bureau d'un agent s'il tourne déjà dans le banc ; lancé
depuis le bureau habituel, il crée son propre bureau séparé avant de lancer a1pa. Aucun appel
ne peut viser une fenêtre d'une autre conversation, même en donnant son identifiant brut.

## 5. Apparence et composants

- **Design system maison** dans `crates/ui`, jamais une bibliothèque de composants tierce (on peut s'inspirer de
  `gpui-component` sans en dépendre).
- **Couleur de signature** (valeurs dans `crates/engine/src/palette/signature.rs`, partagées par les interfaces) :
  rose par défaut ; les préréglages Rouge, Orange, Ambre, Vert, Turquoise, Bleu, Violet et Rose, une valeur libre
  (`#rrggbb`) ou « Aucune ». Chacune à 3:1 au moins sur chaque surface où elle se dessine (une valeur libre garde sa
  teinte et déplace sa luminosité juste assez) ; sur les couleurs nommées d'un terminal, la couleur claire la plus
  proche, jamais celle d'un état. Placements gardés : le trait du bord haut du composer, toujours visible, qui
  s'efface sous l'échec affiché juste au-dessus ; la marque de la conversation ouverte dans la liste ; le « 1 » du nom
  et du logo ; les deux textes du §4 d'`AGENTS.md`. Essayés puis retirés, à ne pas remettre : le curseur de texte, le
  pouls « au travail », la barre du composer du terminal. Un changement se fond en 160 ms dans la fenêtre (tout de
  suite si les animations sont réduites) ; une valeur d'une version plus récente est gardée telle quelle et dessinée
  comme le défaut.
- **Thème à soi** (« Personnalisé ») : deux couleurs, le fond et « Actions » (« Couleur d'accent » reste la
  signature), d'où le moteur tire toute la palette (`alpaa_engine::palette::own`), pour la fenêtre et le terminal.
  Elle tient les promesses des palettes intégrées (le texte à 7:1, les textes atténué et discret à 4,5:1 et à 1,5 l'un
  de l'autre et du texte, les états et le code à 4,5:1, l'anneau du focus à 3:1) ; le fond n'est déplacé que là où
  elles ne tiennent pas, et une ligne le dit.
- **Trois niveaux de texte** : le texte, le texte atténué et le texte discret sont à un écart de contraste de 1,5 au
  moins l'un de l'autre dans les deux thèmes, le texte discret à 4,5:1 sur chaque surface, survolée ou choisie
  (`text_levels_read_apart`). Le terminal, qui n'a qu'un niveau en retrait, prend le texte discret.
- **Couleurs d'état** : `success` et `danger` tiennent 4,5:1 sur une ligne survolée ou sous le curseur ; en thème
  clair, le rouge d'erreur n'est plus clair que le cramoisi du préréglage Rouge que de peu (0,002 en luminosité) :
  laissé tel quel par l'utilisateur.
- **Les pièges de GPUI** (`OneLine`, la boîte de largeur définie, `Window::defer`) : `AGENTS.md` §7.
- **Menus contextuels** (`alpaa_ui::PointerMenu`) : au clic droit là où est le pointeur, à Maj+F10 et à la touche Menu
  sur l'élément du clavier ; fermés par Échap, un clic à côté ou un choix, le focus rendu où il était ; le
  presse-papiers n'est pas lu pour l'ouvrir.
- **Rien ne bouge ni ne s'anime pour rien** (`AGENTS.md` §8) : un pouls par paliers, seulement fenêtre affichée ; le
  curseur ne clignote que dans une fenêtre active ; une durée se redessine quand son texte change, jamais sur un
  battement.

## 6. Terminal

- Le même moteur, les mêmes données et réglages que la fenêtre (§2). Sa vérification visuelle passe par les écrans du
  `TestBackend` (80×24 et 120×40, en français et en anglais) et `A1PA_TUI_DUMP`.
- Des surfaces marquées d'une barre plutôt que de bordures ; les couleurs de `AGENTS.md` §5 (le thème d'a1pa en 24
  bits, le thème « Terminal » par `[tui] theme`, le repli ANSI). Ses marques : `›` un message en file, `*` le mode et
  le modèle en cours, `△` toute attente, `◇` les étapes et les notes du fil, `◆` le titre d'un message d'un autre
  genre, un carré de la couleur pour une couleur de signature (vide pour aucune) ; des mots plutôt qu'un symbole pour
  les états de la liste.
- **Liens** (OSC 8) seulement là où le terminal les ouvre (Windows Terminal, iTerm2, WezTerm, VS Code, Ghostty, kitty,
  foot, Alacritty, Contour, VTE 0.50 et plus, Konsole 20.12 et plus), jamais dans tmux, screen ou la console de
  Windows ; une adresse avec un schéma, sans caractère de contrôle, 2 048 octets au plus. Ctrl et un clic ouvrent un
  lien dans tout terminal. Le forçage passe par `[tui] links` de la config, pas par une variable d'environnement
  (choix de l'utilisateur).
- **Onglet** : le titre par OSC 0, rendu à la sortie ; la progression (OSC 9;4) et la notification (OSC 9) seulement
  là où le terminal les documente, ce qu'un terminal ne documente pas ne lui étant jamais envoyé ; la notification
  sous le réglage « Notifications ».
- **Copier** : ce qui est copié va au presse-papiers du système et à celui du terminal (OSC 52), et c'est ce que
  l'écran montre (le Markdown rendu, sans marges ni décorations) ; rien ne bouge pendant la sélection.
- **Écrire dans le défilement du terminal** (`[tui] inline`, `--inline`) : ni écran alterné ni capture de la souris ;
  le fil s'écrit une fois, morceau par morceau quand il ne peut plus changer ; seul le pied est redessiné, et il ne
  raccourcit jamais à l'écran ; jamais la dernière colonne.
- **L'éditeur de l'utilisateur** (Alt+E) : `$VISUAL`, `$EDITOR`, le `core.editor` de git, puis Notepad, nano ou vi ;
  le terminal lui est prêté en gardant le mode brut ; le brouillon passe par `<data>/edit/`, retiré une fois revenu et
  repris après un plantage : rien de ce qui est tapé n'est perdu.

## 7. Plateformes et installation

- **Windows** : la fenêtre reste cachée au compositeur (`DWMWA_CLOAK`) jusqu'à sa première image, sans
  `activate_window` au lancement (GPUI y envoie un Alt synthétique). Les places vides de la barre de titre et ses
  boutons cachent au pointeur ce qui est dessous (`occlude`), sans quoi déplacer, ancrer, réduire, agrandir et fermer
  ne marchent plus. La fenêtre se redimensionne par une bande de la largeur du système sur chaque bord, le haut
  compris (procédure de fenêtre sous-classée, `crates/app/src/edges.rs`).
- **Linux** : les features `x11` et `wayland` de GPUI sous Linux seulement ; la copie de `xattr` dans `patches/` part
  quand GPUI ne la demande plus (marque `TEMP:`) ; sous Wayland, a1pa décore lui-même sa fenêtre ; une police n'est
  prise que si son gras est une face à elle.
- **Logo** : un « a1 » géométrique, le « 1 » dans le rose de signature (`#f0609e` sur fond sombre, `#c0266d` sur fond
  clair), sources dans `crates/app/assets/logo/`, chaque taille sortie de `tools/logo.sh` et gardée dans le dépôt (un
  build n'a besoin d'aucun outil de dessin) ; sous Windows, l'icône entre dans les exe par `embed-resource`, déjà dans
  l'arbre par GPUI.
- **Mises à jour** : un seul chemin de programme (choix de l'utilisateur). `tools/install.ps1` met la nouvelle version
  à la place de l'ancienne, garde la précédente dans `previous\` et la remet toute seule si la nouvelle ne démarre pas
  (`crates/engine/src/versions.rs`), qu'on l'ait lancée ou que la ligne de commande l'ait lancée en arrière-plan
  (elle a démarré une fois qu'elle héberge) ; le pare-feu, le raccourci et les épingles visent toujours le même chemin.

Les sous-agents dont le travail se termine normalement sont archivés automatiquement, tout en restant
lisibles et réutilisables. Une attente, une erreur, un arrêt temporaire, des messages à traiter, un objectif
non terminé ou du travail en arrière-plan ne valent pas fin du travail. Une terminaison explicite par le
parent archive aussi le sous-agent et ceux qu'elle termine avec lui. Un nouveau message peut reprendre
une conversation archivée ; l'archivage ne supprime jamais son journal.
