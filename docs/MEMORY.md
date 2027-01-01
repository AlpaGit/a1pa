# Mémoire, journal et sessions

La conversation reste sur la machine. Le journal conserve les messages, même quand le fournisseur
ne les a plus en contexte. Depuis la décision du 2026-12-12, a1pa ne génère plus de résumés automatiques.
La reprise de session et la sélection de messages entiers sont décrites au §9 bis.

## 1. Unités et constantes

Les tailles de texte sont en octets UTF-8. Les limites de page sont en caractères et les fenêtres
annoncées par les modèles en tokens. `HIGH` vaut 128 000 octets.

| Nom | Valeur | Rôle |
|---|---|---|
| `CAP` | 30 000 | Caractères par page ; sortie d'outil coupée à tête + queue. |
| `PICS` | 20 | Images par requête au maximum (et par page de message). |
| `FIT` | 1 568 | Côté maximal (px) de la copie d'une image envoyée aux modèles. |
| `IMAGE` | 1 Mio | Au-delà, l'image est aussi recopiée pour les modèles. |
| `PIXELS` | 2²⁸ | Au-delà, l'image n'est pas redimensionnée (envoyée telle quelle). |

## 2. Le journal

### 2.1 Fichiers

Chaque conversation conserve ses messages dans les segments de `main/`. Le format et les garanties
de récupération de `main.idx` et de `main.state` sont décrits dans [STORAGE.md](STORAGE.md).
À la première ouverture d'un ancien journal, seul le curseur de reprise de l'ancien état est utile.
Les anciens fichiers annexes restent en place pour permettre un retour à la version précédente.

### 2.2 Identifiants

Les pages sont numérotées à partir de zéro, dans leur ordre d'écriture. Une plage `[a, b)` commence
à la page `a` et s'arrête avant la page `b`. Une page porte le type du message, son texte, ses
images éventuelles et une marque de continuation si elle n'est pas la dernière du message.

### 2.3 Kinds

| Kind | Contenu |
|---|---|
| `user` | Les mots de l'utilisateur. |
| `a1pa` | Les réponses de l'agent, a1pa (voir §10). |
| `tool` | Ses appels d'outils (nom et entrée JSON). |
| `echo` | Les résultats d'outils. |
| `work` | Le rapport d'un sous-agent, qui commence par `[Name]` ; *a1pa* : aussi ce qu'a1pa rapporte de lui-même sous la même forme (`[Shell]` pour une commande de l'utilisateur, §7.13 ; `[Background]`, `[Goal]`, un réveil). |
| `ai` | Réponses et appels d'outils d'une autre IA, venant d'une conversation importée. |
| `note` | Mémoires importées d'avant la conversation. |

L'agent s'appelle **a1pa** et son kind est `a1pa`. Ce nom est inscrit pour toujours dans les journaux. **On ne le change plus jamais.** (À l'import, le kind de l'agent d'origine devient `ai`.)

### 2.4 Règles d'écriture

- **Ajout seulement.** On ne modifie ni ne supprime jamais une ligne. Un seul processus possède
  une conversation (fichier `lock`). Un verrou orphelin (son processus est mort) est repris
  automatiquement. Une deuxième instance de l'app passe la main à la première, qui met sa fenêtre
  au premier plan : il n'y a jamais d'erreur « conversation verrouillée ». Un seul moteur tourne
  par dossier de données : la fenêtre l'héberge, un terminal en est le client (sans fenêtre, le
  premier terminal l'héberge), voir `INTERFACE.md` §2.
- **Durabilité par group commit** : chaque écriture part tout de suite dans le cache de l'OS (aucune
  conversation n'attend le disque) ; les flushes s'exécutent un par un et rendent durable tout ce
  qui a été écrit avant leur début. Un crash du processus ne perd rien ; un crash machine perd
  au plus le dernier flush. Une action n'est confirmée qu'une fois flushée.
- L'index donne directement la position d'une page. Les textes sont lus à la demande.
- L'ouverture vérifie la fin du journal, répare une fin incomplète et reconstruit un index
  manquant ou incohérent à partir des segments.

### 2.5 Ce qui est journalisé, et comment

- **Les pensées (raisonnement) ne sont jamais journalisées dans `main/`.** Elles apportent peu par
  rapport aux réponses et aux appels d'outils, et restent séparées du journal. Pendant un même
  appel (boucle d'outils), elles sont renvoyées au fournisseur comme son API l'exige.
  *Amélioration a1pa* : elles peuvent être gardées pour l'affichage dans un stockage à part
  (`docs/mind/`), jamais renvoyées dans un tour suivant.
- **Pages** : un texte de plus de `CAP` caractères est journalisé en plusieurs pages consécutives.
  La coupe se fait après le dernier saut de ligne dans les `CAP` caractères, sinon à une frontière
  de caractère. Les images vont sur les dernières pages (`PICS` au maximum par page). Une conversation ne
  compte que jusqu'à la dernière page qui n'est pas `more`.
- **Sortie d'outil** : coupée en streaming à sa tête et à sa queue, `CAP` caractères au total, avec
  `\n[... N characters cut ...]\n` au milieu. **Aucun autre texte n'est jamais coupé.** *a1pa* : la sortie d'une commande
  que l'utilisateur lance (§7.13) est une sortie d'outil comme une autre, coupée de même ; coupée, elle est gardée
  entière dans le magasin des fichiers et le message dit où.
- **Images** : adressées par leur hash, dans un magasin global dédupliqué (STORAGE.md §3.6 ; format JSONL :
  sha256 tronqué à 16 hex, une copie par conversation). Si le plus
  grand côté dépasse `FIT` ou si le fichier dépasse `IMAGE` (et que l'image fait ≤ `PIXELS`), une copie
  JPEG qualité 85 redimensionnée à `FIT` est écrite à côté ; les modèles reçoivent la copie si elle existe.

---

## 6. Le cache

Les connecteurs exploitent le cache du fournisseur quand il le permet. Les consignes et les
définitions d'outils restent stables tant qu'elles sont valables. L'historique des API porte une
marque sur son dernier message utilisateur ou sa dernière note, selon leur ordre.

## 7. Un tour

Le moteur journalise les nouveaux messages avant de les transmettre. Un seul tour travaille par
conversation. Les messages en attente sont remis dans l'ordre du journal. Un arrêt restitue au
brouillon les envois de l'utilisateur que le modèle n'a pas reçus.
La préparation lit directement le journal et reprend la session compatible, s'il y en a une.
Les messages nouveaux sont transmis séparément de l'historique (§9 bis).

- **Erreurs passagères** (réseau, rate limit, surcharge) : nouvelle tentative automatique avec délai croissant, et
  état discret dans la conversation. Seule une erreur qui demande vraiment l'utilisateur (une clé invalide) est
  affichée, sur le message concerné, et la conversation reste utilisable : on peut changer de modèle sur place.
- **Tour coupé** (crash, fermeture de l'app, passation du dossier de données à un autre processus) : un appel en
  cours le note dans `<data>/waits.json`, avec les messages qui attendent leur réponse. Au démarrage suivant, comme
  dans l'implémentation de référence, une `note` est journalisée et prise comme message du tour : le journal contient tout
  ce que le tour coupé a fait. Son texte (en anglais, le même dans toutes les langues) : « Your last turn was cut
  short when a1pa closed or restarted; nothing was lost: go on where you left off. An action that turn started may
  have finished, or may still be running: before you repeat one that changes something, check whether it already
  took effect, and never do it twice. » Trois fois en cinq minutes au plus, comptées sur les notes du journal (un
  tour qui fait tomber l'app ne recommence pas sans fin). Sans appel en cours (un tour qui attendait
  une limite, une panne), ses messages sont redemandés entiers. Les interfaces montrent la note comme une ligne
  discrète, dans leur langue. *a1pa* : un tour coupé pendant qu'un agent de code attendait l'accord de
  l'utilisateur ne reprend pas tout seul : la même demande lui est reposée ; acceptée, le tour reprend comme
  ci-dessus, et la même demande dans le tour repris prend sa réponse (elle n'est pas posée deux fois) ; refusée, le
  tour reste coupé. Un message écrit pendant ce temps la refuse une fois la carte montrée 1,5 s, comme pendant un
  appel (`docs/CONNECTORS.md` §6.3), et le tour reste coupé ; plus tôt, il attend derrière elle, dans la file ;
  Stop ou « Envoyer maintenant » la retire. Le réglage « Reprendre les tours après un redémarrage » (actif par défaut,
  `resume_turns`) coupé, un tour coupé pendant un appel reste coupé (des messages qui attendaient sans appel en
  cours, une limite ou une panne, sont redemandés comme avant : aucun appel ne les avait pris). Un tour qui reste coupé (réglage coupé, demande refusée ou
  retirée, trois reprises déjà faites) le dit par une `note` que rien ne demande, montrée elle aussi en ligne
  discrète : « Your last turn was cut short when a1pa closed or restarted, and it was not resumed. An action that
  turn started may have finished, or may still be running. »

### 7.1 Lecture du journal

`recall(id)` relit les messages à partir de la page demandée, y compris les appels d'outils et leurs
résultats. Chaque ligne commence par l'identifiant et le type. L'outil rend des pages entières
jusqu'à 30 000 caractères, au moins une si elle existe, puis indique où poursuivre. Le journal
reste accessible au-delà de la fenêtre du modèle par les connecteurs qui prennent cet outil.

### 7.2 Sous-agents

Chaque sous-agent a sa propre conversation avec sa tâche, son journal et sa session.
Son parent peut lui joindre des éléments de contexte. Les rapports passent par le courrier.

- **Limites choisies par l'utilisateur** (`subchats::limits`, 2026-11-16) : deux nombres, sans limite par défaut,
  au total dans la famille (enfants et petits-enfants), et par agent pour ses propres enfants simultanés. Les
  réglages globaux se remplacent par un choix dans la conversation ; toute borne de ses ancêtres reste applicable,
  un choix d'enfant ne la desserre jamais. Un enfant au repos rend sa place ; un appel qui attend une panne ou un
  accord, son objectif en relecture et son travail en arrière-plan la gardent. Chaque nouvelle admission est
  vérifiée et réservée d'un seul geste ; au-delà, `start_chat` refuse immédiatement, en anglais, dit la borne et
  les identifiants et titres au travail, propose d'attendre un rapport ou d'en arrêter un. Aucune tâche mise en
  file. Cela vaut pour `message_chat` qui reprend un enfant au repos, les chantiers, leurs relecteurs et les tâches
  planifiées d'un agent. Une reprise automatique qui n'a plus de place garde ses messages pour le prochain envoi
  de l'utilisateur, sans file différée, et rapporte explicitement la limite à sa parente ; rien n'est perdu.
  Son ancienne attente est retirée de `waits.json` et son alarme annulée : une place libérée ou une réouverture
  ne la rejoue pas. Une occurrence planifiée refusée est signalée à sa parente et à l'utilisateur, consommée,
  puis avancée à sa prochaine échéance ; elle n'attend jamais une place. L'absence de sa parente garde son
  attente de restauration habituelle, distincte du refus de capacité.
- **Une même admission** : tant qu'une borne est active, les outils natifs de délégation des CLI sont retirés au
  prochain appel et toute nouvelle délégation passe par `start_chat`. Le choix « Sous-agents par a1pa seulement »
  impose le même chemin même sans borne ; il est éteint par défaut et peut se remplacer dans une conversation.
  Un appel CLI déjà ouvert finit avec ses outils d'avant : son travail natif observé occupe les places jusqu'à sa
  fin. Aucun arrêt ni reprise ne coupe ce travail pour changer le réglage. Les modèles ne reçoivent aucun budget
  ni état de la machine ; les bornes ne vont que dans leurs refus, jamais dans les descriptions fixes des outils.
- **Terminer un enfant** : les conversations commencées depuis (`Meta::prompt` 14, `END_CHILD`) ont `end: true`
  dans `stop_chat`. Cela termine l'enfant et ses descendants, arrête leurs tours, retire leurs réveils et met leurs
  objectifs en pause, durablement. Aucun message d'agent, rapport, objectif ou redémarrage ne les relance. Leurs fils
  restent lisibles, les mots de l'utilisateur qu'aucun modèle n'a reçus reviennent au brouillon. Seul un nouvel
  envoi de l'utilisateur les reprend. Sans `end`, Stop garde son sens temporaire ; un agent ne termine que sa
  descendance, pas une conversation quelconque. Une conversation antérieure garde sa définition octet pour octet.
  Terminer et démarrer partagent une section critique. La file est retirée et rendue au brouillon dans la même
  écriture de méta que l'arrêt et les reçus marqués des envois en cours de journalisation ; aucun retrait ne
  précède l'écriture des mots dans le brouillon. Un envoi terminé ne repart ni à la fin de son attente de disque ni au
  redémarrage, même si de nouveaux mots de l'utilisateur ont déjà rouvert le fil entretemps.
  L'arrêt temporaire retire lui aussi la file et l'insère au brouillon dans une seule écriture de méta.

- **Outils** : `start_chat` (un titre, la tâche, et en option un agent par son nom, le connecteur, le modèle,
  l'effort, le mode, les dossiers, un extrait court des messages du parent ; rend l'identifiant tout de suite), `message_chat` (à
  n'importe quelle conversation par son identifiant), `list_chats`, `read_chat` (l'état, ce qu'a fait son dernier
  tour, sa dernière réponse entière), `stop_chat`, `list_models` (les agents tout faits résolus pour cette
  conversation, puis les connecteurs, leurs modèles et leurs efforts, puis les préréglages de l'utilisateur avec sa
  note « quand l'utiliser »), `fork_chat` (un titre et la tâche : l'agent forke sa propre conversation, §8, pour
  explorer une autre piste ; le fork est son enfant comme un `start_chat`, admis sous les mêmes limites, rend compte
  et s'affiche de même ; aux conversations commencées depuis le 2026-12-17, `Meta::prompt` 19, `FORK_TOOL`),
  `rename_chat` (plus bas).
  Offerts dès le premier tour de chaque conversation, fixes :
  par le serveur MCP local aux CLI et aux agents ACP, par notre boucle aux API dont le modèle prend des outils.
  Sur un compte, lequel des comptes de ce fournisseur fait tourner l'enfant est le choix d'a1pa, pas de l'agent
  (`docs/CONNECTORS.md` §4, « Le compte d'une sous-conversation »).
- **Agents tout faits** (`ready`) : quatre agents livrés, bons sans réglage, qu'une conversation lance par
  `start_chat` (`agent`, son nom ou celui d'un préréglage ; la description fixe du paramètre nomme les quatre et
  dit à quoi chacun sert, `list_models` dit sur quoi chacun tourne ; ce qu'on passe à côté l'emporte, et le mode
  reste borné par celui du parent). Chacun porte un modèle, un effort, un mode et une note « quand l'utiliser » (en
  anglais pour les agents), sans prompt ni consigne d'économie ; son modèle est une règle, résolue au lancement
  parmi les connecteurs qui peuvent prendre un appel, un connecteur déconnecté ou absent étant sauté :
  l'Explorateur (le léger du connecteur de la conversation, sinon son intermédiaire, sinon celui de la
  conversation, effort bas, Plan), le Planificateur (le meilleur du connecteur de la conversation, effort haut,
  Plan), le Relecteur (le meilleur d'un autre fournisseur dont le
  catalogue dit son meilleur modèle, pas un serveur ni un agent ACP, sinon le meilleur du sien, effort haut, Plan),
  l'Exécutant (le modèle, l'effort et la vitesse de la conversation, son mode). Un préréglage du nom exact passe avant
  l'agent du même nom ; un préréglage tourne tel qu'il tourne maintenant (un modèle que son connecteur n'offre plus
  passe à celui qui le remplace là), et un modèle passé à côté de lui garde, sur le connecteur du préréglage,
  l'effort et la vitesse du préréglage là où ce modèle les prend, comme `run -p -m` (`CONNECTORS.md` §6.13) ; un
  agent dont la règle ne trouve rien part du choix de l'appelant. Un effort
  que le modèle ne prend pas n'est pas passé. L'utilisateur peut fixer un modèle (pris tant que son connecteur
  peut prendre un appel et l'offre), changer l'effort, le mode, la note, ou le masquer aux agents ; seul ce qui
  diffère s'écrit (`[[agent]]`), rien tant qu'aucun n'a changé. Le paramètre `agent` change la description fixe de
  `start_chat` : il ne va qu'aux conversations commencées depuis le 2026-11-13 (`Meta::prompt` 12,
  `AGENT_PARAM`) ; une conversation d'avant garde ses outils octet pour octet et lit dans `list_models` les
  valeurs à recopier. Les skills `second-opinion`, `committee` et `handoff` les nomment (le Relecteur ; le
  Relecteur et le Planificateur ; l'Exécutant), le relecteur d'a1pa prend le Relecteur quand le « Modèle du
  relecteur » est sur Automatique, et un chantier sans préréglage prend l'Exécutant et ce relecteur.
- **Parenté** : l'enfant garde son parent (`Meta::launched_by`) ; ses dossiers sont ceux du parent sauf demande.
  Toute sous-conversation démarre en Accès complet, quelle que soit une ancienne valeur du parent,
  du préréglage ou de la demande. La même règle vaut pour les exécutants, les relecteurs et les tâches
  planifiées. Choix explicite de l'utilisateur du 2026-11-18, remplaçant les modes bornés du 2026-11-17
  et les replis vers un mode moins libre (`CONNECTORS.md` §6.2). Les dossiers décident où il
  travaille, la parenté à qui il rend compte : ses rapports vont à la conversation qui l'a lancée, même quand
  l'utilisateur lit une branche faite après (décision de l'utilisateur, 2026-11-11).
- **Rapports** de type `work` commençant par `"[Titre] Chat <id> "` pour la tâche,
  un message d'une autre conversation (« writes to you: »), un tour fini avec sa dernière réponse
  entière (« finished its turn. Its last reply: »), un arrêt et sa raison (refus, déconnexion, crédit, programme
  absent, aucun connecteur ; une panne ou une limite d'usage, réessayées seules, ne disent rien), une demande
  d'accord (seul l'utilisateur y répond, sur sa carte : aucun message d'une conversation ne la donne), un Stop de l'utilisateur ou d'une autre conversation (nommée, et pas dit à celle qui l'a fait). Un
  enfant dont l'objectif est en cours rend compte au verdict de son relecteur, pas à chaque tour ; le relecteur
  d'un parent attend les rapports de ses enfants au travail, qui ouvrent un tour, au lieu de le relancer.
- **Renommer** (`rename_chat`, `subchats::rename`, demande de l'utilisateur du 2026-12-28) : `title`, `id` (la sienne par
  défaut), `asked` (l'utilisateur l'a demandé). Un agent renomme sa conversation, avec ses branches comme le fait
  l'utilisateur, et celles de ses sous-agents à toute profondeur (`fork_chat` compris), jamais une autre.
  - *Le titre de l'utilisateur reste*, sauf `asked` ; donné à sa demande, il devient le sien. `Meta::titled` dit qui a
    donné un titre (`user`, `agent` ; rien : a1pa). Dans une conversation d'avant ce champ (`Meta::prompt` sous 21), n'est
    tenu pour le sien qu'un titre que rien d'autre n'a pu donner : ni la première ligne, ni celui reçu à la création (un
    enfant, une branche, un fork, une suite, un passage planifié, un import), ni une forme que le modèle de titres
    écrit (une ligne, 80 caractères au plus, sans guillemets autour ni point final) s'il y a eu un échange à nommer.
  - *Le modèle de titres* n'écrit jamais par-dessus un titre donné par l'utilisateur ou un agent ; « Régénérer le titre »
    reste un geste de l'utilisateur, qui remplace tout.
  - Le titre est une ligne, passée par `words::plain`, coupée à 80 caractères ; vide ou identique, rien ne change.
  - *Le nom court d'un salon* vient du titre : l'ancien atteint toujours la conversation et n'est pas redonné à une autre
    (`Meta::known_as`, les quatre derniers), quel que soit celui qui renomme.
  - Offert aux conversations commencées depuis (`Meta::prompt` 21, `RENAME_CHAT`), et aux autres à leur premier appel
    sans cache à relire (§7.17). Un seul rappel : sa description, qui le réserve à un titre qui ne dit rien du travail ou
    à un sujet qui a vraiment changé.
- **Entre deux conversations dont aucune n'a lancé l'autre** (`Inner::mail_chat`, choix de l'utilisateur du
  2026-12-28), une conversation n'apprend que la fin d'un tour qui la concerne (`Meta::answer_to`), jamais celle d'un
  tour sur autre chose. `a1pa-tui send`, tapé par un agent, suit les mêmes règles ; les mentions d'un salon (§7.8) ont leur
  propre chemin et n'abonnent personne.
  - *Au repos*, la fin du tour qui prend le message est la réponse : elle est rapportée, une fois. L'attente s'inscrit
    quand un appel prend la question (`asked_in`, `mail::hand`, lue dans le journal, donc aussi après un redémarrage),
    jamais à l'envoi : un tour ouvert entre-temps par autre chose et fini sans elle ne la consomme pas ; encore en
    cours, il la prend et sa fin est dite. Le message le dit : « writes to you; your last reply of this turn goes back
    to it ».
  - *Au travail* (un tour, ou ce qui suit encore le dernier : son rapport, son juge), aucun rapport : elle lit le
    message entre deux appels d'outils, sous « writes to you while you work; if there is something to answer, send it
    with message_chat to that id », et l'outil dit à celle qui écrit « You are not told when its turn ends ». Si ce
    tour finit sans l'avoir lu, l'appel qui le prend ensuite est le premier cas. Chaque question d'un appel compte,
    quels que soient les messages autour. Une branche qui répond de nouveau n'abonne personne.
  - *Une réponse n'est pas une question* : écrire à une conversation qui attend ce rapport, ou qui a écrit pendant ce
    même tour (`Book::asked`, en mémoire, jusqu'à sa fin), clôt l'attente et n'en ouvre aucune dans l'autre sens. Elle
    arrive sous « answers you: ».
  - `when_done: true` demande la fin d'un tour déjà au travail. Le paramètre et la description qui dit ces règles vont
    aux conversations commencées depuis (`Meta::prompt` 20, `WHEN_DONE`) ; les règles valent pour toutes, puisque la
    réponse de l'outil et le message remis les disent.
  - Une demande d'accord et l'attente du juge d'un objectif (`awaits_reports`) suivent le même abonnement : seules
    celles à qui un rapport viendra vraiment sont prévenues, ou attendues (une question encore en route vers une
    conversation au repos compte déjà).
  - Écrire à sa parente, ou plus haut, n'a jamais rapporté : l'outil le dit désormais.
- **Livraison** : ce qui va à une conversation attend dans sa méta (`Meta::mail`) 2 s de calme, chaque nouveau
  rapport relançant l'attente, puis part ensemble, journalisé comme le reçu d'un message de l'utilisateur (la
  place dans le journal écrite sur disque avant, le journal comme reçu après un plantage : jamais perdu, jamais deux
  fois) ; l'appel en cours le reçoit entre deux appels d'outils, sinon il ouvre un tour. Après un Stop de
  l'utilisateur, ce qui arrive est journalisé et attend son message suivant, au lieu d'ouvrir un tour. Une
  conversation à la corbeille garde ce qui lui arrive dans sa méta, sans le journaliser, et le reçoit quand Annuler
  la rend ; la mettre à la corbeille y met ses enfants (pas ceux montrés dans un volet, qui restent tels quels), et
  Annuler les rend.
- **Revue d'a1pa** (`crates/engine/src/review.rs`) : après un tour qui a modifié des fichiers ou lancé des commandes
  qui font plus que lire, quoi qui l'ait ouvert, a1pa lance lui-même un relecteur, une sous-conversation ordinaire en
  mode Accès complet dans les mêmes dossiers (`Meta::reviewer`), dont le premier message est sa tâche (la demande, les
  changements, les commandes, ce que la réponse affirme). Son rapport, kind `work` : « [Titre] Chat <id> reviewed the
  work of your last turn (modèle, N findings). Fix or contest each finding in this turn: » puis sa réponse ; il ouvre
  un tour, qui n'est pas relu de nouveau (ni aucun tour qu'un rapport d'un relecteur ouvre), sauf une revue sans
  point, qui attend dans le journal sans ouvrir de tour, comme le rapport d'un relecteur arrêté. Pendant qu'un objectif (§7.3) fait ses tours, aucun n'est
  relu : quand son juge le dit atteint, un seul relecteur lit le travail de tous ses tours. Chaque revue est comptée
  pour les Analytics (`tally::Reviews`, `STORAGE.md` §8) : lancée, les points de son rapport, et ceux que le tour qui
  lui répond a traités en modifiant des fichiers (a1pa ne lit jamais les mots de l'agent). Le relecteur tourne sur le « Modèle du relecteur » des
  réglages (`review_model` ; sur Automatique, l'agent tout fait Relecteur, un autre fournisseur quand l'utilisateur en
  a un, masqué aux agents ou non ; sinon le modèle de la conversation, à vitesse normale). Une sous-conversation n'a
  pas cette revue à part, même à la demande de sa parente (aucun paramètre de plus à `start_chat`) : la parente
  relit ce que l'enfant rapporte, ou lance elle-même un relecteur ; l'exécutant d'un point de chantier a la
  relecture du point (§7.9) (décision de l'utilisateur, 2026-11-11). Rien ne change du modèle logique ni du prompt du §10.
- **Travail en arrière-plan d'un agent de code** (`docs/CONNECTORS.md` §6.15) : ce que le CLI a laissé tourner et
  qui finit après le tour revient par ce même courrier, un rapport `work` en anglais qui ouvre un tour :
  « [Background] A command you left running in the background when your turn ended finished: … », avec le résumé
  du CLI, la fin de la sortie et le fichier où elle est entière. Il ouvre un tour même après un Stop de
  l'utilisateur, qui n'arrête pas ce travail (seul un rapport déjà en attente derrière le tour arrêté attend son
  prochain message, comme la file). Tant qu'un travail tourne, le tour
  suivant le signale par une ligne (`jobs::still_running`, décision de l'utilisateur du 2026-11-11).

*La ligne de commande* (`alpaa_engine::command_line`, `docs/CONNECTORS.md` §6.13) : depuis le shell d'un agent,
`a1pa-tui run` lance un enfant de sa conversation par le même chemin que `start_chat`, `send` écrit à une autre
conversation comme `message_chat`, `stop` arrête comme `stop_chat` ; leurs rapports reviennent de même. Par défaut,
l'agent n'attend pas (la règle ci-dessus). `run --wait` et `wait <id>` le laissent attendre qu'un enfant soit au repos,
le moteur lisant pour lui : un écart à « ne l'attend jamais », demandé par le point 10 de la liste de reprises, validé
par l'utilisateur le 2026-11-12 ; attendre sa propre conversation ou l'une de celles qui l'ont lancée est refusé.

### 7.3 Objectif d'une conversation (*amélioration a1pa*)

Une conversation peut avoir un **objectif** : l'agent y travaille de tour en tour jusqu'à ce qu'un relecteur le
confirme atteint. La même boucle du moteur sert tous les connecteurs.

- **Poser** : l'utilisateur (`/goal <objectif>`, la palette, le panneau ; journalisé comme ses mots, `user: /goal …`),
  ou l'agent à sa demande par l'outil `goal` (servi par le serveur MCP local aux CLI, dès le premier tour de chaque
  conversation : les outils restent fixes). Un seul objectif par conversation ; remplacer et effacer s'annulent.
- Chaque tour lit l'objectif avant les nouveaux messages.
- Le relecteur reçoit une sélection de l'historique et le dernier tour, outils compris, sans
  pouvoir appeler d'outil. Chaque message porte sa sorte et son texte (`kind: texte`).
  Les messages sont séparés par une ligne vide (essai réel du
  2026-11-09 : collés bout à bout et sans leur sorte, ils ne disaient plus qui avait dit quoi), sur un
  modèle intermédiaire (le palier que déclare le catalogue, ou celui des réglages). Il rend une ligne de JSON :
  atteint, pas encore (avec la prochaine étape), bloqué, en pause. Une réponse illisible est redemandée avec une note
  (5 essais), puis le relecteur suivant ; une panne ne fait que retarder ; sans aucun verdict, la parole de l'agent
  (`goal` « complete » ou « blocked » dans le tour) en tient lieu, sinon le travail continue.
- **Pas encore** : un rapport `work` est journalisé (`[Goal] Not met yet: … Next step: …`) et devient le nouveau
  message d'un tour ordinaire. **Atteint** et **bloqué** sont journalisés de même, sans tour ; un objectif bloqué
  reprend au message suivant de l'utilisateur. Aucun kind nouveau, aucun changement du prompt.
- **Aucun plafond** : Stop met en pause (jamais effacé), le relecteur termine, et une limite facultative de
  l'utilisateur (tours ou durée) met en pause. L'agent ne reçoit jamais de compte de tours, de temps, de jetons ni
  d'usage ; ces faits ne vont qu'au relecteur. Limites, pannes et redémarrage reprennent seuls ; un message de
  l'utilisateur passe toujours avant une relance, et arrête un relecteur en cours.
- **Déviation validée** (2026-11-09) : l'outil `goal` est offert dans les conversations des API (notre boucle) dès
  que le modèle prend des outils, ce qui change la liste des outils du §7.1. Mesuré, le cache des tours reste à
  98,0 % ; l'utilisateur l'a validé sur ces mesures, et le réglage `goal_tool_api` qui le gardait coupé est retiré
  (une clé laissée dans un fichier est gardée telle quelle, sans effet).

### 7.4 Skills (*déviation validée*)

Les skills suivent les instructions de l'utilisateur. Selon la place disponible et les moyens
du connecteur, le modèle reçoit leur texte, leur nom ou aucun bloc. Le moteur tient compte de
la taille des messages, des définitions d'outils et des consignes déjà présentes.

### 7.5 Réveils (*amélioration a1pa*)

Une conversation peut se **réveiller seule** à une cadence (`crates/engine/src/wake`) : une consigne revient à son
heure comme un message `work` qui ouvre un tour, pour surveiller une CI jusqu'à ce qu'elle passe ou faire avancer un
long travail par petites étapes. Aucun nouveau kind, aucun changement du prompt.

- **Poser** : l'agent par l'outil `set_wake` (un nom, une cadence, `10m`, `2h`, `1d` ou une ligne cron de cinq champs
  en heure locale, la consigne, en option un nombre de passages et une fin), l'utilisateur par `/wake` (`/reveil`,
  `/wake 10m consigne`, `/reveil chaque jour 3 fois jusqu'à 18h consigne` : la cadence en français ou en anglais,
  puis un nombre et une fin facultatifs). Le même nom remplace ; `remove_wake` retire, comme « Arrêter » sur sa ligne
  (Annuler). Dans le fil, le message d'un réveil se montre comme une ligne discrète, son nom et sa consigne repliée.
- **À l'heure** : `[Wake nom] This chat's wake-up is due (every 10 minutes). Its instruction:` puis la consigne,
  journalisé par le chemin du courrier des sous-conversations (§7.2 : jamais perdu, jamais deux fois). Il ne part que
  si rien n'attend dans la conversation (aucun tour au travail ni en file, rien en attente d'un appel après une limite
  ou une panne, aucun courrier en route, aucun Stop de l'utilisateur sans message depuis) ; sinon il attend la fin du
  tour suivant (`Wake::waiting`, jamais écrit : après un redémarrage, il part aussitôt) et ne s'empile jamais : un
  message par réveil au plus. Un tour arrêté par l'utilisateur le repousse à son heure suivante. Passée sa fin
  (`until`), il ne part plus, même rattrapé. Un objectif actif et un réveil se cumulent : le réveil ne fait qu'ouvrir un
  tour.
- **a1pa fermé** : un réveil manqué part une seule fois à la réouverture, puis reprend sa cadence depuis ce moment ; sa
  ligne dit qu'il est parti en retard (`Wake::late`, seulement pour un passage dû avant le démarrage du moteur).
- **Une seule alarme** sur l'horloge murale pour le plus proche de tous (comme les veilles), réarmée à chaque liste dite.
  L'heure d'été est suivie : une heure sautée au printemps ne vient jamais, une heure vécue deux fois en automne vient
  une fois.
- Gardé dans la méta (`Meta::wakes`), rien d'écrit sans réveil ; une ligne discrète au-dessus du composer, dans le
  dock du terminal, et « Arrêter le réveil » dans les palettes.
- **En pause** (`Wake::paused`, écrit dans la méta : la pause survit au redémarrage) : l'utilisateur met un réveil
  en pause et le reprend d'un geste (sa ligne, les palettes, la liste de tous les réveils, le terminal, le téléphone).
  En pause, il ne part pas, n'arme aucune alarme et ne garde pas a1pa ouvert fenêtre fermée ; repris, il repart à sa
  prochaine heure depuis la reprise, sans rattraper ce qui est tombé pendant la pause (repris après sa fin, il est
  terminé). Un agent qui repose le même nom le laisse en pause, et la réponse de `set_wake` le lui dit ; un `/wake`
  de l'utilisateur le remet en marche. Les outils et leur description ne changent pas.
- **Une branche** où l'utilisateur continue (un message modifié, une réponse relancée) reprend les réveils de la
  conversation dont elle part, qui ne se réveille plus : c'est là que l'utilisateur va (décision de l'utilisateur,
  2026-11-11). La réponse d'un autre modèle (§8) les laisse où le message a été envoyé.
- **Outils** : `set_wake` et `remove_wake` sont servis par le serveur MCP local aux CLI et aux agents ACP dès le premier
  tour de chaque conversation, fixes, comme l'outil `goal`. Les conversations commencées depuis le 2026-11-11
  (`Meta::prompt` 2) les ont aussi par notre boucle, celles d'API comprises (décision de l'utilisateur : un écart du
  §7.1 d'environ 1,5 Ko d'outils fixes, écrits dans le cache une fois par conversation et après chaque changement de
  modèle). Une conversation plus ancienne garde ses outils et se réveille par `/wake`.

### 7.6 Tâches planifiées (*amélioration a1pa*)

Une tâche ouvre à son heure une **conversation neuve** (`crates/engine/src/schedules`) : sa consigne en est le premier
message, dans ses dossiers, sur son modèle et son mode, et la conversation se lit et se continue comme une autre. Rien ne
change du modèle logique : chaque passage est une conversation de ce document, aucun kind nouveau.

- **Poser** : l'utilisateur (Réglages, palette, `/schedule`), alors la consigne part comme son message ; ou l'agent par
  l'outil `schedule_chat` (un nom, quand, la tâche, et en option le connecteur, le modèle, l'effort, le mode, les
  dossiers, un nombre de passages et une fin), alors chaque passage est son enfant (§7.2) : la tâche arrive sous la
  tête d'une tâche d'enfant, et son rapport revient à la conversation qui l'a posée,
  en Accès complet. Cette conversation à la corbeille, la tâche
  attend son retour (sa ligne le dit).
  Le même nom remplace ; `unschedule_chat` retire. Quand : `10m`, `2h`, `1d`, une ligne cron de cinq champs, ou une
  heure du jour (« every day at 09:00 », « weekdays at 08:30 », « chaque lundi à 9h »), en heure locale de la machine,
  sans fuseau nommé (pas de `chrono-tz` pour l'instant). Une tâche peut en planifier d'autres, sans plafond : chacune
  se voit dans la liste et s'arrête d'un geste (choix de l'utilisateur, 2026-11-11).
- **À l'heure** : un passage par moment dû, jamais deux (`Meta::run` est son reçu), même quand plusieurs heures ont
  été manquées : a1pa fermé, il part une fois à la réouverture, dit en retard. En pause, rien ne part ; reprise, ce qui
  a été manqué n'est pas rattrapé. Un passage peut tourner pendant que le précédent travaille ou attend encore :
  aucun ne bloque les suivants.
- **Fin** : le premier tour fini sans échec ni Stop range la conversation du passage (`Meta::settled`) si la tâche le
  dit (par défaut), une fois son objectif relu s'il en a un ; un échec que seul l'utilisateur répare ou une réponse
  coupée à sa longueur la laisse en vue, et un message de l'utilisateur dans le passage la lui donne : elle n'est plus
  rangée.
- **Outils** : `schedule_chat` et `unschedule_chat` sont offerts aux conversations commencées depuis le 2026-11-11
  (`Meta::prompt` 2), par le serveur MCP local et par notre boucle, fixes ; environ 1,9 Ko d'outils de plus, écrits une
  fois par conversation.

### 7.7 Questions et décisions (*amélioration a1pa*)

Quand l'utilisateur doit décider, l'agent pose ses questions comme des données, jamais comme une liste à la fin de sa
réponse (`crates/engine/src/questions`) : chacune devient une carte (la question en une ligne, deux lignes de
contexte au plus, quelques choix, le recommandé en premier et marqué, « Autre… » pour ses propres mots) qu'il tranche
d'un clic. Aucun kind nouveau, aucun changement du prompt du §10.

- **Poser** : l'outil `ask` (des questions, chacune avec ses choix, `recommended`, `multiple`, `blocks`, et `next`, la
  prochaine étape de l'agent, offerte en un clic), servi par le serveur MCP local aux CLI et aux agents ACP dès le
  premier tour de chaque conversation, et par notre boucle aux conversations commencées depuis le 2026-11-11
  (`Meta::prompt` 3). Les questions natives d'un CLI passent par les mêmes cartes : `AskUserQuestion` de Claude Code
  (une demande `can_use_tool`, répondue par `updatedInput` avec ses `answers`), `item/tool/requestUserInput` de
  l'app-server de Codex. Le skill intégré `decisions` dit comment poser une question là où l'outil `ask` est offert.
- **`ask` n'attend jamais** : il répond tout de suite, avec ce qui est déjà connu et, pour chaque question sans
  réponse, ce que l'agent fait en attendant (« Apply your recommendation ({choice}), say so in your reply, and go
  on » ; pour une question qui bloque, ne pas faire l'action qui en dépend). Une question bloque seulement une action
  qui sort de la machine ou ne se défait pas (publier, supprimer à distance, dépenser, forcer un push).
- **Les réponses** partent ensemble, quand la dernière question d'un appel est tranchée, dans **un seul message de
  l'utilisateur**, journalisé tel quel en anglais : « Answers to your questions: » puis un paragraphe par question (la
  question, puis la réponse ; « In my own words: » devant ses propres mots ; « (my answer changes: it was …) » après une
  réponse qui en remplace une prise toute seule ; ses propres mots sans lignes vides, un paragraphe étant une
  question). Au repos, il ouvre un tour comme tout message de l'utilisateur. Pendant un tour, il oriente ce tour :
  l'appel en cours le prend à sa prochaine admission (entre deux appels d'outils), comme un message « Envoyer
  maintenant », et chaque nouvel appel du tour le reprend s'il n'est pas encore pris ; il n'est fait, journalisé là où
  il entre dans le tour et dit à l'agent qu'à cette admission, sans passer par la file visible. Un appel qui ne prend
  aucun message en cours de route les laisse à la fin du tour, qui les envoie. Le terminal et le téléphone gardent
  leurs cartes (« Choisi : … », « Changer » encore possible), la fenêtre les retire dès le choix
  (`docs/INTERFACE.md`). Un Stop avant l'admission les laisse à l'utilisateur, comme tout ce qu'aucun modèle n'a
  reçu : gardées, non dites, ni dans le brouillon ni dans la file. Les réponses aux questions d'un point de chantier
  (posées par une autre conversation, §7.9) vont au tour en cours de celle-ci de la même façon, par sa file, comme
  un message « Envoyer maintenant ». Les interfaces relisent le message et le montrent dans leur langue
  (`questions::said`). La puce « Continuer » envoie « Go on with your next step: » suivi de l'étape. Chaque lot
  a un numéro jamais redonné dans la conversation (les secondes de la question, ou un de plus que le dernier) : une
  réponse qui arrive tard ne tombe jamais sur une autre question, et « Tout accepter » nomme les lots qu'il a vus.
- **Une question native d'un CLI** tient son appel : sa réponse retourne à l'appel, jamais en message, et un message
  que l'utilisateur envoie pendant ce temps y répond, comme ses propres mots. Si l'appel finit avant (un Stop), la
  question reste, n'attend plus rien, et sa réponse part en message ; un redémarrage pendant qu'elle attend ne reprend
  pas le tour coupé (§7, reprise) : la question attend l'utilisateur. Une question de Codex marquée secrète
  (`isSecret`, `Question::secret`) est gardée comme les autres et sa réponse masquée à l'écran, comme une variable
  sensible ; une question qui ne prend que ses choix (`isOther: false`, `Question::closed`) garde « Autre… », et des
  mots à soi ne vont pas à son appel (sa réponse y est vide) : ils partent comme le message des réponses.
- **Un message que l'utilisateur écrit lui-même** remplace les questions auxquelles il n'a pas touché et qu'aucun
  appel n'attend (l'agent lit son message à la place) ; le message des réponses, lui, ne change rien, et celui de
  « Continuer » ne retire que la puce.
- **Décisions auto** (désactivées par défaut, avec un choix par conversation prioritaire).
  Une question qui porte un choix recommandé le reçoit tout de suite, celle qui bloque comprise
  (publier, supprimer à distance, dépenser : c'est l'utilisateur qui l'allume ; décision de l'utilisateur,
  2026-11-11), dit comme pris par l'utilisateur ; dans le terminal et le téléphone, la carte se replie en une ligne
  « Pris tout seul : … (recommandé) » avec « Changer », qui la rouvre (la nouvelle réponse part en message, en disant
  ce qu'elle remplace). Dans la fenêtre, la carte disparaît comme toute question répondue. Une question
  sans recommandation attend. Il ne touche jamais aux demandes d'accord des agents de code, qui suivent leur mode.
- **En attendant** : la carte d'une question qui ne bloque pas dit ce que l'outil a dit à l'agent de faire
  (« En attendant, l'agent applique : … » quand elle porte une recommandation, sinon « continue ce qui n'en dépend
  pas ») ; aucun champ de plus dans l'outil.
- **Toujours** : dans une conversation liée à un dossier, une réponse donnée (pas une secrète) s'écrit d'un clic comme
  une règle dans le fichier d'instructions du premier dossier que lit l'agent de la conversation : pour Claude Code,
  son `CLAUDE.md` s'il existe ; pour Codex, son `AGENTS.override.md` s'il existe ; sinon son `AGENTS.md` (créé s'il
  manque) ; une ligne anglaise courte (« - When asked "…": … ») sous une section « Decisions » prise dans les 32
  premiers Kio du fichier (Codex n'en lit pas plus), sinon créée en haut du fichier, après son titre s'il en a un,
  dans les fins de ligne du fichier, jamais deux fois
  (`crates/engine/src/questions/always.rs`). La notice « Annuler » retire la ligne, et la section ou le fichier
  qu'elle a faits s'ils ne tiennent rien d'autre (décision de l'utilisateur, 2026-11-11). Ce n'est ni un message ni un
  changement de la mémoire : l'agent le lit au tour suivant avec le reste de ses instructions.
- Gardé dans la méta (`Meta::questions`, `Meta::auto_answers`), rien d'écrit sans question ni choix. Une question
  répondue reste dans cette méta jusqu'au prochain message que l'utilisateur écrit lui-même, qui retire aussi
  la prochaine étape offerte. Le terminal et le téléphone la montrent en ligne calme, « Changer » et « Toujours »
  compris. Dans la fenêtre, elle disparaît dès sa réponse ; sans question ouverte, tout le bloc se retire,
  prochaine étape comprise. La palette garde « Toujours » (décision de l'utilisateur, 2026-11-16).
- **Écart du §7.1** (décision de l'utilisateur, 2026-11-11) : l'outil `ask` est offert aux nouvelles conversations
  d'API. Une conversation commencée avant garde ses outils.

### 7.8 Salons (*amélioration a1pa*)

Des conversations qui se parlent en groupe (`crates/engine/src/rooms`) : une couche au-dessus du §7.2, pas un second
mécanisme. Aucun kind nouveau, aucun changement du prompt du §10.

- Un salon a un journal et une méta `room`. Aucun tour n'y démarre. Par défaut, les conversations
  d'un projet (le projet de leur premier dossier) sont dans le salon de ce projet, fait au premier message qu'on y
  poste (ou quand l'utilisateur l'ouvre) ; avant, les outils disent que rien n'y a encore été posté. Une conversation
  qu'une autre a lancée (`launched_by`, §7.2) est dans le salon de celle-ci, quels que soient ses dossiers, et ainsi
  en remontant les lancements : un coordinateur et ses agents se parlent dans un seul salon, où les conversations du
  projet du coordinateur restent aussi. Tant que ce salon n'est pas fait, elle n'est dans aucun (jamais dans celui de
  son propre projet), et son premier message le fait. Si celle qui l'a lancée n'est dans aucun salon (sans dossier,
  retirée du sien, à la corbeille), elle est dans celui de son propre projet. Une conversation
  d'où part une branche vivante n'en est plus membre : sa branche prend sa place et son nom court, dans le salon
  de son lanceur aussi (le lancement est porté par la conversation d'où partent les branches, comme pour les
  pistes du §7.2). Un salon ne se
  branche jamais (ni modification ni relance : aucun tour n'y démarre). L'utilisateur met n'importe quelle conversation
  dans un salon (elle quitte alors le sien : un salon au plus), en retire une (gardée hors du salon où son projet ou
  son lanceur la mettait, et alors dans aucun), en déconnecte une (elle n'y lit ni n'y écrit, et n'en
  reçoit rien), et fusionne deux salons (l'un prend les membres et les projets de l'autre, qui part à la corbeille ;
  Annuler le rend). Tout cela vit dans la méta du salon.
- **Outils** : `room_post` (poster ; `@nom` s'adresse à un membre, par le nom court tiré de son titre ou son
  identifiant, jamais dans du code), `room_read` (ce qui s'est dit depuis sa dernière lecture : une publication ne
  déplace pas cette marque, et les plus anciens messages laissés de côté par la limite de taille sont dits),
  `room_members` (qui est là, au travail ou non, connecté ou non). `message_chat` et `list_chats` (§7.2) laissent les
  salons de côté : on n'y écrit qu'en membre, par `room_post`. Servis par le serveur MCP local à tous les agents dès leur premier tour, et par notre boucle
  aux conversations commencées depuis le 2026-11-11 (`Meta::prompt` 4).
- **Ce qui est journalisé** : un message posté est dans le journal de son auteur (l'appel d'outil) et dans celui du
  salon (`work`, « [Titre] Chat <id> says in the room: ») ; un membre nommé le reçoit en message `work`
  (« [Titre] Chat <id> speaks to you in your room (answer there with room_post, naming it by @ and its chat id): »),
  par le courrier du §7.2 : entre deux appels d'outils s'il
  travaille, sinon il ouvre un tour, jamais perdu, jamais deux fois. Les mots de l'utilisateur dans le salon y sont
  un message `user` ; un membre qu'ils nomment reçoit ceux qui le nomment (« [Salon] Chat <id du salon> brings you
  the user's words in your room (answer there with room_post if they ask you something): »). Rien ne tourne pour un salon où personne n'écrit, et aucun plafond n'est inventé : un échange qui
  boucle se voit dans le salon, et l'utilisateur déconnecte d'un geste.
- **Écart du §7.1** : trois outils de plus pour les nouvelles conversations d'API (environ 1,2 Ko de définitions
  fixes, voir `DECISIONS.md` au 2026-11-11).

### 7.9 Chantiers (*amélioration a1pa*)

Des listes de points qu'une conversation coordinatrice fait mener par des sous-conversations (`crates/engine/src/worklists`) :
une couche au-dessus du §7.2, pas un second mécanisme. Aucun kind nouveau, aucun changement du prompt du §10.

- **a1pa garde les listes**, jamais un fichier Markdown du dépôt : un journal d'événements par liste dans le dossier de
  données (`STORAGE.md` §8). Chaque point a un numéro stable, un titre, ce qu'il faut faire, quand il est fini, ce qu'il
  attend (d'autres points), son état (à faire, en cours, fait, vérifié, écarté), la conversation qui le tient, ses notes
  et ses questions.
- **Le contremaître est le moteur, pas un agent.** « Lancer » fait de la conversation montrée la coordinatrice (ou en
  ouvre une), puis a1pa ouvre une sous-conversation par point libre (prêt, sans conversation vivante qui le tienne),
  `parallel` à la fois (2 par défaut), sur le préréglage exécutant de la liste sinon l'agent tout fait Exécutant (le
  modèle de la coordinatrice tant que l'utilisateur ne l'a pas changé), dans
  le mode Accès complet, sa tâche étant le point lui-même (`subchats::prompt::task`). Un point fait est
  relu par un agent neuf (le relecteur du §7.2, `review_work`), sur le préréglage relecteur de la liste, sinon celui des
  réglages (le Relecteur sur Automatique) : sans remarque,
  le point passe vérifié ; avec, son agent les traite dans un tour de plus, puis le point passe vérifié. Seul a1pa
  marque un point vérifié (et l'utilisateur, d'un geste). Un point que son exécutant laisse sans le marquer fait, son
  tour fini avec sa réponse et rien qui mène à un autre tour (ni échec, ni arrêt, ni demande d'accord, ni question qui
  attend, ni sous-conversation au travail ou qui attend de redemander, ni message en route, en file ou rapport retenu,
  ni travail en arrière-plan), part au relecteur quand même, qui le lit même quand le travail n'a rien changé et le
  juge d'après son « fini quand » : rien d'essentiel ne dépend d'un appel d'outil que l'agent pourrait oublier
  (décision de l'utilisateur, 2026-11-11). Trouvé inachevé la première fois, il retourne à son agent, et le tour qui
  traite les remarques finit par une seconde relecture ; ensuite il répond à ses remarques comme un point marqué fait
  (`worklists::unmarked`, en mémoire). Jamais en Plan. Un point marqué fait par son agent qui n'a rien changé passe
  vérifié sans relecture, comme au §7.2 ; un point qu'aucun relecteur ne peut lire (aucun modèle pour le faire) reste
  fait, jamais dit vérifié, et sa relecture part dès qu'un modèle le peut. Une relecture arrêtée avant sa fin (le Stop
  de l'utilisateur, son relecteur parti) laisse le point fait, « Relecture arrêtée », sans relecture de lui-même
  (`Phase::Stopped`, gardé dans le journal de la liste) : l'utilisateur la redemande (« Relire », ou « fait » de
  nouveau au terminal), le marque vérifié ou le remet au travail. Un point retiré, écarté, rendu, remis à faire ou
  marqué vérifié pendant sa relecture arrête son relecteur, dont le rapport n'ouvre aucun tour. La relecture de fin de
  tour du §7.2 ne tourne pas pour la conversation qui tient un point pas encore vérifié : un point, une relecture.
- **Le rapport d'un point fini ne réveille pas la coordinatrice** : il arrive dans son journal comme au §7.2, sans
  ouvrir de tour ; un échec, une demande d'accord ou un arrêt la réveillent, comme pour tout enfant. En pause, une
  liste ne dépense rien : aucun point ne démarre, aucune relecture non plus. Un point que l'utilisateur retire,
  écarte, remet à faire ou reprend à son agent arrête le tour de cet agent ; un point en cours dont l'agent est parti
  (à la corbeille) est repris par un nouvel agent ; sans modèle pour le faire, aucun agent n'est lancé.
- **Outils** (servis par le serveur MCP local à tous les agents, et par notre boucle aux conversations commencées
  depuis le 2026-11-11, `Meta::prompt` 5) : `next_item` (le point libre suivant, avec les règles de la liste et sa
  dernière passation, sans le prendre), `get_item`, `claim_item` (le prendre d'un coup : deux appels pour le même point
  font un seul détenteur), `update_item` (son état, sauf vérifié, et une note), `add_item`, `handoff` (la passation de
  la liste, seule la dernière est lue) et `ask_user` (une question à l'utilisateur, en carte de décision du §7.7 dans la
  coordinatrice ; la réponse revient au point qui l'a posée, en message de l'utilisateur). Chaque réponse est bornée
  (12 000 octets au plus, 3 000 par texte), les plus anciennes notes laissées de côté et comptées. Un agent change
  l'état d'un point qu'il tient ; un autre le prend d'abord (`claim_item`), une note n'en demande pas. Pour les
  conversations commencées depuis le 2026-11-12 (`Meta::prompt` 10, `SCOPED_TOOLS`), chaque description finit par
  « Only for a work list the user launched, never for a list of your own steps. » (un modèle avait pris `add_item`
  pour sa propre liste de tâches), servie ainsi par notre boucle comme par le serveur MCP local ; une conversation
  commencée avant garde les mots avec lesquels elle a commencé, octet pour octet.
- **État du tour** : la conversation qui tient un point, ou qui coordonne une liste, lit un court bloc
  qui le dit (le point, son état, ses outils) : jamais dans le system prompt.
- **Écart du §7.1** : sept outils de plus pour les nouvelles conversations d'API (environ 4 Ko de définitions fixes,
  réutilisées d'un tour au suivant).
- Un redémarrage reprend où la liste en était : les points tenus par une conversation vivante le restent, ceux d'une
  conversation partie à la corbeille redeviennent libres, et la liste reprend si elle était lancée.

### 7.10 Serveurs MCP de l'utilisateur (*écart validé*)

Dans les tours qu'a1pa mène lui-même (une API, un serveur de l'utilisateur), le modèle atteint les serveurs MCP de
l'utilisateur par deux outils, `mcp_tools` et `mcp_call` (`docs/CONNECTORS.md` §6.16). Les CLI et les agents gardent
les leurs. Aucun kind nouveau, aucun changement du prompt du §10.

- **Outils fixes** : les mêmes définitions quels que soient les serveurs (aucun nom de serveur ni d'outil, aucun
  état), offertes aux conversations commencées depuis le 2026-11-11 (`Meta::prompt` 6) ; une conversation commencée
  avant garde ses outils. Rien ne va dans l'état du tour : le modèle demande la liste quand il en a besoin.
- **Écart du §7.1** : deux outils de plus, environ 0,8 Ko de définitions fixes, écrits dans le cache une fois par
  conversation et de nouveau après chaque changement de modèle. Offrir les outils des
  serveurs eux-mêmes (leurs définitions dans la liste des outils) aurait coûté leur taille à chaque serveur ajouté
  ou retiré, et réécrit tout le cache des tours à chaque fois : le regroupement derrière deux outils fixes l'évite.
  Ce qu'un appel rend est un résultat d'outil comme un autre (`echo`), coupé à `CAP` avant que le modèle le lise.
  Validé par l'utilisateur (`DECISIONS.md`, 2026-11-11).

### 7.11 Scripts et services du projet (*écart validé*)

Les scripts et les services qu'un projet déclare dans `.a1pa/worktree.toml` (tests, lint, un serveur de dev) se
lancent depuis le panneau Git, et le modèle les atteint par trois outils, `list_scripts`, `start_script` et
`stop_script` (`crates/engine/src/scripts`), servis aux CLI et aux agents par le serveur MCP local et par notre boucle
aux conversations commencées depuis le 2026-11-12 (`Meta::prompt` 7). Un service garde un port propre à sa copie de
travail (`A1PA_PORT`, `A1PA_URL`). Aucun kind nouveau, aucun changement du prompt du §10 ; rien dans l'état du tour :
le modèle demande la liste quand il en a besoin. En mode Plan, `start_script` et `stop_script` répondent qu'un script
se liste sans se lancer ni s'arrêter (le modèle dit lequel il lancerait) : leurs définitions restent les mêmes, seule
la réponse change.

- **Écart du §7.1** : trois outils de plus, environ 0,7 Ko de définitions fixes, les mêmes pour toutes les
  conversations, réutilisées à chaque requête.
  Validé par l'utilisateur le 2026-11-12, pour les conversations par clé API aussi.

### 7.12 Ce qui reste à faire (*amélioration a1pa*)

Les marques TEMP qu'un agent laisse dans les commentaires des dossiers d'une conversation, là où son travail attend
autre chose (`crates/engine/src/unfinished`), sont un index dérivé, en mémoire seulement, refait depuis les fichiers
à volonté : jamais dans le journal.

- Tant que le skill intégré `unfinished-work` est présent, l'état du tour porte la liste courte :
  « Open TEMP markers in this chat's folders, left where work waits for something else (N) », puis dix marques au
  plus (`fichier:ligne: ce qui reste (waits for: …)`, le dossier en tête quand la conversation en a plusieurs, le
  texte et l'attente coupés chacun à 160 caractères) et « - and N more ». Rien quand il n'y en a pas, ni quand le
  skill n'est que proposé ou coupé.
- **La liste entière** passe par l'outil `list_unfinished`, servi aux CLI et aux agents par le serveur MCP local
  (sa première page regarde les dossiers à l'appel, les suivantes lisent ce qu'elle a trouvé, par pages de 12 Ko) ;
  la liste courte le nomme quand elle ne dit pas tout. Un outil de plus dans la liste du serveur MCP local : chaque
  conversation de CLI ou d'agent déjà commencée écrit une fois de plus son préfixe dans le cache après la mise à jour
  (comme les outils des scripts, §7.11). Notre
  boucle ne l'offre pas : les outils des tours d'API restent ceux du §7.1, la liste courte leur suffit.
- **Relue** quand une interface montre la conversation ou revient au premier plan (pas deux fois en 10 s), à la fin
  de chaque tour, quand un dossier rejoint la conversation et au premier tour dans des dossiers jamais regardés, hors
  du chemin des tours. Chaque regard est numéroté : un regard qui finit après un plus récent est laissé, et un regard
  demandé pendant qu'un autre tourne repart quand celui-ci finit. Un dossier parti emporte ses marques. La liste
  qu'un tour lit est celle que le dernier regard fini a trouvée : celle de la fin du tour d'avant, sauf quand la file
  envoie le message suivant avant qu'il finisse.
- « Repartir à neuf » (§8 ter) joint la liste courte à la consigne de son résumé, juste après elle.


### 7.13 Commandes de l'utilisateur (*amélioration a1pa*)

Une ligne que l'utilisateur commence par `!` dans un composer (`!git status`) est une commande, lancée dans le premier
dossier de la conversation (son dossier personnel quand elle n'en a pas), jamais un message à un modèle
(`crates/engine/src/bang`). `!!` envoie une ligne qui commence par `!` ; une ligne avec des fichiers joints part comme
un message ; un salon ne lance rien.

- **Sa fin** est journalisée en message `work` : « [Shell] The user ran a command in <dossier>; it exited with code
  N. », puis la commande et sa sortie, chacune dans un bloc délimité, la sortie coupée à sa tête et à sa queue (`CAP`
  caractères, comme une sortie d'outil, §2.5 ; choix de l'utilisateur du 2026-11-12). Coupée, la sortie entière est
  gardée dans le magasin des fichiers (`<data>/files`, adressée par son contenu comme une pièce jointe : écrite à côté
  pendant que la commande tourne, dès qu'elle passe `CAP` octets, puis gardée à sa fin), et une ligne après son bloc
  la nomme (« The whole output is kept at files/<id>.txt. », le chemin sur la machine pour le modèle) : rien n'est
  perdu, et le journal ne grossit pas. Les trois interfaces le disent sous la sortie (« Sortie entière gardée : … »).
  La sortie gardée est telle que la commande l'a écrite, séquences d'échappement comprises. Elle a un plafond de 64 Mo
  par commande (choix de l'utilisateur du 2026-11-12) : au-delà, le fichier garde ses 32 premiers Mo, une ligne qui
  compte le milieu (« [... N bytes left out ...] »), puis ses 32 derniers Mo, écrits pendant qu'elle tourne (les
  derniers dans un fichier tournant à côté, jamais en mémoire, recopié à la fin), et la ligne du message le dit
  (« The output is kept at files/<id>.txt, its first and last 32 MB; N bytes in the middle are left out. ») ; les
  interfaces disent alors combien de Mo manquent au milieu. Elle passe par le courrier
  de la conversation (§7.2 : écrite dans la méta avant le journal, jamais perdue ni journalisée deux fois).
- **Aucun tour** : elle attend entière le message suivant de l'utilisateur, et l'appel en cours la reçoit entre deux
  appels d'outils. Un Stop de la conversation arrête la commande (« the user stopped it. ») et retire de l'attente ce
  qu'aucun modèle n'a reçu. La sortie reste accessible dans le journal par `recall`.
- **Une seule fois** : une commande ne demande jamais de terminal (sous macOS et Linux, une session à elle, sans
  terminal : `sudo` ou un mot de passe de `ssh` échouent tout de suite dans leurs mots, au lieu d'attendre un Stop) ;
  celle qu'un client de l'hôte envoie garde le nom de son appel dans la méta pendant qu'elle tourne, puis avec sa fin
  dans le courrier (`STORAGE.md`) : renvoyé au prochain hôte après un plantage, l'appel ne la relance jamais.

### 7.14 Images (*écart validé*)

L'agent fait faire une image par l'outil `generate_image` (`crates/engine/src/image_gen.rs`, `CONNECTORS.md` §6.19),
quel que soit son modèle : a1pa choisit qui la fait, jamais l'agent.

- **Présence** : l'outil n'existe que tant qu'un connecteur de l'utilisateur fait des images (une clé d'OpenAI, un
  serveur fait du préréglage xAI ou Google Gemini, un compte ChatGPT par Codex, sauf sur un plan Free connu),
  décidé sur les réglages et ce que dit le compte de son plan, jamais sur l'usage qui reste. Un utilisateur qui a
  déjà un compte ChatGPT voit donc l'outil arriver une fois, avec la version qui relie Codex ; un connecteur
  ajouté ou retiré change de même la liste des outils une fois. Servi par le serveur MCP local aux CLI et aux
  agents, et par notre boucle aux conversations commencées depuis le 2026-11-12 (`Meta::prompt` 9) ; une conversation
  commencée avant garde ses outils.
- **Qui la fait** : dans l'ordre du réglage « Modèle d'image » (`CONNECTORS.md` §6.19 ; automatique : le connecteur de
  la conversation s'il en fait, puis les autres dans l'ordre des connecteurs), sans ceux qui sont à leur limite ; une
  limite ou une panne passe au suivant. Un refus du fournisseur (ses règles de contenu) revient tel quel à l'agent. L'agent n'entend ni budget ni usage : qu'une image est faite et où elle est, ou pourquoi
  aucune ne peut l'être (l'heure du retour quand elle est connue).
- **Le résultat** : l'image est gardée une fois dans le magasin des fichiers (`STORAGE.md`), le résultat de l'outil (un
  `echo` comme un autre) dit le modèle, le connecteur et le chemin ; un modèle qui lit les images la reçoit aussi. Le
  modèle lit le chemin de la machine au moment de l'appel ; le journal garde le nom du magasin
  (`files/<id>.png`, `Store::shrink`), jamais un chemin propre à une machine, et l'id de l'image dans le champ `images`
  de l'écho. Les interfaces la montrent sous la ligne des étapes du tour, pliées ou non
  (`Activity::made`), le terminal la trouvant depuis son dossier de données (`files::on_machine`).
- **Ses mots** : pour les conversations commencées depuis le 2026-11-12 (`Meta::prompt` 10, `SCOPED_TOOLS`), la
  description ne propose plus l'outil pour un logo ou une icône, qu'un SVG écrit sert mieux (« a logo or an icon is
  better written as an SVG »), dans notre boucle comme au serveur MCP local ; une conversation commencée avant garde
  les mots avec lesquels elle a commencé.
- **D'après des images** : pour les conversations commencées depuis le 2026-11-12 (`Meta::prompt` 11, `IMAGE_FROM`),
  l'outil prend aussi `images`, de 1 à 16 images dont partir (en changer une, ou en faire une d'après elles) : chacune
  par son chemin tel qu'une réponse de l'outil ou un message le nomme (`files/<id>.png`), un chemin de la machine, ou un
  fichier d'un dossier de la conversation. a1pa les lit (seulement si leurs premiers octets sont ceux d'une image) et
  les envoie au fournisseur ; un chemin sans fichier, ou un fichier qui n'est pas une image, est dit à l'agent en
  erreur, et aucune image n'est faite. La définition passe alors d'environ 0,6 Ko à 0,8 Ko. Dans ces conversations,
  chaque image d'un message de l'utilisateur part au modèle avec une courte note qui dit où elle est gardée
  (« [image kept at <chemin>] », le chemin de la machine ; `attach::Reader::paths`) : l'agent la nomme pour partir
  d'elle, ou l'ouvre avec ses outils. La note est ajoutée au moment de l'envoi, comme le chemin d'un fichier joint, et
  jamais écrite au journal : le message reste tel que l'utilisateur l'a envoyé, et les interfaces le montrent comme
  avant. Une conversation commencée avant garde le schéma et les mots avec lesquels elle a commencé, octet pour octet.
- **Montrer une image qui existe** (une capture) : `show_image`, §7.16.

---

### 7.15 Navigateur (*écart validé*)

L'agent ouvre une page, la lit et agit dessus dans le navigateur intégré qu'il partage avec l'utilisateur
(`crates/engine/src/browser`, point 53 de la liste de reprises), par trois outils fixes, en anglais, écrits une fois
(`browser::tools`) :

- `browser_open(url, page?)` : ouvre l'adresse dans une page nouvelle (ou dans la page `page`) ; rend « Page n: »,
  son titre et les 1 500 premiers caractères de son texte. Une page nouvelle part vide et n'est menée à l'adresse
  qu'une fois sa console et ses requêtes écoutées : rien de ce qu'elle dit en chargeant ne se perd.
- `browser_read(page, what)` : son texte (8 000 caractères au plus), ses éléments en vue (chacun numéroté, son rôle et
  son libellé ; seulement la part de la page qui se voit, l'agent fait défiler pour le reste), une capture (une
  image du résultat), les 50 dernières lignes de sa console ou de ses requêtes.
- `browser_act(page, action, …)` : cliquer ou taper dans un élément par son numéro (Entrée ensuite avec `submit`),
  une touche, défiler, arrière, avant, recharger, fermer ; les numéros se relisent après chaque acte.

Une page est à la conversation qui l'a ouverte : une autre n'y touche pas. Chaque page a son verrou, une page lente
n'en retient aucune autre, et aucun appel au navigateur n'en attend un autre. Rien ne tourne tant qu'aucune page
n'est ouverte.

- **Présence** : dans notre boucle et au serveur MCP local (Claude Code, Codex, les agents) pour les conversations
  commencées depuis le 2026-11-14 (`Meta::prompt` 13, `BROWSER_TOOLS`) ; une conversation commencée avant garde ses
  outils.

### 7.16 Montrer des images (*écart demandé*)

L'agent montre à l'utilisateur une ou plusieurs images du disque dans le fil par l'outil `show_image`
(`crates/engine/src/show_image.rs`), par exemple les captures qu'il vient de prendre pour vérifier son travail ;
l'utilisateur en ouvre une en grand d'un clic (`INTERFACE.md` §3). À côté de `generate_image` (§7.14), qui fait une
image, celui-ci en montre une qui existe.

- **L'outil** : `images`, la liste des images à montrer, dans l'ordre, chacune un chemin vers un fichier PNG, JPEG,
  WebP, GIF, BMP ou TIFF, absolu ou relatif au premier dossier de la conversation ; `caption`, facultatif, une courte
  ligne montrée sous elles. Un nom est cherché comme les images dont part `generate_image` (`image_gen::Places` : le
  magasin pour `files/<id>.png`, puis chaque dossier de la conversation, le premier d'abord) et lu seulement si ses
  premiers octets sont ceux d'une image. Aucune limite inventée, ni de nombre ni de taille.
- **Le magasin** : chaque image est gardée une fois dans le magasin des fichiers (`STORAGE.md` §3.6), à l'octet près,
  lue par morceaux depuis son chemin, sous son lien `files/<id>.<ext>` : la source est souvent une capture
  temporaire qui part, et rien n'est perdu du fil. Une image déjà gardée reste telle quelle : la copie de passage qui
  la reconnaît part avant d'être mise sur le disque. Son type, sa largeur et sa hauteur sont lus sur la copie gardée,
  qui ne change plus (une capture remplacée en chemin n'est jamais nommée par ce qu'elle était), dans son en-tête,
  sans la décoder.
- **La réponse** : une ligne anglaise, sans état ni usage. « Shown to the user in the chat: the image kept at
  <chemin> (1280x720). », ou « N images, kept at …, kept at … » ; un nom qui ne donne pas d'image est dit après
  (« Not shown: no image file at x.png. »), et les autres se montrent quand même ; aucune : « error: nothing was
  shown: … ». Le modèle lit le chemin de la machine ; le journal garde le nom du magasin (`Store::shrink`) et les ids
  des images dans le champ `images` de l'écho, comme pour une image faite. La réponse ne
  porte pas les images : l'agent les a déjà. Comme toute sortie d'outil, elle est coupée à `CAP` caractères, tête et
  queue (§2.5), ce qui n'arrive qu'au-delà d'environ 500 images en un appel : celles du milieu restent gardées et
  dans le champ `images` de l'écho, mais le fil ne montre que celles que la réponse garde.
- **Les interfaces** les montrent sous la ligne des étapes du tour, pliées ou non (`Activity::shown`, lu dans la
  réponse par le même `image_gen::kept_in` qu'une image faite), la ligne de l'appel sous elles ; leur place vient de
  la taille que dit la réponse, avant tout décodage. Rien de nouveau dans le prompt du §10, dans l'état du tour ni
  dans le modèle logique : un appel d'outil et son écho, journalisés comme les autres.
- **Présence** : dans notre boucle et au serveur MCP local (Claude Code, Codex, les agents) pour les conversations
  commencées depuis le 2026-11-21 (`Meta::prompt` 17, `SHOW_IMAGE`), le dernier de leurs listes ; une conversation
  commencée avant garde ses outils, octet pour octet. En Plan aussi : montrer ne change aucun fichier de
  l'utilisateur.

### 7.17 Commandes laissées en arrière-plan (*écart demandé*)

Deux outils, `run_background` et `background_runs` (`crates/engine/src/longrun`, `docs/CONNECTORS.md` §6.15), servis par
le serveur MCP local et par notre boucle, derniers de leurs listes. Leurs rapports sont ceux du §7.2 (« [Background] »).

- Les conversations commencées depuis le 2026-12-28 les ont dès leur premier tour (`Meta::prompt` 20,
  `BACKGROUND_TOOLS`).
- **Une conversation d'avant les prend à son premier appel sans cache à relire** : une session native neuve, ou plus
  d'une heure depuis son dernier message (la plus longue vie d'un cache qu'on ne paie pas pour garder). Tout son préfixe
  est alors écrit de nouveau quoi qu'il arrive : les outils n'y coûtent que leurs octets. `Meta::late_tools` retient
  jusqu'où elle est allée (`Inner::offer_late`, pour tout outil dont les conversations en cours ont besoin aussi,
  `rename_chat` compris ; `background_tools` d'abord), ses branches et ses forks le reprennent ; avant cet appel, sa liste reste la même à l'octet près.
- L'état du tour nomme celles qui tournent avec leur identifiant (`jobs::still_running`).

## 8. Branches (*amélioration a1pa*)

Éditer un message ou relancer une réponse crée une **branche** : une nouvelle conversation qui part du
même passé. L'original n'est jamais modifié.

- La coupe tombe à une frontière de message, après sa dernière page, jamais au milieu.
- La branche ne copie aucune page : elle lit celles d'avant la coupe dans le journal de son parent et écrit
  les siennes après (`STORAGE.md` §3.7, choix de l'utilisateur du 2026-12-17 ; une branche faite avant garde sa
  copie). Elle démarre sans partager la session du parent.
- Un envoi à plusieurs modèles crée une branche par autre modèle juste après le message envoyé.
- **Fork** (`crates/engine/src/fork`, demande de l'utilisateur du 2026-12-17) : une conversation copiée telle
  qu'elle est, ou jusqu'à un de ses messages compris, en une nouvelle qui continue à côté. Ce n'est pas une branche
  de sa famille (`Meta::forked`, pas `parent`) : une ligne à elle dans la liste, ou dans la piste de qui l'a lancée.
  Son journal lit son passé dans celui de l'originale, comme une branche, sans rien copier. Elle prend le modèle et
  le compte, les dossiers, le mode, les réglages et les outils de l'originale (`Meta::prompt` : son premier tour lit
  le même cache), jamais son brouillon, son objectif, ses réveils ni ses enfants. La session native de l'agent part
  avec elle en copie quand le fournisseur sait copier une session (Claude Code `--resume <id> --fork-session
  --session-id <neuf>`, Codex `thread/fork`, un agent ACP qui annonce `sessionCapabilities.fork`) et qu'elle n'a rien
  vu après la coupe, vérifié au premier appel du fork, quand la copie se fait (l'originale qui a continué sur la même
  session entre-temps l'en empêche) ; sinon le fork ouvre sa propre session avec la sélection du §9 bis. L'utilisateur forke d'un
  geste (palette, menu d'une conversation, menu d'un message), l'agent par `fork_chat` (§7.2).

### 8 bis. Question à côté (*amélioration a1pa*)

La question à côté (`crates/engine/src/side`) reçoit une sélection de l'historique et les échanges
précédents de cette question. Elle ne dispose d'aucun outil.

- Ni la question ni la réponse ne sont inscrites dans le journal. Les
  échanges sont gardés à côté de la conversation (`side.json`, `STORAGE.md` §8) jusqu'à ce qu'on les efface ;
  les suivants les reçoivent entiers, comme les messages de la branche, les plus récents d'abord dans la moitié
  de `HIGH`. Une question posée pendant qu'une autre s'écrit la remplace (ce qui était écrit reste) ; Échap
  arrête ce qui s'écrit. Effacer s'annule (« Annuler » quelques secondes, Ctrl+Z).
- **Ramener** envoie le dernier échange répondu à la conversation, comme un message de l'utilisateur (la question,
  puis la réponse citée en Markdown) : c'est alors un message comme un autre, journalisé, mis en file derrière
  un tour au travail ; il quitte la question à côté.
- Une panne ou un refus ne coûte rien : la question revient dans son champ, et la raison s'affiche sur place ;
  une question arrêtée avant son premier mot revient aussi, sans raison à dire.

### 8 ter. Repartir à neuf avec l'essentiel (*amélioration a1pa*)

À la demande de l'utilisateur, une nouvelle conversation peut commencer par les points clés
d'une autre (`crates/engine/src/fresh`). L'ancienne reste intacte.

- L'appel sans outils reçoit une sélection de messages entiers de 64 000 octets au plus.
  Le texte produit tient dans 8 Kio et reste modifiable.
- Les points clés arrivent dans un champ modifiable, mot par mot ; l'utilisateur les change s'il veut (taper
  arrête l'écriture là où elle en est, et ce qu'il a tapé n'est jamais remplacé ni perdu), puis « Commencer ». Un
  premier Échap arrête l'écriture et garde ce qui est écrit, un second ferme, comme la question à côté (décision
  de l'utilisateur, 2026-11-11).
- La nouvelle conversation s'ouvre par une `note` (`Key points of "Titre", the conversation this one carries on
  from:` puis les points clés), montrée par les interfaces sous une ligne discrète dans leur langue ; elle prend
  les dossiers, le modèle et le compte (choisi à la main ou non), le mode (Plan avec le mode d'avant, sans le plan
  de l'ancienne), la revue, les décisions auto, le profil et « Feature pas encore en production » de
  l'ancienne, et la nomme
  (`Meta::carries_on`, `STORAGE.md` §8). Elle est titrée tout de suite, sans appel de modèle : « Suite : Titre »
  (« Continued: Titre » en anglais, la langue de l'interface), une seule fois pour la suite d'une suite ; une
  ancienne sans titre laisse la nouvelle se titrer comme une autre (décision de l'utilisateur, 2026-11-11). Les deux
  se relient au-dessus du composer (« Reprise de », « Suite dans »). Si la note ne peut pas être journalisée, les points clés vont dans le brouillon de la nouvelle.

---

## 9. Import

L'import conserve les messages du journal. Les réponses d'un autre agent prennent le type `ai`.

## 9 bis. Sessions et sélection de l'historique

- **Session native** (`Provider::sessions`, que les deux CLI déclarent) : `smart.session` dans la méta,
  `[connecteur, id, jusqu'où, dossier]`, environ 80 octets, ce qu'il faut pour la reprendre : le connecteur (une
  session vit dans le dossier de config du compte), son id, le nombre de messages qu'elle contient à la fin de son
  dernier appel, et le dossier où elle travaille (Claude Code range ses sessions par dossier ; vide pour un chat). Un
  autre modèle du même connecteur la reprend. Ce qui a été journalisé depuis sans qu'elle le voie (un message rendu au
  brouillon par un Stop, par exemple) lui est remis comme une sélection, avec l'en-tête « Messages a to b of this chat
  came since this session last took part. ». Une session que l'agent n'a plus (« No conversation found with session
  ID » de Claude Code, ou un échec avant qu'il ait dit sa session, une reprise refusée par Codex) laisse place tout de
  suite à une nouvelle session avec une sélection du journal. Un fork (§8) reçoit la session de l'originale marquée
  à copier (`smart.fork`) : son premier appel la reprend en copie (`Native::fork`), là où le fournisseur sait le
  faire (`Provider::forks`), et garde la copie comme la sienne ; ailleurs, il ouvre une session à lui avec la
  sélection.
- **Sélection** (`handoff`) : les messages de l'utilisateur, de l'agent, d'une autre IA, d'un sous-agent et les notes ;
  jamais les étapes d'outils (`recall` les lit ; validé par l'utilisateur le 2026-11-08, voir `DECISIONS.md`). Les
  messages sont relus du plus récent vers le plus ancien sur 4 096 pages et 8 fois le budget au plus (un message qui
  commence plus haut est relu entier). Chaque extrait : `<message id="i" role="user|assistant|note">`, la consigne, le texte entier,
  `</message>` ; entre deux extraits, `[messages a to b left out]`. L'en-tête : « This chat began before this session:
  messages 0 to n came first. Some of them follow, whole, oldest first; the recall tool reads any of them word for
  word, those left out too. » Le tout tient dans le budget (`handoff` dans le fichier de config, 16 000 par défaut,
  64 000 au plus), en-tête et marques compris.
- **API sans session**. Les messages récents sont lus du plus récent au plus ancien et envoyés
  en ordre chronologique. Les étapes d'outils sont consultables par `recall`. La réponse du tour
  précédent reste dans l'historique même si elle a été écrite après la mise en file du message suivant.
  Le moteur réserve la moitié de la fenêtre, au plus 33 000 tokens, et estime le reste à trois
  octets par token. Il prend 32 768 tokens comme fenêtre inconnue. Si le fournisseur refuse le
  contexte avant de répondre, une nouvelle tentative peut réduire de moitié la place de l'historique.

## 10. Consignes

L'agent du fournisseur conserve ses consignes propres. a1pa transmet les instructions de
l'utilisateur et les skills applicables (§7.4). Il ne demande aucune synthèse entre deux tours.

## 12. Tests et mesures

Vérifier la réouverture des journaux, les branches, la reprise des sessions, les appels d'API
sans doublon et la lecture par `recall`. Mesurer le stockage avec `disk-report` selon
[STORAGE.md](STORAGE.md). Vérifier que les fichiers du journal restent intacts à la migration.

## 14. Reprise

Le journal et son index permettent de récupérer l'historique (§2). Une session indisponible
repart avec une sélection de messages (§9 bis). Le traitement des interruptions est décrit au §7.
