# Connecteurs, comptes et usage

> Comment a1pa atteint les modèles. **Rien n'est utilisé tant que l'utilisateur n'a pas ajouté
> un connecteur** : pas de détection de variables d'environnement, pas de clé ni de login récupérés
> ailleurs en douce. Ensuite, zéro friction : changer de compte se fait en un geste, l'usage se voit
> d'un coup d'œil, et la bascule automatique est possible si l'utilisateur la veut.

---

## 1. Les connecteurs

Un **connecteur** est une façon d'atteindre un fournisseur avec un compte précis. L'utilisateur peut en
ajouter autant qu'il veut, y compris plusieurs du même type (deux comptes ChatGPT, trois clés Anthropic…),
et il nomme chacun comme il l'entend (« Perso », « Boulot »…).

| Connecteur | Authentification | Comment on appelle le modèle |
|---|---|---|
| **Compte ChatGPT** | login ChatGPT (abonnement) | le CLI officiel Codex, piloté localement |
| **API OpenAI** | clé API | API directe (Responses), notre propre boucle |
| **Compte Anthropic** | login Claude (abonnement) | le CLI officiel Claude Code, piloté localement |
| **API Anthropic** | clé API | API directe (Messages), notre propre boucle |
| **Compte Google** | login Google (Google AI Pro, Ultra ou gratuit) | le CLI officiel Antigravity (`agy`), piloté par l'Agent Client Protocol (§1.7) |
| **Serveur** | clé facultative | le protocole que le serveur parle (Chat Completions, Responses, Messages), notre propre boucle (§1.3) |
| **Agent** | celle de l'agent, faite chez lui | un agent de code de l'utilisateur, piloté par l'Agent Client Protocol (§1.4) |

Les quatre premiers sont les connecteurs de la v1, le Compte Google les rejoint (choix de l'utilisateur du
2026-11-21) ; le serveur couvre tout endpoint compatible (OpenRouter, Groq,
Mistral, Google, modèles locaux…), sans rien changer au moteur.

### 1.1 Connecteurs « API »

- La clé est enregistrée dans le fichier de config, telle quelle (pas de sécurité de façade, cf. `AGENTS.md`).
- On contrôle tout : streaming, marques de cache (`MEMORY.md` §6.1), relances, usage exact (tokens lus en
  cache, écrits, en sortie).
- Rien n'est refusé qu'on puisse réparer : une réponse coupée par la limite de sortie continue dans l'appel
  suivant (la sortie coupée renvoyée telle quelle, ses appels d'outils répondus « non exécutés », une consigne de
  reprise) et s'affiche et se journalise comme une seule réponse quand la coupe tombe dans le texte ; deux coupes
  de suite sans rien d'autre que des pensées, ou quatre coupes de suite, arrêtent l'appel (tout ce qui est écrit
  reste ; `Stop::Cut`, dit comme tel dans les trois interfaces, jamais comme un refus : « Écris « continue » pour
  qu'elle reprenne »), et une compaction coupée s'arrête comme avant. Une entrée d'outil mal formée (objet en chaîne JSON, nombre ou booléen entre
  guillemets, `null` pour un champ facultatif, champ que l'outil refuse) est réparée quand son schéma ne laisse
  aucun doute. Une image au-delà des limites du modèle (côté, pixels, octets, côté plus strict au-delà de
  20 images chez Anthropic, déclarés dans ses capacités) est réduite et recompressée avant l'envoi (une photo reste
  en JPEG, une capture en PNG quand elle tient) ; le type réel est lu dans les octets, un GIF part en PNG de sa
  première image, un type que les API ne lisent pas est converti ; le journal garde l'original.
- **Les modèles d'une clé** (`engine/src/key_models.rs`, `connectors/src/listed.rs`) : la liste que son fournisseur
  donne (`GET /v1/models` ; Anthropic avec `limit=1000` et `x-api-key`, OpenAI avec la clé en bearer ; lus dans leur
  doc le 2026-11-10 ; rien de généré, rien de facturé), lue au repos une fois la fenêtre affichée (comme les fenêtres
  des comptes), à l'ajout ou au changement de la clé, puis toutes les 10 minutes (15 sur batterie), deux lectures à
  la fois avec celles des comptes. La dernière liste lue est gardée, en mémoire et dans `models.json` (quelques Ko par
  clé, `STORAGE.md`) : un redémarrage repart d'elle, avant qu'un tour reprenne. Une lecture ratée garde la dernière
  liste et attend de plus en plus : 30 s, puis le double, 10 min au plus, quand rien n'a répondu, que le fournisseur
  est occupé ou en panne, ou qu'une page qui n'est pas du JSON répond (un portail, un proxy) ; 10 min, puis le double,
  un jour au plus, quand il a refusé dans ses propres mots (un 401 ou un 403, une clé restreinte qui n'a pas le droit
  de lister ses modèles, « Missing scopes: api.model.read », une clé sans crédit, une autre erreur 4xx qui n'est pas
  une limite) ou répondu sans liste : la même réponse reviendrait. Un échec de l'autre sorte recommence le compte. Une telle clé n'est pas dite déconnectée (elle génère peut-être quand
  même) ; changée, elle est lue tout de suite, et un redémarrage repart à zéro. Une clé refusée est aussi relue tout
  de suite (deux lectures à la fois au plus, comme les autres), même pendant son attente, sur un geste de
  l'utilisateur qui la touche : sa ligne ouverte dans les réglages (« Changer la clé » compris), le panneau ou la liste
  des modèles ouverts sur son connecteur (fenêtre, terminal, téléphone), un de ses modèles choisi (pour le prochain
  message aussi) ; une fois par minute au plus de cette façon (`Engine::models_touched`, commande `models_touched` de
  l'hôte). Une telle lecture qui échoue ne change aucune attente : sans geste, elles restent celles d'avant (choix de
  l'utilisateur, 2026-11-10). Seule une clé jamais lue montre la
  liste écrite dans a1pa (`connectors/src/models.rs`), sans les modèles qu'elle ne garde que pour les clés qui les
  listent (`listed_only` : Terra, le palier intermédiaire d'OpenAI, que toutes les clés n'ont pas ; choix de
  l'utilisateur, 2026-11-11). Une clé changée oublie la liste de l'ancienne. Le modèle d'une
  nouvelle conversation, le modèle léger (compacteur) et le modèle intermédiaire (message de commit, titre,
  relecteur d'un objectif) sont pris parmi ceux que la liste lue offre (`connect::Offering`) : le modèle du palier que la liste
  écrite déclare s'il est encore listé, sinon un modèle listé de la même gamme (un Haiku plus récent), sinon aucun ;
  pour le modèle d'une nouvelle conversation, la liste écrite parcourue dans son ordre, chaque modèle pris là où la
  clé le liste, sinon le plus récent qu'elle liste de sa gamme (au palier que la liste écrite déclare : la place
  qu'elle donne à cette gamme), sinon le plus récent des modèles généraux de la clé (par la date de la liste), sinon
  son premier ; un modèle pris pour sa gamme (là, pour un palier ou par la bascule) n'est jamais un modèle de
  complétion seule (`instruct`, `davinci`, `babbage`, `curie`, `ada` dans son nom, une liste d'OpenAI ne disant rien
  de l'usage d'un modèle) ni un modèle affiné (`ft:`), et le modèle même de la gamme (`gpt-7-sol`) passe avant une
  variante (`gpt-7-sol-mini`) ; tous restent dans le sélecteur (choix de l'utilisateur du 2026-11-10) ; la liste
  écrite d'OpenAI met Sol, son modèle principal, en premier, puis Astra et Luna (le léger) : une clé OpenAI montre et
  prend d'abord Sol (choix de l'utilisateur, 2026-11-10) ;
  un dernier choix que la clé ne liste plus passe au modèle qui le remplace sur la clé (même gamme), sinon à son
  modèle par défaut ; le choix par défaut des réglages qui nomme un tel modèle passe une fois au modèle qui le remplace, pour que
  chaque interface montre ce sur quoi une nouvelle conversation tourne. Un compte garde l'alias de la liste écrite
  pour ses paliers (`sonnet`, `haiku` : son CLI les prend pour le dernier de chaque famille). La bascule entre deux
  connecteurs garde le même modèle quand l'autre le liste (Opus 6 reste Opus 6, aussi depuis l'alias `opus` d'un
  compte qui le fait tourner), sinon prend le premier de la même gamme qu'il liste. Le sélecteur montre les modèles listés que cette liste écrite
  connaît, dans son ordre, puis tous les autres, les plus récents d'abord (la date que le fournisseur donne ; ceux sans
  date après, dans son ordre), même plus anciens que le plus récent des modèles connus (choix de l'utilisateur,
  2026-11-10 : il en masque un d'un geste). Il laisse de côté ce que le
  fournisseur dit retiré ou en fin de vie (un `lifecycle` autre que `active` chez Anthropic, une `shutdown_date` chez
  OpenAI), la version datée d'un modèle listé (`gpt-6.1-sol-2026-10-01` à côté de `gpt-6.1-sol` : le même modèle,
  figé) ; pour une liste qui ne dit rien de l'usage d'un modèle (celle d'OpenAI : un id, une date, un propriétaire),
  les mots de son nom (`embedding`, `whisper`, `tts`, `transcribe`, `audio`, `realtime`, `image`, `dall`,
  `moderation`, `sora`, `search`, `research`, `computer`). Ce qui reste passe par les favoris et les masqués. Un
  modèle connu que le fournisseur ne liste plus quitte le sélecteur ; une conversation qui l'avait le garde, et si
  l'appel est refusé, la carte habituelle propose d'en changer. Un modèle ajouté à la main (§1.5) reste.
- **Ce qu'un modèle d'une clé peut faire** : ce que la liste du fournisseur en dit d'abord (Anthropic :
  `max_input_tokens`, `max_tokens`, `display_name`, `capabilities.image_input`, `pdf_input`,
  `thinking.types.adaptive`, `effort` ; un nombre nul ne dit rien), puis la liste écrite (efforts, effort par défaut,
  vitesses, nom court, prix), sinon les valeurs sûres des serveurs (§1.3 : pas d'images, pas de raisonnement, pas de
  PDF, 32 768 tokens, aucune vitesse en plus, aucun effort, 8 192 tokens de sortie en Messages et aucun plafond
  envoyé en Responses). Un tel modèle part sans `thinking` ni effort (`output_config`) chez Anthropic, sans
  `reasoning` chez OpenAI, quand il ne les prend pas, et avec sa propre sortie max quand la liste la dit. Un modèle
  de la liste écrite listé seulement sous une version datée est offert sous l'id de la liste écrite. Ce que l'API fixe pour tous ses modèles reste le sien : marques
  de cache, limites d'images, appels en même temps, outils. Son prix reste inconnu (l'usage du jour en tokens)
  jusqu'à une mise à jour d'a1pa ou un `[prices."modèle"]`. Ce qu'une liste a dit est gardé par clé et par adresse
  pour tout le processus : chaque connecteur de la clé le voit.

### 1.2 Connecteurs « compte » (abonnement)

On pilote **le CLI officiel, non modifié**, installé sur la
machine. C'est lui qui gère la connexion : a1pa ne lit ni ne copie jamais ses identifiants.

Le sélecteur montre les modèles et leurs noms résolus annoncés par le CLI du compte, y compris les nouvelles
familles. La dernière liste qu'une lecture a donnée est gardée d'un lancement à l'autre (`account-models.json`,
`docs/STORAGE.md`) : dès que la fenêtre s'ouvre, le sélecteur, le terminal et le téléphone montrent les modèles
du lancement précédent, puis ceux que la lecture de ce lancement donne. Cette liste ne compte pas comme un
catalogue reçu : la lecture du lancement se fait quand même, et elle ne sert qu'à l'affichage : un modèle choisi
(dernier choix, préréglage, bascule) qui n'y figure pas reste tel quel, puisqu'il peut être plus récent qu'elle.
Une lecture commencée avant la suppression du connecteur n'écrit rien à sa fin, même si un nouveau connecteur a
reçu son identifiant entre-temps. Tant que ce catalogue n'est pas arrivé, ouvrir le panneau ou la liste des modèles en demande la lecture
immédiate, même si des fenêtres d'usage récentes retardent le prochain passage périodique. Cette lecture ne génère
rien, partage le vol unique existant et respecte l'attente après une panne. Un catalogue déjà reçu n'est pas relu
à chaque ouverture. Une lecture dont la liste des modèles n'a pas répondu (un CLI lent au lancement de l'app) ne
compte pas comme un catalogue reçu : la lecture suivante la redemande, au rythme habituel (au plus une fois par
3 min), même pour un compte au travail dont les appels donnent déjà les fenêtres ; et elle n'efface jamais les
modèles qu'une lecture précédente du même compte avait donnés. Si le CLI n'a pas encore donné de version, a1pa
conserve l'alias de secours sans en inventer une.

- **Une session neuve à chaque appel**, sans persistance de session (`--no-session-persistence` pour Claude
  Code) : la mémoire durable reste celle d'a1pa, conformément à `MEMORY.md` §7. Sauf avec Smart-Compact coupé, où
  la conversation garde la session de l'agent, reprise à chaque tour (§6.9).
- **Un résumé attendu est prioritaire.** Les comptes gardent des places pour les appels dont l'utilisateur
  attend le résultat ; une compaction qui bloque un tour les utilise aussi (`Provider::call_waited`), sans
  changer ses règles de refus, de panne ni de sortie (`Ask::foreground` reste faux). Avec Codex, ce résumé
  prend le fil de cache s'il est libre et démarre sinon sur un fil éphémère, sans attendre les huit secondes
  réservées aux vues neuves de fond. Les sessions natives gardent toujours leur fil et son historique.
- Notre system prompt est passé tel quel, et nos outils de mémoire (`zoom`, `date`) passent par un **serveur MCP
  local** ; dans les tours, les outils propres au CLI travaillent dans les dossiers liés ou, sans projet,
  depuis le dossier personnel (§6). Ils restent désactivés pour les compactions.
- L'environnement du CLI est nettoyé des variables de clé API et de fournisseur (`ANTHROPIC_*`, etc.), pour
  qu'un connecteur compte ne bascule jamais en silence vers une facturation API.
- **Plusieurs comptes du même type** : chaque connecteur compte a son propre dossier de configuration du CLI
  (pour Claude Code, `CLAUDE_CONFIG_DIR` ; pour Codex, `CODEX_HOME`), donc son propre login, le premier de son type
  compris : dans les données d'a1pa (`accounts/<id>`), jamais le dossier du CLI lui-même, qu'une connexion faite
  dans un terminal changerait (deux connecteurs devenaient alors un seul compte sans rien dire). Ajouter un compte
  lance le login officiel du CLI dans ce dossier ; le navigateur ne demande en général qu'un clic quand
  l'utilisateur y est déjà connecté. a1pa ne lit ni ne copie jamais les identifiants d'un CLI (`auth.json`,
  `.credentials.json`).
- **Un compte qui suit le CLI** : un compte ajouté avant ce choix peut encore nommer le dossier du CLI
  (`config_dir`, `connect::follows_cli`). Il marche comme avant ; sa carte dit en une phrase qu'il suit la
  connexion du CLI sur cet ordinateur, avec « Séparer » (`Engine::sign_in_apart`) : le login officiel tourne dans
  un dossier fait pour lui, vide (`accounts/<id>.<n>`, le premier numéro libre : jamais un dossier qu'un login
  précédent a laissé connecté), le compte répond comme avant pendant ce temps, et il passe à ce dossier (nommé
  dans `config_dir`) seulement quand le login a fini sans erreur et qu'ensuite le dossier se dit connecté. Un
  login abandonné ou en échec ne change rien et son dossier part. Tant qu'aucun compte ne l'a pris, ce dossier
  porte une marque, un fichier vide (`.a1pa-login`, `connect/apart/folders.rs`), retirée à l'adoption : un
  dossier encore marqué que n'est le dossier d'aucun connecteur et où aucun login ne tourne (un login qui
  tournait encore au bout de 10 min, ou a1pa fermé pendant le login) part au démarrage suivant. Un dossier
  qu'un compte a pris, même retiré ensuite, n'est jamais effacé, comme `accounts/<id>`. Un seul login à part
  par compte (`connect::Aparts`) : un second geste pendant qu'il tourne ne lance rien, son bouton le dit en
  cours dans la fenêtre comme dans le terminal, et un compte retiré entre-temps (même redonné sous le même
  identifiant) ne prend rien de lui. Ce qu'il partageait de la configuration de l'utilisateur reste partagé
  (ci-dessous) : le partage se fait à chaque appel, dans le nouveau dossier aussi.
- **L'ancien dossier, après « Séparer » ou « Se reconnecter »** : rien n'est effacé, exprès. Un compte qui a déjà
  son propre dossier se reconnecte dans ce même dossier, qui garde ses sessions. Un compte qui suivait le CLI
  laisse le dossier du CLI, celui de l'utilisateur, qu'a1pa n'efface jamais : ses sessions y restent, et
  `claude --resume` ou Codex les trouvent toujours dans le terminal. Une conversation Smart-Compact coupé
  (§6.9) garde sa session native, avec Codex comme avec Claude Code : leurs sessions se partagent entre les
  dossiers des comptes (ci-dessous).
- **La configuration de l'utilisateur, partagée** (`connectors/src/cli/home.rs`) : un compte dans un dossier à lui
  la prend dans le dossier du CLI. Pour Codex, avant chaque appel : `config.toml`, `AGENTS.md`,
  `AGENTS.override.md`, `hooks.json` copiés quand ceux de l'utilisateur sont plus récents (le plus récent gagne :
  le CLI peut réécrire sa copie ; rien du compte n'est jamais effacé), et chaque entrée de ses `rules`, `skills`
  et `prompts` dans le dossier du compte (un fichier copié de même, un dossier lié une fois : une jonction sous
  Windows, sans droits ; un lien symbolique ailleurs ; ce que le CLI garde caché, `skills/.system`, reste au
  compte). Pour Claude Code, avant chaque appel lié à des dossiers et chaque lecture de ses commandes dans des
  dossiers (un chat ne charge rien de l'utilisateur) : `settings.json` et `CLAUDE.md` copiés de même, et chaque
  entrée de ses `agents`, `commands`, `skills`, `output-styles`, `rules` et `plugins`. Restent au compte sa
  connexion, ses caches et `.claude.json`, l'état de Claude Code qui dit aussi quel compte est
  connecté : les serveurs MCP de portée utilisateur qu'il garde là ne sont pas vus d'un compte dans son propre
  dossier (limite dite telle quelle ; ceux de `settings.json` et d'un projet le sont). Les sessions Codex sont
  celles de l'utilisateur : les dossiers `sessions`, `archived_sessions`, `sqlite`, `shell_snapshots` et
  `thread-writer-locks` du dossier de l'utilisateur (faits d'abord s'il ne les a pas) sont liés entiers dans celui du compte (un dossier vide du compte
  est remplacé ; un dossier où le compte a déjà écrit reste le sien, rien n'est perdu). Une session ouverte par un
  compte se reprend donc dans un autre : Smart-Compact coupé, une conversation qui passe d'un compte ChatGPT à
  l'autre (à la main ou par la bascule automatique) garde sa session native au lieu d'en ouvrir une neuve
  (`connect::share_sessions`). Sa connexion (`auth.json`) et ses caches restent à lui.
- **Les sessions de Claude Code, partagées** (`cli::home::CLAUDE_SESSIONS`, documentation lue le 2026-11-21,
  code.claude.com/docs/en/claude-directory) : Claude Code garde une session dans `projects/<projet>/<id>.jsonl`
  du dossier du compte, et ce qui va avec elle dans `projects/<projet>/<id>/` (sous-agents, gros résultats
  d'outils, tâches MCP qu'une reprise suit), avec la mémoire du projet (`projects/<projet>/memory/`). Avant
  chaque appel qui garde une session (Smart-Compact coupé, un chat compris), le dossier `projects` de
  l'utilisateur, le magasin des sessions, est lié entier dans celui d'un compte à son propre dossier, comme
  ceux de Codex (un dossier vide ou absent du compte est remplacé). Restent au compte `sessions` (les
  processus en cours), `session-env`, `file-history` (les points de retour, qu'a1pa n'utilise pas), `tasks` et
  `shell-snapshots`. Une session ne bouge jamais : elle a une seule place, le magasin, où chaque compte la
  trouve. Un compte qui avait déjà ses propres sessions les y rejoint une fois, au démarrage d'a1pa
  (`connect/sessions.rs`, `alpaa_connectors::join_claude_sessions`), avant tout appel : a1pa est seul à
  écrire dans le dossier d'un compte, et un appel qui garde une session attend la fin de ce passage. Un compte
  où un Claude Code tourne encore (son `sessions/<pid>.json`, au processus vivant) attend le démarrage
  suivant. Chaque projet du compte rejoint le magasin : entier s'il n'y est pas, entrée par entrée sinon
  (une session et son dossier ensemble), sans jamais rien remplacer : un fichier passe par un lien fait là
  où il n'y a rien, puis son ancien nom part ; un fichier que le magasin a déjà sous le même nom, avec d'autres
  octets, reste à côté sous le nom du compte (`notes.claude-2.md`). La mémoire du projet (`memory/`,
  `connectors/src/cli/home/sessions/memory.rs`) garde tout ce que le compte avait noté dans ce que Claude Code
  charge : ses fichiers rejoignent ceux du magasin, un fichier renommé voit d'abord sa ligne de l'index du
  compte pointer vers son nouveau nom, puis les lignes de l'index du compte (`MEMORY.md`) qui manquent à celui
  du magasin y sont ajoutées à la fin, dans leur ordre ; une ligne est déjà là quand l'index du magasin l'a
  telle quelle, ou a une ligne vers le même fichier. Rien de ce que l'utilisateur avait n'est retiré ni
  réécrit. Le `projects` vidé devient alors le lien. Un démarrage coupé au milieu laisse un
  passage que le suivant finit (un fichier déjà lié n'est pas gardé deux fois) ; d'ici là, une session
  introuvable repart de la sélection de l'historique (§6.9), comme un fichier qui ne peut pas passer (un autre
  disque, sans lien possible), resté au compte. La liste de `claude --resume` dans le terminal montre ensuite
  toutes les sessions des comptes, comme Codex les siennes. Smart-Compact coupé, une conversation qui passe
  d'un compte Claude à l'autre (à la main, par la bascule, « Séparer » ou « Se reconnecter ») garde donc sa
  session native (`connect::share_sessions`).
- **Au premier lancement** (aucun connecteur), l'état vide dit quels CLI sont installés et connectés dans leur
  propre dossier (leur commande de statut seulement) : un CLI connecté s'ajoute en un geste, qui ouvre son login
  dans le dossier du nouveau compte (un clic dans le navigateur, en général) ; un CLI absent
  s'installe par la commande que sa doc recommande, prête à copier : pour Claude Code son installateur natif
  (`irm https://claude.ai/install.ps1 | iex` sous Windows, `curl -fsSL https://claude.ai/install.sh | bash`
  ailleurs, code.claude.com/docs/en/setup, lu le 2026-11-08), pour Codex `npm install -g @openai/codex`. Un CLI
  se trouve dans le chemin réglé, sinon sur le PATH, sinon là où son installateur natif le met
  (`~/.local/bin`, lu même avant que l'app voie le PATH changé par l'installation), sinon sous le shim de npm
  (le binaire natif de Codex).
- **L'environnement du shell de connexion** (macOS et Linux, `alpaa_engine::login_env`) : lancée depuis le Dock,
  le Finder ou un lanceur, l'app reçoit un environnement appauvri, et un CLI installé par nvm, asdf ou mise paraît
  absent. Hors d'un terminal (et jamais pour une capture ou un script), a1pa lance une fois, à côté de la première
  image, `$SHELL -i -l -c` (puis `-l -c` quand il ne donne rien ; `/bin/sh` sans `$SHELL` ; fish aussi, avec ses guillemets à lui ;
  les autres shells qui ne sont pas POSIX, sur demande de l'utilisateur), qui relance a1pa
  (`--a1pa-env`) pour imprimer l'environnement qu'il voit entre deux marques, 30 s au plus en tout (20 pour le premier
  essai, le reste au second), dans une session à lui sans terminal (un shell interactif dans un groupe à lui sous un
  terminal s'arrêtait en le touchant). Il est lu dès que les deux marques sont là : ce que les fichiers de démarrage
  laissent tourner (un `sleep &`, un agent) ne fait jamais échouer un bon essai, et part avec le groupe du shell.
  Ses variables ne sont jamais écrites dans l'environnement d'a1pa (d'autres fils et des bibliothèques C le lisent) :
  elles sont posées par-dessus dans chaque programme qu'a1pa cherche ou lance (`alpaa_connectors::set_login_env`,
  `alpaa_git::set_env`), sauf celles qui ne disent que le shell (`_`, `PWD`, `OLDPWD`, `SHLVL`, `TERM`, `COLUMNS`,
  `LINES`, `GPG_TTY`) et celles de la session de bureau qu'a1pa a déjà (`DISPLAY`, `WAYLAND_DISPLAY`,
  `XDG_RUNTIME_DIR`, `DBUS_SESSION_BUS_ADDRESS`, `XAUTHORITY`, `XDG_ACTIVATION_TOKEN`, `DESKTOP_STARTUP_ID`) ; le PATH
  du shell passe d'abord, puis les dossiers du PATH d'a1pa qu'il n'a pas. Les vérifications des connecteurs (statut,
  fenêtres, agents, commandes d'un dossier, CLI trouvés), leurs appels, l'installation et la mise à jour d'un CLI et
  la connexion d'un compte l'attendent, 32 s au plus quoi qu'il arrive, Stop restant immédiat. Un échec garde
  l'environnement hérité et dit au journal le shell et la raison de chaque essai.
- **Versions qu'a1pa ne sait pas faire marcher** : une liste dans l'app (`connectors/src/cli/manifest.json`, des
  plages `[de, à]` par CLI), vide tant qu'aucune version n'est connue cassée (rien n'est deviné), mise à jour avec
  l'app, jamais par le réseau. Chaque vérification des comptes lit `--version` (ni session, ni réseau) ; une version
  de la liste met une phrase et « Mettre à jour » dans la carte du connecteur. Le bouton lance la mise à jour par le
  gestionnaire qui a installé le CLI, lu dans son chemin (liens suivis), avec les commandes de leurs docs (lues le
  2026-11-08) : installateur natif de Claude Code, `claude update` ; npm, `npm install -g <paquet>@latest` ;
  Homebrew, `brew upgrade <cask>` (le cask lu sous `Caskroom`, `claude-code@latest` compris) ; WinGet, `winget
  upgrade Anthropic.ClaudeCode` avec l'accord des sources donné (sinon WinGet attendrait une réponse que personne
  ne voit). Un gestionnaire du système (apt, dnf, apk : il faut être administrateur) ou inconnu : la phrase dit de
  le mettre à jour comme il a été installé, sans bouton. Une mise à jour qui échoue le dit dans ses propres mots ;
  une qui réussit relit la version. `A1PA_CLI_MANIFEST` remplace la liste par un fichier (une version cassée
  simulée, pour un test ou une capture).
- **Ce que lancent les CLI meurt avec l'app**, même tuée ou plantée, et survit à la fin d'un appel (un
  serveur de dev que l'utilisateur a demandé) : sous Windows, un job object de l'app (`KILL_ON_JOB_CLOSE`) où
  entre chaque CLI, sans sortie permise : Git Bash (MSYS2) lance chaque commande hors de son job dès que le job le
  permet, si bien qu'une commande de Claude Code survivait à l'app (Codex lit son job avant d'en sortir et ne
  demande la sortie que pour son démon, qu'a1pa ne lance pas). **Ce qui montre une fenêtre survit à l'app** (un
  navigateur, un éditeur qu'une commande d'agent a ouvert), avec tout ce qu'il a lancé (ses processus d'aide) : un
  gardien, le binaire d'a1pa lancé à côté de lui (`--a1pa-guard`, hors du job où a1pa est peut-être lui-même quand ce
  job le permet), tient l'autre handle du job, dès que le premier CLI y est entré ; une fois l'app finie (fermée,
  tuée ou plantée), il finit dans le job tout ce qui n'a pas de fenêtre, puis, seulement si tout ce qui y reste
  montre une fenêtre (la liste lue en entier, chaque processus ouvert), retire au job sa mise à mort et laisse ce que
  ces programmes lanceront ensuite naître hors de lui ; il finit ce qui y est né entre-temps et sort
  (`platform::spare`). Un processus montre une fenêtre s'il a une fenêtre de premier niveau visible au moment du
  regard ; la fenêtre d'une console ne compte jamais (un serveur lancé dans une console meurt quel que soit le
  terminal qui la dessine), seuls ses parents dans le même job comptent (tout CLI descend de l'app, qui a la
  sienne), et ce qu'a1pa a lancé lui-même (un CLI, un agent) est toujours fini. Un processus n'est fini que s'il est
  encore dans le job quand on l'ouvre (un numéro repris entre-temps n'est jamais touché). Un gardien qui ne démarre
  pas, une attente qui échoue, un processus qui ne s'ouvre pas, ou un gardien mort avec l'app (« Terminer
  l'arborescence ») laissent le job tout tuer comme avant. Limites dites telles quelles : un programme qui n'a pas
  encore ouvert sa fenêtre est fini comme le reste ; un programme gardé perd l'hôte de console caché du CLI (sans
  effet pour un programme à fenêtre, qui n'en a pas) ; le gardien est un second processus `a1pa.exe`. Ailleurs, un
  shell gardien, dans son propre groupe, qui tue les groupes qu'on lui a dits quand le pipe de l'app se ferme, et
  tout ce qui est sous leurs processus (lu dans la liste des processus avant de tuer). Claude Code lance le shell de chaque commande dans une session à lui,
  hors du groupe du CLI : à la fin de chaque appel qui n'est pas un arrêt, avant de fermer l'entrée du CLI, les
  groupes de ces sessions sont dits au gardien (`platform::adopt`), sinon un serveur de dev laissé par un appel fini
  échapperait au gardien. Un groupe qui n'existe plus est oublié au groupe suivant dit (un numéro repris entre-temps
  par un autre groupe reste dit : rare, les numéros tournent lentement). Limite dite telle quelle, hors de Windows :
  un programme lancé en arrière-plan (`&`) par le shell d'une commande déjà sorti avant la fin de l'appel n'est plus
  sous le CLI ni chef de son groupe ; ni l'arrêt ni le gardien ne le trouvent.
- **Un arrêt de l'utilisateur finit tout ce que l'appel a lancé** (`platform::stop`), comme une lecture finie (une
  lecture ne laisse rien derrière elle) : sous Windows, chaque CLI a aussi un job à lui, dans celui de l'app et sans
  limite (la fin de l'appel le ferme sans rien tuer), dont l'arrêt finit chaque processus, même si le CLI est déjà
  sorti (on lui a fermé son entrée), puis l'arbre des processus pour ce qui est né avant que le CLI y entre ; sauf,
  dans le job comme dans l'arbre, ce qui montre une fenêtre et ce qu'il a lancé, qui reste (la même règle qu'à la
  fin de l'app). L'arbre seul ne suffit
  pas : le `exec` de Git Bash lance le programme depuis un shell fourché qui sort aussitôt, et ce programme n'a plus
  de parent vivant. Ailleurs, le groupe du CLI et tout ce qui est sous lui dans la liste des processus (`/proc` sous
  Linux, `ps` sous macOS), lue avant de dire au CLI de s'arrêter (sorti, ce qu'il a lancé n'est plus sous lui). Une
  autre fin (un appel cassé, un CLI qui ne sort pas 10 s après sa réponse, une connexion finie, dont le navigateur
  ouvert reste) ne prend que le CLI et son arbre (son groupe ailleurs ; sous Windows, sans ce qui montre une
  fenêtre) : ce qui n'y est plus rattaché, un serveur de
  dev, reste et meurt avec l'app (`platform::kill`). Un job à soi reste tant que quelque chose y tourne ; celui d'un
  CLI dont le numéro est repris par un nouveau CLI est oublié, ce qu'il tenait restant dans le job de l'app.
- Le CLI gère son propre cache de prompt et sa fenêtre de contexte : nos marques ne s'y appliquent pas. Mais la
  disposition de nos appels (préfixe stable, vue qui ne grandit qu'à sa fin) maximise quand même son cache automatique.
- Les compactions faites via un compte consomment aussi l'usage de ce compte.

**À vérifier au moment de l'implémenter**, dans la documentation officielle de chaque CLI : les options exactes
(flags, formats de flux, MCP, dossiers de config), et ce que chaque fournisseur autorise pour un usage personnel
local de son abonnement. C'est ainsi qu'on reste dans les règles d'intégration d'Anthropic : le CLI officiel
tourne localement et garde la main sur la connexion.

Les diagnostics de latence de Claude Code sont au niveau `debug` (`claude latency`), dans l'anneau
de « Copier le diagnostic » et dans la console de développement. Chaque lancement a un numéro `call`.
Les jalons distinguent la vérification du compte, l'admission (place disponible et porte d'authentification),
la préparation et le lancement du processus, l'entrée mise en file vers son écriture, la première ligne
stdout, le premier texte de réponse, le résultat et la fin du nettoyage. `elapsed_ms` part du début local,
`phase_ms` du jalon précédent. Le premier texte exclut les pensées et les appels d'outils. Ces mesures
incluent le CLI : elles ne prétendent pas isoler le temps du serveur du fournisseur.
Un appel abandonné ou annulé laisse son dernier jalon et ses durées. Aucun prompt, réponse, pensée,
secret ni chemin n'y entre. Les résumés ont aussi leurs départs, fins et abandons (`compactor latency`),
avec un numéro `summary_call` distinct des numéros du CLI et le connecteur et modèle choisis.
Ces diagnostics sont aussi écrits dans `a1pa-latency.log` du dossier de données, par lots de
250 ms au plus ou de 64 Kio, sur un fil dédié. Le fichier tourne à 8 Mio, avec un seul ancien
`a1pa-latency.old.log` (16 Mio au plus en tout). Chaque ligne porte le PID ; `summary_call`
relie le résumé à son lancement Claude, et `claude_call` relie l'admission à ce lancement.
L'admission distingue les places de fond, les places du compte et l'authentification, avec
leur durée, les places occupées, les appels de l'utilisateur en cours (`work_running`, ils
n'occupent aucune place), la promotion de priorité et la sortie de file ; un appel ne
dit une étape que s'il y a attendu. Tant que des appels attendent, le compte donne une seule
ligne toutes les cinq secondes (combien attendent à chaque étape, places occupées, appels de
l'utilisateur en cours), quel que
soit leur nombre. Les résumés annoncent aussi leur promotion. Les identifiants de comptes sont des numéros locaux sans chemin.
Une saturation du tampon est comptée dans le fichier. Le flush rend les écritures visibles
rapidement ; les dernières 250 ms peuvent se perdre à la sortie, et aucune synchronisation
physique n'est promise après coupure machine. Aucun appel réseau supplémentaire.

Les tours en attente de mémoire y donnent aussi leur progression au départ, toutes les cinq secondes et
à la fin : nombre de messages encore sans résumé avant le tour, feuilles en cours et fusions occupant
les places de la conversation. Ces compteurs se lisent dans les files existantes, sans texte ni parcours
de l'arbre. Ils distinguent une longue file de résumés d'une feuille retenue par des fusions.

Un résumé déjà en file reçoit la priorité dès qu'un tour l'attend, sans annulation ni nouveau
lancement, sauf si son compte n'a plus de place et qu'un autre compacteur en a une : il y est alors
relancé (passation, `docs/MEMORY.md` §4.4). Cette promotion libère aussi l'attente du fil de cache Codex quand un fil éphémère peut
servir la même vue. Les résumés du compte disposent de douze places, dont dix au plus pour le fond ;
deux restent réservées aux résumés qu'un tour attend. Ce plafond est partagé par toutes ses conversations.
Le travail de l'utilisateur n'y entre pas : un tour, une question à part, un message de commit ou une
image ne prend aucune place et ne fait jamais la queue derrière les autres conversations du compte ; il
ne passe que par sa porte d'authentification (et, pour Codex, la lecture de l'état du compte et le verrou
d'écriture du fil de sa propre conversation).
Un résumé marque, le temps qu'il attend sa place, qu'il est en file (`alpaa_core::Admission`) : il
n'en occupe aucune parmi celles de sa conversation pour les feuilles qu'un tour attend
(`docs/MEMORY.md` §4.1). Un connecteur dit aussi s'il a de la place pour un appel attendu
(`Provider::room`) : un résumé qu'un tour attend part chez le premier compacteur qui en a une
(`docs/MEMORY.md` §4.4).

### 1.3 Serveurs de l'utilisateur (`ConnectorKind::Server`)

Un connecteur « serveur » atteint n'importe quel endpoint, réglé entièrement par l'utilisateur
(`crates/connectors/src/server`, réglages dans `[connector.server]` de la config, `crates/engine/src/servers`) :

- **Réglages** : nom, adresse de base jusqu'à la version (`{base}/chat/completions`, `{base}/models`), clé facultative
  (en clair, comme les autres ; vide, aucun en-tête d'authentification n'est envoyé : un serveur de la machine n'en
  prend pas), protocole (`chat`, `responses`, `messages`), en-têtes en plus (un en-tête de l'utilisateur remplace celui
  du protocole), silence toléré avant de redemander (`timeout`, 1 200 s par défaut, le plus long des connecteurs : un
  modèle qui pense sans rien écrire, ou un serveur qui charge son modèle), et ses modèles.
- **Modèles** : lus sur `GET {base}/models` à l'ajout (et sur demande, « Relire les modèles »), ou ajoutés par leur
  nom. Une relecture garde ce que l'utilisateur a réglé et n'apprend que ce qui manquait ; un modèle que la liste n'a
  plus reste (tapé à la main, ou utilisé par une conversation) jusqu'à ce qu'on le retire. Chaque fait est lu dans le
  champ qui le porte, jamais d'après le nom du serveur : fenêtre (`context_length`, `context_window`,
  `max_context_length`, `max_model_len`, `top_provider.context_length`), sortie max (`top_provider.max_completion_tokens`,
  `max_output_tokens`, `max_output_length`…), images (`architecture.input_modalities`, `input_modalities`,
  `capabilities.vision`), outils (`supported_parameters`, `capabilities.function_calling`), raisonnement et ses efforts
  (`reasoning.supported_efforts`, `effort.supported_levels`, `capabilities.reasoning_effort`), cache à marques (un prix
  d'écriture du cache, `pricing.input_cache_write`, que seul un cache à marques facture). Une liste dont les valeurs ne
  sont documentées nulle part (`supported_features`) ne dit que oui, jamais non.
- **Valeurs sûres** pour ce que personne n'a dit : outils actifs (le zoom de la mémoire en a besoin), ni images ni
  raisonnement, fenêtre de 32 768 tokens (un modèle plus petit se règle ; un modèle à qui on donne moins que sa
  fenêtre reçoit une vue plus grossière, jamais d'erreur, `MEMORY.md` §7), sortie max du serveur (champ omis ; en
  Messages, où le champ est obligatoire, 8 192, et une réponse plus longue continue dans l'appel suivant, §1.1), cache
  implicite gardé 5 minutes (la plus courte des durées des services ; une durée plus courte ne fait qu'attendre moins
  au vol unique).
- **Chat Completions** (`server/chat.rs`) : flux SSE, usage demandé en fin de flux (`stream_options.include_usage`,
  coupé par le préréglage d'un service qui refuse un champ inconnu, et plus envoyé dès qu'un serveur le refuse ; de
  même pour les outils d'un modèle que son serveur dit sans outils : la requête repart sans eux) ; le flux finit à `[DONE]`, ou quand le serveur
  ferme après une raison de fin. Pensées lues dans `reasoning_content`, `reasoning`, `reasoning_details` (morceaux
  joints par index), des morceaux `thinking` dans le contenu, ou un bloc `<think>` qui ouvre la réponse ; pendant
  l'appel, elles repartent dans le champ où elles sont venues (DeepSeek refuse un appel d'outils sans elles, Fireworks
  les exige, OpenRouter les veut pour les modèles d'Anthropic), avec ce que le serveur a accroché à un appel d'outil
  (la signature de pensée de Gemini) ; jamais journalisées. Usage : `prompt_tokens_details.cached_tokens`,
  `prompt_cache_hit_tokens`, `cached_tokens`, `num_cached_tokens`, `cache_write_tokens`. `finish_reason` `length` :
  la réponse continue (§1.1) ; `content_filter` : échec ; une erreur en plein flux est classée par son code (un statut
  HTTP) ou ses mots. Les blocs de l'appel partent bout à bout en un seul texte (ce que tout serveur prend, et un
  préfixe que le serveur a vu reste le même texte), sauf pour un cache à marques : des morceaux de texte, le prompt
  système et les blocs marqués portant `cache_control` (quatre marques au plus).
- **Responses et Messages** (`server/tune.rs`) : les connecteurs d'OpenAI et d'Anthropic, à l'adresse du serveur, sans
  ce que le modèle n'a pas (pensée et effort sans raisonnement, marques sans cache à marques, une vitesse qu'il ne
  déclare pas, outils pour un modèle sans outils, flux anticipé des entrées d'outils d'Anthropic) ; une vitesse
  déclarée à la main part dans le champ du protocole (§7).
- **Erreurs** : le même classement que les autres (§4, §5.2) ; ce que le serveur dit est transmis tel quel. Une liste
  de modèles qui échoue s'affiche sur la carte du serveur et sa ligne du sélecteur, dans ses propres mots.
- **Préréglages** (`servers/presets.rs`, données pures, chacun lu dans la doc officielle du service le 2026-11-08) :
  abliteration.ai (`https://api.abliteration.ai/v1`, avec ses quatre modèles documentés : fenêtres, sorties, images,
  efforts), OpenRouter (`https://openrouter.ai/api/v1`), Groq (`https://api.groq.com/openai/v1`), Together
  (`https://api.together.ai/v1`), Fireworks (`https://api.fireworks.ai/inference/v1`), DeepSeek
  (`https://api.deepseek.com`), Mistral (`https://api.mistral.ai/v1`, sans `stream_options`), xAI
  (`https://api.x.ai/v1`), Google Gemini (`https://generativelanguage.googleapis.com/v1beta/openai`, avec les modèles
  de Google, ci-dessous), Cerebras
  (`https://api.cerebras.ai/v1`, sans `stream_options`), et sur la machine Ollama (`http://localhost:11434/v1`, fenêtre
  de 4 096 tokens pour un modèle que rien ne décrit : la fenêtre d'exécution d'Ollama par défaut, qui coupe sans rien
  dire un prompt plus long), LM Studio (`http://localhost:1234/v1`), llama.cpp (`http://localhost:9931/v1`) et vLLM
  (`http://localhost:8000/v1`). Un préréglage remplit les réglages ; tout reste modifiable. « Personnalisé » part de
  zéro.
- **Les modèles de Google** (`connectors/src/google.rs`, écrits une seule fois, lus dans la doc de Google le
  2026-11-21 : `aistudio.google.com/docs/models` et la page de chaque modèle, `/docs/thinking`, `/docs/openai`,
  `/docs/pricing`, `/docs/caching`) : Gemini 4 Hydrogen, Carbon, Neon et Argon, 3.8 Flash, 3.6 Flash, 3.5
  Flash-Lite, 3.1 Flash-Lite, 3.1 Pro Preview, 3 Flash Preview et 2.5 Flash-Lite, chacun avec sa fenêtre
  (1 048 576 tokens), sa sortie (65 536), les images, le PDF, ses niveaux de réflexion tels que `reasoning_effort`
  les nomme (`xhigh` pour Neon et Hydrogen seulement, `minimal` hors Gemini 4 et 3.8 Flash, `none` pour 2.5
  Flash-Lite, dont c'est le défaut) et son niveau par défaut, et son prix (Standard, payant ; une lecture du cache
  implicite au prix de Google, aucune écriture facturée ; les changements datés de Google, Carbon et Argon au
  2026-12-01, 3.8 et 3.6 Flash au 2027-01-01, s'appliquent au jour de l'appel, en UTC). Le préréglage Google Gemini
  les donne à une clé Gemini : sa liste lue montre d'abord ces modèles, dans cet ordre, puis les autres dans l'ordre
  du serveur ; un id donné comme un chemin (`models/gemini-4-hydrogen`) est gardé sous son id nu, que le service
  prend aussi ; 2.5 Flash et 2.5 Pro, que Google dit dépréciés, sont laissés de côté. Une relecture range aussi ce que le
  serveur tenait déjà : un modèle gardé comme un chemin passe sous son id nu avec ce que l'utilisateur y avait réglé,
  sans doublon, et un modèle déprécié quitte le sélecteur (une conversation qui l'avait le garde). Ces faits valent
  tout de suite, sans relire la liste : ce que les réglages d'un modèle laissent vide, la doc du préréglage le dit, là
  où le modèle est offert (ordre, paliers, efforts et effort par défaut) et là où il est appelé (fenêtre, images,
  raisonnement, prix), et un choix fait sous le chemin tourne sous l'id que les réglages gardent. Une nouvelle conversation
  prend Hydrogen, le compacteur 3.5 Flash-Lite, le palier intermédiaire 3.8 Flash (`docs/DECISIONS.md`,
  2026-11-21). Le cache est implicite (rien à marquer) ; ce qu'il a lu se lit dans l'usage comme pour tout serveur,
  la page de compatibilité de Google ne nommant pas son champ. Un PDF n'y part pas entier : la page de
  compatibilité ne dit pas comment l'envoyer. Un compte Google (CLI Antigravity, dont les noms de modèle portent
  l'effort, `gemini-4-neon-xhigh`) retrouvera ces faits par l'id de base (`google::gemini_model`).
- **Ajout en un geste** : la ligne du service dans Réglages > Connecteurs (sa clé, puis l'adresse et le protocole sous
  « Plus de réglages », §1.6 ; « Autre serveur » pour un serveur de zéro), la
  palette (« Ajouter un serveur : … »), le terminal (palette, « Ajouter un serveur », protocole aux flèches). Les
  modèles apparaissent dans le sélecteur sous le nom du serveur, avec leur nom tel quel, l'usage du jour en tokens (en
  coût quand un prix est connu) ; le sélecteur a un filtre et montre 100 modèles à la fois (un agrégateur en a des
  centaines). Le premier serveur ajouté donne le modèle des nouvelles conversations une fois ses modèles lus (le
  premier qui prend les outils). Le prix d'un modèle, s'il en a un, se donne dans `[prices."modèle"]` (ceux de
  Google sont déjà connus).
- **Appels en même temps** : autant que la mémoire pour un service en ligne, un seul pour un serveur de la machine
  (qui traite une requête à la fois par défaut : d'autres ne feraient qu'attendre et chasser son préfixe en cache).
- **Modèles locaux** : tant qu'aucun connecteur n'existe, et tant que les réglages sont affichés (§1.6), a1pa demande
  `/models` aux serveurs de la machine (800 ms au plus chacun) et propose d'ajouter ceux qui répondent, jamais sans
  geste de l'utilisateur.
- **Vers les autres interfaces** : la clé et les en-têtes ne partent pas vers un client de l'hôte (un en-tête peut
  porter un secret) ; ceux qu'un client envoie s'ajoutent à ceux de l'hôte, nom par nom. Commande `refresh_models`
  (la recherche des serveurs de la machine reste propre à la fenêtre).

### 1.4 Agents de l'utilisateur, par l'Agent Client Protocol (`ConnectorKind::Agent`)

Un connecteur « agent » pilote un agent de code installé par l'utilisateur (Gemini CLI, GitHub Copilot, Cursor, Kiro,
Qwen Code, Kimi Code, Auggie, Mistral Vibe, Goose, Junie, Grok Build, OpenCode, Antigravity, Muse Code, fx, ou tout autre
qui parle le protocole ; Pi, par son propre protocole), par l'Agent Client
Protocol : JSON-RPC 2.0 sur l'entrée et la sortie standard de l'agent, une ligne par message, version 1 du protocole
(lue sur agentclientprotocol.com et dans son schéma le 2026-11-08 ; la version 2 est un brouillon). Code :
`crates/connectors/src/acp`, réglages dans `[connector.agent]`, `crates/engine/src/agents`.

- **Réglages** : nom, programme (un nom trouvé sur le PATH, y compris le script qu'npm installe sous Windows, ou un
  chemin), arguments, variables d'environnement en plus, et ce que l'agent a dit de lui à la lecture (ses modèles, s'il
  prend les images). Un préréglage remplit le programme et ses arguments, comme la doc de chaque agent les donne (lue le
  2026-11-08) : `gemini --acp`, `copilot --acp`, `agent acp` (Cursor), `kiro-cli acp`, `qwen --acp`, `kimi acp`,
  `auggie --acp`, `vibe-acp`, `goose acp`, `junie --acp true` ; puis, lus le 2026-11-09 : `grok agent stdio` (Grok
  Build, docs.x.ai), `opencode acp` (OpenCode, docs.opencode.ai ; son serveur HTTP, local ou distant, par le préréglage
  « OpenCode HTTP », plus bas), `agy acp` (Antigravity, antigravity.google), `muse acp` (Muse Code, expérimental chez Meta), et `fx acp`
  (macOS et Linux seulement, d'après sa page d'installation : sous Windows, le préréglage n'est pas proposé). Kiro tourne
  sur son moteur V3, celui que `kiro-cli acp` lance par défaut ; a1pa ne le force pas, pour garder le repli de Kiro sur
  sa version précédente là où V3 ne tourne pas. Tout reste modifiable ; un agent sans préréglage s'ajoute par sa ligne
  de commande.
- **Connexion** : c'est l'agent qui la tient, à sa façon ; a1pa ne lit ni ne copie rien. Une session refusée en
  « Authentication required » (code `-32000`), à un tour comme à une lecture, est une erreur d'authentification : le
  connecteur passe à « déconnecté », et « Se reconnecter » ouvre la connexion de l'agent dans un terminal à lui (celle
  que sa doc donne, tant que l'agent lance le programme du préréglage : `agent login`, `kiro-cli login`,
  `auggie auth login`, `vibe --setup`, `grok login`, `opencode auth login`, `agy acp --login`, `fx login` ; sinon sa
  commande seule, qui demande comment se connecter au premier
  lancement), avec ses variables d'environnement, dans le dossier de l'utilisateur. Sous Windows, une console à elle ;
  sous macOS, une fenêtre de Terminal ; ailleurs, le terminal de l'utilisateur (`TERMINAL`), sinon celui du système ou
  un terminal courant. Quand la console se ferme (Windows), ou dès qu'une lecture de l'agent ne demande plus de
  connexion (toutes les 5 s pendant 15 min au plus, là où le terminal rend la main tout de suite), l'agent est relu,
  et ce qui attendait repart. Un programme introuvable ou un terminal qui ne s'ouvre pas se dit sur la carte.
- **Ce qui ne va pas, dans la langue de l'interface** : un programme introuvable (« pas installé sur cet ordinateur,
  ou sa commande ne mène à aucun programme »), un agent d'une autre version du protocole (`protocolVersion` lu dans la
  réponse à `initialize`, avant d'ouvrir une session), un agent qui s'arrête sans rien dire, une connexion demandée, un
  terminal introuvable pour la connexion sont dits par a1pa, en français ou en anglais ; seules les paroles de l'agent
  passent telles quelles (sa dernière ligne d'erreur quand il se tait jusqu'à l'échéance). Une lecture réussie relance
  ce qui attendait (un agent installé entre-temps, une connexion faite). Un tour dont le programme manque
  finit sur un échec « pas installé » (`Stop::Missing`), avec le nom du programme et le choix d'un autre modèle quand
  il y en a un (sinon les réglages) ; la bascule automatique passe à un autre connecteur quand elle en a un.
- **Modifier un agent** : sa commande (arguments compris, une ligne comme dans un terminal), ses variables
  d'environnement (une ligne chacune : nom, valeur, masquée ou non à l'écran) et ses modèles ajoutés ou renommés se
  changent depuis sa carte (§1.5) ; l'agent est relu quand sa commande ou ses variables changent. Une clé (`CURSOR_API_KEY`,
  `KIRO_API_KEY`, `GEMINI_API_KEY`) se pose ainsi.
- **Lecture** (à l'ajout, et sur « Relire l'agent », jamais au démarrage : elle lance l'agent) : `initialize`, puis
  `session/new` dans un dossier vide et fixe, sans serveur MCP ; aucun prompt, donc aucun appel de modèle. Les modèles
  viennent de l'option de catégorie `model` de la session (`configOptions`, groupes compris), sinon de l'ancienne liste
  `models` que certains agents envoient encore, avec le nom que l'agent donne à chacun (montré dans le sélecteur). Un
  agent qui n'en propose aucun tourne sur son propre modèle (modèle `default`). Le premier connecteur ajouté donne le
  modèle des nouvelles conversations : celui que l'agent prend par défaut. Les niveaux de raisonnement d'un modèle
  viennent de l'option de catégorie `thought_level` : celle de la session pour le modèle en cours, et pour chacun des
  autres, celle que renvoie son choix par `session/set_config_option` (un agent peut ne les offrir que pour certains
  modèles) ; l'ancien `session/set_model` n'en dit rien. La lecture des niveaux a 15 s pour tous les modèles (au-delà,
  les autres restent sans niveau, la liste des modèles est lue quand même), et l'agent est remis ensuite sur son modèle
  de départ, pour un agent qui garde le dernier choisi. Ils vont dans les réglages du modèle (`efforts`) et le
  sélecteur les propose comme ceux des autres connecteurs.
- **Un appel** : un processus par appel, dans le premier dossier de la conversation (un chat : un dossier vide et
  fixe, `a1pa-acp-chat`), gardé comme ceux des autres CLI (meurt avec l'app, survit à la fin d'un appel). Le client
  n'offre ni fichiers ni terminal (`clientCapabilities`) : l'agent travaille avec ses propres outils. Notre serveur MCP
  local (`zoom`, `date`) lui est donné en HTTP quand il le prend (`mcpCapabilities.http`) ; sinon l'appel part sans
  lui, comme un modèle sans outils (`MEMORY.md` §7.1). Les autres dossiers vont dans `additionalDirectories` quand
  l'agent les prend, avec en dernier le dossier où a1pa garde les fichiers joints aux messages, qu'un message nomme
  par leur chemin (`Work::kept`). Le modèle choisi est posé par `session/set_config_option` (ou l'ancien `session/set_model`)
  seulement s'il diffère de celui de la session ; un modèle que l'agent n'a plus laisse répondre le sien. Le niveau de
  raisonnement choisi est posé ensuite de la même façon, quand les options du modèle l'offrent ; sinon le modèle garde
  le sien.
- **Le profil de l'agent** : sa propre façon de travailler, quand il en offre plusieurs (les agents de Kiro, Default,
  Spec, Plan et ceux de `~/.kiro/agents` ; les modes d'un autre agent) : l'option de session de catégorie `mode`
  (`configOptions`, groupes compris), sinon l'ancien `modes`. Lus à la lecture de l'agent avec leur nom et ce que
  l'agent dit de chacun, et le profil où une session neuve démarre (`[connector.agent]`, `profiles` et `profile`). Une
  conversation garde celui qu'elle choisit avec le connecteur où elle l'a choisi (`Meta::profile`,
  `[connecteur, profil]`, rien d'écrit sans choix ni pour le profil par défaut de l'agent) : il ne vaut que là. Un
  appel le pose juste après l'ouverture de la session (`session/set_config_option`, ou l'ancien `session/set_mode`),
  avant le modèle, puisqu'un profil de Kiro amène son modèle ; un profil que la session ne liste pas n'est jamais
  demandé. Il s'appelle « profil » dans a1pa, pour ne pas le confondre avec le mode d'a1pa (§6.2), qui répond à ce
  que l'agent demande ; un profil qui ne demande rien (un mode « yolo ») est le choix de l'utilisateur, comme un
  réglage chez l'agent. Il se choisit à côté du modèle dans le panneau du modèle (fenêtre, téléphone ; seulement à
  partir de deux profils) et dans la palette (fenêtre, terminal), et ne change rien d'autre : ni ligne dans la
  conversation, ni nouvel essai. Chaque appel nomme le profil en vigueur, le choisi ou celui où l'agent dit qu'une
  session démarre, si bien qu'une session reprise (Smart-Compact coupé) revient au profil montré ; il n'est demandé
  que si la session en tourne un autre. Le modèle de la conversation est posé après lui et l'emporte : le modèle
  qu'un profil amène ne tourne que pour le modèle `default`. Un profil que l'agent refuse laisse tourner le sien ;
  après l'ancien `session/set_mode`, qui ne dit rien du modèle, le modèle de la conversation est reposé. Une branche
  garde le profil de sa conversation. Un agent ajouté avant cette version montre ses profils après « Relire
  l'agent ». Une question à côté tourne dans le profil par défaut de l'agent (elle n'a pas d'outils).
- **Le registre ACP** : la liste officielle des agents du protocole
  (`https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json`, `agents::registry`), lue sur un geste
  seulement (« Agents du registre ACP », sous « Autre agent » dans les réglages, et dans la palette du terminal, qui
  ouvre un dialogue filtrable ; une requête, jamais au démarrage),
  sans les agents qu'un préréglage couvre déjà. Chacun s'ajoute d'un clic : un paquet part par son outil (`npx -y
  <paquet> <arguments>`, `uvx <paquet> <arguments>`), avec les variables que le registre donne ; un programme pour
  cette plateforme est téléchargé dans le dossier de données de la machine (jamais itinérant, comme le Git d'a1pa),
  sous `agents/<id>-<version>`, vérifié par le SHA-256 du registre (sinon rien n'est gardé), dépaqueté (zip ou tar.gz,
  une entrée qui sortirait du dossier est ignorée, une archive sans le programme nommé n'est pas gardée) puis mis en
  place d'un bloc ; pendant ce temps, sa carte dit « Téléchargement de l'agent… » et la part reçue quand le serveur
  donne la taille (`Listing::Fetching`), et sa ligne a le bouton « Installation… » au travail ; un téléchargement qui
  n'aboutit pas se dit dans les mots du réseau ou de l'archive (`Listing::Unfetched`), avec « Installer » pour
  réessayer : le connecteur garde l'entrée du registre d'où il vient (`[connector.agent]`, `registry`, un paquet
  compris), et le registre est relu sur ce geste. Un paquet n'est choisi que si son outil (`npx`, `uvx`) est sur la
  machine, sinon le programme de cette plateforme. L'archive est reconnue à ses premiers octets (gzip, zip, sinon le
  programme lui-même) ; sous Unix, les modes et les liens symboliques qui restent dans son dossier sont gardés. Un
  téléchargement à la fois par dossier ; retirer le connecteur l'arrête ; pendant le dépaquetage, la carte dit
  « Préparation de l'agent… ». Au démarrage, a1pa retire ce qu'il a téléchargé et qu'aucun connecteur ne lance plus
  (une ancienne version, un connecteur retiré, un téléchargement coupé), et un connecteur dont le programme a disparu
  dit « pas installé », avec « Installer » (une vérification de fichier, rien n'est lancé). Les mots qu'a1pa ajoute
  (archive différente de celle du registre, programme absent de l'archive, agent absent du registre, registre
  illisible) sont dans la langue de l'interface ; ceux du réseau ou du disque passent tels quels. Une machine de
  scénario ne télécharge rien (`A1PA_REGISTRY` lui donne une liste ; « Installer » y dit, après une minute, qu'un
  scénario ne télécharge rien).
- **Antigravity géré par a1pa** : son préréglage lance `agy acp`, l'installation de l'utilisateur, qui passe d'abord :
  a1pa ne télécharge rien tant qu'elle est là. Quand `agy` n'est pas sur la machine, la ligne d'Antigravity offre
  « Installer » : a1pa relit le registre
  (sur ce geste), y prend l'entrée que le préréglage nomme (`antigravity-acp`, le serveur ACP qu'en publient ses
  auteurs, `Preset::registry`), télécharge son programme par la même voie qu'un agent du registre, puis le connecteur
  le lance avec les arguments et les variables du registre (celles de l'utilisateur restent) et il est relu. Rien
  n'est téléchargé avant ce geste : comme tout préréglage, Antigravity n'est actif qu'une fois ajouté. Ses quatre
  façons de se connecter : un compte Google, ou Gemini Enterprise, par « Se reconnecter » ; une clé Gemini par
  `GEMINI_API_KEY` dans ses variables ; Agent Platform (Vertex AI) par les identifiants par défaut de Google Cloud avec
  `GOOGLE_CLOUD_PROJECT` et `GOOGLE_CLOUD_LOCATION` dans ses variables (doc d'Antigravity, « ACP », lue le
  2026-11-09).
  L'entrée `antigravity-acp` du registre télécharge le serveur ACP de l'extension d'IDE d'Antigravity
  (`agy_acp_server`, 1.5.2 le 2026-11-21), pas le CLI `agy` : le Compte Google (§1.7) installe le CLI par
  l'installateur de Google. Le préréglage reste dans les agents : il sert les autres façons de se connecter (clé
  Gemini, Gemini Enterprise, Agent Platform), que le Compte Google n'offre pas. Comme tout agent qui l'annonce
  (`agentCapabilities._meta.antigravity.systemPrompt.append`), il reçoit notre prompt dans le champ d'Antigravity
  à l'ouverture de la session (après le prompt d'agy, qu'un agent du préréglage garde), plus en tête du prompt.
  Son serveur dit la limite de son forfait comme la réponse entière d'un tour qu'il finit bien (son module
  `quota_errors`, serveur 1.5.2, lu le 2026-11-25) : « Usage Limit Reached » sur sa ligne, puis « You have reached
  your current quota for this period. Your limit will reset in 5 days, 6 hours. » (ou « … reset on <heure> UTC. »).
  Chez tout agent qui annonce l'extension d'Antigravity (`agentCapabilities._meta.antigravity`, un objet), cette
  réponse, et seulement elle en entier (512 octets au plus, le titre puis cette phrase), fait échouer l'appel en
  limite d'un forfait (`Stop::Limit`, dans ses mots sans le titre), avec sa remise à zéro (une fenêtre `limit` pleine,
  §4) ; elle n'est ni montrée ni journalisée comme la réponse du modèle (§1.7, « Erreurs »). Le préréglage ne dit pas
  ses fenêtres hors de cette limite. Sa connexion est le jeton de son serveur, à part de celle d'agy
  (`~/.gemini/antigravity-acp/acp_token.json`) : tant qu'il est valide, « Se reconnecter » (`authenticate`) le reprend
  sans ouvrir le navigateur ; changer de compte demande que le serveur se déconnecte d'abord (sa méthode ACP
  `logout`, ou sa commande `/logout`).
- **Connexion d'un agent du registre** (un programme qu'a1pa a téléchargé, un paquet qu'il lance) : il n'a pas de
  commande de connexion à lui ; « Se reconnecter » passe par le protocole : `initialize`, puis `authenticate` avec la
  première façon que l'agent offre (`authMethods`, l'agent mettant d'abord son usage courant : le compte Google pour
  Antigravity), pendant que l'agent ouvre le navigateur lui-même ; la première adresse `https://` qu'il écrit hors du
  protocole (sur sa sortie ou sa sortie d'erreur) est ouverte une fois dans le navigateur de l'utilisateur. Il a
  15 min ; sa réponse, ou sa fin, fait relire l'agent ; un second clic arrête la connexion en cours et en lance une
  neuve (un onglet fermé, une connexion restée en route).
- **Pi, par son propre protocole** : Pi ne parle pas l'Agent Client Protocol ; son préréglage (`pi`, connexion par
  `/login` dans `pi`) en fait un agent comme les autres (mêmes réglages, mêmes modèles, mêmes modes), qu'a1pa pilote
  par son mode RPC (`pi --mode rpc` : un objet JSON par ligne, `[connector.agent] protocol = "pi"`, doc de Pi,
  `docs/rpc.md`, lue le 2026-11-09 ; `crates/connectors/src/pi`). Lecture : `get_available_models` (seuls les modèles
  dont le fournisseur a ses identifiants : aucun veut dire une connexion à faire), le modèle de départ par `get_state`,
  hors ligne et sans fichier de session ; un modèle s'appelle `fournisseur/id` ; ses niveaux de raisonnement sont ceux
  de Pi (`off` à `high`, `xhigh` et `max` là où le modèle les nomme, aucun pour un modèle qui ne raisonne pas). Un
  appel : un processus, avec une petite extension d'a1pa (`--extension`, en TypeScript, que Pi exécute, écrite dans un
  dossier d'a1pa du dossier temporaire du système, un par utilisateur de la machine) qui donne notre system prompt (lu
  dans un petit fichier propre à l'appel, à la place de celui de Pi avec Smart-Compact actif, après lui sinon ; ses
  variables sortent de l'environnement de Pi dès sa lecture, les commandes qu'il lance ne les voient pas), demande à a1pa avant un outil qui n'est pas une lecture hors de l'accès complet
  (Pi ne demande rien de lui-même ; le mode répond comme pour un agent ACP, sinon l'utilisateur), et offre les outils
  de notre mémoire depuis le serveur MCP local. Puis le modèle (`set_model`), le niveau (`set_thinking_level`, après le
  modèle, qui remet le sien), et le prompt ; un message transmis en cours d'appel oriente le tour (`steer`), envoyé seulement après le prompt du tour ;
  un message que Pi refuse (pendant une compaction) revient à a1pa, qui l'envoie ensuite, et ne fait pas échouer le
  tour ; un message que Pi a pris (son `message_end` d'utilisateur) n'est plus rendu par un Stop. Une confirmation
  d'une extension de l'utilisateur passe d'office en accès complet, ailleurs elle est posée à l'utilisateur en carte,
  avec ses mots. Un nouvel essai de Pi (`auto_retry_start`) retire ce que l'essai manqué avait écrit. Le tour finit
  quand Pi s'est posé sans plus rien à faire (`agent_settled`, ou la fin d'une compaction, puis `get_state`), un message
  transmis après la question attendant le suivant. Smart-Compact actif, une
  session sans fichier (`--no-session`) ; coupé, le fichier de session de la conversation, repris par
  `switch_session` (un fichier disparu, ou que Pi n'a jamais écrit, laisse place à une nouvelle session, avec la
  sélection de l'historique, sans lancer Pi). Une
  erreur du modèle est classée par le statut qui ouvre les mots de Pi (`401: …`), sinon par ses mots. Stop : `clear_queue`, `abort`,
  puis l'arbre du processus est tué ; à la fin d'un appel réussi, Pi sort de lui-même, son entrée fermée, et ce qu'il a
  lancé pour l'utilisateur (un serveur de dev) lui survit, comme pour les autres agents (à vérifier sur un vrai Pi :
  qu'il sort bien à la fermeture de son entrée).
- **OpenCode par son serveur** : en plus de son préréglage ACP (`opencode acp`, sur cette machine), le préréglage
  « OpenCode HTTP » parle au serveur d'OpenCode (`opencode serve`, ici ou sur une autre machine ; doc d'OpenCode,
  « Server », lue le 2026-11-09 ; `crates/connectors/src/opencode`, `protocol = "opencode"`) : sa commande est
  l'adresse du serveur (`http://127.0.0.1:4096` par défaut), son mot de passe la variable `OPENCODE_SERVER_PASSWORD`
  (masquée ; HTTP Basic, l'utilisateur `opencode` ou `OPENCODE_SERVER_USERNAME`) ; ses fournisseurs se connectent là
  où il tourne (`opencode auth login`). Lecture : `/global/health`, les modèles des fournisseurs connectés
  (`/provider`, `fournisseur/modèle`, ses variantes comme niveaux de raisonnement), ses agents principaux (`/agent`,
  `build` et `plan`) comme profils. Un appel : le flux d'événements écouté d'abord (`/event`, filtré par session), une
  session (une neuve par appel avec Smart-Compact actif, titrée « a1pa » pour qu'OpenCode n'appelle pas un modèle pour la
  nommer, retirée du serveur à la fin de l'appel ; ses permissions posées par le mode : tout demande sauf les lectures,
  ou tout passe en accès complet ; coupé, celle de la conversation, reprise et dite au moteur, dont les permissions
  demandent tout sauf les lectures, puisqu'elle survit à un changement de mode ; dans les deux cas, le dossier où a1pa
  garde les fichiers joints et les autres dossiers de la conversation ne sont pas des dossiers extérieurs
  (`external_directory`), et l'outil `question`, auquel seule une personne devant OpenCode répond, est coupé), puis `prompt_async` avec le
  modèle, sa variante, l'agent choisi et notre system prompt (`system`, après celui d'OpenCode). Les permissions qu'il
  demande sont répondues par le mode, sinon par l'utilisateur (`once`, ou `reject` avec un mot pour le modèle, qui
  continue après lui ; ceux d'un sous-agent aussi) ; la réponse arrive par morceaux
  (`message.part.delta`), l'usage par étape (`step-finish`), la fin quand la session redevient libre et tient chaque message transmis ; un nouvel essai d'OpenCode retire
  ce que l'essai manqué avait écrit, une commande qui sort sur un autre code que 0 est un échec. Seuls les événements de
  la session (et de ses sous-agents) comptent pour son silence ; chaque requête a 60 s, et un Stop est entendu tout de
  suite, pendant la préparation comme pendant le tour. Une adresse sans `http://` le prend ; aucune réponse à
  l'adresse se dit dans la langue de l'interface. Le dossier de la
  conversation est donné au serveur (`directory`) : un serveur sur une autre machine y travaille sous le même chemin.
  Les outils de la mémoire ne lui sont pas donnés (ses serveurs MCP valent pour toute son instance, partagée par les
  conversations), comme à un agent sans MCP par HTTP. Stop, ou un appel qui finit autrement que répondu : `abort` de la
  session et de ses sous-agents.
- **Le system prompt** : le protocole permet au client de le donner à l'ouverture de la session (`systemPrompt`,
  stable depuis le 2026-11-06, `sessionCapabilities.systemPrompt`). Avec Smart-Compact actif, notre prompt (`MEMORY.md`
  §10, mot pour mot) remplace celui de l'agent quand il le permet (`override`), sinon vient après le sien (`append`) ;
  un agent qui ne prend aucun prompt du client le reçoit en tête du prompt du tour, avant la vue, le même texte à chaque
  appel. Avec Smart-Compact coupé, seules les instructions de l'utilisateur, après le prompt de l'agent. Dans les deux
  derniers cas, le prompt de l'agent précède le nôtre : c'est une adaptation (décision à valider par l'utilisateur sur
  les mesures du §12, faites avec un vrai agent ; aucun n'est installé sur la machine de dev).
- **Smart-Compact coupé** : la session de la conversation continue, par `session/resume` (sans rejouer l'historique)
  quand l'agent le permet, sinon par `session/load`, dont l'historique rejoué est ignoré (il est déjà au journal). Un
  agent qui ne garde aucune session en reçoit une nouvelle à chaque tour, avec la sélection de l'historique (`MEMORY.md`
  §9 bis).
- **Le flux** : `agent_message_chunk` (la réponse), `agent_thought_chunk` (pensées, montrées, jamais journalisées),
  `tool_call` et `tool_call_update`, fondus au fil des mises à jour (journalisés comme au §6.6 : l'appel quand son
  entrée est là, c'est-à-dire quand il tourne, quand l'agent demande la permission ou quand il finit, sous le mot du protocole
  pour ce qu'il fait, `execute`, `read`, `edit`, `search`, `fetch`…, avec le titre de l'agent, le nom de son outil s'il
  le donne, son entrée et les fichiers qu'il touche ; le résultat quand il finit, `error:` en tête s'il échoue). Le
  résumé des étapes d'un tour lit ces mots comme ceux des autres agents. L'usage en tokens est lu quand l'agent le
  donne (champ `usage` de la réponse, encore instable dans le protocole) ; `usage_update` ne dit que le contexte occupé,
  sans partage entre cache et entrée : il n'est pas compté. Le brouillon officiel de l'usage de fin de tour reste
  ambigu sur l'inclusion du cache dans l'entrée, des pensées dans la sortie et sur la période mesurée (un tour ou
  toute la session). a1pa ne compte le champ `usage` que si `totalTokens`, `inputTokens` et `outputTokens` permettent
  une seule décomposition cohérente entre entrée neuve, cache et sortie, et seulement pour le premier prompt d'une
  session neuve, où le cumul de session et celui du tour coïncident. Sans total, avec plusieurs décompositions ou
  des nombres contradictoires, dans une session reprise ou à partir de son deuxième prompt, l'usage reste non mesuré.
  Aucun delta cumulatif n'est inventé. Sources relues le
  2026-11-16 : [brouillon de l'usage de fin de tour](https://github.com/agentclientprotocol/agent-client-protocol/blob/main/docs/rfds/end-turn-token-usage.mdx),
  [discussion ouverte sur ses ambiguïtés](https://github.com/agentclientprotocol/agent-client-protocol/issues/1860).
- **Les demandes** (`session/request_permission`) : le mode de la conversation répond selon ce que l'outil fait
  (`kind`), jamais selon le nom de l'agent. Une lecture (`read`, `search`, `think`) passe toujours ; en accès complet
  tout passe ; en Modifications acceptées, les modifications (`edit`, `delete`, `move`) passent et le reste est
  demandé ; en Supervisé, tout le reste est demandé ; en Plan, comme dans un chat, ce qui n'est pas une lecture est
  refusé sans rien demander. Limite : seul ce que l'agent demande passe par le mode ; un agent que ses propres
  réglages laissent modifier sans demander le fait aussi en Plan, et sa demande de quitter son plan
  (`switch_mode`) est refusée comme le reste (à reprendre avec l'essai réel du mode Plan). Auto n'est pas proposé (aucune revue de l'agent ne décide pour
  l'utilisateur) : une conversation en Auto (le mode par défaut des réglages, ou un autre connecteur avant) tourne en
  Modifications acceptées, le mode le plus proche qui demande plus, jamais moins ; elle y passe et le dit en une ligne
  calme, et le modèle lit ce même mode après la vue. La carte d'une demande montre la commande, sinon chaque fichier
  et ses lignes retirées (`-`) et ajoutées (`+`) sans les lignes communes du début et de la fin, sinon les fichiers
  touchés ; le mot du protocole pour l'outil (`execute`, `edit`…) en petit, et le titre de l'agent en dessous quand il
  dit autre chose que l'action. Dans un chat, ce qui n'est pas une lecture est refusé sans rien demander (`error: declined` au
  journal), comme un chat des autres agents tourne en lecture seule. La réponse prend l'option « une fois » dès que l'agent
  l'offre (« toujours » pourrait s'écrire dans ses réglages, et ne sert que s'il n'offre rien d'autre) ; « Autoriser pour ce tour » couvre le même type d'outil
  jusqu'à la fin de l'appel. Un mode que l'agent applique de lui-même avant de demander (un réglage de l'utilisateur
  chez lui) n'est pas vu par a1pa.
- **Message transmis en cours d'appel** (« Envoyer maintenant ») : le protocole ne permet pas d'en glisser un dans un
  tour. Dès que le tour est entre deux étapes (aucun appel d'outil annoncé et pas fini, aucune demande en attente de
  l'utilisateur), le prompt est annulé (`session/cancel`, `acp/call/now.rs`). Sa fin se lit comme celle de tout
  prompt : la réponse vérifiée (une limite ou une panne d'Antigravity reste un échec), journalisée, puis le message,
  resté annulable dans la file jusque-là, est admis au moment de partir dans un prompt suivant de la même session, la
  réponse partielle gardée. Cette fin peut être `cancelled`, comme le protocole le veut, une fin normale arrivée
  avant l'annulation, ou une erreur qui dit l'annulation ; une autre erreur (connexion, limite, crédit) fait échouer
  l'appel dans sa classe, les messages du prompt gardés. Un message repris avant le moment d'annuler n'annule rien,
  et une réponse qui peut encore être la limite ou une panne d'Antigravity n'est jamais coupée : l'annulation
  attend qu'elle ne le puisse plus. Un message arrivé pendant qu'une demande attend la réponse de l'utilisateur
  attend qu'elle soit répondue (un message qui y répond annule déjà le prompt, §6.3). agy annonce dans ses notes de version qu'un second `session/prompt` oriente le tour en cours, sans le dire
  dans ses capacités : ce chemin n'est pas pris, ses réponses n'ayant pas été vues en vrai. Un message jamais pris
  revient au moteur (`End::left`).
- **Stop** : chaque demande en attente reçoit `cancelled`, `session/cancel` est envoyé (écrit en 200 ms au plus),
  puis l'arbre de processus est tué. Si la fermeture est annoncée, `session/close` est aussi envoyé dans ce même
  délai, sans attendre sa réponse.
- **Fermer une session active** : avant de fermer l'entrée du processus ou de terminer une lecture de l'agent,
  a1pa demande `session/close` seulement si `agentCapabilities.sessionCapabilities.close` est un objet. Il attend
  sa réponse au plus une seconde, interrompue par Stop, puis ferme l'entrée. La réponse vide et `-32002` valent
  réussite ; une fermeture refusée ou silencieuse ne change pas la réponse du tour. Cette fermeture libère la session
  active, sans supprimer son historique persistant. Le protocole v1 ne définit pas `session/delete` ; aucune
  suppression n'est demandée. Source relue le 2026-11-16 :
  [fermeture des sessions en ACP v1](https://github.com/agentclientprotocol/agent-client-protocol/blob/main/docs/protocol/v1/session-setup.mdx#closing-active-sessions).
- **Une compaction** passe par l'agent comme un tour sans outils de notre part ; ses propres outils restent là (le
  protocole ne permet pas de les couper), et toute demande est refusée. Un agent ne déclare aucun palier : sans
  compacteur réglé, le modèle léger de chaque autre connecteur passe d'abord, l'agent de la conversation en dernier
  recours (`MEMORY.md` §4.4).
- **Vers les autres interfaces** : les valeurs des variables d'environnement d'un agent ne partent vers aucun client
  de l'hôte (une clé peut en être une), seulement leurs noms ; celles qu'un client envoie avec une valeur s'ajoutent à
  celles de l'hôte, nom par nom, et une qu'il renvoie sans valeur garde celle de l'hôte.
- **Ajout en un geste** : la ligne de l'agent dans Réglages > Connecteurs (§1.6 ; « Autre agent » pour une ligne de
  commande), la palette
  (« Ajouter un agent : … », dans la fenêtre comme dans le terminal).

### 1.5 Réglages propres à un connecteur

Comme plusieurs comptes d'un même fournisseur (§1.2), chaque connecteur garde ses propres réglages : une configuration
égale un compte. Ils se changent depuis le crayon de sa carte, sous elle, dans les réglages, et dans le terminal depuis la
palette (« Réglages du connecteur : … », une ligne par réglage, Entrée enregistre) ; aucun n'est nécessaire. Les deux
passent par le même chemin du moteur (`alpaa_engine::instance`, commande `edit_instance` de l'hôte). Le terminal, client
de l'hôte, reçoit le nom des variables sans leur valeur : un nom laissé seul garde la valeur que l'hôte a, un nom retiré
retire la variable, `NOM=valeur` la pose.

- **Un compte** (`[connector.cli]`) : son programme (vide : celui que l'app trouve sur le PATH ou là où le CLI
  s'installe ; un nom est cherché sur le PATH, un chemin pris tel quel, et un programme réglé qu'on ne trouve pas rend le
  compte « pas installé » sans en prendre un autre), son dossier (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, ou le dossier
  `--gemini-dir` / `--gemini_dir` d'un Compte Google : sa connexion et sa configuration ; vide, celui qu'a1pa lui donne),
  des arguments en plus, mis après ceux d'a1pa à chaque appel (`claude` d'un tour, `codex app-server`, `agy acp`), et ses
  variables d'environnement, posées en dernier dans chaque lancement du CLI (état, connexion, lecture des fenêtres, appel) :
  elles l'emportent sur celles de l'app et sur celles d'a1pa (y compris `AGY_CLI_FORCE_FILE_TOKEN_STORAGE`), choix
  de l'utilisateur (une clé, un proxy, un certificat). Une clé ou un autre point d'accès qu'il y pose lui-même (un nom
  que a1pa retire de l'environnement de l'app, `ANTHROPIC_…`, `OPENAI_API_KEY`…) est son choix de facturation : le
  compte connecté par elle tourne, au lieu d'être tenu pour déconnecté. Le dossier nommé dans les variables
  (`CLAUDE_CONFIG_DIR` pour Claude Code, `CODEX_HOME` pour Codex) passe dans le champ du dossier à l'enregistrement : la
  connexion, la configuration partagée et l'état sont lus au même endroit. Ces réglages peuvent défaire ce qu'a1pa pose pour le
  cache (`MEMORY.md` §6 : la durée des entrées, les variables retirées) et baisser les taux du §12 : c'est le choix de
  l'utilisateur. Un programme, un dossier, des arguments ou des variables changés font relire l'état du compte ; ses
  liens et ses limites repartent de zéro, comme pour un autre compte (masquer une valeur n'y touche pas). Un programme
  introuvable finit un tour sur « pas installé », avec son nom, comme celui d'un agent (§1.4).
- **Un agent** (`[connector.agent]`, §1.4) : sa commande, ses variables.
- **Variables masquées** : chaque variable peut être masquée à l'écran (`sensitive`, par nom) ; une variable ajoutée
  l'est d'abord, puisque c'est le plus souvent une clé. Masquée, sa valeur ne se montre que pendant que son champ a le
  focus (un clic ou Tab). C'est un réglage d'affichage, pour un écran partagé ou une capture : le fichier de config
  garde la valeur en clair (`AGENTS.md` §3, pas de sécurité de façade). Les valeurs ne partent vers aucun client de
  l'hôte, masquées ou non ; leurs noms partent (vides de valeur), et une variable qu'un client renvoie sans valeur garde
  celle de l'hôte.
- **Modèles ajoutés ou renommés** (`[connector.own_models]`) : un champ, un modèle par ligne, `id` ou `id = nom`. Un id
  que le connecteur propose déjà (son catalogue, ou ce que son compte a dit de ses modèles) n'est que renommé ; un autre
  est ajouté après ses modèles, envoyé tel quel (le CLI ou l'agent dit s'il le prend ; un agent qui le refuse répond
  avec le sien) ; un serveur (§1.3) a sa propre liste et n'en prend pas. Le nom donné passe avant tout autre, dans
  chaque interface, sous chacun des ids qui désignent ce modèle (l'alias avant la lecture du compte, l'id complet
  après). Favoris, masqués et ordre existent déjà dans le sélecteur.

### 1.6 La liste des fournisseurs

Les réglages montrent les connecteurs comme une **ligne par fournisseur** (`crates/engine/src/providers`, partagé
par la fenêtre et le terminal) : Anthropic (compte Claude ou clé API), OpenAI (compte ChatGPT ou clé API), Google
(Compte Google, §1.7 ; une clé Gemini reste la ligne du service Google Gemini), les services
en ligne et les serveurs de la machine (les préréglages du §1.3), les agents de code (les préréglages du §1.4), puis
« Autre serveur » et « Autre agent ». Un serveur ou un agent fait d'un préréglage est la ligne de ce préréglage ; un
serveur ou un agent monté de zéro a sa propre ligne, sous son nom. Les fournisseurs déjà là passent en tête, dans
l'ordre de leurs connecteurs ; les autres restent en bas, dans l'ordre du catalogue, sous le titre de leur groupe.
Un fournisseur ajouté pendant que la page est ouverte garde sa place jusqu'à la prochaine ouverture : rien ne bouge
sous le pointeur.

**Les connecteurs restent rangés par fournisseur** (`providers::group`), toujours : les fournisseurs dans l'ordre
du catalogue (un serveur ou un agent monté de zéro à la place d'« Autre serveur » ou d'« Autre agent »), les comptes
d'un fournisseur avant sa clé, puis l'ordre de leur ajout ; un connecteur modifié garde sa place. Les réglages les
gardent ainsi à chaque changement (le fichier lu, une fusion avec un autre processus comprise) : toute liste des
comptes, dans les trois interfaces (sélecteur de modèles, palette, réglages), les montre dans cet ordre sans tri à
elle, et « l'ordre des connecteurs » des autres règles est celui-là. Seuls les ordres que l'utilisateur choisit
lui-même (« Mon ordre » de la bascule, l'ordre du modèle d'image) gardent le leur, et la page Usage, qui garde ces
groupes mais range les comptes d'un fournisseur par la remise à zéro de leur semaine (§3).

- **D'un coup d'œil** : une ligne dit où en est son fournisseur. Pas encore là : ce que la machine en sait (« Claude
  Code est connecté sur cet ordinateur », « est installé, pas encore connecté », « n'est pas installé », « Recherche
  de Claude Code… », « Répond sur cet ordinateur » pour un serveur de la machine). Déjà là : une carte, avec une ligne
  par connecteur (« connecté en tant que … », le plan, « à reconnecter », « clé refusée », « non installé »,
  « connexion dans le navigateur… ») et son usage à droite, la jauge de sa fenêtre la plus pleine dessous.
- **Une seule action principale**, qui suit l'état : Connecter (un CLI déjà connecté : le compte s'ajoute et marche
  tout de suite ; un serveur de la machine qui répond ; un agent ; un service, qui s'ouvre sur sa clé), Se connecter
  (le CLI installé : le compte s'ajoute et sa connexion s'ouvre), Installer (le CLI absent), Se reconnecter, Changer
  la clé (une clé refusée), Mettre à jour (une version cassée, §1.2). Un agent dont le programme manque le dit, avec
  « Installer » quand a1pa sait le télécharger (Antigravity, un agent du registre, §1.4), sans action sinon : a1pa ne
  connaît pas son installation. Sur une ligne pas encore là, l'action qui n'ouvre que la ligne ou
  ajoute un agent n'apparaît qu'au survol et au focus clavier ; celle qui sert ce que la machine offre est toujours
  là.
- **Ouverte sur place** : chaque connecteur avec ses outils (ses réglages, §1.5 ; sa clé ; « Relire » pour un serveur,
  un agent ou un Compte Google ; Retirer, avec Annuler), ses modèles, la commande d'un agent, ce dont son CLI a besoin ;
  puis « Ajouter un compte » et « Ajouter une clé API » (Anthropic, OpenAI), « Ajouter un compte » (Google), « Ajouter
  une clé API » pour un service (un autre connecteur du même préréglage). Un service pas encore là demande d'abord sa
  clé, son adresse et son protocole sous « Plus de réglages ».
- **Une clé est vérifiée sur place** (`alpaa_connectors::check_key`), puisque l'utilisateur vient de la donner : une
  seule requête légère au fournisseur, sa liste de modèles, qui ne génère ni ne facture rien (`GET /v1/models`, avec
  `x-api-key` et `anthropic-version` pour Anthropic, en bearer ailleurs), à l'adresse où son connecteur appellera ;
  pour un service dont la liste répond sans clé, le chemin que son préréglage nomme (`key_path` : `GET /key` pour
  OpenRouter). Prise (ou une limite d'usage, qui l'a lue, ou une clé restreinte à qui seule la liste est refusée,
  « Missing scopes ») : elle est gardée. Sans crédit : gardée, et la ligne le dit dans les mots du fournisseur.
  Refusée (401, 403, ou les mots d'une mauvaise clé sous un autre statut, comme le 400 `API_KEY_INVALID` de Google), ou
  sans réponse claire (réseau, panne, un statut qu'aucune règle ne connaît) : les mots du fournisseur sous le champ,
  qui garde la clé, et « Ajouter quand même », offert aussi pendant la vérification (aucune police, §3 d'`AGENTS.md`).
  Un lien « Obtenir une clé » mène à la page de la console du fournisseur où l'on en crée une, lue dans sa doc le
  2026-11-09 (`providers::catalog`).
- **Un CLI s'installe d'un geste** (« Installer ») : la commande que sa doc recommande (§1.2), lancée par a1pa sur ce
  geste (l'installateur natif de Claude Code dans PowerShell sous Windows, `sh` ailleurs ; `npm install -g
  @openai/codex`), dix minutes au plus, sans fenêtre ; la ligne dit « Installation de … », puis, l'installation finie,
  le CLI est cherché de nouveau et les comptes relus : la ligne passe d'elle-même à « Se connecter » ou « Connecter ».
  Un échec se dit dans les derniers mots de l'installation, avec la commande prête à copier pour la lancer soi-même.
- **La connexion d'un compte** ouvre celle du CLI (le navigateur) ; la ligne dit « connexion dans le navigateur… »
  jusqu'à ce que le compte soit connecté (dix minutes au plus, comme l'attente du moteur), puis « connecté en tant
  que … », d'elle-même.
- **Ce que la machine offre est cherché** tant que les réglages sont affichés, comme pour l'état vide (statut des CLI
  pour les comptes que rien ne relie encore, serveurs de la machine qui répondent), jamais au démarrage.
- **L'état vide du premier lancement** montre les mêmes lignes (Anthropic, OpenAI, les serveurs de la machine qui
  répondent) ; ouvrir une ligne mène à elle dans les réglages.
- **Le terminal** a la même liste dans un dialogue (palette, « Fournisseurs ») : Entrée lance l'action de la ligne ;
  un service s'ouvre dans le dialogue des serveurs. Installer un CLI et coller une clé d'API restent ceux de la fenêtre.
- **Une machine de scénario** (`A1PA_SCENARIO`) n'appelle aucun fournisseur et n'installe rien : une clé contenant
  « refused » est refusée, « credit » est sans crédit, « wait » ne reçoit jamais de réponse, toute autre est prise ;
  une installation dure une minute puis dit qu'un scénario n'installe rien.
- **Le diagnostic d'un fournisseur** (`alpaa_engine::providers::seen`) : pour un connecteur qui lance un programme,
  où il est trouvé (ou cherché), ce qu'il répond à `--version`, lancé avec les variables du connecteur, et le PATH
  que voit a1pa. Lu sur un geste seulement, jamais au repos (le bouton « Diagnostic » de sa ligne, la palette, et de
  lui-même quand le programme est introuvable) ; le programme et ce qu'il a lancé sont arrêtés dès que la réponse est
  là ou que le délai passe ; « Copier le diagnostic » ne porte aucun secret ; un scénario ne lance aucun programme de
  l'utilisateur.

### 1.7 Le Compte Google (`ConnectorKind::GoogleAccount`)

Google sert Google AI Pro, Ultra et les comptes individuels gratuits par son CLI Antigravity (`agy`), plus par
Gemini CLI, depuis le 2026-06-18. Le Compte Google est un compte comme les deux autres (même place dans les
réglages, le premier lancement et la palette, sous la marque de Google), piloté par le client ACP d'a1pa (§1.4,
`crates/connectors/src/acp`, avec `acp/antigravity.rs` ; côté moteur `crates/engine/src/google.rs`). Faits mesurés
avec agy 1.5.13 et un vrai compte Google AI Pro le 2026-11-21.

- **Programme** : celui des réglages du compte (`[connector.cli]`, comme pour un autre compte : programme,
  arguments, variables), sinon `agy` sur le PATH, sinon là où son installateur le met (`%LOCALAPPDATA%\agy\bin`,
  `~/.local/bin` ailleurs). « Installer » lance l'installateur de Google (`irm https://antigravity.google/cli/install.ps1
  | iex` sous Windows, `curl -fsSL https://antigravity.google/cli/install.sh | bash` ailleurs, lus le 2026-11-21),
  comme celui de Claude Code ; agy se met à jour tout seul.
- **Son dossier et plusieurs comptes** : chaque Compte Google a son propre dossier Gemini (`google::account_dir`,
  jamais le `~/.gemini` de l'utilisateur) dans le dossier de données de la machine (jamais itinérant) : `antigravity`
  pour le premier compte (`id == "google"`, ce qui garde les sessions existantes en place),
  `antigravity-accounts/<id>` à côté pour les suivants (`google-2`, `google-3`…), ou le dossier choisi dans ses réglages
  (`config_dir`). Chaque lancement d'agy (tour, lecture, connexion, `/usage`) pose
  `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1` avant les variables de l'utilisateur : agy contourne ainsi entièrement le magasin
  d'identifiants du système et garde le jeton OAuth du compte dans `<dossier>/antigravity-cli/antigravity-oauth-token`
  (vérifié avec agy 1.5.17). Plusieurs comptes Google tournent ainsi en parallèle sans collision entre eux ni avec
  l'`agy` du terminal de l'utilisateur, et a1pa ne lit, n'écrit ni ne copie jamais ce jeton. Les sessions, les journaux
  et les agents d'a1pa vivent aussi dans ce dossier. Les règles d'un projet (`GEMINI.md`, `AGENTS.md`, `.agents/`) sont
  chargées, agy les cherchant depuis le dossier de travail.
- **La configuration de l'utilisateur, partagée** : comme un compte Claude ou Codex dans son propre dossier (§1.2,
  `cli/home.rs`), le dossier du compte reprend avant chaque appel ce que l'utilisateur a réglé pour agy dans son
  `~/.gemini`, lu et jamais écrit : ses règles globales (`GEMINI.md`), ses serveurs MCP (`config/mcp_config.json`),
  ses réglages (`config/config.json` : les plugins allumés), et ses skills, plugins et workflows (`config/skills`,
  `config/plugins`, `config/workflows`, `config/global_workflows`), les fichiers copiés quand le sien est plus
  récent, les dossiers liés. Ni connexion (le jeton vit dans `antigravity-cli/`, jamais partagé), ni sessions, ni
  caches, ni `config/agents` (a1pa y écrit les siens). Vérifié avec agy 1.5.13 sans prompt : un serveur de
  `config/mcp_config.json` démarre à l'ouverture de la session, une skill de `config/skills` est offerte. Mais
  l'agent d'un tour n'atteint un serveur MCP de l'utilisateur que s'il le nomme : a1pa écrit donc les noms de
  `mcp_config.json` dans ses agents de tour (`a1pa`, `a1pa-solo`), réécrits quand la liste change, et le modèle les
  atteint par `call_mcp_tool` (vérifié par un prompt). Les règles globales, elles, ne passent pas dans un tour
  d'a1pa : sans les composants d'agy (`excludeDefaultComponents`), son modèle ne les suit pas (vérifié) ; elles
  valent pour la session d'agy que garde une conversation sans Smart-Compact.
- **Connexion** : « Ajouter un compte », « Se connecter » et « Se reconnecter » lancent
  `agy acp --login --gemini-dir <dossier>` dans une console à lui avec `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1` (le
  navigateur s'ouvre, agy sort une fois connecté), puis le compte est relu. Une session refusée (`-32000`) passe le
  compte à « déconnecté ».
- **Lecture** (`initialize` puis `session/new` sans prompt, dans le dossier du compte, puis la session oubliée) : à
  l'ajout, sur « Relire le compte », quand ses réglages changent, et à chaque vérification des comptes (fenêtre
  affichée, retour du focus) au plus toutes les 3 minutes, puisque chaque lecture lance agy (environ 2 s). Elle dit
  la connexion, le plan (`_meta.antigravity.tier.name` : « Google AI Pro »), montré où l'état du compte se montre,
  les modèles de l'option `model` de la session et leurs efforts (`thought_level`, lus modèle par modèle comme pour
  un agent).
- **Modèles** : ceux de la session (Pro : Gemini 4 Neon, Argon, Hydrogen, les deux Orchestrator, Gemini 3.8 Flash,
  Claude Opus 5.5 et Sonnet 5.5, GPT-OSS 120B), sous les noms qu'agy leur donne ; leur fenêtre de contexte et leur
  effort par défaut viennent des faits de Google (`alpaa_connectors::google`) et, pour Claude, de la liste
  d'Anthropic. Paliers : le léger (compacteur) est le Flash-Lite de Google s'il est listé, sinon le modèle
  intermédiaire, Gemini 3.8 Flash (celui d'un compte Pro) ; une nouvelle conversation prend le modèle par défaut
  d'agy (Neon).
- **Un appel** : agy lancé avec un agent d'a1pa (`--agent`), écrit dans `config/agents` du dossier : sans corps et
  avec `excludeDefaultComponents: true`, il n'ajoute rien de son prompt d'environ 9 000 tokens ; notre system prompt
  (`MEMORY.md` §10) passe mot pour mot dans le champ d'Antigravity (`_meta.antigravity.systemPrompt.append`). Le modèle
  voit alors notre prompt seul, à l'octet près (vérifié en lui faisant recopier ce qui précède son message ; le corps
  d'un agent, lui, verrait ses titres `#` changés en balises). Trois agents : `a1pa` pour un tour (les outils de
  travail d'agy, `read_file`, `run_command`, `write_file`, `edit_file`, `search_web`, `generate_image`,
  `manage_task`, `ask_question`, sans ses sous-agents ni `schedule` et `send_message` ; le serveur MCP d'a1pa par son
  nom, `mcpServers: [{name: a1pa}]`, qui reprend l'adresse que la session donne, puis ceux de l'utilisateur),
  `a1pa-solo` pour un tour sans le serveur MCP d'a1pa (avec ceux de l'utilisateur), `a1pa-bare` pour une compaction ou une question à côté (`tools: []`, aucun outil). Le serveur MCP
  d'a1pa passe en HTTP dans `session/new`, bien qu'agy n'annonce pas `mcpCapabilities` (vérifié) ; ses outils sont
  marqués `_meta: {"antigravity/alwaysLoad": true}`, sans quoi agy ne les offrait que par un `call_mcp_tool`
  générique qu'un modèle léger a manqué dans un vrai tour. Smart-Compact coupé : l'agent d'agy lui-même, la session
  de la conversation reprise (§6.9), avec les instructions de l'utilisateur dans le même champ.
- **La session oubliée** : agy garde chaque session dans son dossier (une base SQLite d'environ 400 Ko, ses fichiers
  `-wal` et `-shm`, un dossier d'artefacts). Après chaque appel d'un agent d'a1pa, ils sont retirés (réessayés 3 s
  pendant qu'agy lâche ses fichiers, sans faire attendre un Stop) ; ce qui reste attend dans `a1pa-sessions` et
  est retiré au premier appel suivant. Le dossier d'artefacts n'est retiré que vide : une image que `generate_image` y a faite
  reste à l'utilisateur. Une fois ses fichiers partis, sa fiche part aussi de la liste qu'agy tient de ses sessions
  (`antigravity-cli/conversation_summaries.db`, SQLite en WAL : a1pa attend le verrou d'agy 2 s au plus, retire
  cette seule ligne, ne crée jamais la base ; `acp/summaries.rs`). Une fois par processus et par dossier, les fiches
  dont la session n'a plus aucun fichier de base (oubliées avant, ou qu'un verrou a gardées) partent aussi, sauf
  celles changées depuis moins de 10 minutes : une session qui s'ouvre, une session vivante ou gardée ont leur base.
  Les sessions gardées pour Smart-Compact coupé restent à agy.
- **Usage** : chaque appel compte son usage, lu dans la réponse de `session/prompt` (`inputTokens` sans le cache,
  `cachedReadTokens`, `outputTokens` avec les pensées : une seule décomposition, §1.4). La jauge du plan vient de la
  commande `/usage` d'agy en mode print, dans le dossier du compte : `agy --gemini_dir <dossier> -p /usage
  --output-format json` (le drapeau racine d'agy prend un tiret bas, `--gemini_dir`, jamais `--gemini-dir` ; agy 1.5.17,
  lu le 2026-11-25 : aucun tour, rien de dépensé, `command.name` à `usage` ; les arguments passent tels quels, sans
  shell, pour que `/usage` ne devienne pas un chemin envoyé comme prompt). `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1` et
  `AGY_CLI_NONINTERACTIVE_HEADLESS=1` sont posés avant les variables du compte : un compte déconnecté n'ouvre jamais le
  navigateur, et dès que stderr écrit « Authentication required » la lecture s'arrête aussitôt sans attendre les 30 s
  ni journaliser l'URL d'authentification. Elle est
  lue comme les fenêtres des autres comptes (§3 : au même rythme, au même moment, après la vérification du compte
  au démarrage, au retour au premier plan et à sa reconnexion, jamais avant que la fenêtre soit affichée, une
  lecture à la fois par compte), et aussi après chaque refus d'une limite, même propre à un modèle (la fenêtre de
  son groupe dit quand il revient), avec les variables du compte et sans ses arguments,
  `alpaa_connectors::antigravity::read_quota`. Une fenêtre lue remplace ce que le message d'une limite avait dit des
  modèles qu'elle lie (la semaine `gemini` et `limit:gemini-4-neon`), et une lecture qui dit les fenêtres de tous ses
  groupes remplace aussi ce qui avait été dit du compte entier. Le plan compte
  à part chaque groupe de modèles, nommé par l'id de ses buckets (`gemini-5h`, `3p-weekly`) : les modèles Gemini
  (`gemini`), puis ceux de Claude et de GPT (`3p`), chacun sur 5 heures et sur la semaine. Chaque bucket devient une
  fenêtre (`five_hour_gemini`, `seven_day_gemini`, `five_hour_3p`, `seven_day_3p`), utilisée de ce qui ne reste pas
  (`remaining_fraction`) ; une remise à zéro qui n'est pas à venir (agy dit 1970 pour une fenêtre pas encore entamée)
  n'est pas connue, et un bucket coupé (`disabled`), sans part ou d'une autre durée ne dit rien. Connecté par une clé
  Gemini, le compte n'a pas de quota à montrer : agy le dit en nommant la clé et sort avec le code 2 (ses notes de
  version) ; aucune fenêtre, et ce n'est pas une lecture ratée. La fenêtre d'un
  groupe lie ses modèles, ceux dont l'id dit le groupe (`gemini-…` ; `claude-…` et `gpt-…` ; un autre, `default`
  compris, n'est lié par aucun, `connect::binds`) : la bascule juge le modèle d'une conversation sur la fenêtre de son
  groupe, avec les seuils des 5 heures et de la semaine, une limite d'un de ses modèles attend sa remise à zéro, et la
  jauge du compte montre la plus pleine des fenêtres de ses groupes (`usage::whole`). Les modèles du compte viennent
  de sa propre lecture (ci-dessus), jamais de celle des fenêtres.
- **Erreurs** : agy écrit certaines pannes comme le texte de sa réponse, finie normalement, derrière un signe
  d'avertissement (U+26A0 : « failed to construct executor… », « You have exhausted your quota on this model. ») :
  une réponse qui commence par ce signe fait échouer
  l'appel, dans ses mots, classés comme les autres (« exhausted your quota » est la limite d'un plan, réessayée à la
  remise à zéro). La limite dite comme une réponse entière par le serveur ACP d'Antigravity (§1.4) est reconnue de
  même. Une telle réponse est tenue sans s'afficher tant qu'elle peut encore en être une (`antigravity::may_fail`),
  puis n'est ni montrée ni journalisée comme celle du modèle. Hors de ce cas, chaque étape du modèle d'agy se termine
  par `usage_update` (`used > 0`) : la réponse écrite s'y termine aussitôt (`acp/update.rs`), comme à l'arrivée d'un
  résultat d'outil, et les lignes vides d'ouverture d'une étape reprise sont retirées, si bien qu'une phrase écrite
  pendant qu'une commande tourne en arrière-plan s'affiche entière tout de suite et reste journalisée avant son
  résultat ; dans les étapes du tour, ce résultat rejoint son appel, avant la phrase (fenêtre, terminal, téléphone).
  Stop : comme pour tout agent ACP (§1.4).
- **Accès complet imposé** (§6.2) : les demandes d'agy sont approuvées par a1pa ; ses modes (`default`, `accept-edits`,
  `plan`) restent ses profils.
- **Cache : la session gardée** (*écart à `MEMORY.md` §7 validé par l'utilisateur le 2026-11-21*) : le cache de Google
  suit la session d'agy, pas le contenu. Avec une session neuve par appel, rien ne se relisait d'un appel à l'autre
  (0 %, mesuré le 2026-11-21 pour les tours comme pour les compactions, même pour le même message exact dans deux
  sessions, ou une session vide rechargée). Chaque conversation (chaque branche, par son propre identifiant) garde
  donc sa session d'agy d'un tour à l'autre (`acp/kept.rs`) :
  - le tour suivant reprend la session par `session/resume` dans un nouveau processus (mesuré aussi bon qu'un
    processus gardé vivant : 63 % relus contre 67 % sur le même essai), et n'y envoie que ce que le modèle n'a pas
    vu : l'état du tour et ses nouveaux messages entiers. Rien ne vit entre deux tours (ni processus, ni mémoire) :
    une session au repos ne coûte que ses fichiers ;
  - elle va plus loin tant que la vue n'a fait que grandir à sa fin depuis l'ouverture de la session (la vue
    d'ouverture sans sa ligne `</chat>`, retrouvée octet pour octet au début de la vue du tour : aucun lot de
    fusion, ni vue plus grossière, ni autres skills devant), sur le même system prompt, le même modèle, le même
    effort et le même agent d'a1pa, et si le dernier tour de la conversation a tourné sur le même choix (compte,
    modèle, effort), Smart-Compact allumé, et que les messages entiers du tour commencent juste là où ce tour a
    laissé le journal, sa réponse écrite (`Thread::continues`) : un message dont le début est passé dans la vue
    (des messages en attente au-delà de `HIGH`), un rapport laissé au journal pour la vue suivante (une revue
    qui n'a rien trouvé) ou tout autre ajout que la session n'a pas reçu ouvre une session neuve ; et tant que ce qu'elle porte (la vue d'ouverture,
    puis ce que chaque tour envoie, les réponses, les appels d'outils et leurs résultats, en octets UTF-8) ne dépasse
    pas le plafond de la vue (`HIGH`, 128 000 octets). Sinon une session neuve s'ouvre avec la vue du moment, comme
    avant, et l'ancienne est oubliée ; une reprise refusée par agy ouvre aussi une session neuve, dans le même appel ;
  - Stop : la réponse coupée reste dans la session, comme dans le fil ; une session neuve arrêtée avant son premier
    prompt (pendant le réglage du modèle ou de l'effort) n'est pas gardée, puisqu'elle n'a rien reçu de la vue. Un
    appel en échec oublie sa session. La file et « Envoyer maintenant » passent dans la session du tour, comme
    avant ;
  - un redémarrage d'a1pa ouvre des sessions neuves. Chaque session qu'a1pa ouvre dans le dossier (tour, compaction,
    lecture du compte) y est inscrite dès qu'agy la nomme (`a1pa-sessions`, réécrit en entier à chaque changement,
    `acp/ledger.rs`), et en sort une fois ses fichiers retirés : la liste ne tient que les sessions encore là. Ce
    qu'un crash, un appel lâché ou un fichier encore tenu y laisse est retiré à l'appel suivant, et par le processus
    suivant à son premier appel. Un appel que le moteur lâche en cours (une tentative de compaction remplacée)
    oublie ses sessions par une tâche à part ;
  - les compactions gardent une session neuve par appel : une session gardée mettrait les tâches et les résumés
    précédents devant chaque nouvelle compaction, ce que le compacteur ne voit pas d'après la spec (non mesuré).

  **Ce qui diffère de la spec** : dans une même session, le modèle garde les appels d'outils (les zooms) et les
  réponses entières de ses tours précédents au lieu de leurs lignes dans la vue. La vue elle-même ne change pas : le
  moteur de mémoire n'est pas touché, ses lots et sa dent de scie restent les mêmes.

  **Mesures** (en vrai, le 2026-11-21, compte Google AI Pro, Gemini 3.8 Flash, effort bas, un premier message de
  15,5 Ko puis des messages courts, la part du préfixe lue depuis le cache) :

  | Tour | Session | Lus / préfixe | Part |
  |---|---|---|---|
  | 1 | neuve | 0 / 16 619 | 0 % |
  | 2 (3 minutes après, la compaction du premier message entre deux) | reprise | 7 164 / 16 942 | 42 % |
  | 3 | reprise | 14 915 / 17 265 | 86,4 % |
  | 4 | reprise | 15 116 / 17 588 | 85,9 % |
  | 5 (moteur redémarré) | neuve | 0 / 14 176 | 0 % |
  | 6 | reprise | 12 014 / 14 499 | 82,9 % |

  Avant : 0 % à chaque tour. Il reste de 2 100 à 2 500 tokens neufs par tour : une part fixe qu'agy place en fin de
  chaque requête (mesurée aussi sans notre prompt : 2 125 tokens), plus l'état du tour et le message. La part relue
  monte avec la vue (environ 93 % estimés pour une vue de 128 Ko), mais les 98 % du `MEMORY.md` §12 restent hors
  d'atteinte avec agy. Le cache de Google se perd en partie en quelques minutes (42 % après 3 minutes). Le moteur
  qu'`a1pa-tui` lance en arrière-plan s'arrête après moins de deux minutes de repos : chaque tour après une pause y
  ouvre alors une session neuve.

---

## 2. Changer de compte

- **En un geste**, depuis le sélecteur de modèle du composer : le connecteur de la conversation d'abord, ses modèles
  côte à côte sur une rangée (un clic, ou Ctrl+1 à 9), puis les autres connecteurs, groupés. Aussi depuis la palette
  (« Changer de compte »), avec un raccourci clavier. Sans ouvrir le sélecteur, Alt+. et Alt+, (Ctrl sous macOS ;
  Alt+; sur un clavier français) passent au modèle suivant ou précédent du même connecteur, dans l'ordre du sélecteur
  (favoris d'abord, masqués exclus) ; la palette a « Passer sur … » pour chacun ; Alt+M revient au modèle récent.
- **Tous les modèles disponibles** : pour un compte, ceux que son CLI dit à la lecture au repos (§3, « Ce que le compte
  offre ») ; sans lecture encore, ceux du catalogue d'a1pa ; pour une clé, son catalogue ; pour un serveur ou un agent,
  sa liste. Le nom affiché est court (« Opus 5.5 », « Sonnet 5.5 1M », « GPT-6.1 Sol ») ; un alias d'un compte
  (`opus`) se lit comme le modèle qu'il désigne. Le `default` de Claude Code devient le modèle qu'il désigne, sauf si une
  autre entrée le nomme déjà. Les options d'un modèle (efforts, vitesses) sont des données
  (`alpaa_engine::connect::Offering`), lues dans ce que le connecteur déclare, jamais d'après son nom.
- Le choix est mémorisé par conversation, comme le modèle. Un connecteur par défaut s'applique aux nouvelles conversations.
- Le sélecteur montre sous le nom du compte l'identité annoncée par son CLI, généralement son adresse courriel,
  quand elle est connue. Le nom choisi pour le compte reste visible. Aucun appel supplémentaire ne la recherche.
- **Changer de compte ou de fournisseur au milieu d'une conversation ne perd rien** : la mémoire est la nôtre,
  pas celle du fournisseur. Le tour suivant envoie la même vue au nouveau compte, ce qui ne coûte qu'une
  écriture de cache. Le cache étant propre à chaque compte, la clé du vol unique inclut le connecteur.

---

## 3. Voir son usage

- **D'un coup d'œil, sans densité ajoutée** : dans le sélecteur, chaque connecteur affiche une jauge fine et un
  chiffre (par exemple « 62 %, réinitialisé dans 2 h 10 », ou « 4,20 $ aujourd'hui »). Ailleurs, rien n'est
  affiché en permanence, sauf un indicateur discret quand un seuil approche.
- **Vue détaillée** : la page Analytics (son bouton au pied de la liste, la palette) : par connecteur, par
  conversation, par jour, avec la part prise par les tours et celle prise par les compactions, ainsi que la part lue
  depuis le cache, et ce que le cache a fait économiser sur la période et par modèle : les tokens lus au prix d'une
  entrée neuve moins leur prix lu, moins ce que l'écriture en cache a coûté de plus qu'une entrée neuve, au prix
  d'aujourd'hui, pour les seuls appels qui avaient un prix quand ils ont tourné (rien pour un compte), dit à partir
  d'un centime. Calculé à la lecture de la page, rien de plus sur le disque.
- **Sources** :
  - API : l'usage renvoyé par chaque réponse (tokens d'entrée, lus et écrits en cache, de sortie) multiplié par une
    table de prix, plus les en-têtes de rate limit du fournisseur.
  - Comptes : les fenêtres de limite du plan (par exemple sur 5 heures et à la semaine), lues dans le CLI
    officiel, sans appel de modèle :
    - **Codex** : `codex app-server` (JSON-RPC sur stdio : `initialize`, `initialized`, puis
      `account/rateLimits/read`), qui donne les fenêtres `primary` et `secondary` avec `usedPercent`,
      `resetsAt` et `windowDurationMins`, et le plan du compte ; puis, sur la même connexion, `account/read`
      sans rafraîchir les jetons, qui dit qui il est (`account` : `type: "chatgpt"`, son `email`, sinon son
      `workspaceName` ; rien pour une clé), vérifié dans le protocole de Codex 0.166 (`codex app-server
      generate-ts`) et en vrai. Une réponse qui tarde (3 s) ou une erreur laisse les fenêtres sans identité.
    - **Claude Code** : le protocole de contrôle du CLI (`--input-format stream-json`), comme le fait l'Agent SDK :
      les requêtes de contrôle `initialize` puis `get_usage` (avec `skip_behaviors`, qui évite de parcourir
      les transcripts locaux), chacune suivie d'un `control_response` au même `request_id`. On en garde le
      type d'abonnement (`subscription_type`), les fenêtres `five_hour` et `seven_day` (utilisation de 0 à 100,
      réinitialisation en RFC 3339), qui valent pour tous les modèles, et celles des familles `seven_day_opus` et
      `seven_day_sonnet` : relues au repos aussi, une limite de famille se lève dès qu'elle le peut, pas seulement
      au tour suivant. Les autres fenêtres propres à un modèle arrivent avec les événements de rate limit d'un tour
      (`rate_limit_event`, utilisation de 0 à 1). Une fenêtre marquée `rejected` ne compte comme pleine que si
      l'événement lui-même refuse (son `status` de tête) : le schéma de Claude Code dit qu'une fenêtre `rejected`
      seule ne veut pas dire que les requêtes sont refusées. Le message « usage limit reached|<date> » donne la
      réinitialisation quand aucune fenêtre ne la dit.
    - **Compte Google** : la commande `/usage` d'agy en mode print, une fenêtre par groupe de modèles et par durée
      (§1.7).
    - **Ce que le compte offre**, dans la même réponse à `initialize` de Claude Code : qui il est (`account` :
      son e-mail, sinon son organisation), ses modèles (`models` : l'alias, le modèle qu'il désigne, ses niveaux
      d'effort, son mode rapide `supportsFastMode` ; une entrée `disabled` est laissée de côté) et les commandes de
      son CLI (`commands`) ; pour Codex, l'identité (ci-dessus) et, sur la même connexion, sa liste de modèles
      (`model/list`, pages suivies, ceux que son sélecteur cache laissés de côté) : le modèle, son nom, ses efforts
      (`supportedReasoningEfforts`) et ses vitesses (`serviceTiers`, sinon `additionalSpeedTiers`). Lu une fois par
      lancement même quand les fenêtres viennent d'être dites, puis comme les fenêtres. Les modèles sont aussi
      écrits pour le lancement suivant, qui les montre en attendant sa propre lecture (§1.2,
      `account-models.json`) ; les commandes restent en mémoire seulement ; l'identité est écrite avec l'usage, et
      montrée dans les réglages à côté du nom du connecteur. Une autre identité derrière le même
      connecteur (un autre compte connecté dans son dossier) efface les fenêtres et le plan du précédent, et la
      carte du compte le dit une semaine, en une phrase : qui il est maintenant, qui il était, et que son usage
      repart de zéro (`ConnectorUsage::was`, `docs/STORAGE.md`).
    - **Le même compte deux fois** (`providers::signed`) : deux comptes d'un même fournisseur connectés sous la
      même identité (celle que dit chaque CLI, sans tenir compte de la casse) le disent sur leurs deux cartes
      (« Même compte que ChatGPT 2 », et sur la ligne de chacun quand la carte est fermée), sans rien bloquer : les
      appels continuent. Celui à reconnecter est celui qui y est arrivé en dernier : un compte qui suit la
      connexion du CLI avant un compte dans son propre dossier, puis celui dont l'identité a changé le plus
      récemment, puis le dernier de la liste. Il porte « Se reconnecter » (sur sa carte et sur la ligne du
      fournisseur, aussi dans le terminal), qui relance le login officiel dans son propre dossier même s'il est
      connecté (dans un dossier à lui pour un compte qui suivait le CLI, comme « Séparer », §1.2), puis relit tout de
      suite qui il est. La bascule automatique ne compte jamais l'autre comme un compte où aller (§4).
    - **Une nouvelle connexion derrière un compte** (le login à part adopté, §1.2) : ce qui avait été lu de la
      connexion d'avant ne compte plus (`UsageBook::signed_in_elsewhere`, l'ère du compte change) ; une lecture
      partie avant et finie après n'écrit rien et ne touche pas au rythme des lectures. Le rythme repart de zéro
      (une lecture ratée de l'ancienne connexion ne fait pas attendre la nouvelle) et la nouvelle connexion est
      lue tout de suite. Deux identités qui ne diffèrent que par la casse sont le même compte, ici comme pour
      les doublons (`usage::same_account`).
    - Au repos, chaque compte à son rythme (`crates/engine/src/plans/cadence.rs`), compté depuis sa dernière
      lecture ou la dernière fenêtre qu'un appel a dite (un compte actif les donne avec ses appels). Chaque lecture
      qui réussit fixe la suivante d'après ce qui a bougé : la moitié de l'intervalle quand la fenêtre la plus
      pleine a bougé d'un point, une fois et demie quand elle n'a pas bougé, entre 3 minutes et 5 pour le compte au
      travail (un appel dans la dernière demi-heure), entre 3 et 10 pour les autres (5 par défaut) ; une minute
      pour le compte au travail quand une de ses fenêtres monte d'un point à moins de 15 points de son seuil (jusqu'à
      ce qu'il passe le seuil et que la bascule parte, ou que la montée s'arrête) ; un compte épuisé toutes les 10
      minutes ; jamais plus tard qu'une réinitialisation plus une minute ; un dixième de plus ou de moins au hasard,
      pour que les lectures ne tombent pas ensemble. Quand un compte au travail de la liste de la bascule est à
      moins de 15 points d'un seuil (ou que ses fenêtres ne disent rien), les comptes que la bascule peut prendre
      sont relus toutes les 3 minutes : une bascule se décide sur des chiffres frais. Sur batterie, en dehors de ces
      lectures, 5 minutes au moins pour le compte au travail et 15 pour les autres. La plus ancienne de ses fenêtres
      compte (sauf une fenêtre qu'un appel seul dit) : un appel qui n'en dit qu'une partie laisse les autres à une
      lecture. Jamais deux lectures réussies d'un compte à moins de 3 minutes (une minute pendant une montée), qui que
      ce soit qui la demande, la page Usage comprise : vingt par heure en moyenne au
      plus, sous les trente environ que le service d'usage d'un compte Claude admet d'un client avant de le refuser
      jusqu'à une heure (mesure d'un outil tiers sur le point d'usage OAuth ; si la lecture par le CLI, client du
      fournisseur lui-même, partage ce budget n'a pas pu être vérifié sans compte réel : a1pa vise donc le budget le
      plus strict). Chaque passage (toutes les minutes) lit deux comptes au plus, les plus en retard d'abord, et deux
      lectures au plus tournent à la fois. Une lecture qui échoue laisse les dernières valeurs affichées et espace
      les suivantes (30 s, puis le double à chaque fois, 10 minutes au plus) ; elle ne dit rien du compte : jamais
      déconnecté pour elle, puisqu'une session expirée au repos est rafraîchie par le CLI à son prochain appel. La
      bascule ne croit plus une fenêtre dite il y a plus d'une heure. Jamais au démarrage avant que la fenêtre soit
      affichée : l'app la demande après sa première image. Quand un compte atteint sa limite, on le relit tout de
      suite (sauf lu dans les 3 minutes), pour que l'attente affichée soit sa vraie réinitialisation. Une lecture
      qui montre de la place sur un compte de la liste de la bascule fait regarder de nouveau les tours qui
      attendent une limite. À défaut, notre propre mesure (requêtes, tokens), présentée comme une estimation.
    - **Sans effet de bord** : une lecture ne lance que le CLI lui-même, dans un dossier temporaire, puis ferme
      son entrée pour qu'il s'arrête seul (il n'est tué que s'il ne s'arrête pas en 3 s : jamais pendant qu'il
      écrit ses fichiers). Elle passe par le vol unique d'authentification du compte (§5.1), comme un appel.
      Vérifié avec un dossier de config dont un hook et un serveur MCP laissent une trace : `codex app-server`
      ne démarre les serveurs MCP qu'avec un thread, et on n'en crée pas ; Claude Code, lui, lance les hooks
      `SessionStart` et les serveurs MCP de l'utilisateur dès son démarrage, d'où ses options de lecture :
      `--strict-mcp-config --mcp-config '{"mcpServers":{}}'`, `--setting-sources ""`, `--settings
      '{"disableAllHooks":true}'`, `--tools ""`, `--no-session-persistence`, aucun modèle ni prompt système, et
      `ENABLE_CLAUDEAI_MCP_SERVERS=false` (les connecteurs du compte claude.ai, que `--strict-mcp-config` ne
      couvre pas). Les appels de chat et les compactions reçoivent les mêmes protections ; une conversation liée à
      des dossiers, elle, travaille avec la configuration de l'utilisateur (§6.4).
- **Les resets en réserve d'un compte ChatGPT** (« banked resets ») : une réserve que l'utilisateur dépense quand il
  veut, un reset à la fois, qui remet les fenêtres du compte à zéro. Codex 0.166 en donne le nombre avec chaque
  lecture des fenêtres (`rateLimitResetCredits.availableCount` de `account/rateLimits/read`, détail des crédits
  laissé de côté par `excludeResetCreditDetails`), et en dépense un par `account/rateLimitResetCredit/consume`
  (`idempotencyKey`, le crédit suivant si aucun `creditId` n'est donné), qui répond `reset`, `nothingToReset`,
  `noCredit` ou `alreadyRedeemed` (formes vérifiées avec `codex app-server generate-ts`, sans compte). a1pa n'en
  dépense **jamais** tout seul : un geste de l'utilisateur (« Utiliser un reset » dans Usage, sur la ligne de
  limite, sur la carte d'une limite, dans la palette) lance un compte à rebours de 5 s avec « Annuler » (la notice
  de la fenêtre ; Ctrl+Z dans le terminal), puis l'appel, sur une connexion de l'app-server ouverte pour lui
  (sans fil, sans appel de modèle), qui relit aussitôt les fenêtres : ce qui attendait la limite repart par le
  réveil habituel (§4). Une tentative garde sa clé jusqu'à ce que Codex y réponde : redemandée après une réponse
  qui n'est jamais venue, c'est la même tentative (Codex dit alors `alreadyRedeemed`), jamais un second reset. Le
  résultat est dit en une ligne, dans les mots d'a1pa ; une erreur, dans ceux de Codex.
- **La page Usage** (son bouton au pied de la liste, entre Analytics et Réglages, la palette,
  `Ctrl+Maj+U`) : une ligne par compte et par clé, et par agent tant qu'il est à une limite que ses mots ont dite
  (§1.4, avec son retour), rangées par fournisseur puis par la remise à zéro de la semaine (`docs/INTERFACE.md`,
  « Analytics et Usage »). Un compte : chaque fenêtre (5 heures, 7 jours, celles d'un groupe, puis d'un modèle ou d'une famille), ce qui
  reste, la jauge avec la marque d'un rythme régulier, la prochaine réinitialisation, le rythme de la semaine (« à ce
  rythme : épuisé dans 22 h », et « en avance » quand l'usage dépasse de plus de 15 points la part de la semaine
  écoulée, jamais dans les 24 h qui suivent une réinitialisation ni sur les 5 heures), ses resets en réserve. Une
  clé : la dépense du jour et du mois (le mois lu dans le relevé des Analytics, `docs/STORAGE.md` §8), avec la part
  des vitesses rapides. Ouverte, elle relit les comptes dont les fenêtres ont plus de 3 minutes (une lecture au plus
  toutes les 3 minutes par compte), sans appel de modèle ; les durées se redessinent quand leur texte change. Sous
  les comptes, les bascules du jour, une ligne chacune (« 14:02, de Perso à Boulot : 93 % de la semaine utilisés »),
  gardées dans `usage.json` avec le connecteur quitté (`today_moves`, 50 au plus par jour, rien un jour sans
  bascule), dans la fenêtre comme dans le terminal.
- Les chiffres viennent du fournisseur quand il les donne ; une estimation est présentée comme telle.

---

## 4. Bascule automatique (si l'utilisateur la veut)

La bascule entre comptes, abonnements compris, est gardée malgré le risque lié aux conditions d'utilisation des
fournisseurs ; elle reste optionnelle (choix de l'utilisateur, en connaissance de cause).

Elle est **désactivée par défaut** et se règle en quelques secondes, dans les réglages de la fenêtre comme dans le
dialogue « Bascule automatique » du terminal, par un seul chemin (`Engine::switch_change`) ; le moteur dans
`crates/engine/src/chat/switch`, le choix lui-même dans `switch/policy.rs`, une fonction pure :

- **une liste** de connecteurs (par exemple : Compte Anthropic Perso, puis Compte Anthropic Boulot, puis API Anthropic),
  que suivent les comptes et les clés ajoutés depuis (jamais un agent de l'utilisateur, ni la démo) ;
- **une stratégie** : « Le plus de marge » (par défaut : rester tant que le compte est sous ses seuils, puis aller sur
  celui qui a nettement plus de marge), « Semaine d'abord » (partir au même moment, puis aller, parmi les comptes où
  « Le plus de marge » pourrait aller, sur celui dont la semaine se réinitialise le plus tôt, la marge départageant),
  « Ce qui expire d'abord » (vers le compte dont la semaine se réinitialise strictement plus tôt, même sous le seuil,
  pour ne pas perdre un reste de semaine ; rien quand la réinitialisation de la semaine du compte actif n'est pas
  connue ; la fenêtre `seven_day` du compte seule, pas celle d'un modèle) ou « Mon ordre » (le premier compte de la
  liste qui est sous tous ses seuils, sans marge, et le retour sur un compte plus haut dès qu'il l'est, après le
  délai ; jamais vers un compte au-dessus d'un seuil : sans compte prêt, le tour reste où il est ; seule exception,
  du principe zéro, un compte qui ne peut plus répondre va sur celui qui a le plus de place plutôt que d'attendre) ;
- **les seuils**, des parts de la fenêtre : celui des 5 heures (90 % par défaut, de 70 à 95 % dans les réglages),
  que suit par défaut toute fenêtre ; celui de la semaine (« Comme les 5 heures » par défaut, sinon de 90 à 99 %),
  pour la semaine du compte et la fenêtre propre à un modèle ; un compte sans fenêtre de 5 heures est jugé sur les
  autres. Le seuil propre à un compte (`window`, de 70 à 95 % dans les réglages, son menu sur la ligne du compte ;
  de 50 à 99,9 % à la main dans le fichier) remplace celui des 5 heures pour lui, et celui de toutes ses fenêtres
  tant que la semaine suit les 5 heures. Une API se juge sur son montant du jour (`daily_micros`). Un fichier qui
  porte encore 97 % pour la semaine, l'ancien défaut écrit d'office, se lit « Comme les 5 heures ».
- **la marge** se mesure sur la règle du seuil des 5 heures : une fenêtre à son seuil a autant de marge que les 5
  heures au leur, quel que soit son seuil, et chaque côté du seuil est linéaire (avec un seul seuil, c'est
  simplement ce qui reste). La fenêtre qui retient un compte est celle qui est au-dessus de son seuil d'abord, puis
  celle qui a le moins de marge : c'est elle qui décide, et elle que la ligne de bascule nomme.
- **le même compte deux fois** : un connecteur connecté sous la même identité que celui de la conversation (§3)
  n'est jamais une cible : ses fenêtres sont les siennes ;
- **hors bascule** : un compte que la bascule ne prend jamais (gardé, choisi à la main seulement), en un geste dans
  les réglages, la palette (« Sortir Perso de la bascule ») et le sélecteur de modèle (le clic droit sur son titre ;
  « Hors bascule » s'y lit à côté du nom) ;
- **un compte par projet** : un projet de la liste se lie à un compte (son menu, la palette : « Lier le projet app
  à Boulot »), gardé dans `projects.json` (`account`). Une conversation créée dans ce projet le prend (sur le
  modèle qui tient lieu du sien), et la bascule le préfère : elle y va d'abord quand elle part (une clé comprise,
  puisque l'utilisateur l'a choisie), et y revient dès qu'il a de la place, sauf par-dessus un choix à la main ou
  hors bascule. Lier un projet à un compte y fait passer ses conversations déjà ouvertes, chacune à son tour suivant,
  jamais au milieu d'un tour, avec la ligne d'une bascule, que la bascule soit active ou non (`Meta::to_project`,
  rien d'écrit au repos) ; un choix à la main fait ensuite dans la conversation l'emporte ;
- **l'ordre** : sous « Mon ordre », chaque connecteur de la liste monte ou descend d'un clic dans les réglages
  (Maj+flèches dans le dialogue du terminal) ;
- **les clés d'API** (et les serveurs) coûtent de l'argent : la bascule n'en prend une qu'en dernier recours (quand
  le compte passe un seuil ou ne peut plus répondre et qu'aucun compte ne peut prendre le tour, même au-dessus de ses
  seuils sous « Mon ordre » quand le compte ne répond plus), et seulement une que l'utilisateur a autorisée (`paid`,
  « En dernier recours » ou « Jamais prise » sur sa ligne, la palette), sous toutes les stratégies ; depuis une clé,
  la bascule revient sur un compte dès qu'un compte est sous ses seuils. Une clé choisie pour le projet reste le
  choix de l'utilisateur. Une clé passée au-delà de son montant du jour le dit (« dépense du jour atteinte »).
- **un fichier écrit avant ce choix** garde « Mon ordre », la règle qu'il suivait, et perd les seuils de 90 % qu'allumer
  la bascule écrivait pour chaque compte (les deux lignes en tiennent lieu). Une stratégie d'une version plus récente se
  lit comme le défaut.

Comportement :

- **Jamais de va-et-vient** : 5 minutes au moins entre deux bascules d'une conversation (sauf quand son connecteur ne
  peut plus répondre ou qu'une de ses fenêtres est à 100 % : il part tout de suite, sans délai ni marge, vers un
  compte qui a de la place, même au-dessus de ses seuils) ; on ne part que vers un compte sous tous ses seuils et qui
  a au moins 10 points de marge de plus ; un compte dont les fenêtres ne disent rien (jamais lu, ou lu il y a plus
  d'une heure) n'est jamais une cible : quand le tour ne peut plus aller ailleurs, il est relu tout de suite, et une
  lecture qui montre de la place reprend le tour qui attendait. Quand tous sont au-dessus des leurs, on ne va vers
  celui qui a le plus de place avant sa limite (la réinitialisation la plus proche départageant) que s'il en a deux
  fois plus que le compte actif, ou 3 points de plus, le plus petit des deux. La bascule ne défait jamais sa dernière
  bascule d'une conversation tant que le compte quitté ne s'est pas rétabli : 3 points de place de plus qu'au départ,
  une fenêtre qui le retient réinitialisée 5 minutes plus tôt, ou deux fois plus de place que le compte actif plus 3
  points (parti parce qu'il ne répondait plus : sous ses seuils, ou réinitialisé nettement avant le compte actif, dans
  les 4 heures) ; rétabli, il ne revient que s'il bat le compte actif comme dans le cas « tous au-dessus », ou s'il est
  le seul où aller. Ce retour interdit ne vaut ni pour une fuite (connecteur qui ne répond plus, fenêtre à 100 %), ni
  après un choix à la main, ni sous « Mon ordre » ; il vit en mémoire (un redémarrage le lève, comme une bascule sans
  photo du départ). Une ligne fait partir, elle ne bloque jamais : sans meilleur connecteur (ni clé autorisée), le
  tour reste où il est.
- **Avant d'agir sous le seuil** (« Ce qui expire d'abord », le retour de « Mon ordre »), les fenêtres du compte actif
  et de la cible ont moins de 3 minutes : sinon elles sont relues, et la bascule se décide au tour suivant. Sous « Mon
  ordre », un départ prend le premier compte prêt dont les fenêtres sont fraîches ; un compte qui ne répond plus prend
  aussi un compte prêt aux fenêtres moins fraîches (moins d'une heure) plutôt que d'attendre (principe zéro).
- **Le choix de l'utilisateur d'abord** : un compte choisi à la main reste jusqu'à sa propre ligne, puis la bascule
  repart comme d'habitude (le choix à la main est gardé dans la méta, `Meta::by_hand`, ou se lit dans la dernière
  marque de la conversation). Une conversation qui n'a jamais changé de compte n'est pas un choix à la main : la
  bascule la déplace comme les autres (décision de l'utilisateur, 2026-11-09).
- La bascule part sur le modèle équivalent, parmi ceux que l'autre connecteur offre maintenant (ce que son compte ou
  la liste de sa clé a dit, sinon sa liste écrite) : le même modèle s'il l'offre, sinon le premier de la même gamme
  dans la même famille ; s'il n'y en a pas, le choix de l'utilisateur pour ce connecteur s'il l'offre encore, sinon son
  premier modèle.
- Si une limite stricte tombe **pendant** un appel, on le relance aussitôt sur le connecteur suivant : rien n'est perdu,
  et la réponse partielle déjà affichée est conservée.
- Une ligne discrète signale la bascule, d'où vers où, et pourquoi, en nommant la fenêtre qui retenait le compte
  quitté et son seuil (« Passé de Perso à Boulot : 93 % de la semaine utilisés, seuil 90 % » ; « Passé de ChatGPT
  travail à Claude perso : c'est le compte du projet »). Pas de modal, aucune question posée.
- Le compacteur suit les mêmes règles, avec sa propre liste : les compacteurs réglés, ou sans réglage le modèle
  léger du connecteur de la conversation, puis celui de chaque autre connecteur, le modèle de la conversation en
  dernier recours (`MEMORY.md` §4.4) ; une conversation sur un serveur de la machine n'a que ce que l'utilisateur
  a réglé puis son propre modèle, pour ses résumés, son titre et la relecture de son objectif (rien d'elle ne sort
  de la machine sans qu'il l'ait réglé ainsi) ;
  un compacteur limité ou déconnecté laisse place au suivant.

**Le compte d'une sous-conversation**, bascule active ou non (`crates/engine/src/chat/switch/started.rs`, le choix
dans `policy::start`, une fonction pure) : un agent nomme un modèle, et c'est a1pa qui choisit lequel des comptes de
l'utilisateur le fait tourner. L'agent ne sait rien de leur usage, et rien ne lui en est dit (`AGENTS.md` §3).

- **Quand** : au lancement d'une conversation par une autre, sur un compte (Claude ou ChatGPT) : `start_chat` (que
  le compte vienne de la conversation qui lance, d'un agent tout fait, d'un préréglage ou du `connector` passé), un
  passage d'une tâche planifiée par un agent (choisi au moment où il part), le relecteur d'a1pa. Une clé, un
  serveur ou un agent de l'utilisateur ne sont jamais pris ni quittés ainsi.
- **Parmi** les comptes du même fournisseur qui offrent ce modèle même (jamais un autre modèle à sa place),
  connectés et dans la bascule (« hors bascule » : jamais pris tout seul) ; le compte nommé reste candidat.
- **Lequel** : le compte prêt (sous tous ses seuils, ceux de la bascule) dont la semaine se réinitialise le plus
  tôt, pour ne pas perdre un reste de semaine ; la marge départage, puis le compte nommé. Le compte du projet
  (`projects.json`) passe avant, quand il est prêt. Sans compte prêt : celui qui a le plus de place avant sa
  limite ; sinon un compte dont les fenêtres ne disent rien (jamais lu, ou lu il y a plus d'une heure) ; tous à
  leur limite, celui qui se réinitialise d'abord (la sous-conversation y attend le moins). Un compte déconnecté
  n'est gardé que s'il est le compte nommé et qu'il n'y a rien d'autre.
- **Sous « Mon ordre »** avec la bascule active, c'est l'ordre de l'utilisateur qui dit lequel des comptes prêts,
  pas la semaine : le premier de sa liste, le compte du projet toujours avant ; sans compte prêt, la suite est la
  même. Le choix se fait au lancement, sans attendre la bascule : elle ne remonte l'ordre que sur des fenêtres
  lues à l'instant et si le retour au compte préféré est permis, et un premier tour partirait sinon sur le compte
  que l'agent a nommé.
- **Ce qui ne change pas** : un seul compte de ce fournisseur, rien à choisir. Ensuite la sous-conversation vit
  comme une autre : la bascule la déplace si elle est active, et un compte choisi à la main dans son sélecteur
  reste. Aucune ligne de bascule : elle commence là.
- **Ce que l'agent lit** : avant, la réponse de `list_models` dit en une phrase, quand un fournisseur a plusieurs
  comptes, qu'il en nomme un quelconque, qu'a1pa prend le compte, et qu'un compte précis se règle à la main par
  l'utilisateur dans la sous-conversation (il peut ainsi le dire à qui lui demande « lance-le sur tel compte »).
  Après, la réponse de `start_chat` nomme le compte pris, et dit en une phrase, quand ce n'est pas celui demandé,
  que le choix est celui d'a1pa et qu'il n'y a rien à corriger (un coordinateur qui vérifie sur quoi tourne ce
  qu'il lance ne le relance pas). Les deux phrases sont dans des réponses d'outils, pas dans la description des
  outils : celle-ci reste fixe pour le cache et ne porte pas ces mots à chaque tour.

**Sans bascule configurée**, une limite atteinte ne bloque pas non plus : on peut continuer à écrire (un message
envoyé pendant l'attente est essayé tout de suite, voir plus bas), une action en un clic propose de changer de compte
ou de modèle sur place, et si rien n'est fait, la file repart toute seule quand la fenêtre se réinitialise. Tant
que son tour attend ainsi (bascule coupée, ou plus aucun compte où aller), la conversation rappelle l'utilisateur
comme une décision à prendre : badge de la barre des tâches, notification, marque « attend » de la liste
(`docs/INTERFACE.md`, « Notifications du système » et « Badge de la barre des tâches »).

**Toute limite et toute saturation se réessaient toutes seules**, quelle que soit leur formulation :

- **Limite d'un plan** (`crates/connectors/src/classify.rs`) : « usage limit », « You've hit your 5-hour limit,
  resets 3am (Europe/Paris) », « weekly limit reached », « You've reached your Opus limit », « out of extra usage »,
  « try again at 8:30 PM »… Ce n'est ni une panne ni un échec : le connecteur attend sa réinitialisation, puis la
  file repart. Un rate limit passager (« Rate limit reached for requests, try again in 20ms ») n'en est pas un, et
  une requête trop grande pour le contexte du modèle non plus. Une limite gagne sur le code d'erreur qui l'accompagne
  (Claude Code peut la marquer `rate_limit` ou `billing_error`). La lecture se fait ligne par ligne : ce que le CLI
  écrit autour (son stderr, qui peut parler de « token » ou de « context ») ne cache jamais la limite.
- **Heure de réinitialisation** (`crates/connectors/src/reset.rs`) : quand aucune fenêtre ne la donne, elle se lit
  dans le message : « resets 3am », « resets Mon 9am », « resets Nov 12, 3am », « try again at Nov 9th, 2026 8:30
  PM », « try again in 2 days 3 hours », « try again in 20ms », « will reset in 5 days, 6 hours » et « will reset on
  Nov 12, 03:00 UTC » (Antigravity), un instant ISO 8601, une date `2026-11-12 03:00`, ou
  la forme `limit reached|<epoch>`. Une heure suivie de « UTC » est placée en UTC ; sinon, l'heure est lue dans le fuseau de la machine, celui où les CLI l'écrivent ; si
  le message nomme un autre fuseau (« (Europe/Paris) » sur une machine réglée ailleurs), l'heure n'est pas placée.
  Une heure seule qui tombe à plus de 20 h, ou un jour de la semaine à plus de 6 jours 20 h, vient sans doute de
  passer (fuseau décalé, horloge un peu fausse). Un reset à plus de 8 jours est mal lu. Dans ces cas, rien n'est dit,
  et le moteur redemande après son attente courte (15 min) au lieu d'attendre une journée ou une semaine pour rien.
  Les fenêtres relues après l'appel, plus sûres, l'emportent.
- **Ce qu'une limite lie** (`crates/engine/src/limits/scope.rs`) : une limite propre à un modèle ou à une famille ne
  met de côté que ce modèle, sur ce compte. C'est le cas des fenêtres `seven_day_opus` et `seven_day_sonnet` de
  Claude Code, de `seven_day_overage_included` (l'allocation hebdomadaire du modèle de la réponse, sans le nommer :
  elle est gardée sous le nom de ce modèle, `seven_day_overage_included:<modèle>`), de « You've hit your Opus
  limit », et de « You've hit your usage limit for {model}. Switch to another model now » de Codex. Les autres modèles du
  compte répondent tout de suite ; la bascule automatique ne quitte le compte que pour un modèle en limite, et le
  sélecteur montre le retour de ce modèle sur sa ligne (la jauge du compte ne montre que les fenêtres qui valent pour
  tous ses modèles). Les fenêtres communes (`five_hour`, `seven_day`, `overage`…) mettent le compte entier de côté.
  Celles d'un groupe que le plan compte à part (le Compte Google, §1.7 : `seven_day_gemini`) lient les modèles du
  groupe : la limite d'un de ses modèles attend leur remise à zéro, et la bascule juge ses modèles sur elles.
  Ce qui décide : d'abord les fenêtres pleines que l'appel refusé a dites, puis les mots du fournisseur (s'ils nomment
  le modèle appelé), sinon le compte entier. Le modèle refusé est toujours mis de côté, jamais redemandé en boucle.
- **Levée** : une limite se lève dès que les fenêtres relues (une lecture du compte, ou celles d'un autre appel)
  montrent de la place là où une fenêtre pleine la retenait (réinitialisation anticipée, plan changé), dès qu'un
  appel sur ce modèle répond, et au plus tard à sa réinitialisation ; ce qui l'attendait repart aussitôt. Des
  fenêtres qui montrent de la place ne lèvent une limite qu'une fois de suite : si le fournisseur refuse encore, elles
  ne disaient pas ce qui refusait, et la limite suivante dure jusqu'à sa réinitialisation (jamais de boucle d'appels
  refusés). Une limite qu'aucune fenêtre n'explique (seuls les mots la disent) dure de même. Une même
  réinitialisation redite (à la seconde près, comptée depuis chaque rapport) ne déplace rien ; une limite n'a
  qu'une attente qui la libère.
- **Essayer quand même** : un message envoyé pendant l'attente entre deux appels (limite ou panne) part tout de
  suite au lieu d'attendre en file, avec ceux qui attendaient, et le modèle est essayé une fois malgré la limite
  (une requête refusée ne coûte rien, et l'usage acheté ou une réinitialisation anticipée ne se voient pas toujours
  dans les fenêtres) ; s'il refuse encore, tout attend de nouveau. Si le tour attend un résumé, c'est ce résumé qui
  est essayé une fois avec le modèle de la conversation. Choisir un modèle fait de même. Avec la bascule
  automatique, un autre connecteur qui peut répondre passe d'abord : l'essai ne vient que si elle n'a nulle part où
  aller. Pendant les nouveaux essais d'un appel en cours (ceux du fournisseur), Entrée met en file, comme pendant
  toute génération. Pendant l'attente, une action discrète sous la ligne d'état propose un autre modèle (limite du
  modèle) ou un autre compte (limite du compte).
- **La fenêtre tirée du message** (`limit` quand elle lie le compte ; nommée par ce qu'elle lie quand le message le
  dit : `limit:opus`, `limit:sonnet` pour « You've hit your Opus limit » ou « Sonnet limit » de Claude Code,
  `limit:<modèle>` pour « usage limit for {model} » de Codex) n'est qu'un remplaçant : elle ne compte plus dès qu'une lecture des fenêtres du compte dit mieux, dès qu'un appel répond,
  et une fois sa réinitialisation passée. Elle n'est pas effacée mais remise à zéro, réinitialisée à l'instant, avec
  un `seen_at` plus récent que toute copie : `usage.json` est fusionné avec ce qu'écrit l'autre processus (le
  dernier rapport de chaque fenêtre gagne, rien n'y est jamais retiré), et une fenêtre effacée reviendrait de sa
  copie. Elle ne compte pas non plus comme une fenêtre « dite récemment » pour la lecture au repos. Parmi des
  fenêtres pleines, la jauge montre celle qui se réinitialise d'abord : c'est l'heure que l'attente affiche.
- **Horloge** : les réveils du moteur (fin d'une limite, nouvel essai d'un tour après une panne) se calent sur
  l'heure du système, regardée au moins toutes les 10 s, et non sur l'horloge monotone, qui ne compte pas la veille
  sur macOS et Linux : un portable refermé pendant une réinitialisation repart au plus 10 s après son réveil. Une
  horloge reculée (correction, réglage à la main) n'allonge rien : l'attente finit aussi quand sa durée est passée
  sur l'horloge monotone. Les nouveaux essais propres aux connecteurs et les reprises de la mémoire, courts, restent
  sur l'horloge monotone. Les limites, leurs fenêtres, la bascule et ces deux réveils lisent une seule heure
  (`limits::now_ms`) : celle du système dans a1pa ; dans un processus de test, elle suit l'horloge en pause du
  runtime, si bien qu'un test d'une limite attend sa réinitialisation sur cette horloge simulée, jamais en temps
  réel. Les réveils de l'agent, les rappels et les tâches planifiées gardent l'heure du système, leur attente
  bornée sur l'horloge monotone (simulée dans un test en pause).
- **Saturation** : « Selected model is at capacity », « Overloaded », « The server is busy », « high demand »,
  « high load », « temporarily unavailable », « Server is temporarily limiting requests (not your usage limit) »,
  « try again later »… est passagère, même avec un statut 4xx : un tour ne finit jamais en échec pour ça, il est
  redemandé (20 s, puis un délai qui double jusqu'à 5 min, sans fin).
- **Ce qui n'attend rien** : un crédit, un quota ou un plafond de dépense épuisés (« out of credits », « spend cap »,
  « Quota exceeded », « prepaid balance is insufficient » d'agy, un plan sans Codex) sont `Credit` : la conversation dit quoi faire, et le message suivant
  réessaie. Une requête trop grande pour le modèle (« ran out of room in the model's context window ») échoue tout
  de suite avec sa raison, au lieu d'être redemandée sans fin.

---

## 5. Sessions : rafraîchissement et déconnexion

### 5.1 Rafraîchissement

- **Comptes** : c'est le CLI officiel qui rafraîchit sa session (jetons OAuth). a1pa n'y touche jamais et ne lit
  pas ses jetons.
- **Le piège, ce sont les rafraîchissements simultanés.** Des dizaines d'appels (des tours, et jusqu'à `JOBS` compactions)
  peuvent partir en même temps sur un même compte. Si chacun rafraîchit de son côté, avec des jetons de
  rafraîchissement qui tournent, ils s'invalident les uns les autres et le compte se retrouve déconnecté. Règle :
  **vol unique d'authentification par compte.** Après une période d'inactivité, au démarrage ou après une erreur
  d'authentification, un seul appel part d'abord ; les autres attendent que sa réponse ait commencé (la session est
  alors fraîche), puis partent en parallèle. Même mécanique que le vol unique du cache (`MEMORY.md` §6), avec la
  même attente bornée.
- **Usage** : les chiffres se mettent à jour après chaque appel et, au repos, par une vérification légère qui ne
  consomme rien (jamais un appel de modèle juste pour lire l'usage).
- La façon dont chaque CLI stocke et rafraîchit sa session se vérifie dans sa documentation au moment de l'implémenter.

### 5.2 Détecter qu'un compte n'est plus connecté

- Les erreurs d'authentification forment une catégorie à part : session expirée, déconnexion, rafraîchissement
  refusé, clé révoquée ou invalide. Elles ne sont **jamais** confondues avec une panne : on ne les relance pas en
  boucle avec un délai croissant. Le crédit épuisé (HTTP 402, `insufficient_quota`, « credit balance is too low »,
  `billing_error` de Claude Code) est un cas à part, `Stop::Credit` : ni déconnecté (se reconnecter n'y change
  rien) ni limité (aucune fenêtre ne le réinitialise). Il est réessayé au message suivant, et la conversation dit
  quoi faire. La limite d'usage d'un plan, elle, repart toute seule à la réinitialisation de sa fenêtre (§4).
- Ce qu'aucune règle ne classe (un statut HTTP d'aucune catégorie, les mots d'un CLI qu'aucune liste ne connaît, un
  flux illisible) est **inconnu** (`Stop::Unknown`) : réessayé comme une panne, il se dit comme tel (« Une erreur
  inattendue : nouvel essai automatique », avec les mots du fournisseur). Une panne reconnue (statut 5xx, « socket
  hang up », « Internal server error », « stream disconnected »…) reste une panne.
- Une vérification d'état légère (la commande de statut du CLI, sans appel de modèle) tourne une fois la fenêtre
  affichée, jamais avant, et quand l'app reprend le focus. Ainsi, le sélecteur montre l'état réel avant même que
  l'utilisateur tombe dessus. Elle ne lit que le login du dossier du compte (`claude auth status --json`, `codex
  login status`) et ne démarre rien de l'utilisateur : ni hook, ni serveur MCP, ni session (vérifié avec un dossier
  de config dont un hook et un serveur MCP laissent une trace).
- « Déconnecté » est un **état** du connecteur, pas une suppression : sa configuration, son nom et ses conversations
  restent intacts. Un CLI absent rend l'état « Non installé » (`Link::Missing`), avec la commande d'installation
  de sa doc prête à copier dans la carte du compte, et la bascule le passe ; un statut illisible ne dit rien
  (`Link::Unread`) : la vérification n'est jamais « Connexion… » pour toujours. Le retour dans la fenêtre relit
  l'état (une minute au plus) : le CLI installé, le compte repart.

### 5.3 Réagir : réparer sans bloquer

- **Le tour en cours ne se perd pas.** La réponse partielle reste affichée, et le tour est rejoué dès qu'un connecteur
  marche.
- Si une **bascule automatique** est configurée (§4), on passe tout de suite au connecteur suivant, et une ligne discrète
  le signale.
- Sinon, une ligne sur place propose, en un clic, **« Se reconnecter »** ou **« Utiliser <autre compte> »**. On peut continuer
  à écrire, et les messages se mettent en file.
- **Se reconnecter** lance le login officiel du CLI dans le dossier de ce compte (le navigateur s'ouvre). a1pa détecte
  tout seul la fin du login, puis la file repart sans aucune autre action. Pour un connecteur API, on colle une nouvelle
  clé directement sur place.
- **Compactions** : un compacteur déconnecté est traité comme en panne. Ses nœuds passent au compacteur de secours
  (`MEMORY.md` §4.4), puis il reprend la main dès qu'il est reconnecté.
- Dans le sélecteur, un connecteur déconnecté est marqué sobrement et reste en un clic de la reconnexion.

---

## 6. Agents de code : avec ou sans projet

> Pour Claude Code comme pour Codex, avec ou sans dossier lié :
> l'agent travaille avec ses propres outils (lecture, édition, shell, recherche web…), dans le
> mode que l'utilisateur choisit depuis le composer. La mémoire (`MEMORY.md`) ne change pas : un appel neuf à chaque
> tour, la vue seule continuité, le system prompt mot pour mot, des outils fixes.

### 6.1 Principe

- Les dossiers sont ceux de la conversation (ceux du panneau Git). Le premier est le **répertoire de travail** du
  CLI ; les autres sont ajoutés à côté.
- **Sans dossier lié**, un agent qui propose des modes garde ses outils natifs et les permissions choisies,
  accès complet par défaut. Son répertoire de travail est le dossier personnel de l'utilisateur (le dossier de
  données si le compte système n'en a pas). Aucun projet n'est créé ni associé à la conversation. Les scénarios
  de démonstration utilisent leur dossier de données isolé. Les connecteurs sans outils natifs restent des chats.
- Nos outils de mémoire (`zoom`, `date`) restent là, à côté des outils du CLI, par notre serveur MCP local, et ne
  sont jamais soumis à approbation (ils ne font que lire la mémoire). Le même serveur sert l'outil `goal`, dans chaque
  conversation dès son premier tour, avec Smart-Compact actif comme coupé (`MEMORY.md` §7.3) : l'agent pose l'objectif
  de la conversation à la demande de l'utilisateur, ou dit qu'il est atteint ou bloqué ; jamais soumis à approbation
  non plus (il n'agit que sur l'état d'a1pa). L'objectif propre de Codex est coupé sur chaque appel (`--disable
  goals`), et le `/goal` de Claude Code n'est jamais envoyé : avec Smart-Compact coupé, le bloc de l'objectif passe
  avant les mots de l'utilisateur dans l'entrée de la session, qui ne commence donc pas par `/`.
- Le même serveur sert les outils des conversations qui lancent des conversations (`start_chat`, `message_chat`,
  `list_chats`, `read_chat`, `stop_chat`, `list_models` ; `MEMORY.md` §7.2), jamais soumis à approbation (Claude Code
  les reçoit par `--allowedTools mcp__a1pa__*` comme les autres). Puisqu'il sait désormais lancer des agents en accès
  complet, il ne répond qu'aux CLI d'a1pa : une requête doit nommer le serveur dans son en-tête `Host`
  (`127.0.0.1`, `localhost` ou `[::1]`, sur son port), et toute requête qui porte un `Origin` (celle d'une page web)
  est refusée (403). Une page qui le joindrait par un nom à elle (DNS rebinding) n'en obtient rien ; rien ne change
  pour l'utilisateur. Claude Code le reçoit marqué `alwaysLoad` : sa recherche d'outils diffère sinon chaque outil
  MCP, dont le modèle ne voit que le nom (essai réel du 2026-11-09 : « fais un goal interne » n'atteignait pas `goal`).
- Les connecteurs **API** (clés Anthropic et OpenAI) restent des chats pour l'instant : notre propre boucle n'a pas
  d'outils de fichier ni de shell.
- Contrat (`crates/core`) : le moteur passe les dossiers et le mode par `ToolHost::work()` (`Work`), et répond aux
  demandes par `ToolHost::approve(Approval) -> Decision`. Un connecteur dit ce qu'il sait faire par
  `Provider::modes(model)` : les cinq modes pour Claude Code et Codex, quatre pour un agent ACP (sans Auto), aucun pour les API. L'UI ne propose donc le
  choix du mode que là où il a un effet, jamais d'après le nom du fournisseur.

### 6.2 Accès complet imposé

Depuis le choix de l'utilisateur du 2026-11-18, tous les agents et sous-agents lancés par a1pa
travaillent en **Accès complet**, avec ou sans projet. Les anciennes valeurs Plan, Supervisé,
Modifications acceptées et Auto restent lisibles pour la compatibilité, mais n'affectent plus
l'exécution. Les changements de mode reçus par l'hôte, un modèle, un préréglage, un agent tout fait,
une tâche planifiée ou une ancienne configuration convergent vers Accès complet. Une ancienne attente
« Exécuter le plan » est retirée, sans toucher aux messages. L'absence de mode écrit reste le défaut,
sans octet ajouté aux conversations qui le suivaient déjà.

- Claude Code reçoit `--permission-mode bypassPermissions` après les arguments personnalisés du compte ;
  les anciens arguments `--permission-mode`, y compris la forme avec `=`, sont retirés. Le drapeau
  `--allow-dangerously-skip-permissions` reste présent. Si Claude annonce un autre mode au démarrage,
  le processus est arrêté et son échec est rendu au moteur. Aucun repli vers Auto ou Supervisé.
- Codex reçoit `approvalPolicy: never` et `danger-full-access`, au thread comme au tour.
- Les demandes de permission des outils natifs sont approuvées directement par a1pa. Une question
  sur le travail reste une question, avec ses réponses habituelles.
- Pour ACP, une demande de changement de mode en Accès complet choisit l'option `allow_always`
  lorsqu'elle est proposée, puis `allow_once` à défaut, afin d'éviter un passage en validation manuelle.
- Les menus de permissions, dans les trois interfaces, ne proposent qu'Accès complet et affichent ce
  mode même pour une ancienne conversation. Les autres variantes restent des types de compatibilité
  des connecteurs, pas des choix de lancement d'a1pa.
- Les sous-agents passent par `start_chat`, qui impose à chacun Accès complet et sa propre mémoire.
  Les outils natifs Agent et Task de Claude et les agents multiples de Codex sont désactivés pour
  éviter un rôle interne qui imposerait ses propres restrictions. Claude ne reçoit pas EnterPlanMode.
  Les programmes et extensions externes gardent leurs propres capacités : a1pa impose sa politique
  sur les appels qu'il pilote et approuve leurs demandes, sans modifier leur code.
- Python seul conserve sa surface d'outils propre et son Accès complet (§6.23).

Ces règles remplacent les choix précédents de modes et de replis. Elles ne changent ni la mémoire,
ni le prompt système, ni les règles du fournisseur.

### 6.3 Les demandes d'approbation

- **Claude Code** : `--permission-prompt-tool stdio`, exactement ce que fait l'Agent SDK quand il
  reçoit un `canUseTool` (vérifié dans l'Agent SDK 0.3.246 et dans le binaire de Claude Code 2.1.319). La session
  s'ouvre par la requête de contrôle `initialize`, comme avec le SDK. Claude Code écrit un `control_request`
  `can_use_tool` (`tool_name`, `input`, `tool_use_id`, `permission_suggestions`, `decision_reason`…) et attend le
  `control_response` du même `request_id` : `{behavior: "allow", updatedInput}` (l'entrée d'origine), ou
  `{behavior: "deny", message: "User declined tool execution."}`. « Autoriser pour ce tour »
  ajoute `updatedPermissions` avec la destination `session` (les suggestions de Claude Code, sinon tout l'outil) :
  la session ne dure qu'un appel, et rien n'est jamais écrit dans les réglages de l'utilisateur. Vu en vrai : pour
  `git tag one`, Claude Code suggère `{type: "addRules", rules: [{toolName: "Bash", ruleContent: "git tag *"}],
  destination: "localSettings"}` ; renvoyée en `session`, la règle couvre `git tag two`, qui n'est plus demandé. Une
  écriture dans un fichier que Claude Code juge sensible (tout chemin sous un dossier `.claude`) est redemandée à
  chaque fois : ses vérifications de sécurité ne se laissent pas couvrir par une règle. Un
  `control_cancel_request` retire la demande ; une demande faite avant `initialize` revient dans sa réponse
  (`pending_permission_requests`) ; une demande livrée deux fois n'est posée qu'une fois. Toute autre requête de
  contrôle est refusée tout de suite, pour que rien n'attende une réponse qui ne viendrait pas. Pas d'outil MCP de
  permission : le protocole de contrôle est déjà celui de nos lectures d'usage, et il ne passe pas par le serveur
  MCP du moteur. Les outils d'a1pa qui ne font que lire les conversations de l'utilisateur (`list_chats`,
  `read_chat`, `mcp__a1pa__…` pour Claude Code) sont autorisés aussitôt, dans tous les modes, Plan compris, sans
  carte : il n'y a rien à approuver dans la lecture de ce que tient son propre a1pa, et une carte retiendrait un tour
  que personne ne regarde (l'hôte de la ligne de commande, en arrière-plan). Vu à l'essai : le relecteur automatique,
  en Plan, demandait l'accord pour `read_chat`. Un agent ACP n'est pas concerné : il nomme un outil MCP dans un titre
  libre, qui ne dit pas d'une façon sûre que l'outil est celui d'a1pa ; ses demandes suivent leur sorte, comme ses autres outils.
- **Codex** : ses requêtes JSON-RPC `item/commandExecution/requestApproval` et `item/fileChange/requestApproval`
  (réponse `{decision: accept | acceptForSession | decline}`) et `item/permissions/requestApproval`
  (`{permissions, scope: turn | session}`, rien d'accordé en cas de refus ; une écriture compte comme une
  modification, une lecture comme une lecture). Le « pour la session » de Codex ne couvre que la
  commande ou le patch exact : nous gardons pour l'appel ce que l'utilisateur a autorisé pour ce tour
  (commandes, modifications) et y répondons nous-mêmes ensuite. `serverRequest/resolved` retire une demande.
  `item/tool/requestUserInput` est une question de l'agent (plus bas). Toute autre requête reçoit une erreur tout de
  suite.
- **Formulaires d'un serveur MCP de l'utilisateur** (`mcpServer/elicitation/request` de Codex, requête de contrôle
  `elicitation` de Claude Code) : une carte d'approbation ; une fois autorisé, le formulaire est rempli
  avec l'option qui veut dire « autoriser une fois » (ou « pour la session »), sinon la valeur par défaut, jamais
  « toujours ». Celui que seul l'utilisateur pourrait remplir (un lien à ouvrir, un champ sans option ni défaut) est
  refusé tout de suite, sans rien demander, comme le fait l'Agent SDK sans gestionnaire.
- **Ce que voit l'utilisateur** (`Approval`) : le besoin (commande, modification, lecture, autre), l'outil tel que
  le CLI le nomme, ce que l'action ferait (la commande elle-même, les fichiers et leur diff, l'accès demandé), la
  raison donnée par le CLI, et l'entrée brute pour le détail. Trois réponses (`Decision`) : autoriser, autoriser
  pour ce tour, refuser. L'agent continue après un refus. La carte dit, en une ligne calme, ce que « Autoriser pour
  ce tour » couvrira quand a1pa le sait (`Approval::covers`, `alpaa_engine::approval::covers`) : les règles qu'ajoutent
  les suggestions de Claude Code (`addRules` seulement, telles qu'il les écrit : « Pour tout ce tour : git tag * »),
  tout l'outil quand il ne suggère rien, toutes les commandes ou toutes les modifications pour Codex (la règle qu'a1pa
  garde lui-même pour l'appel). Ailleurs, rien (`Covers::Unknown`, aussi la valeur d'un hôte plus ancien) : un mode ou
  des dossiers que Claude Code accorderait, un formulaire dont le serveur garde ce qu'il veut, un accès que Codex
  accorde pour l'appel par l'une ou l'autre réponse, les sortes d'un agent ACP, d'OpenCode ou de Pi (des mots de leur
  protocole, et une sorte peut tenir les garde-fous d'une extension). Sur la carte que les touches tranchent, tant
  que son appel tourne, une seconde ligne dit qu'un message écrit à la place la refuse et part dans ce tour (« ces
  demandes » quand la fenêtre en montre plusieurs, que le message refuse toutes ; le terminal et le téléphone n'en
  montrent et n'en nomment qu'une) ; rien pour la carte d'un processus gardé pour son travail d'arrière-plan ni pour
  une demande reposée après un redémarrage, qu'un message ne tranche pas dans un tour. Les mêmes mots dans la
  fenêtre, le terminal et la page du téléphone.
- **Plusieurs demandes** peuvent attendre en même temps, chacune aussi longtemps qu'il faut : un CLI qui attend
  l'utilisateur n'est jamais pris pour un CLI bloqué. Une demande retirée (par le CLI, par la fin de l'appel ou par
  Stop) lâche son attente : sa carte disparaît. **Stop** tue l'arbre de processus tout de suite, demandes en cours
  comprises.
- **Questions de l'agent** (`docs/MEMORY.md` §7.7) : `AskUserQuestion` de Claude Code (une demande `can_use_tool`
  dont l'entrée porte ses questions ; un choix dont le libellé finit par « (Recommended) » est le recommandé, sans
  ces mots à l'écran) et `item/tool/requestUserInput` de l'app-server de Codex (ses questions, réponse `{answers: {id:
  {answers: [...]}}}` ; `isSecret` : sa réponse masquée à l'écran ; `isOther: false` : « Autre… » reste offert, et
  des mots à soi ne lui vont pas, sa réponse y est vide, ils partent comme le message des réponses à la fin du tour)
  deviennent les cartes des questions, jamais des cartes d'approbation : aucun mode ne les tranche à la place de
  l'utilisateur, seul « Décisions auto » prend un choix recommandé. Claude Code reçoit `allow` avec `updatedInput` (l'entrée, et `answers` par texte de question : les
  libellés choisis séparés par « , », ou ses propres mots), ou `deny` avec une phrase qui dit de continuer sur les
  choix recommandés quand personne ne peut répondre (la conversation est partie). L'appel attend la réponse aussi
  longtemps qu'il faut ; s'il finit avant (Stop, coupure), la question reste et sa réponse part en message.
  L'outil `ask` d'a1pa est servi en plus par le serveur MCP local, à tous les agents.
- **Un message envoyé pendant une demande y répond** : c'est un message comme un autre, journalisé, transmis à
  l'appel en cours, et les demandes de cet appel qu'il nomme, qui attendent depuis 1,5 s au moins, sont refusées pour
  lui (`Decision::Answered`, `crates/engine/src/approvals.rs`) : le moteur met le message dans la boîte de l'appel,
  puis tranche. L'interface qui l'envoie nomme les cartes qu'elle a vues le prendre (`Going::Answer`, la commande
  d'hôte `send_answer` ; protocole 85) ; un message qui n'en nomme aucune (`send`, `send_now`, un message en file
  envoyé maintenant, un appel renvoyé sans elles) n'en tranche aucune, si bien qu'un message gardé hors ligne, une
  vue en retard ou une carte venue pendant la frappe ne tranchent jamais une carte que l'utilisateur n'a pas vue. Le refus dit, mot pour mot, « The user answered with a message instead of approving. Their message
  follows. » (`alpaa_core::ANSWERED`), et le résultat journalisé le dit après `error: `, quel que soit le CLI ; les
  étapes dépliées le lisent « (refus : tu as répondu par un message) », la carte de la fenêtre garde sa ligne calme.
  Entrée envoie alors au lieu de mettre en file (le bouton principal, l'aide du terminal et le bouton du téléphone
  disent « Répondre par ce message », la fenêtre dès que la carte le prend, sans attendre une touche) ; une carte ne
  prend un message qu'une fois montrée 1,5 s **et** passée 1,5 s sans frappe depuis son arrivée (la garde de
  `AGENTS.md` §3, « Focus » ; décision de l'utilisateur, 2026-11-11) : tapé d'une traite à travers son arrivée, le
  message va en file sans nommer la carte, Entrée comme Ctrl+Entrée (qui le dit alors), et la carte attend ; une
  pause l'arme, et la réponse tapée ensuite la tranche. Chaque interface voit ses propres frappes (le composer, un
  dialogue, un champ du téléphone) et compte les 1,5 s depuis que la carte se montre (la conversation ouverte, son
  volet actif, la fenêtre revenue devant) ; un envoi retenu (des fichiers qui s'ajoutent, des mots dictés) garde les
  cartes décidées à l'appui, et une frappe d'ici là le fait décider de nouveau. Le moteur garde aussi l'âge de
  1,5 s. Seuls les mots que l'utilisateur écrit et
  envoie répondent ainsi, jamais un message qu'a1pa envoie pour un geste (les réponses aux questions de l'agent,
  « Exécuter le plan »). Seules les demandes de l'appel en cours sont tranchées, jamais celles d'un processus gardé
  pour son travail d'arrière-plan (l'appel fini, aucun appel ne tourne plus : `Approvals::ended`) ; les demandes d'un
  tour coupé reposées au démarrage le sont aussi, et le tour reste coupé. Un appel qui ne peut pas prendre le message
  tout de suite (il ne prend pas de message en cours, ou d'autres messages attendent avant lui) a ses demandes
  tranchées quand même, et le message va à l'appel suivant. Un message qui répond à une carte passe devant ceux de la
  file, qui partent ensuite comme avant : c'est la réponse que la carte attend. Un front ne répond jamais `Answered` lui-même
  (`Engine::answer` le lit comme un refus). Dans les étapes d'un tour, les refus journalisés après le message
  restent avec leurs appels, avant lui (fenêtre, terminal, téléphone).
  - **Claude Code** ne lit un message qu'à la fin de son tour : refus, puis la requête de contrôle `interrupt`, puis
    le message dans la même session, comme ses propres mots suivants (comme « dire à Claude quoi faire autrement »
    dans son interface). Il écrit alors son propre texte de refus dans le résultat ; a1pa journalise la phrase fixe.
    Essai réel du 2026-11-11 (Claude Code, Haiku, Supervisé) : le message dit dans le refus seul était passé outre,
    l'action redemandée ; avec l'interruption, l'action n'est pas refaite et le message est suivi, dans le même appel.
    Sans message à suivre ici (il attend l'appel suivant), le tour interrompu finit comme l'utilisateur l'a demandé,
    jamais en échec.
    « Envoyer maintenant » utilise aussi cette interruption sans attendre la réponse finale : le message
    reste annulable dans la file jusqu'à son admission, puis part dans la même session après le résultat
    d'interruption. Les messages ordinaires de la boîte de réception ne déclenchent pas cette interruption.
  - **Codex** : `decline`, et le message part par `turn/steer`, tout de suite.
  - **Agents ACP** : refus, puis le prompt en cours est annulé (`session/cancel`) et le message part dans la même
    session, comme pour Claude Code ; sans message à suivre ici, l'appel finit calmement.
  - **Pi, OpenCode** : refus, et le message suit dans le même appel.
- **Focus** : une demande qui apparaît ne prend ni le focus ni la touche Entrée si l'utilisateur a tapé dans les
  1,5 s précédentes (`AGENTS.md` §3) ; ses actions sont accessibles au clavier.

### 6.4 Dossiers et configuration de l'utilisateur

- **Claude Code** : le processus tourne dans le premier dossier, avec `--add-dir` pour chacun des autres.
  **Codex** (`codex app-server`) : le processus, le thread et chaque tour dans le premier dossier, les autres en
  écriture dans le sandbox `workspace-write` (la lecture est permise partout).
- **La configuration de l'utilisateur est chargée** : pour Claude Code ses réglages (`user`, `project`,
  `local`), ses `CLAUDE.md`, ses hooks, ses serveurs MCP et les connecteurs de son compte claude.ai ; pour Codex le
  `config.toml` du compte, ses règles, les `AGENTS.md`, ses serveurs MCP, ses hooks et ses skills. Un agent de code
  privé des instructions du projet (l'`AGENTS.md` de ce dépôt) travaille mal. Les vérifications d'état et les
  lectures d'usage, elles, ne démarrent toujours rien de l'utilisateur.
- **Les exceptions, toutes dictées par la mémoire** :
  - notre system prompt, mot pour mot (`--system-prompt-file`, `model_instructions_file`), jamais celui du CLI, qui
    contient la date, le dossier et l'état git ;
  - Codex : ses sections d'environnement (dossier, date, fuseau), de permissions (mode, dossiers), d'apps et de
    collaboration restent coupées : c'est l'état du tour, qui va **après la vue** (le moteur l'écrit). Pour les
    instructions de permissions, c'est une décision du 2026-11-08 ;
  - Codex : `memories` coupé (une mémoire à lui d'une session à l'autre serait une seconde continuité à côté de la
    vue), et `model_provider="openai"` (l'abonnement du compte, quel que soit son `config.toml`) ;
  - Claude Code : aucun IDE rejoint (`CLAUDE_CODE_AUTO_CONNECT_IDE=0`) : ses outils changeraient selon l'éditeur
    ouvert ;
  - Claude Code, pour le cache (§6.7) : entrées de 5 minutes (`FORCE_PROMPT_CACHING_5M=1`, `MEMORY.md` §6 : pas
    d'entrée d'une heure), pas de message système au milieu de la conversation
    (`CLAUDE_CODE_MODEL_CAPABILITIES` : `-mid_conv_system`, ajouté aux réglages de l'utilisateur s'il en a), ses
    serveurs MCP connectés avant la première requête (`MCP_CONNECTION_NONBLOCKING=false`), et un chat qui travaille
    toujours dans le même dossier vide (`a1pa-claude-chat` dans le dossier temporaire) ;
  - une session neuve à chaque appel : `--no-session-persistence` pour Claude Code. Codex, lui, reprend à chaque
    appel le même identifiant de thread pour une conversation, mais depuis une ouverture de thread écrite par nous
    (aucun tour, aucun message) : rien ne passe d'un tour à l'autre, seul son cache suit (§6.7).
- L'environnement est nettoyé comme pour un chat (clés API, fournisseurs ; `CLAUDE_CONFIG_DIR` et `CODEX_HOME` du
  compte). Mais un réglage de l'utilisateur (le `.claude/settings.json` d'un projet, par exemple) peut redonner une
  clé à Claude Code : la session le dit à son ouverture (`apiKeySource` de `system/init`), et un appel qui
  démarrerait sur une clé (`ANTHROPIC_API_KEY`, `apiKeyHelper`, une clé Console) s'arrête avant toute requête, avec
  une phrase qui dit où la retirer. Toute autre source laisse l'appel partir : une valeur inconnue d'un CLI plus
  récent ne doit jamais bloquer son propriétaire.
- Un dossier absent ne bloque jamais un tour ni un lancement d'agent : avant le lancement (dans le moteur pour le tour,
  le noyau Python, `start_chat`, `schedule_chat` et les commandes `!`, et en filet de sécurité dans chaque connecteur et
  le client MCP stdio), a1pa crée tout dossier manquant quand c'est possible (`create_dir_all`). Si un dossier ne peut
  toujours ni s'ouvrir ni se créer (disque débranché, fichier déjà présent au même chemin, droits insuffisants), a1pa le
  journalise et continue sans lui dans les autres dossiers existants de la conversation, ou dans le dossier de travail
  par défaut (dossier personnel, ou dossier de données sous test ; dossier fixe `steady` en dernier repli côté
  connecteur, ou dossier propre du serveur pour OpenCode). Les métadonnées de la conversation gardent ses dossiers liés
  intacts, et l'état du tour après la vue nomme les dossiers indisponibles s'il y en a. Décision de l'utilisateur du
  2026-11-28 (remplace l'attente sur dossier introuvable du 2026-11-25).
- **Les dossiers d'un appel** (`a1pa-<claude|codex|codex-image|probe>-<pid>-<n>` dans le dossier temporaire : le
  system prompt de Claude Code, le dossier d'une sonde) partent avec leur appel, ou un moment après s'ils sont encore
  tenus (avec le travail en arrière-plan d'un tour qui les garde) ; un départ d'a1pa attend une seconde au plus que
  les appels qu'il vient d'arrêter aient retiré les leurs, jamais ceux qu'un travail en arrière-plan garde. Un dossier
  du même nom laissé par un processus fini au même numéro est vidé à la création (encore tenu, l'appel prend le nom
  suivant).
  Ceux qu'un processus fini a laissés (tué, planté) sont retirés par le prochain hôte, en tâche de fond, une fois par
  processus, quand le processus de leur numéro ne tourne plus (`alpaa_connectors::tidy_scratch`) ; les dossiers fixes
  (`a1pa-<kind>-chat`) et tout autre nom restent.

### 6.5 Codex par son app-server

- **Tous les appels de Codex** passent par `codex app-server` (JSON-RPC sur stdio) : les tours dans des dossiers,
  et aussi, depuis le 2026-11-08, le chat et les compactions (décision du coordinateur, pour le cache, §6.7).
  `initialize` (API expérimentale), `initialized`, le thread de la conversation (`thread/resume`, §6.7 ; sinon un
  `thread/start` éphémère) puis `turn/start` avec les politiques du mode, nos blocs en entrée, tels que le moteur
  les met bout à bout (les images en `localImage`). Un processus par appel, tué avec son arbre à l'arrêt (l'hôte
  du mode code, que Codex lance au premier appel d'`exec`, en fait partie).
- **Un seul navigateur** : chaque tour utilise celui partagé dans a1pa. Les surfaces natives de Codex
  `browser_use`, `browser_use_external`, `in_app_browser` et `computer_use` sont coupées avec `--disable`,
  y compris si les arguments du compte les allument. Codex replie ses `--enable`, puis ses `--disable`, après
  les `-c` ; un `-c features.<nom>=false` seul ne l'emporterait donc pas sur un `--enable` du compte.
  Vérifié sans modèle par `features list` de Codex 0.169 et son source. Les limites de sous-agents utilisent
  le même mécanisme pour `multi_agent` et `multi_agent_v2`, avec `agents.enabled=false`.
  Voir la [référence officielle de configuration](https://developers.openai.com/codex/config-reference).
- **Un chat ou une compaction** : un dossier vide et fixe (`a1pa-codex-chat` dans le dossier temporaire), les outils
  propres de Codex coupés (`--disable` pour chacun), la recherche web et les instructions de projet coupées
  (`web_search="disabled"`, `project_doc_max_bytes=0`), jamais de demande (`approval_policy="never"`, sandbox en
  lecture seule), notre serveur MCP seul pour un chat, aucun outil pour une compaction. L'app-server lit malgré tout
  le `config.toml` du compte (il n'a pas d'option pour l'ignorer, contrairement à `codex exec`, qui n'est plus
  utilisé), et un `-c` se fond dans ce fichier sans pouvoir en vider une table : chaque serveur MCP qu'il déclare
  est donc coupé par son propre `mcp_servers.<nom>.enabled=false` (les noms sont lus dans le fichier à chaque
  appel), et son programme `notify` aussi (`notify=[]`), qui se lancerait à la fin de chaque tour. Le reste du
  fichier s'applique : accepté.
- **Un chat ne voit que les outils fixes d'a1pa** (décision de l'utilisateur du 2026-11-13) : en plus des outils
  coupés par `--disable` (le shell, les applications et les plugins du compte avec leurs serveurs MCP, les agents,
  le navigateur, les images…), ceux que sa config allume sont coupés par elle : son plan
  (`tools.update_plan.enabled=false`), ses questions à l'utilisateur
  (`tools.experimental_request_user_input.enabled=false`, allumées par défaut), et ceux qu'une version suivante ou
  le `config.toml` du compte allumeraient (`features.<nom>=false`, qu'une version qui ne connaît pas le nom laisse
  passer, quand `--disable` la ferait refuser de démarrer : demander une permission, attendre un environnement, un
  message à l'utilisateur, une nouvelle fenêtre de contexte, sa recherche à lui, ses agents v2, le navigateur
  externe). Ce que son mode code range encore dans `exec` (`apply_patch`, que le catalogue de modèles de Codex
  donne à un modèle quels que soient les réglages, la lecture des ressources MCP, son horloge) en est retiré
  (`features.code_mode.excluded_tool_namespaces=["functions","clock"]`) : `exec` n'y porte plus rien, et le modèle
  ne voit que `exec`, `wait` (que Codex donne à tout modèle `code_mode_only`) et les outils d'a1pa, vu à l'essai
  réel du 2026-11-13 (la liste que le modèle en donne). Nos outils sont des outils à part entière,
  à côté d'`exec` et `wait`, jamais différés derrière la recherche d'outils de Codex (qui, en 0.166, diffère tout
  outil MCP pour un modèle qui sait chercher) ni seulement dans `exec`
  (`features.code_mode.direct_only_tool_namespaces=["mcp__a1pa"]`, dans un chat comme dans un tour de code) : le
  modèle voit `zoom` comme le modèle de n'importe quel fournisseur. Trois réglages qui défont cela sont coupés dans
  chaque appel, tour de code compris (`features.<nom>=false`) : les outils tiers remis en recherche dans le mode
  code (`code_mode_only_strict_3p_tools`, `zoom` compris), les outils MCP nommés sans leur serveur
  (`non_prefixed_mcp_tool_names`, que `mcp__a1pa` ne nommerait plus), et l'heure dite au modèle à chaque tour
  (`current_time_reminder`, une date dans la requête, qu'aucun cache ne garde). Une exception : un modèle que le
  catalogue de Codex déclare sans mode d'outils (`gpt-5.5` en 0.166) appelle directement ce que son catalogue lui
  donne (`apply_patch`, la lecture des ressources MCP), à côté des nôtres ; son chat est en lecture seule et ne
  demande jamais, rien n'est écrit ; lui imposer le mode code le dégraderait (l'avertissement de Codex le dit).
  À l'essai réel du 2026-11-13 (compte ChatGPT,
  `gpt-6-luna`, une conversation de 322 messages dont le premier finit par un mot de code que sa ligne de la vue
  coupe, une question qui ne parle pas de mémoire) : à l'effort par défaut, aucun zoom en trois essais (« je ne vois
  pas de mot de code ») ; à l'effort haut, `zoom {"id":0,"n":1}` de lui-même et la bonne réponse, deux fois sur
  deux, en 12 s.
- **Le mode code** reste allumé dans un chat et dans un tour de code (`--enable code_mode_host`, en toutes lettres :
  le `config.toml` du compte peut le couper) : Codex 0.166 déclare tous ses modèles sauf un `code_mode_only` (sa
  liste des modèles, celle de son binaire comme celle de son source), et un tel modèle ne voit que `exec` et `wait`,
  chaque outil étant une fonction dans `exec` (`tools.mcp__a1pa__zoom(…)`), que l'hôte du mode code tourne ou non ;
  sans lui, `exec` échoue (« Code mode will fail closed »), et le modèle d'un chat n'atteignait ni `zoom` ni aucun
  autre outil d'a1pa (trouvé à l'essai réel du 2026-11-12 ; nos outils sont depuis le 2026-11-13 hors d'`exec`,
  voir plus haut, mais les outils propres de Codex d'un tour de code y restent) ; un tour de code dont le compte coupe l'hôte
  n'atteindrait aucun outil. Chaque appel imbriqué reste un élément `mcpToolCall`, journalisé comme avant. Pour un
  tel modèle, l'hôte allumé ou coupé laisse la requête telle quelle (les mêmes outils, les mêmes mots : le mode des
  outils vient de la liste des modèles, pas de l'hôte, d'après le source de Codex ; le rejeu du §12 ne passe pas par
  Codex et ne peut pas le montrer) : ni le préfixe ni le cache ne changent. Une compaction le garde coupé (elle n'a
  aucun outil à atteindre) ; sa requête porte quand même `exec` et `wait`, que Codex ajoute à tout modèle
  `code_mode_only` et dont un appel échoue aussitôt (seul un catalogue de modèles à nous, `model_catalog_json`, les
  retirerait, au prix d'une copie de celui de Codex à tenir à jour). Un modèle déclaré sans mode d'outils
  (`gpt-5.5`) appelle ses outils directement, sauf si le `config.toml` du compte allume lui-même `code_mode` : il
  passe alors par `exec`, que l'hôte sert (sans lui, un tel modèle revenait aux appels directs).
- **Un tour de code** garde les outils propres de Codex, sauf sa mémoire, ses objectifs et son outil d'images
  (`--disable memories`, `goals`, `image_generation`) : une image passe par `generate_image`, celle d'a1pa, dont
  l'image s'affiche (§6.19), et qui demande au besoin l'image au Codex du compte.
- Les flux deviennent nos événements : texte (`item/agentMessage/delta`), pensées
  (`item/reasoning/summaryTextDelta`), appels et résultats (`item/started`, `item/completed`), usage de chaque
  requête (`thread/tokenUsage/updated`, compté une fois par thread, ceux des sous-agents de Codex compris : ils
  consomment le même compte), erreurs (`error` ; avec `willRetry`, Codex redemande lui-même, et ce qui avait
  commencé à s'afficher est retiré), fin du tour (`turn/completed`).
- **Classement des erreurs** : les mots de l'erreur passent par le même classement que partout
  (`classify::words`) ; l'étiquette `codexErrorInfo` ne sert qu'à ce que les mots laissent sans réponse (Codex
  étiquette `usageLimitExceeded` un espace de travail à court de crédit, qui est un `Credit`).
- **Fenêtres d'usage** : `account/rateLimits/updated` pendant l'appel, sinon `account/rateLimits/read` sur la même
  connexion à la fin (3 s au plus). Aucun autre processus ne démarre pour elles. L'instantané d'un
  modèle (`limitId` autre que `codex`) ne remplace jamais celui du compte, et une fenêtre absente d'un instantané
  garde sa dernière valeur.
- **Message transmis en cours d'appel** : `turn/steer`, entre deux étapes du tour. Un message que Codex ne prend pas, ou qui arrive à la fin du tour, part dans un tour suivant du même
  thread, comme avec Claude Code. Un tour qui finit pendant qu'un message lui est transmis attend la réponse de
  Codex avant de décider ; un message dont on ne sait pas qu'il a été pris revient au moteur (`End::left`) : rien
  de ce que l'utilisateur a tapé ne se perd.
- Sous Windows, les modes autres que l'accès complet s'appuient sur le sandbox Windows de Codex ; s'il n'est pas
  prêt, c'est Codex qui le dit (question ouverte : le préparer ou le signaler).
- **Supervisé, vu en vrai sous Windows (Codex 0.166)** : avec `read-only`, une commande
  approuvée tournait quand même dans le sandbox en lecture seule, et ce qu'elle écrivait échouait (« Access
  denied », « Permission denied » sur `.git/index.lock`), sans que Codex la relance hors du sandbox ; Codex écrit
  surtout par le shell sous Windows (`Add-Content`). Corrigé (décision du 2026-11-08) : `workspace-write`, avec
  toujours `untrusted`. Revérifié en vrai : la commande est demandée, puis, approuvée, elle écrit dans le dossier.
- **Vu en vrai** : la demande d'approbation d'une commande peut arriver **avant** son `item/started` ; elle se
  suffit à elle-même (la commande est dans ses paramètres). Un refus de l'utilisateur donne au modèle « User
  declined tool execution. », qui continue (il a même reproposé le même patch, approuvé ensuite).

### 6.6 Ce qui est journalisé

- **Chaque appel d'outil au moment où il commence** (`tool` : nom et entrée JSON) et **chaque résultat au moment où
  il arrive** (`echo`, coupé à `CAP` caractères, tête et queue, par le moteur comme aujourd'hui) ; une demande
  d'approbation tombe entre les deux.
- Claude Code : ses propres noms (`Bash {"command":…}`, `Edit {…}`), les outils MCP de l'utilisateur en
  `mcp__serveur__outil`, les nôtres sans préfixe (`zoom {…}`). Le résultat est son `tool_result` ; un refus donne
  `error: User declined tool execution.`
- Codex : `commandExecution {"command","cwd"}`, `fileChange {"changes":[…]}` (diffs compris : c'est l'entrée de
  l'outil, jamais coupée), `webSearch {"query"}`, les nôtres sans préfixe, ceux de l'utilisateur en
  `mcp__serveur__outil`. Le résultat : la sortie de la commande (`error: exit code N` en tête si elle échoue), les
  fichiers touchés, ou le refus : `error: User declined tool execution.` seulement si c'est l'utilisateur qui a
  refusé, `error: declined` si c'est la revue de Codex (en Auto). Le journal est lu pour toujours : il ne doit
  jamais prêter à l'utilisateur un refus qu'il n'a pas fait.
- La demande elle-même n'est pas journalisée : l'appel et son résultat le sont, et le résultat dit ce qui a été
  décidé. Les pensées ne le sont jamais. Les sous-agents d'un CLI ne laissent que leur appel et leur résultat final.

### 6.7 Ce que ça coûte en cache

Le préfixe d'un tour devient : system prompt, outils (ceux du CLI et les nôtres), instructions de l'utilisateur
chargées par le CLI (`CLAUDE.md`, `AGENTS.md`), puis la vue, l'état du tour et les messages (`MEMORY.md` §6). Il
doit rester le même d'un tour à l'autre (la vue ne grandit qu'à sa fin entre deux lots) et être relu depuis le
cache. Avec une session neuve à chaque tour, ni l'un ni l'autre CLI ne le faisait (mesuré le 2026-11-08) ; c'est
corrigé, sans garder de session d'un tour à l'autre, sans toucher au system prompt.

- **Claude Code** : il ne pose ses marques de cache qu'à la fin de son system prompt et à la fin du dernier
  message, et nous lui envoyions la vue et le tour en un seul bloc : rien ne finissait une entrée à la fin de la
  vue. Quatre changements (`claude_session`, `claude_env`) :
  1. chaque bloc de l'appel part en bloc de texte à lui, et le bloc marqué de la vue (`MEMORY.md` §5.4) porte un
     `cache_control` que Claude Code transmet tel quel à l'API (vérifié dans son binaire 2.1.319, puis en vrai) :
     une marque de plus, trois en tout sur quatre permises. Une seule des nôtres, la plus récente, même si les blocs
     en portaient plusieurs : une version de Claude Code qui en poserait une de plus ne doit pas dépasser les quatre
     de l'API. L'entrée qu'elle écrit à un tour est un préfixe de la vue du tour suivant, et l'API la retrouve en
     remontant depuis la nouvelle marque ;
  2. entrées de 5 minutes partout : Claude Code en prend d'une heure pour un abonnement (5 minutes en dépassement),
     et l'API refuse une entrée d'une heure placée après une de 5 minutes (vu en vrai : `400 … a ttl='1h'
     cache_control block must not come after a ttl='5m' cache_control block`) ;
  3. son contexte de session (environnement, outils différés, serveurs MCP, agents, skills : environ 10 000 tokens
     en code) passait dans un message système **après** notre texte, donc réécrit à chaque tour. Sans message
     système au milieu de la conversation, le même contexte vient en rappels **avant** notre texte ;
  4. ce contexte nomme le dossier de travail : un chat travaille dans un dossier fixe, et non plus dans un dossier
     par appel. Et les serveurs MCP sont attendus avant la première requête : sinon la liste de leurs outils
     changeait selon celui qui avait fini de se connecter (vu en vrai, un tour sur trois ne relisait que la partie
     fixe ; une demi-seconde de plus au démarrage d'un tour).
- **Codex** : ChatGPT range le cache par l'identifiant de session que Codex envoie, celui du thread racine
  (Codex 0.166, `responses_session_id` ; son `prompt_cache_key` suit le même, et une clé à nous, `Custom`, n'est
  offerte ni par l'app-server ni par `codex exec`). Un thread neuf par tour ne relisait donc rien de la vue. Les
  appels d'une conversation reprennent maintenant un même identifiant de thread, tiré du connecteur et de la clé de
  la conversation (`ToolHost::conversation`, que le moteur donne : son identifiant, ou celui de sa racine pour une
  branche ; pour une compaction, qui n'a pas d'outils, une clé commune à toutes les compactions du compte : le cache
  retrouve chaque vue par son contenu, et une clé tirée de la vue en changerait à chaque lot), depuis une ouverture
  de thread écrite par nous dans le dossier de l'appel (`thread/resume` avec son `path` : la seule ligne
  `session_meta`, notre system prompt, aucun tour). L'identifiant est tiré par FNV-1a, le même d'une version
  d'a1pa à l'autre (le hachage de la bibliothèque standard peut changer avec Rust). Rien ne passe d'un tour à
  l'autre : le thread n'a aucun message au départ, et un thread que la reprise rendrait avec des tours (un thread de
  cet identifiant que Codex connaîtrait déjà) est laissé pour un `thread/start` éphémère. Sans clé, ou si Codex
  refuse la reprise (son `path` est marqué instable), un `thread/start` éphémère comme avant. Codex exige un seul
  écrivain par thread : a1pa attend que son appel précédent libère la session avant de lancer
  un autre processus dessus, avec Stop disponible pendant cette attente. Les autres sessions restent parallèles.
  Pour un appel sur une vue neuve, cette attente est bornée par celle du vol unique (8 s), puis l'appel part
  directement sur un thread éphémère : un compacteur de secours ne reste pas derrière le principal bloqué.
  Une session native, dont l'historique appartient à Codex, attend sa session sans changer d'historique.
  Codex compte ce
  thread parmi ceux du compte (sa base d'état), comme une exécution de `codex exec` : une entrée par conversation,
  plus une pour les compactions du compte, mise à jour à chaque appel, hors de ses listes interactives (source
  `exec`) ; accepté. `thread/delete` ne la retire pas pendant l'appel (il ne prend qu'un
  thread archivé tant que son historique existe), mais la retire une fois l'historique parti (vu en vrai).

**Mesures** (format de `MEMORY.md` §12, en vrai, le 2026-11-08 : une vue d'environ 16 Ko qui grandit de 2 lignes à
chaque tour, découpée comme le moteur la découpe, sessions neuves, même dossier et même mode ; la part du préfixe
de la première requête de chaque tour lue depuis le cache, aux tours 2 et 3, le premier écrivant tout).
Exigence : tours ≥ 98 %.

| CLI | Chat, avant | Chat, après | Code, avant | Code, après |
|---|---|---|---|---|
| Claude Code 2.1.319 (haiku) | 0 % ; 0 % | **99,2 % ; 98,7 %** | 47,7 % ; 47,6 % | **99,8 % ; 99,6 %** |
| Codex 0.166 (gpt-6-luna) | 18,0 % ; 0 % (`exec`) | **97,8 % ; 97,5 %** (app-server) | 0 % à 69,6 % ; 0 % à 69,4 % | **99,1 % ; 98,8 %** |

Compactions (une vue de compaction de 300 lignes qui grandit, sa tâche à la fin, sans outils) : Claude Code
**99,3 % ; 98,8 %** (10 424 lus sur 10 501 et 10 551 ; avant : 0 %, comme le chat). Codex : **97,8 % ; 97,5 %**
(11 648 lus sur 11 906 et 11 948), après un premier passage à 20 % et 45 % sur une clé neuve, que la mesure
suivante n'a pas reproduit (avant, par `codex exec` : 0 à 18 %). Exigence : compactions ≥ 96 %.

- Claude Code, après : 10 424 tokens lus sur 10 508 et 10 558 (chat), 35 370 sur 35 454 et 35 504 (code) ; ce qui
  reste écrit à chaque tour, ce sont les nouvelles lignes de la vue, l'état du tour et le message.
- Codex, avant : la partie fixe (14 848 tokens) est parfois relue d'une session à l'autre, parfois non (0 lu sur
  19 171 le matin, 14 848 sur 21 343 le soir), la vue jamais. Après : 19 584 lus sur 19 771 et 19 813.
- Les vues réelles (64 à 128 Ko) font peser encore moins le peu qui reste écrit à chaque tour : les 97,5 à 97,8 %
  de Codex en chat viennent d'une petite vue (16 Ko) dont 260 à 300 tokens changent à chaque tour.

- **Lier un premier dossier** (passer du chat au code) ou **changer de dossier** : un nouvel ensemble fixe, écrit
  une fois.
- **Changer de mode** : pour Claude Code, la partie fixe ne change pas (mesuré : 16 131 tokens relus d'un mode à
  l'autre) ; pour Codex, la politique d'approbation change la définition de son outil shell (les paramètres
  d'escalade de `on-request`) : une écriture.
- **Une pause de plus de 5 minutes** entre deux tours : le cache est perdu, comme partout (`MEMORY.md` §6).
- **Modifier sa configuration** (un `CLAUDE.md`, un serveur MCP, un connecteur claude.ai) : une écriture, comme
  modifier ses instructions personnelles (`MEMORY.md` §6), accepté.
- **La date** : Claude Code place la date du jour dans le contexte qu'il ajoute avant notre texte (déjà le cas en
  chat). On la garde (décision du 2026-11-08) : un défaut de cache par jour au plus.

### 6.8 Ce que le moteur donne aux interfaces

Pour la fenêtre comme pour le terminal (un seul moteur, `AGENTS.md` §3 « Plusieurs interfaces ») :

- **Le mode** : `Meta.mode` (`Option<Mode>`, absent tant que la conversation suit le réglage), `Config.default_mode`
  (accès complet par défaut, jamais écrit alors). Commande `set_mode(id, Option<Mode>)` : `Engine::set_mode`, et la
  même sur `Front` (le client de l'hôte). Une branche garde le mode de son parent. Le mode n'a d'effet que pour une
  conversation dont le connecteur choisi propose des outils natifs, avec ou sans projet : `ConnectorView.modes`
  (dans l'événement `Connectors`), les modes que son fournisseur déclare (`Provider::modes`), vide pour un
  connecteur qui ne fait que discuter. Les interfaces s'y fient, jamais au type du connecteur (`AGENTS.md` §6). Un
  mode écrit par une version plus récente, inconnu de celle-ci, se lit comme absent ; deux processus qui écrivent la
  même méta fusionnent le mode comme les autres champs.
- **Les demandes** : l'événement `Approval { id, approval }` (la conversation, et l'`Approval` du §6.3 : `id`,
  `need`, `tool`, `what`, `why`, `input`), puis `Approved { id, approval, decision }` quand elle se résout :
  `decision` est la réponse, ou `None` si la demande a été retirée (par le CLI, la fin de l'appel ou Stop) : sa carte
  disparaît. Commande `answer(id, approval, Decision)` : la première réponse l'emporte, une réponse tardive (de
  l'autre interface, ou après le retrait) ne fait rien, et chaque interface voit la résolution, exactement une fois.
  Une réponse qui croise le retrait résout la demande en `None` : aucune carte ne reste affichée. Une demande reposée
  sous le même identifiant remplace la première, dont le retrait ne touche pas la nouvelle. Une interface qui
  rejoint l'hôte reçoit, dans son instantané d'arrivée, les demandes encore en attente (des événements `Approval`).
- **Le changement de mode subi** : `RanIn { id, mode }` (l'accès complet refusé par un réglage ou par `root` : la
  conversation passe en `mode`, mémorisé, et l'interface le dit en une ligne calme) ; la liste (`Conversations`)
  porte le nouveau mode. Si l'utilisateur a choisi un autre mode pendant l'appel, son choix reste, et rien n'est
  dit.
- **Ce que reçoit le connecteur** (`ToolHost`, par les outils du tour) : `work()` (dossiers et mode effectif, seulement
  pour un connecteur qui déclare des modes), `approve()` (la demande ci-dessus), `ran_in()`, `conversation()` (la clé de cache : l'identifiant
  de la conversation, ou celui de sa racine pour une branche). L'état du tour, après la vue, dit au modèle ses
  dossiers et son mode (`Folders: …`, `Mode: …`), jamais le system prompt (`MEMORY.md` §6, §7).

### 6.9 Smart-Compact coupé : la session de la conversation

Avec Smart-Compact coupé (`MEMORY.md` §9 bis), un connecteur qui garde des sessions (`Provider::sessions` : Claude Code
et Codex ; les API non) fait tourner chaque tour de la conversation dans sa session à elle, reprise d'un tour à
l'autre, et l'agent se compacte lui-même sans rien demander. Le contrat (`crates/core`) passe par le `ToolHost` du
tour, comme les dossiers et le mode :

- `native()` : `Native { resume }`, la session à reprendre (`Some(id)`) ou une nouvelle (`None`). Absent avec
  Smart-Compact actif : rien ne change alors (§6.4, §6.7).
- `session(id)` : le connecteur dit la session sur laquelle l'appel tourne (`Some`), que le moteur garde dans la méta
  (`smart.session`), ou que celle à reprendre n'existe plus (`None`) : l'appel n'a pas tourné, et le moteur repart
  aussitôt sur une nouvelle, avec la sélection de l'historique.
- `past()` : pour un connecteur sans session (une clé API), l'historique en messages (`Past { user, text, mark }`),
  avant les blocs de l'appel. Le fil de chaque API le traduit dans sa forme (`Wire::said` : un bloc de texte de
  l'assistant pour Messages, un message `output_text` pour Responses ; à défaut, le texte de l'utilisateur avec la
  mention de qui il est).
- Le system prompt de l'appel (`Ask::system`) ne contient alors que les instructions de l'utilisateur : l'agent garde
  le sien.

**Claude Code** (`claude_args::native_args`, vérifié avec `claude --help`, 2.1.319) : sans `--no-session-persistence`
ni `--system-prompt-file` ; une nouvelle session sous un id tiré par a1pa (`--session-id <uuid>`, un UUID version 4),
sinon `--resume <id>` ; les instructions de l'utilisateur, s'il y en a, après le prompt de Claude Code
(`--append-system-prompt-file`). L'id annoncé par `system/init` (`session_id`) est ce qui est gardé. Son
auto-compaction reste active (aucun réglage ne la coupe ; un chat garde `--setting-sources ""`). Une session qui
n'existe plus : Claude Code écrit « No conversation found with session ID: <id> » et sort en erreur avant tout appel
au modèle (vu en vrai) ; l'appel dit alors `session(None)`. Comme ces mots peuvent changer, une reprise qui échoue
avant que Claude Code ait dit sa session (`system/init`), pour une autre raison que le compte (connexion, limite),
compte de même : une nouvelle session ne coûte rien de plus, et la suivante ne reprend rien, donc ne boucle pas. Le reste ne change pas : environnement, outils, modes,
demandes, dossier fixe d'un chat (il garde ses sessions par dossier : une session reprise dans un autre dossier n'est
pas trouvée, d'où le dossier gardé avec la session).

**Codex** (son app-server, §6.5) : sans `model_instructions_file` ni les `include_*_instructions=false` (son propre
prompt, avec son contexte d'environnement, comme une session à lui l'a) ; une nouvelle session par `thread/start`
avec `ephemeral: false` et les instructions de l'utilisateur en `developerInstructions` (paramètre de `thread/start`
de Codex 0.166), sinon `thread/resume` de l'id gardé, sans `path`, ses tours compris (la vérification « un thread
repris n'a aucun tour », §6.7, ne vaut qu'avec Smart-Compact actif). L'id gardé est celui du `thread` que la
réponse rend. Une reprise refusée dit `session(None)`. `memories` reste coupé : la continuité est la session et le
journal d'a1pa, pas une mémoire de plus.

**Où vivent les sessions** : dans les dossiers des CLI de l'utilisateur, comme celles qu'il ouvre lui-même ; a1pa ne
garde que leur id. Claude Code les range dans `projects/<dossier>` du dossier de config du compte (elles apparaissent
dans `claude --resume`, lancé avec ce dossier de config) ; Codex garde ses threads non éphémères dans son historique.
Rien n'est effacé par a1pa : c'est le CLI qui les gère, comme les siennes. Les sessions d'un CLI se partagent entre
les dossiers de ses comptes (§1.2) : une conversation qui change de compte Claude ou ChatGPT les reprend là où elle
les avait laissées, et ne repart d'une sélection de l'historique que pour une session vraiment introuvable.

**La compaction au repos de Claude Code** (`chat/native/idle.rs`) : après un tour sur la session native d'un compte
Claude, si son dernier appel tenait au moins 100 000 tokens de contexte, a1pa envoie la commande `/compact` de Claude
Code sur cette session 2 minutes avant que le cache de ce dernier appel n'expire (1 heure sur un compte), pour que le
message suivant, après la pause, ne réécrive pas tout le contexte dans le cache. Une fois par tour au plus (une
compaction n'en arme pas une autre) ; jamais avec Smart-Compact actif, jamais tant qu'un tour tourne ou attend (un
tour qui commence l'annule), jamais dans une conversation en veille ou rangée, ni si sa session a changé. Rien n'entre
au journal et rien ne s'affiche : la commande n'est pas un message de l'utilisateur ; ce qu'elle coûte est compté
comme un résumé de la conversation. Le seuil de la compaction automatique de Claude Code (`autoCompactWindow`, de
100 000 à 1 000 000 tokens) se règle par sa variable `CLAUDE_CODE_AUTO_COMPACT_WINDOW` dans les variables du compte
(§1.5), qui l'emporte sur ses réglages (doc de Claude Code, « Environment variables », lue le 2026-11-09) ; vide, la
fenêtre que Claude Code choisit pour le modèle.

**Une barre oblique en tête** (tous les tours d'un CLI, Smart-Compact actif ou coupé ; `cli/words.rs`) : Claude Code
(vérifié dans le binaire 2.1.319) prend la fin d'un message `stream-json` (le texte, ou le dernier bloc de texte),
l'épure de ses blancs, et s'il commence par `/`, le lance comme une de ses commandes (`/compact`, `/clear`, une
skill) au lieu de l'envoyer au modèle ; les commandes de Codex sont celles de son interface, mais son app-server est
gardé de même. Un texte qu'a1pa envoie comme tour (au début de l'appel ou pendant) ne commence donc jamais par `/` :
celui qui commencerait ainsi passe derrière la ligne « The user's message, word for word: », le texte inchangé. Avec Smart-Compact
actif, le tour commence par la vue ou par « Turn: », et rien ne change.

**Une commande du CLI, envoyée telle quelle** (`slash`, `Engine::command_next`) : les commandes que Claude Code annonce
à `initialize` (`commands` : intégrées, skills, plugins) sont proposées à `/` dans une conversation où Smart-Compact
est coupé, marquées de son nom (`ConnectorView.commands`) ; actif, aucune ne l'est (le tour est un appel neuf qui
commence par la vue : le CLI y lirait des mots). La lecture au repos, sans rien de l'utilisateur, ne voit que les
commandes intégrées ; dans une conversation liée à des dossiers, la liste est celle que Claude Code annonce là, lancé
dans le premier dossier (les autres en `--add-dir`) avec les réglages de l'utilisateur et des dossiers, comme un tour
les charge, toujours sans modèle, outil, serveur MCP ni crochet (`ClaudeCodeCli::commands_in`,
`ConnectorView.in_folders`) : les commandes et skills de l'utilisateur, les fichiers `.claude/commands` du dossier
(« (project) » après leur description), ceux des plugins. Elle est lue quand une conversation de ces dossiers s'ouvre
ou que Smart-Compact y est coupé, avant que `/` soit tapé, pour un compte qu'une conversation de ces dossiers utilise
Smart-Compact coupé, au plus une fois par minute, gardée en mémoire. Une commande se lance aussi par ses autres noms (`aliases` : `review` pour `code-review`). Les prompts des
serveurs MCP n'y sont pas (leurs serveurs ne sont pas lancés pour lire). Choisie, la commande part comme message
de l'utilisateur, journalisée telle qu'elle est tapée, et le front prévient le moteur juste avant (`command_next`).
Un tour sur la session de l'agent (Smart-Compact coupé) qui n'envoie que ce message, rien devant, l'envoie comme texte
entier du message (`Native.command`, `claude_session::first`), lié à ce message une fois envoyé (un appel repris le
renvoie tel quel, `//` et les mêmes mots ensuite restent des mots), comme la documentation envoie une commande
(code.claude.com, Agent SDK, Slash commands, lu le 2026-11-09 : « Send a command by including it in your prompt
string ») ; Claude Code la lance. Partout ailleurs (Smart-Compact actif, une passation devant, un autre texte), elle
reste les mots de l'utilisateur, derrière la ligne ci-dessus. `//` en tête envoie un `/` comme écrit, sans prévenir le moteur. Codex et les agents ACP
n'annoncent aucune commande ici.

**Interfaces** : commandes `set_compact(id, Option<bool>)` (le choix de la conversation, `None` : comme dans les
réglages) et `set_smart_compact(bool)` (le réglage), sur `Engine` et sur `Front` ; la méta (`Meta.smart`) porte le
choix, les changements (`turned`) et la session ; le protocole de l'hôte a été relevé pour eux (`protocol!()`).

### 6.10 Le shell des agents sous Windows, et les longues commandes

Réglage « Shell des agents » (`agent_shell`, réglages et palette de la fenêtre, dialogue du terminal par sa
palette, sous Windows seulement) : **Bash par défaut, toujours** ; PowerShell seulement si l'utilisateur le choisit
(`crates/engine/src/shell`, textes partagés dans `shell/said.rs`).

- **Claude Code** : Bash gardé et Git Bash trouvé (celui de l'utilisateur d'abord : `CLAUDE_CODE_GIT_BASH_PATH`,
  puis celui qui accompagne `git` dans le PATH, puis les dossiers d'installation de Git for Windows ; ensuite la
  copie d'a1pa ; jamais le `bash.exe` de WSL), il est lancé avec `CLAUDE_CODE_USE_POWERSHELL_TOOL=0`
  et `CLAUDE_CODE_GIT_BASH_PATH` : l'agent n'a que Bash. PowerShell choisi : `CLAUDE_CODE_USE_POWERSHELL_TOOL=1`.
  Sans Git Bash, rien n'est posé : Claude Code prend PowerShell tout seul le temps qu'a1pa installe le sien (plus
  bas), et la section du réglage le dit en une ligne. Git Bash est cherché au démarrage, quand le réglage change et
  quand la copie d'a1pa est en place, jamais sur le fil de l'interface.
- **La copie d'a1pa** (`crates/engine/src/own_git.rs`, demande de l'utilisateur, qui vaut accord pour cet appel
  réseau) : sous Windows, Bash choisi et aucun Git Bash de l'utilisateur, a1pa télécharge en tâche de fond, sans
  question, le paquet portable officiel de Git for Windows (`PortableGit-<version>-64-bit.7z.exe`, ou `arm64`),
  depuis les publications de git-for-windows sur GitHub. La version, la taille et l'empreinte SHA-256 sont écrites
  dans le binaire (celles que la version publie dans ses notes, et que GitHub donne pour le fichier) : un paquet
  d'une autre taille ou d'une autre empreinte est effacé sans rien ouvrir. Le paquet, une archive qui s'extrait
  elle-même, est lancé avec `-y -gm2` (aucune fenêtre, aucune question) dans `git-get`, puis
  `post-install.bat` (l'étape que Git for Windows lance après l'extraction) dans une console cachée ; la copie,
  marquée par `.a1pa-version`, passe alors dans `git`, le tout dans le dossier de données de la machine
  (`LocalAppData`, jamais itinérant). Ni droits d'administrateur, ni PATH, ni registre.
  Pendant ce temps, la section du réglage dit l'avancée (« a1pa installe Git Bash (23 sur 60 Mo) ») ; un échec y
  est dit dans les mots du réseau et réessayé 10 min plus tard, puis 30 min, puis toutes les heures, et au
  démarrage suivant. La copie suit l'épinglage : une version d'a1pa qui en épingle une autre la télécharge de la
  même façon et la met en place au démarrage suivant, quand rien de l'ancienne ne tourne. Dès
  que l'utilisateur a son propre Git for Windows, la copie part au démarrage (environ 400 Mo). Le panneau Git s'en
  sert aussi, comme du Git for Windows de l'utilisateur hors du PATH, quand aucun `git` n'est dans le PATH
  (`cmd\git.exe`, `alpaa_git::set_program`). Un scénario de capture ne télécharge rien : `A1PA_GIT_BASH`
  (`missing`, `fetching`, `unpacking`, `failed`) fait semblant.
- **Les longues commandes** : l'outil Bash de Claude Code sous Windows casse une commande de plus d'environ 4 Ko en
  route vers Git Bash (mesuré sur 5 585 heredocs : aucun échec sous 4 Ko, 60 sur 62 au-delà de 8 Ko ; les
  commandes en échec passent `bash -n`). Dans une conversation liée à des dossiers, a1pa passe un crochet
  `PreToolUse` sur `Bash` par `--settings` (les crochets se cumulent avec ceux de l'utilisateur, rien n'est écrit
  chez lui), lancé par Git Bash : le binaire d'a1pa lui-même avec `--a1pa-bash-hook` (`crates/engine/src/hook.rs`).
  En accès complet (`bypassPermissions`), une commande de plus de 3 Ko est écrite dans un fichier du dossier de
  l'appel (`A1PA_HOOK_DIR`, effacé à la fin de l'appel) et remplacée par `. '<fichier>'`, lue par le même shell :
  `cd` et les variables se comportent comme avant ; l'entrée est rendue entière (`updatedInput` la remplace), sans
  décision de permission. Dans les autres modes, la commande passe telle quelle : l'utilisateur, une règle ou le
  classifieur jugent la commande, et doivent la voir. Vérifié en un tour réel sur la version 2.1.319 : une commande
  de 7 371 octets passée par le fichier, le fichier écrit identique à l'octet. Limite connue : si un autre crochet
  de l'utilisateur rend lui aussi une sortie pour le même appel, Claude Code peut ignorer notre `updatedInput` ;
  la commande passe alors telle quelle, comme sans crochet.
- **Codex** ne connaît que PowerShell sous Windows (aucune option de shell dans son source, à la version 0.167) :
  le réglage ne l'atteint pas, et sa section le dit.

### 6.11 Les fichiers joints aux messages

Une image d'un message part au modèle qui sait la lire (`Caps::vision`), réduite à ses limites
(`ImageCaps`) ; un modèle qui n'en lit pas reçoit une courte note à sa place, jamais un refus. Claude Code reçoit les
images dans son entrée stream-json (blocs `image` en base64, réduites avant), Codex par son app-server (fichiers lus
par lui, `localImage`). Un fichier texte entre dans le texte du message ; un autre fichier (un PDF, une archive) y
est nommé avec l'endroit où a1pa le garde, qu'un agent de code peut lire avec ses propres outils
(`crates/engine/src/attach.rs`, `docs/STORAGE.md` §3.6).

- **Les PDF** partent entiers, en plus de leur nom, au modèle qui déclare les lire (`Caps::pdf_bytes`, le total
  d'octets qu'une requête en porte) : l'API Messages d'Anthropic en bloc `document` (source base64,
  `application/pdf` ; 32 Mo par requête, 600 pages, 100 pour un modèle de 200 000 tokens, lus le 2026-11-09 :
  20 Mo bruts au plus, la place du base64 et du reste gardée), l'API Responses d'OpenAI en `input_file` (une URL
  de données ; 50 Mo par fichier et par requête : 32 Mo bruts au plus). Un PDF de plus que ce total reste nommé
  seulement. Ses pages comptent aussi (ses objets de page, ceux des flux d'objets compressés compris, 4 000 tokens
  la page, le haut du texte d'une page et son image d'environ 1 600 tokens, arrondi au-dessus : 5 000) : les PDF
  d'une requête tiennent dans les deux tiers de la fenêtre du modèle, jamais plus de 100 pages sous une fenêtre
  d'un million de tokens ni de 600 au-delà, et leurs pages réduisent la place de la vue (`MEMORY.md` §7, modèle à
  petit contexte). Une requête refusée avec ses PDF (trop longue pour le modèle, trop de pages, un PDF qu'il ne lit
  pas) repart tout de suite sans eux, nommés seulement, si l'appel n'avait encore rien montré ni fait ; jusqu'à ce
  qu'un appel réponde, ces messages restent sans leurs PDF (jamais deux fois le même refus). Smart-Compact coupé sur
  une API, le résumé de l'historique passe d'abord, les PDF ensuite. Un message transmis pendant un appel qui nomme
  des PDF que le modèle lit attend l'appel suivant : la place de l'appel en cours a été mesurée sans eux. Claude Code et Codex ne les reçoivent pas entiers : ils ouvrent eux-mêmes le fichier gardé (Claude
  Code page par page avec son outil de lecture), et l'app-server de Codex ne prend que des images.
- **Les gros fichiers texte et les agents de code** (décision de l'utilisateur, 2026-11-09) : un agent de code au
  travail (Claude Code, Codex, un agent ACP), avec ou sans projet, reçoit un fichier texte de plus
  de 64 Ko par l'endroit où a1pa le garde, nommé comme un autre fichier, et en lit ce qu'il lui faut avec ses
  outils. Les tours sans outils natifs (API) le reçoivent entier, comme le même texte collé : le texte de
  l'utilisateur n'est jamais coupé. Le journal garde le fichier tel quel dans les deux cas ; seul ce qui part vers
  l'agent change. Le bloc n'est reconnu comme un fichier que si ses mots sont ceux d'un fichier gardé : un texte
  tapé à la main reste tel quel ; le fichier garde dans le message ses dernières fins de ligne et ses espaces (seule
  la toute dernière fin part), pour être retrouvé par ses mots.
- **Lire où a1pa garde les fichiers** : un agent de code lit sans rien demander le dossier des fichiers gardés,
  hors des dossiers de la conversation : Claude Code par une règle `Read(//<dossier>/**)` (chemin absolu, forme
  POSIX sous Windows : `D:\a1pa` s'écrit `/d/a1pa`, lu dans sa documentation le 2026-11-09), jamais une écriture ;
  un agent ACP par `additionalDirectories` ; Codex lit hors de ses dossiers dans tous ses bacs à sable. Claude Code
  et Codex gardent ces outils sans projet lié. Un connecteur sans outil natif ne lit un PDF que si son modèle
  accepte les PDF.
- **Smart-Compact actif et gros fichiers** : un fichier de plus de `HIGH` (128 000 octets) est nommé par son
  chemin pour un agent de code, et son message est mesuré à ce que l'agent reçoit (`MEMORY.md` §7, `whole_sent`) :
  il part entier, ou pas du tout ; jamais ses premières pages dans la vue et sa fin en ligne. Validé par
  l'utilisateur le 2026-11-09 sur les mesures du §12.

### 6.12 Les skills

Un skill est un fichier Markdown à en-tête `name` et `description` (le format `SKILL.md` que lisent Claude Code et
Codex), son corps en anglais (`crates/engine/src/skills`). a1pa en livre treize, dans le binaire
(`crates/engine/skills/*.md`, textes des points 38 et 39 de la liste de reprises, et du point 5 de la liste tirée de
Paseo) : `natural-writing`, `unfinished-work`, `frontend-design`, `testing`, `rust`, `agents-md`, `quiet-windows`,
`windows-shell`, `parallel-agents`, `adversarial-review`, `hardcutover` et `hardcutover-feature` (point 54 de la
liste de reprises), et quatre d'orchestration par les outils des conversations
(`docs/MEMORY.md` §7.2) : `handoff` (passer la tâche à une conversation neuve, avec un briefing à sections fixes),
`second-opinion` (un seul avis, d'un autre fournisseur de préférence, briefé sans la conclusion, sans rien modifier),
`committee` (deux conversations aux positions contrastées, leurs désaccords renvoyés de l'une à l'autre jusqu'au
consensus), `orchestrator` (mener un travail par d'autres conversations, jugé à ce qui est posé dans l'arbre et
vérifié, avec jugement et initiative avant les règles : ce que le coordinateur voit à faire, il le lance sans
attendre qu'on le demande, avec le bon agent sur le bon modèle, et seul ce que l'utilisateur ou le projet
interdit ou exige tient quoi qu'il en pense ; un seul exécutant par tâche du début à la fin, une relecture au
plus et là où un défaut coûterait plus qu'elle, deux tours au plus sur la même chose, aucune cérémonie, un
modèle qu'il choisit tâche par tâche selon ce qu'elle demande (le modèle que nomme le projet ou un préréglage
est un départ, sauf règle qui dit en toutes lettres qu'il doit tenir ;
ce que l'usage a montré : une tâche d'optimisation, ou un texte à lire et à comprendre, va bien à Opus ou Fable
de Claude, et un modèle GPT écrit dense, on se fie à ce qu'il a lancé plus qu'à son récit), chaque briefing qui
demande du code demandant le plus efficace possible en disque, en mémoire et en CPU, des poses par lots,
jamais d'un changement qui n'a pas compilé sur l'arbre courant, le produit lancé pour de vrai, l'ensemble de ce
qui a été posé relu de temps en temps (ce qui manque, ce qui ferait gagner du disque, du réseau, du CPU ou de la
mémoire), et des tours du coordinateur courts, d'une ligne quand rien n'est posé). Ceux de
l'utilisateur vivent dans `skills/<nom>/SKILL.md` à côté du fichier de config, relus chaque fois qu'on les demande ;
un skill de l'utilisateur du même nom remplace celui d'a1pa, un fichier sans en-tête ni nom est laissé de côté (dit au
journal). L'en-tête peut dire `always: true` (toujours présent) et `paths` (motifs comme `**/*.rs` ou
`**/*.{ts,tsx}`, un `/` en tête pour partir du dossier, le nom que Claude Code donne à ce champ). Il se lit comme les
éditeurs l'écrivent : marque d'ordre des octets, fins de ligne Windows, valeurs entre guillemets, blocs `>` et `|`,
valeur continuée sur des lignes en retrait, `paths` en ligne, en liste ou en une valeur ; sans `name`, le skill prend
le nom de son dossier, comme le font les agents.

**L'état d'un skill dans une conversation**, calculé par a1pa sans appel de modèle : absent (pas même listé), proposé
(son nom et sa description, l'agent le charge si la tâche correspond) ou présent. Ce que contiennent les dossiers liés
est lu par un parcours borné, niveau par niveau (4 niveaux, 5 000 entrées ; dossiers cachés, sorties de build et ce
que les `.gitignore` du dossier écartent laissés de côté), hors du chemin des tours, gardé en mémoire et relu au plus
toutes les 2 minutes (pour la page des réglages, relu à son ouverture) : `Cargo.toml` ou `.rs` (rust), du web ou de
l'interface (frontend-design), du code (testing), un `AGENTS.md` ou `CLAUDE.md` (agents-md), chaque fois avec le
premier fichier qui le dit, montré à côté de l'état (« présent : Cargo.toml dans a1pa »). Un parcours coupé par sa
limite n'enlève rien de ce qu'un parcours précédent avait vu : seul un parcours entier dit qu'une chose n'est plus là,
si bien que les skills d'un agent ne changent qu'avec le contenu des dossiers, jamais selon l'endroit où un parcours
s'est arrêté. `rust` et
`frontend-design` sont présents là où les dossiers le disent, proposés là où rien ne dit la tâche (sans dossier, ou
des dossiers sans aucun code : un dossier neuf et vide, où l'on demande souvent une page web), absents là où les
dossiers tiennent du code d'une autre sorte (essai réel du 2026-11-09 : dans un dossier vide, `frontend-design` était
absent, et une demande de page web ne l'aurait jamais reçu) ; `testing`
présent avec du code, proposé sinon ; `quiet-windows` présent avec un dossier ; `windows-shell` présent sous Windows
pour un agent de code ; `parallel-agents`, `handoff`, `second-opinion` et `committee` toujours proposés ; `orchestrator` présent tant
que la conversation tient une conversation qu'elle a lancée elle-même (même mise à la corbeille ; le relecteur
qu'a1pa lance pour un tour n'en est pas une, une conversation détachée par l'utilisateur non plus), proposé sinon ; `natural-writing` et `unfinished-work` toujours présents
(tant que `unfinished-work` l'est, les marques TEMP ouvertes des dossiers suivent la vue en liste courte, et
`list_unfinished` du serveur MCP local les donne toutes : `docs/MEMORY.md` §7.12) ;
`hardcutover` présent quand le projet de chaque dossier de la conversation
est « En développement », `hardcutover-feature` quand la conversation (ou celle qui l'a lancée) est marquée
« Feature pas encore en production » dans un projet en production (`alpaa_engine::cutover` : rien n'est deviné, un
projet en développement couvre tout, et sans dossier rien n'est un hardcutover), absents sinon, quel que soit leur
mode, et sous ces conditions même quand l'utilisateur en réécrit le texte : le réglage est celui de chaque projet des
dossiers et de la conversation (menu du dossier de la fenêtre, feuille du dossier du téléphone, palettes, terminal ;
une marque qui vient de la conversation qui l'a lancée s'y montre, sans s'y changer) ; un tour d'a1pa les reçoit comme
un agent de code, jamais une compaction ;
`adversarial-review` (la revue adversariale) présent tant que la revue est active pour la conversation (réglage
« Revue adversariale », actif par défaut, et le choix de la conversation, qui l'emporte : menu Agent distinct des permissions,
palette, terminal), absent sinon ; ni consigne dans le prompt système ni bloc après la vue. Depuis le point 23 de la
liste Paseo, c'est une consigne : a1pa relit lui-même le travail d'un tour (`alpaa_engine::review`), après tout tour
qui a modifié des fichiers ou lancé des commandes, quoi qui l'ait ouvert (l'utilisateur, un réveil, une tâche planifiée,
le rapport d'une sous-conversation), par un relecteur neuf (une sous-conversation en mode Supervisé, dans les mêmes dossiers,
sur le « Modèle du relecteur » des réglages, sinon l'agent tout fait Relecteur, sinon celui de la conversation ;
`Meta::reviewer`) qui reçoit ce que le tour
a demandé (chaque message avec sa sorte), les changements, les commandes et ce que la réponse affirme, jamais le
raisonnement de l'agent ; l'agent ne lance pas de revue lui-même, et corrige ou conteste chaque point du rapport. Le
rapport dit le modèle qui a relu et ses points comptés (« [Relecture : …] Chat <id> reviewed the work of your last turn
(Sonnet 5.5, 2 findings). Fix or contest each finding in this turn: », `subchats::prompt::reviewed`), et se montre en
une ligne « Relu par Sonnet 5.5 : 2 points » qui se déplie, dans la fenêtre, le terminal et le téléphone. Ni le tour
qu'un rapport de revue a ouvert, ni une sous-conversation (celle qui l'a lancée relit ce qu'elle rapporte ; décision de
l'utilisateur du 2026-11-11), ni un tour pendant qu'un objectif fait ses tours ne sont relus. Le Stop de la conversation
arrête son relecteur au travail.
Un skill de l'utilisateur : présent avec `always`, selon ses `paths` sinon, proposé sans `paths`. L'utilisateur règle
chacun (Auto, Toujours, Proposé, Coupé) dans Réglages > Skills (un menu par skill), la palette et le dialogue
« Skills » du terminal (`config.toml`, `[skills]`, rien d'écrit en Auto ; un mode qu'une version plus récente a écrit
est gardé tel quel, et suivi comme Auto). La page et le dialogue nomment la conversation dont ils montrent les états,
et disent quand elle n'a encore aucun connecteur (rien ne part alors).

**Agents de code**, avec ou sans projet : les skills qui ne sont pas absents sont écrits une fois
dans un dossier d'a1pa, sous son dossier de données (`skills/<empreinte>/a1pa/skills/<nom>/SKILL.md`, nommé par ce
qu'il contient, partagé par les appels qui ont les mêmes), jamais dans les fichiers de l'utilisateur ni dans le
projet. Un skill de l'utilisateur y part avec les fichiers à côté de son `SKILL.md` (scripts, références : copiés,
200 fichiers et 8 Mio au plus, un fichier changé fait un nouveau dossier) ; voulu Toujours ou Proposé, il part sans
les `paths` de son en-tête, pour qu'aucun agent ne le retienne par eux. Les dossiers d'un lancement précédent écrits
il y a plus d'une heure sont retirés au démarrage, quand aucun agent d'a1pa ne tourne. Le dossier du plugin n'est
écrit que pour un appel d'un compte (Claude Code, Codex). Claude Code le charge comme un plugin pour l'appel (`--plugin-dir`, sans manifeste : le plugin prend le nom
du dossier, `a1pa`, et ses skills se nomment `a1pa:rust` ; « Each plugin loads for that session only, and nothing is
written to your settings for it », code.claude.com, plugins, lu le 2026-11-09) ; Codex le prend comme racine de
skills de son app-server (`skills/extraRoots/set { extraRoots }`, vérifié avec `codex app-server generate-ts`,
0.166.0), envoyé juste après `initialized`, le fil ouvert seulement après sa réponse (acceptée ou non). Dans les deux, l'agent lit les noms et les descriptions,
et charge un corps quand la tâche le demande (leur divulgation progressive). Un skill présent, lui, part en entier
dans le bloc des skills de chaque tour (ci-dessous), aucun des deux CLI n'ayant de champ qui force un corps entier.

**Chaque tour** (`docs/MEMORY.md` §7.4, déviation validée par l'utilisateur : « l'API doit marcher pareil qu'un
abonnement ») : un bloc avant la vue, le même tant que les skills de la conversation restent les mêmes, tient les
skills présents en entier puis les proposés par nom et description ; le modèle charge un proposé avec l'outil `skill`
(`name`), offert dans toutes les conversations (notre boucle pour une API, un serveur ; le serveur MCP local pour un
CLI, un agent ACP qui le prend). Un agent de code de Claude Code ou de Codex reçoit les présents seulement, ses
proposés venant de son plugin ou de ses racines, avec une phrase qui lui dit de charger celui qui correspond à la tâche
(sans elle, un petit modèle n'en chargeait aucun) ; un modèle sans outils, les présents seulement. Smart-Compact coupé,
le même bloc suit les instructions de l'utilisateur dans le system prompt de l'appel : une API le lit avec la
conversation en messages, Claude Code relit à chaque appel de sa session le fichier qu'a1pa ajoute à son prompt
(`--append-system-prompt-file`, essai réel du 2026-11-09, Claude Code 2.1.321), et Codex le garde avec son fil depuis
son ouverture (`developerInstructions`, pas encore essayé avec le vrai CLI). `adversarial-review`
ne va qu'à un agent qui modifie des fichiers et lance des commandes (un agent de code) : les tours d'a1pa n'en font
rien. Les compactions n'en reçoivent aucun. Pour un modèle à petite fenêtre, le bloc compte dans la place de la vue et
se réduit après elle (`docs/MEMORY.md` §7.4) : les présents par leur nom, à charger avant de répondre, puis plus rien ;
Smart-Compact coupé, il prend un huitième de la fenêtre au plus. La compaction au repos de Claude Code part avec le même
prompt ajouté et le même serveur MCP que les tours de sa session, pour lire leur cache. Ce qu'un tour lit des skills
est lu avant son appel, hors du runtime async.

### 6.13 Les agents lancés hors d'a1pa

Claude Code ou Codex, lancés par l'utilisateur dans un terminal, lisent les conversations d'a1pa et y écrivent par un
serveur MCP sur stdio, `a1pa-conversations` (`crates/engine/src/outside`) : leur CLI lance `a1pa --a1pa-mcp --data
<dossier>` (le programme de la fenêtre ou celui du terminal), et rien n'écoute sur le réseau. Ce processus est une
interface du dossier de données comme un terminal (`host::Front`), mais client seulement (`Front::client`) : il rejoint
le moteur qui tourne, dans la fenêtre ou sinon dans un terminal, admis par le jeton de `instance.port` qu'il lit dans le
dossier, et ne fait jamais tourner le moteur lui-même (ni les routes du téléphone, ni la reprise des tours, dans un
processus que personne ne voit et que le CLI arrête quand il veut). Ce qu'un agent lit est donc ce qu'a1pa tient, et ce
qu'il envoie est journalisé une fois, par le seul moteur. Un outil attend que le moteur soit joint (10 s au plus) ;
sans a1pa ouvert, ou face à un a1pa d'une autre version, il le dit.

- `list_conversations` (`query`, `limit` : 20 par défaut, 200 au plus) : les conversations, les plus récemment actives
  d'abord, une ligne chacune (`id | titre | dernière activité`, puis la conversation dont elle est une branche et ses
  dossiers quand elle en a), jamais la corbeille ; avec `query`, celles dont le titre contient chaque mot (casse et
  accents à part).
- `read_conversation` (`id`, `from`) : le journal mot pour mot, par pages entières de `CAP` caractères, comme `recall`
  (`id|kind: texte`) ; sans `from`, les derniers messages qui tiennent dans une page ; chaque page dit où commencent la
  suivante et celle d'avant. Commande de l'hôte `read_conversation` : elle ouvre la conversation comme un clic dans la
  liste (ce qui attendait son ouverture repart alors, comme pour ce clic), sans rien y écrire ; une conversation inconnue
  ou dans la corbeille n'est jamais ouverte pour elle, et une conversation qui ne s'ouvre pas tout de suite (tenue par
  un autre processus, passée à une fenêtre) le dit, à redemander.
- `send_message` (`id`, `text`) : un message de l'utilisateur, par la commande `send_outside` de l'hôte, journalisé une
  fois (même renvoyé à un nouvel hôte ou repris d'une boîte d'envoi), après un tour au travail s'il y en a un, auquel
  l'agent de la conversation répond comme à un autre ; il ne touche pas au brouillon (un Stop pendant qu'il attend dans
  la file le rend au composer, comme tout message en file) ; l'hôte laisse tomber celui d'une conversation partie à la
  corbeille entre-temps ; sans `id`, une nouvelle conversation commence avec lui.

Le serveur prend pour lui l'entrée et la sortie standard dès son départ (des copies à lui, les originales n'étant plus
héritées) : rien de ce que le processus lancerait ensuite ne lit le protocole ni n'écrit au milieu. Il répond aux
versions du protocole MCP de 2024-11-05 à 2025-11-25.

L'utilisateur relie son CLI lui-même : Réglages, Agents, « Agents lancés hors d'a1pa » montre la commande de chaque CLI,
prête à copier : `claude mcp add --scope user a1pa-conversations -- <programme> --a1pa-mcp --data <dossier>` et
`codex mcp add a1pa-conversations -- ...`, avec le dossier de données de cette exécution d'a1pa (le serveur rejoint le
même, quel que soit l'environnement du CLI) ; sous Windows, `--` et chaque chemin entre guillemets doubles (PowerShell
lance un CLI installé par npm par un script, où un `--` nu s'arrête ; un chemin qui contient `$`, un accent grave ou
`%` serait lu par le shell, et reste à écrire à la main). a1pa n'écrit jamais dans la configuration d'un CLI.

Un CLI qu'a1pa lance pour un tour charge les serveurs MCP de l'utilisateur : il n'offre jamais ces outils (l'agent
écrirait dans sa propre conversation). Claude Code les a dans `--disallowedTools` (`mcp__a1pa-conversations`), Codex
reçoit `mcp_servers.a1pa-conversations.enabled=false` quand le serveur est dans sa configuration ou dans celle du
dossier de travail (`.codex/config.toml`), et chacun a `A1PA_INSIDE=1` dans son environnement : un serveur lancé avec,
s'il l'atteint, n'offre aucun outil et ne rejoint pas le moteur. Claude Code lance quand même le serveur à chaque tour
d'agent de code ; que son environnement lui parvienne n'est pas vérifié ici (sans lui, ce serveur rejoint le moteur le
temps du tour, sans outil offert). Limite dite telle quelle : le serveur part avec son CLI ; un appel en route vers un
moteur qui ne répond plus est gardé sur disque (`outbox`) et pris par le prochain hôte. Le terminal ne montre pas encore
la commande.

**La ligne de commande, depuis le shell d'un agent** (point 10 de la liste tirée de Paseo, `alpaa_engine::command_line`,
`alpaa_tui::command_line`). `a1pa-tui run`, `send`, `ls`, `wait`, `logs` et `stop` sont un client de l'hôte sans écran,
comme ce serveur ; sans moteur qui tourne, `run`, `send`, `wait` et `stop` lancent d'abord un hôte détaché d'elles
(`command_line::hosted` : sans console et hors de leur job sous Windows quand le job le permet, sa propre session
ailleurs, ses handles standard à lui pour qu'un shell qui lit la réponse par un tuyau ne l'attende pas). Là où le
programme de la fenêtre est à côté et où le système montre le signe d'a1pa (Windows, macOS, un bureau Linux), c'est
le mode en arrière-plan d'a1pa (`a1pa --a1pa-background --data <dossier>`) : la fenêtre n'est pas ouverte, le signe
d'une fenêtre fermée dit ce qui garde a1pa (ou qu'il reste prêt pour la ligne de commande), Ouvrir montre la fenêtre
dans le même processus et Quitter le quitte, et ce qui le garde est ce qui garde une fenêtre fermée (un téléphone
appairé, un réveil, une tâche planifiée compris), plus une minute après la dernière fois que quelque chose l'a gardé,
pour la commande suivante ; sans signe que le système prend, il héberge quand même pour la commande. Sinon (un serveur
joint par SSH, sans programme de fenêtre), c'est ce programme sans écran (`a1pa-tui --a1pa-host --data <dossier>`), qui
garde le dossier tant qu'un tour, une attente, un travail en arrière-plan ou un service tourne, puis une minute, et le
laisse à une fenêtre ou un terminal qui le veut. `ls` et `logs` n'en lancent jamais : sans moteur qui tient le dossier
(son verrou d'instance demandé en partage, sans rien créer), ou face à une autre version ou à un moteur qui ne répond
pas, ils lisent le dossier tel qu'il est (`command_line::offline` : les `meta.json`, le journal depuis sa fin sans
verrou, `STORAGE.md` §8), chaque conversation au repos. `--help` (ou `help`, ou `-h` après une commande) dit tout,
l'usage du terminal et des commandes, et ce qu'elles font depuis le shell d'un agent, en anglais là ; rien n'est
ajouté aux prompts des agents. Ctrl+C sur une commande qui attend n'arrête que l'attente : l'hôte est hors du groupe et
de la session de la commande, et le tour continue ; `wait <id>` reprend l'attente. Une commande qui attend (`wait`, et
`run` ou `send` sauf `--no-wait`) attend
que la conversation **soit au repos** (`command_line::rest`), pas la première fin d'un tour : aucun tour au travail,
jugé, qui attend de redemander ou qui se termine (ce qui suit un tour ou le verdict d'un objectif : son rapport, son
relecteur, le relecteur de l'objectif ; `chat::Following`, compté sous le même verrou que la fin du tour), rien en
file, en route ni dans son courrier, aucune des conversations qu'elle a lancées dans l'un de ces états (leur rapport
ouvrirait un tour, celui d'un relecteur compris), aucun chantier qu'elle coordonne avec des points encore à faire ;
puis elle dit la réponse de son dernier tour (à partir de là où le moteur l'a vu commencer : une revue sans point, le
verdict d'un objectif ou un courrier journalisés après la réponse n'en ouvrent pas), à
partir de son message (jamais celle du tour derrière lequel il attendait en file), ou l'échec que seul l'utilisateur
répare qui l'a arrêté (un échec d'un tour d'avant n'en est pas un : il s'oublie quand un tour demande de nouveau) ;
sans réponse, la sortie standard reste vide et la sortie d'erreur le dit ; en JSON, l'échec porte sa sorte. Une
demande d'accord, une question d'un CLI qui tient son appel, et une limite ou une panne qui fait attendre l'un d'eux,
le disent une fois sur la sortie d'erreur
et l'attente continue ; tant qu'une commande attend sa conversation (elle l'a lue dans les 10 dernières secondes,
`command_line::AWAITED`), une demande qui attend la réponse de l'utilisateur garde l'hôte, comme un tour au travail
(`Background::awaited`, et le signe le dit : « 1 conversation attend ta réponse ») ; sans commande qui attend, elle ne
garde rien. Du travail laissé en arrière-plan qui tourne encore au repos le dit aussi (sa fin ouvrira un
autre tour) ; un `wait` sur une conversation au repos dit l'échec qu'elle montre. Un hôte qui part pendant l'attente
est attendu de nouveau (30 s) ; pour une personne, un hôte est relancé après 3 s sans aucun, comme au départ, et
reprend le tour coupé, sauf si le tour attendait sa réponse (l'hôte relancé redemanderait, puis repartirait) : la
commande dit alors d'ouvrir a1pa pour répondre ; sans hôte, la commande le dit au lieu d'attendre sans fin. Un hôte
que l'utilisateur quitte exprès (tout départ qu'a1pa ne fait pas de lui-même : Quitter depuis le signe, les touches,
la palette, le Dock ou le menu du système ; les touches du terminal qui héberge) le dit à ses clients
(`Out::QuitByUser`) : une commande qui attend l'écrit (« a1pa a été quitté : la commande s'arrête là ») et s'arrête,
code 1, sans relancer d'hôte ; un terminal ouvert prend le dossier comme avant. L'hôte
sans écran fait au départ ce que fait tout hôte (fenêtres des comptes, modèles des clés, Git Bash, dossiers
d'appel laissés). Un premier mot qui
n'est pas une option est une commande : une commande inconnue le dit avec l'usage de la ligne de commande. Un `send` à un salon y pose les mots
de l'utilisateur et n'attend pas (aucun tour n'y commence) ; `logs` lit des messages entiers (leurs pages jointes,
1 000 au plus), en coupe un de plus de 4 000 caractères en son milieu, comme une sortie d'outil, et les donne en liste
en JSON. Un `run` d'une personne dit d'abord, sur la sortie d'erreur, la conversation qu'il attend ; `-p` nomme un
agent tout fait (`explorer`, `planner`, `reviewer`, `worker`, `MEMORY.md` §7.2, même masqué aux agents : il ne l'est
qu'à eux) ou un préréglage, dans l'ordre de `start_chat` (le préréglage du nom exact, puis l'agent, puis le
préréglage sans la casse), l'agent résolu par l'hôte sur le choix de la conversation neuve et dans son mode ; le
modèle de `-m` l'emporte, et garde l'effort et la vitesse d'un préréglage de son connecteur quand il les prend ; ce
que `-m` et `-p` choisissent ne vaut que pour la conversation que la commande crée (`cli_pick`, `apply_agent`) :
aucune commande ne change le modèle des nouvelles conversations de la fenêtre ; un nom qui n'est
ni l'un ni l'autre (ou un préréglage dont le connecteur est parti), un modèle inconnu, ou un dossier qui n'existe
pas, est refusé avec ce qui existe, comme une option qui ne va pas avec sa commande ; un `run` renvoyé à un nouvel
hôte rend l'enfant déjà fait.
Chaque CLI et chaque agent qu'a1pa lance pour le travail d'une conversation (Claude Code, Codex, un agent ACP, Pi) a
dans son environnement `A1PA_CONVERSATION` (l'id de la conversation) et `A1PA_CLI` (le programme de la ligne de
commande, quand il est à côté de celui qui tourne) : un `run` tapé dans son shell lance un **enfant** de sa conversation
par le chemin de `start_chat` (ses dossiers, jamais un mode plus libre, l'agent ou le préréglage nommé par `-p`,
un agent masqué aux agents refusé, et le modèle nommé par `-m`, qui l'emporte et garde l'effort et la vitesse du
préréglage comme pour une personne), rend aussitôt l'id de l'enfant et dit sur la sortie d'erreur, dans les mots de
l'outil, que son rapport lui reviendra comme celui de tout enfant ; un `send` part comme `message_chat` et le dit de même ; un
`stop` arrête une autre conversation comme `stop_chat` (pas la sienne ; celle qu'il arrête le rapporte à sa parente en
nommant qui l'a arrêtée). Un chat n'a ni l'un ni l'autre. Depuis le shell d'un agent, tout est dit en anglais, comme
ses outils le disent ; une commande n'y lance jamais d'hôte (son bac à sable pourrait lui cacher celui qui l'a lancé,
et le dit) ; attendre sa propre conversation ou l'une de celles qui l'ont lancée est refusé (elle ne serait au repos
qu'après la commande) ; une conversation de `A1PA_CONVERSATION` que le moteur joint ne connaît pas (un autre dossier
de données) fait de la commande celle d'une personne. Limites dites telles quelles : un `send` d'un agent renvoyé à un
nouvel hôte peut poser ses mots deux fois ; un message d'une personne rendu au brouillon par un Stop alors qu'un
rapport arrivait entre deux appels d'outils peut se dire envoyé.


### 6.14 Où part le contexte d'un appel

Depuis le 2026-11-16, le diagnostic sépare le contexte des première et dernière requêtes du trafic cumulé
du fil principal : requêtes observées, entrées neuves, lectures et écritures du cache, sorties et pic de
contexte. Le pourcentage de cache accompagne son volume absolu. La dernière requête reste dite quand
elle est plus petite après une compaction. Ces compteurs vivent en mémoire avec la répartition, sans
écriture supplémentaire. Les appels internes du CLI peuvent être partiellement mesurés après une
reprise ou une interruption ; le diagnostic le dit.

Le skill d'instructions suit l'optimiseur : aucun plafond arbitraire de taille, aucune règle perdue ni
affaiblie. Son bilan compare les octets réellement chargés par le CLI avant et après, lectures imposées
par les renvois comprises : déplacer un texte toujours lu ne vaut pas un gain. Il distingue les octets
exacts, les tokens estimés et les compteurs du fournisseur, sans promettre un gain de quota d'abonnement.

Chaque appel dit où va son contexte (`crates/engine/src/context`, point 41 de la liste de reprises) : un tour, une
compaction, un résumé de l'historique (Smart-Compact coupé : celui d'une API quand sa fenêtre se remplit, et la
compaction au repos d'une session de Claude Code), un titre, un message de commit, une question à côté, une relecture
de l'objectif, la résolution d'un fichier en conflit. Ce qu'a1pa envoie est pesé en octets là où la requête se construit, part par part, puis fait tokens
au taux du modèle (plus bas). Un tour : le prompt système (et les instructions de l'utilisateur), le bloc des skills
(chaque skill, entier ou nommé), les définitions des outils (pour un CLI, celles du serveur MCP local d'a1pa, qui
les lui sert), la vue de la mémoire (par niveau), l'état du tour, les
nouveaux messages, leurs images et les pages de leurs PDF (une estimation fixe par image et par page, leurs octets ne
sont pas du texte). Une compaction : le prompt système, la vue des compactions (par niveau), la consigne et sa règle
(avec la note d'une ligne trop longue), ce qu'elle résume. Un résumé de l'historique : ses règles, l'historique
résumé, la consigne (pour Claude Code, ce que sa session tient, compté par le fournisseur). Un titre : ses instructions, le premier échange, les mots qui
demandent le titre. Un message de commit : ses instructions, les règles de commit du dépôt, ses derniers sujets, les
changements (les noms des fichiers, le diff, le début des nouveaux fichiers), les mots qui demandent le message. Une
question à côté : le prompt système, la vue (ou l'historique passé à la session), l'état, les échanges d'avant et la
question. Une relecture : le prompt système, la vue (ou l'historique), l'objectif tel que l'agent l'a lu, les derniers
messages, la consigne. Une résolution : ses instructions et le fichier avec ses blocs. Un tour dit sa répartition deux
fois (pesée au départ, puis comptée) ; les autres appels une fois, à leur fin (comptée quand le fournisseur a compté,
sinon estimée), un message de commit ou une résolution à la conversation dont c'est le dossier ; les compactions d'une
conversation la disent au plus une fois par seconde (la dernière de la seconde attend la suivante), pour qu'un lot de
fusions ne fasse pas redessiner l'inspecteur à chacune. Puis ce que le
fournisseur a compté pour la première requête de l'appel (avant toute étape
d'outil), dont la part lue depuis le cache et la part écrite (tue quand il n'a rien écrit : un cache implicite n'écrit
jamais), et ce que les étapes de l'appel ont ajouté jusqu'à sa
dernière requête ; sans part « autre », l'estimation est dite à côté du compte, pour que l'écart se voie tel quel.
Smart-Compact coupé, ce qui précède les messages n'est pas découpé (la session de l'agent le tient) : le prompt, les
outils, ce que les blocs portent ; le compte d'un tour qui reprend la session d'un CLI tient son historique, il n'a
donc pas de part « autre » (seule une session neuve en a une). Un agent par l'Agent Client Protocol (Pi et OpenCode aussi) dit l'usage de son tour
en entier, qui n'est le contexte d'aucune requête : il n'est pas compté, seulement estimé.

Un agent de code d'un compte (le CLI dans les dossiers de la conversation) ajoute de lui-même :
- **les fichiers d'instructions qu'il charge**, trouvés par a1pa comme sa documentation dit qu'il les cherche (lue le
  2026-11-10), dans le premier dossier de la conversation, où il travaille, chacun compté une fois :
  - Claude Code (« How Claude remembers your project ») : le `CLAUDE.md` géré par l'organisation (`C:\Program
    Files\ClaudeCode\CLAUDE.md`, `/Library/Application Support/ClaudeCode/CLAUDE.md`, `/etc/claude-code/CLAUDE.md`) ;
    le `CLAUDE.md` et le dossier `rules/` du dossier de configuration du compte ; `CLAUDE.md`, `.claude/CLAUDE.md` et
    `CLAUDE.local.md` du dossier de travail et de chaque dossier au-dessus, de la racine vers lui ; à leur place,
    quand aucun de ceux-là n'existe (celui du compte, retrouvé au-dessus d'un projet rangé sous le dossier
    personnel, ne compte pas), `AGENTS.md` et `.claude/AGENTS.md` (son réglage par défaut, `claude-md-or-agents-md`) ;
    le `.claude/rules/` du projet (un dossier lié deux fois, ou dans lui-même, lu une fois). Ne sont pas comptés :
    les règles qui nomment les chemins où elles valent et les fichiers des sous-dossiers (chargés à la demande), les
    imports `@chemin` et sa mémoire automatique (ce qu'ils ajoutent tombe dans la part suivante) ;
  - Codex (« AGENTS.md ») : `AGENTS.override.md`, sinon `AGENTS.md`, dans son dossier (`CODEX_HOME`, le dossier du
    compte) ; puis de la racine du projet (le dépôt git le plus proche au-dessus du dossier de travail, sinon le seul
    dossier de travail) jusqu'au dossier de travail, un fichier par dossier, `AGENTS.override.md` avant `AGENTS.md`,
    jusqu'à 32 Kio pour le projet (`project_doc_max_bytes` par défaut) ; un fichier vide ne compte pas ;
- **le reste qu'il ajoute** (son contexte de session, ses outils et ses serveurs MCP) : seul le compte du fournisseur
  le dit, ce qu'il tient au-delà des parts pesées ; jamais deviné (rien quand le compte tient moins). Les parts étant
  estimées, ce reste l'est aussi : une estimation trop haute le réduit.

**Le taux** (`context::Rates`, décision du 2026-11-11) : 3,3 octets le token au départ (ce qu'a compté un vrai tour de
Claude Code pour de la prose anglaise), puis appris modèle par modèle sur ce que le fournisseur compte, en mémoire
seulement (zéro octet sur le disque, de nouveau 3,3 à chaque lancement). Deux sortes d'appels l'apprennent : un appel
dont a1pa pèse toute la requête (une clé, un serveur : le compte n'est que des parts d'a1pa, les images retirées), et
deux tours de suite d'un CLI sur le même modèle, Smart-Compact actif, où l'écart des parts d'a1pa est mis en face de
l'écart du compte (la part propre du CLI, la même d'un tour à l'autre, tombe) seulement quand les parts ont bougé de
16 Kio au moins. Un compte de moins de 2 Kio, ou qui ferait un taux hors de 1 à 8 octets le token, n'apprend rien ;
chaque nouveau compte pèse deux fois plus que ceux d'avant. Un modèle appris par une clé sert aussi le même modèle par
un compte. La place de la vue dans la fenêtre (`chat::fit`) garde ses trois octets le token, prudents. Les octets de
chaque part se montrent à côté de ses tokens : eux sont exacts.

Rien n'est écrit sur le disque : la répartition du dernier appel de chaque sorte et la moyenne des appels de la même
sorte du lancement vivent en mémoire, passent aux interfaces par `EngineEvent::Context`, et les dernières de chaque
conversation sont redonnées à une interface qui rejoint l'hôte. La fenêtre les montre en tête de l'inspecteur de
mémoire (les sortes d'appel vues, en boutons ; pour celle choisie, une barre contre la fenêtre du modèle, une ligne par
part avec ses octets, ses tokens au dernier appel et leur moyenne, chaque skill, les niveaux de la vue et chaque
fichier d'instructions avec sa part du contexte sous leur part, « Optimiser » à côté des fichiers d'instructions, qui
revient à la conversation pour dire comment le travail part, la place restante, ce que le fournisseur a compté et le
taux), et en une ligne dans l'info-bulle du bouton du modèle ; le terminal, dans un dialogue de sa palette (« Où part
le contexte », Tab d'une sorte à l'autre, la même barre en caractères de blocs, un caractère par palier de la rampe
pour qu'elle se lise sans ses couleurs), dont les lignes défilent aux flèches quand elles ne tiennent pas ; le
téléphone, en une ligne au pied du panneau du modèle qui ouvre une feuille des mêmes lignes.

**Optimiser les instructions** (`crates/engine/src/optimize`) : offert dans une conversation liée à des dossiers
qui ont un fichier d'instructions (la palette, le menu du dossier, le menu des dossiers du panneau Git, et de
lui-même pour un fichier de plus de 40 Ko ou qui grossit vite, jamais optimisé ; un fichier optimisé ne la propose
de nouveau que s'il a grossi d'un cinquième depuis la fin du dernier appel de son travail, ou depuis ses fichiers
rendus, quelle que soit sa taille, dans son dépôt comme dans ses copies de travail). Il tourne sur un agent de code, celui de la
conversation d'abord, sur le meilleur modèle de son catalogue à l'effort élevé, un seul travail à la fois sur des
dossiers. a1pa garde d'abord une copie des fichiers d'instructions et des docs (`STORAGE.md`), sort de lui-même les
journaux d'un fichier de plus de 40 Ko pour qu'il se charge (le journal des décisions, un changelog ; jamais une
autre section), puis envoie la consigne en anglais, qui joint les fichiers d'avant et demande de ne rien perdre, de
ne viser aucune taille (garder dans le fichier toute règle qui vaut pour toutes les tâches, n'en sortir que les
journaux et le détail que seules certaines tâches lisent), de ne rien committer, de dire quelles tâches lisent
chaque doc et de faire relire le résultat par un agent neuf. « Rendre les fichiers d'avant » échange tous les
fichiers ou aucun, sans toucher un fichier changé depuis par un autre, et son Annuler refait le travail.

Les messages « Envoyer maintenant » qu'un connecteur reçoit pendant un appel portent un ticket du moteur :
le message reste dans la file durable jusqu'à sa prise pour transmission, y compris s'il attend dans un tampon
de protocole. Le ticket ne garde qu'une référence faible au moteur et l'identifiant local de l'appel : une copie
ne l'admet pas deux fois et un ticket d'un ancien appel ne livre rien au suivant. L'annulation et l'admission
prennent le même verrou de métadonnées. Le connecteur réclame le contenu seulement quand son protocole est prêt
à le transmettre ; les API attendent d'abord leur vol unique. Stop interrompt aussi cette attente et les messages
déjà admis dans un lot, mais pas transmis, sont rendus dans `End.left`. La préparation initiale d'un appel garde
son admission normale par la file du moteur ; ce contrat n'attend pas un accusé de réception distant.
Les réponses aux questions de l'agent passent par le même ticket, sans entrer dans la file : elles restent avec
leurs questions, non dites, jusqu'à la prise, qui en fait le message de l'utilisateur ; un ticket dont les réponses
sont déjà parties n'est plus en attente et ne livre rien (`MEMORY.md` §7.7).

### 6.15 Le travail en arrière-plan d'un agent de code

Un agent de code peut laisser tourner du travail en arrière-plan : une commande (un serveur de dev, un long build), une
surveillance de sa sortie, un sous-agent à lui. a1pa le montre près du composer, dans les trois interfaces, avec la fin
de ce qu'il écrit et un moyen de l'arrêter (`alpaa_engine::jobs`, `alpaa_core::Job`).

- **Claude Code** (lu dans son flux `stream-json` et dans le binaire de la 2.1.322) : `system`/`background_tasks_changed`
  donne à chaque changement l'ensemble vivant (`task_type` : `local_bash` pour une commande, avec `shell_kind`
  `monitor` pour une surveillance ; `monitor_ws` et `monitor_mcp` pour d'autres surveillances ; `local_agent` et
  `local_workflow` pour ses sous-agents ; une entrée `ambient` est son propre entretien, laissée de côté) ;
  `task_started` peut le précéder pour un travail lancé en arrière-plan ; `task_notification` dit comment il a fini
  (`completed`, `failed`, `stopped`), avec un résumé et le fichier de sa sortie. Deux requêtes de contrôle agissent
  dessus : `stop_task` et `get_task_output` (les 8 derniers Kio écrits, que l'interface relit chaque seconde tant
  qu'elle les montre, sans les séquences d'échappement et en gardant de chaque ligne ce qu'un retour chariot a laissé
  en dernier).
- **Un travail arrêté finit en entier**, aussi sous Windows : Claude Code l'arrête par `taskkill /T` sur son shell, que
  ce soit à la demande de l'utilisateur ou de lui-même (sa limite de temps), ce qui n'atteint pas ce que Git Bash a
  lancé par `exec` (son parent, un shell fourché, est déjà sorti ; vu à l'essai réel, un `sleep 300` survivait à
  l'arrêt). Chaque processus du travail écrit dans le fichier de sa sortie : quand la notification d'un travail arrêté
  (`stopped`) nomme ce fichier, a1pa demande au système (le Restart Manager) quels processus le tiennent encore, et
  finit ceux que ce CLI a lancés (son job), sauf le CLI lui-même, avec ce qu'ils ont lancé (sauf ce qui montre une
  fenêtre, §1.2) ; un processus hors du CLI qui le lit (un éditeur, un `tail`) reste. Limite dite telle quelle : un processus du travail qui ne tient plus ce
  fichier (sa sortie envoyée ailleurs, `> dev.log`) n'est pas trouvé, et meurt avec l'app.
- **Un tour qui finit pendant que du travail tourne garde son processus** : en mode `-p`, Claude Code attend son travail
  d'arrière-plan une fois son entrée finie, et prend des tours à lui sur ce qui en sort, que la conversation ne
  verrait pas ; avant, a1pa le tuait avec son arbre 10 s après la réponse (le serveur de dev mourait, et le tour durait
  10 s de plus). Désormais le tour se termine à la réponse, et le processus reste, son entrée ouverte pour les arrêts,
  tant que son travail vit. Un tour qu'il commence de lui-même est interrompu aussitôt (requête `interrupt`), jamais
  son processus tué pour cela ; les messages de ses sous-agents (`parent_tool_use_id`) sont les leurs, et ce qu'ils
  demandent passe à la conversation comme pendant un tour, selon le mode. Chaque travail qui finit de lui-même, ou que
  Claude Code arrête lui-même (sa limite de temps), jamais un arrêt de l'utilisateur, revient à l'agent dès que la fin
  de sa sortie est lue (dans son fichier, sinon par `get_task_output`) : un rapport de la conversation (kind `work`,
  par le courrier du `docs/MEMORY.md` §7.2) « [Background] A command you left running in the background when your
  turn ended finished: … », avec le résumé de Claude Code, la fin de sa sortie et le fichier où elle est entière ; il
  ouvre un tour d'a1pa. Le message qui retire un travail de l'ensemble et sa notification peuvent venir dans l'un ou
  l'autre ordre (une seconde de grâce). Un processus qui sort avec du travail vivant l'emporte : chacun est rapporté
  « coupé ». Une fois rien en cours et chaque rapport parti, le processus est fermé, lui seul : ce qu'une commande
  finie a laissé tourner survit à l'appel et meurt avec a1pa, comme pour tout appel. Rien de cela n'est écrit sur
  disque ; tant qu'il tourne, fermer la fenêtre laisse a1pa travailler en arrière-plan.
- **L'identifiant d'un travail** n'est unique que dans son processus : le moteur le donne aux interfaces précédé du
  numéro de son processus. La fin d'une sortie, relue chaque seconde tant qu'elle se montre, est lue par le moteur et
  gardée : la première lecture attend le CLI (5 s au plus), les suivantes répondent tout de suite avec la dernière
  pendant que la suivante se fait, si bien qu'une interface cliente n'attend jamais le CLI pour ses autres commandes.
- **Smart-Compact coupé**, le processus gardé tient encore la session native pendant que le tour suivant la reprend
  dans un autre processus : il n'y fait plus de tour (chacun est interrompu), mais Claude Code peut y noter la fin de
  son travail, et `--resume` pourrait suivre cette branche (à vérifier avec un vrai CLI). Limites dites telles
  quelles. Depuis le 2026-11-16, l'observation d'une surveillance est livrée au courrier avant l'interruption
  du tour invisible : un message `user`, `origin.kind = task-notification`, sans `subkind`, dont
  `origin.runId` nomme un `run_id` de Monitor connu et encore vivant. Son `uuid` déduplique la livraison ;
  une fin de commande voisine ne devient pas une observation. Le rapport dit que c'est une sortie de tâche,
  jamais un message ni un accord de l'utilisateur. Sans cette provenance, une ancienne version garde le
  rapport de fin habituel. Les fins sont dédupliquées par `run_id`, sinon `task_id`. La sortie du processus
  vide son flux jusqu'à sa fin avant de fermer les fils et leurs compteurs.
- **Le tour suivant**, Smart-Compact actif, lit dans l'état du tour, après la vue, ce qu'un tour précédent a laissé
  tourner et qui tourne encore, une ligne par travail (son genre et ce qu'il fait), et rien quand rien ne tourne
  (`jobs::still_running`, `docs/MEMORY.md` §7.2) : un second serveur de dev ne se heurte plus au premier sans que
  l'agent le sache.
- **Codex** : son app-server offre, en expérimental (`capabilities.experimentalApi`), `thread/backgroundTerminals/list`,
  `terminate` et `clean`, sans événement quand un terminal change ; l'app-server d'a1pa vit le temps d'un appel, et ses
  terminaux avec lui. Pas encore suivi.
- **Interfaces** : la fenêtre, une ligne calme par travail au-dessus du composer (trois au plus, sinon une ligne qui les
  compte, ouvre leur liste au-dessus d'elle et offre « Tout arrêter »), ce qu'il fait et depuis quand, à la minute,
  « Sortie » qui ouvre juste au-dessus de la ligne la fin de ce qu'il écrit (ses 8 dernières lignes, en police de code),
  et « Arrêter » ; le bloc grandit vers le haut, si bien que la ligne qu'on vient de toucher ne bouge pas sous le
  pointeur ; une sortie ouverte reste au-dessus de la ligne qui compte quand la liste est repliée, chaque ligne coupée
  à la largeur de sa boîte, et se ferme quand une autre conversation se montre. La palette de la fenêtre et celle du
  terminal ont « Sortie : … », « Arrêter : … » et « Tout arrêter en arrière-plan » ; le terminal montre les mêmes
  lignes dans le dock, le téléphone aussi, un appui ouvrant la sortie au-dessus. Le temps de chaque travail se
  redessine quand son texte change (à la minute, puis en jours). Commandes de l'hôte `stop_jobs` et `job_output`,
  événement `Jobs`, rejoué au client qui rejoint.

### 6.16 Les serveurs MCP de l'utilisateur dans les tours d'a1pa

Claude Code, Codex et les agents lancent eux-mêmes les serveurs MCP de l'utilisateur. Pour les tours qu'a1pa mène
lui-même (une API, un serveur de l'utilisateur), a1pa est leur client (`alpaa_connectors::mcp_client`,
`crates/engine/src/user_mcp`).

- **Où ils sont** : là où l'utilisateur les a déjà, lus à chaque appel des outils : le `.mcp.json` des dossiers de la
  conversation (la forme standard, `mcpServers`, `${VAR}` et `${VAR:-défaut}` remplacés, le programme lancé dans ce
  dossier, un chemin relatif trouvé là), les réglages de Claude Code (le fichier `.claude.json` de `CLAUDE_CONFIG_DIR`
  ou du dossier de l'utilisateur : les serveurs d'un dossier de la conversation, sous `projects`, puis les siens,
  lancés dans le premier dossier de la conversation), ceux de Codex (`[mcp_servers]` du `config.toml` de
  `CODEX_HOME`, `enabled = false` respecté, `bearer_token_env_var` en en-tête), et ceux qu'il écrit pour a1pa
  (`[mcp.<nom>]` : `command`, `args`, `env`, `cwd`, ou `url` et `headers`, gardés tels qu'écrits ; `off = true` coupe
  aussi un serveur trouvé ailleurs, `off = false` rallume un serveur que Codex coupe). Une adresse sans `type` est en
  HTTP. Un même nom est celui de la première source, dans cet ordre depuis a1pa.
- **Deux outils fixes** (`docs/MEMORY.md` §7.10) : `mcp_tools` (sans serveur, chaque serveur, d'où il vient, et ses
  outils s'il tourne déjà : une liste ne démarre rien ; avec un serveur, il démarre et donne ses outils entiers avec
  leur schéma, un seul avec `tool`) et `mcp_call` (un serveur, un outil, son entrée ; ce que le modèle met à côté de
  `input` part avec elle, une entrée qui n'est pas un objet est dite). Leurs définitions ne nomment ni serveur ni
  outil : ajouter ou retirer un serveur ne touche pas au cache.
- **Le client** : un programme sur son entrée et sa sortie, un message JSON-RPC par ligne, ou une adresse en HTTP
  « streamable » (la réponse en JSON ou en flux d'événements, `Mcp-Session-Id` et `MCP-Protocol-Version` redits à
  chaque requête ; une session que le serveur a oubliée, un 404, est saluée de nouveau et l'appel refait une fois).
  Un serveur démarre à son premier usage, reste 10 minutes après le dernier, une session par serveur pour toutes les
  conversations, et meurt avec l'app (le job des CLI sous Windows, le gardien ailleurs). Une erreur que le serveur
  répond à une requête ne le relance pas ; une panne du chemin vers lui, si. Ses demandes au client (racines,
  échantillonnage, formulaires) reçoivent qu'a1pa n'en offre pas ; un ping, sa réponse.
- **Le mode** : en Plan, dans une conversation liée à des dossiers, seul un outil que son serveur dit en lecture seule
  (`readOnlyHint`) est appelé ; ailleurs, l'appel part, comme un outil d'agent en accès complet.
- **Ce qui revient** : le texte (coupé tête et queue à `CAP` comme toute sortie d'outil, avant que le modèle le lise),
  les images pour un modèle qui lit les images (sinon leur nombre, dit), une ressource par son texte ou son adresse ;
  un outil qui dit avoir échoué commence par « error: ». Un serveur qui demande une connexion (401, 403) le dit : a1pa
  ne sait pas encore la faire pour lui.
- **La liste** (Réglages > Agents, « Serveurs MCP » ; dans le terminal, le dialogue du même nom de la palette) :
  chaque serveur trouvé pour la conversation montrée (les `.mcp.json` de ses dossiers avec les autres), d'où il vient,
  comment il se joint, tel qu'écrit dans ses réglages (un `${VAR}` reste son nom ; ni l'utilisateur, ni le mot de
  passe, ni la requête d'une adresse, ni la valeur d'un argument qui nomme un secret, `--token x`, `API_KEY=x`), et
  son état lu sans rien démarrer : en marche avec ses outils comptés (où qu'il tourne), démarre au premier usage,
  coupé, ou joint d'une façon qu'a1pa ne parle pas. Un fichier qui ne se lit pas (un JSON abîmé) est dit plutôt
  que de ne rien trouver. Un bouton par serveur (Entrée dans le terminal) le coupe, par son nom partout où il est
  réglé, et l'arrête partout où il tourne, ou le rallume, dans les réglages d'a1pa (`[mcp.<nom>] off`, une entrée
  devenue vide retirée) ; c'est montré tout de suite, écrit hors du fil de l'interface, et fusionné serveur par
  serveur avec ce que l'utilisateur écrit à la main dans le fichier entre-temps. Commandes de l'hôte `mcp_servers`
  et `set_mcp_off` (protocole 80), lues à côté de la ligne du client, la seconde gardée pour l'hôte suivant. Une
  capture ou une démo ne lit pas les réglages des CLI de l'utilisateur ; `A1PA_DEMO_MCP` lui donne trois serveurs.
- **Pas encore** : la connexion OAuth d'un serveur distant ; plusieurs appels à la fois sur un même serveur (un appel
  attend le précédent).

---

### 6.17 La liste de tâches d'un agent

Ce qu'un agent dit faire dans le tour en cours se lit dans son propre flux, jamais deviné, et devient une seule forme
(`alpaa_core::todos`, une étape : ses mots et son état, à faire, en cours ou faite), montrée en carte discrète sous ce
que l'agent écrit, dans les trois interfaces (`EngineEvent::Todos`, la liste entière à chaque changement) :

- **Claude Code** : ses outils de tâches, `TaskCreate` (un sujet ; son numéro vient dans son résultat, « Task #3
  created successfully: ... »), puis `TaskUpdate` par ce numéro (un état, `deleted` qui la retire, un nouveau sujet),
  et l'ancien `TodoWrite` (la liste entière d'un coup). Ceux d'un sous-agent (`parent_tool_use_id`) ne comptent pas.
  Depuis sa 2.1.268, Claude Code ne les donne d'office qu'aux modèles que sa documentation nomme (jusqu'à Opus 4.7,
  Sonnet 4.6 et Haiku 4.5) et les laisse de côté sur les plus récents, sauf si une règle en nomme un
  (code.claude.com, Tools reference, « Task tool availability », lu le 2026-11-12) : un appel d'agent de code passe
  `--allowedTools TaskCreate` (`claude_args`), qui ne change aucune permission (ces outils ne demandent rien) et
  laisse gagner une règle de refus de l'utilisateur. Le modèle les charge par `ToolSearch`, comme Claude Code le
  fait pour ses outils différés. Ces outils sont aussi proposés sans projet lié.
  Ces appels restent journalisés comme les autres : la carte en est une lecture de plus. L'`activeForm` d'une tâche
  (« Running the tests » pour « Run the tests »), que sa documentation dit montrée pendant qu'elle est en cours,
  devient les mots de l'étape en cours (`Todo::doing`, lu par `Todo::words`) dans les trois interfaces ; une étape
  faite ou à faire garde son sujet.
- **Codex** : `turn/plan/updated` de l'app-server (`plan`, chaque `step` et son `status`), seulement pour le tour en
  cours (un autre fil, un autre tour, n'en changent rien). Codex n'enregistre son outil `update_plan` que si sa
  configuration l'allume (`tools.update_plan.enabled`, faux par défaut en 0.166 : son source, `UpdatePlanToolConfig`,
  lu le 2026-11-12 ; sa documentation n'en dit rien) : un appel d'agent de code passe
  `-c tools.update_plan.enabled=true`, un chat et une compaction non.
- **Agent ACP** : la mise à jour `plan` de la session (`entries`, chaque `content` et son `status`), qui remplace la
  liste entière, comme le protocole le dit.

Un état qu'un agent plus récent ajouterait se montre « à faire », jamais coché sur une supposition. La liste est
celle de l'appel : un nouvel appel (le message suivant, une reprise après une limite) part sans elle, et elle s'en va
à la fin du tour ; une liste redite telle quelle n'est pas redite aux interfaces. L'hôte la garde pour une interface
qui le rejoint. Ses mots passent par `words::plain`, comme toute parole d'un fournisseur affichée.


### 6.18 La recherche web du fournisseur

Une clé d'Anthropic ou d'OpenAI offre la recherche web que son API fait elle-même, quand la conversation la propose
(`ToolHost::web_search`, `alpaa_engine::web_search`) et que la liste du fournisseur ne dit pas que le modèle ne l'a pas
(`capabilities.server_tools.web_search` chez Anthropic ; la liste d'OpenAI n'en dit rien). Aucun service tiers : le
fournisseur cherche et facture ses recherches, 10 dollars les 1 000 chez l'un comme chez l'autre, sans le facteur d'une
vitesse, les pages lues comptées comme entrée (platform.claude.com, pricing : une recherche en échec n'est pas facturée ;
developers.openai.com, pricing, « Web search (incl. images) », et son guide : seule une action `search` est facturée ;
lus le 2026-11-12).

- **Anthropic** (platform.claude.com, web search tool, lu le 2026-11-12) : `{"type": "web_search_20250305", "name":
  "web_search"}` à la fin des outils, la version que tous les modèles prennent et appellent directement. Les blocs
  `server_tool_use` et `web_search_tool_result` reviennent tels quels dans la requête suivante d'un même appel
  (`encrypted_content` et `encrypted_index` compris) ; l'appel est journalisé en `tool` (`web_search {"query": …}`),
  les pages lues en `echo` (« titre adresse », une par ligne ; une recherche en échec, `error: <code>`), et la réponse
  garde ses mots. `pause_turn` redemande.
- **OpenAI** (developers.openai.com, web search, lu le 2026-11-12) : `{"type": "web_search"}` et `include:
  ["web_search_call.action.sources"]` ; un `web_search_call` est journalisé en `tool` (`web_search {"query": …}`, ou
  `{"url": …}` pour une page ouverte ou parcourue) et ses pages en `echo` (une adresse par ligne ; une recherche en
  échec, `error: …`) ; il ne repart pas dans la requête suivante (rien n'est gardé chez OpenAI, `store` à faux). Les
  citations de la réponse (`url_citation`) nomment des pages que la recherche a déjà journalisées : elles ne sont pas
  journalisées à part (un résultat sans appel répondrait à l'appel suivant dans chaque lecture des étapes).
- **Le coût** : chaque requête dit ses recherches facturées (`Usage::web_searches` : `usage.server_tool_use.
  web_search_requests` chez Anthropic ; chez OpenAI, ses `web_search_call` d'action `search` qui n'ont pas échoué), et
  le prix d'un modèle, celui de la table ou celui de l'utilisateur (`[prices."modèle"]`, qui reste le prix des tokens),
  y ajoute 10 000 micro-dollars par recherche (`alpaa_connectors::searches_cost`) ; un modèle dont les tokens n'ont pas
  de prix connu compte quand même ses recherches, à leur prix fixe. Le relevé garde ce coût dans celui de chaque ligne
  (`STORAGE.md` §8), sans format nouveau ; le nombre des recherches n'est écrit nulle part.
- **Repli** : une requête que le fournisseur refuse pour sa recherche (une organisation qui l'a coupée dans sa console,
  un modèle qui ne l'a pas : la liste d'OpenAI n'en dit rien) repart tout de suite sans elle, et ce modèle de cette clé
  ne la reçoit plus jusqu'au prochain lancement (`Said::refused_web`). La recherche est lue une fois au début d'un
  appel (`MemoryTools::web`) : la couper pendant un appel prend l'appel suivant ; elle compte dans la clé du vol unique
  (§6 de `MEMORY.md`). Une branche et une conversation reprise à neuf gardent le choix de l'utilisateur.
- **Les outils restent fixes** : la recherche est proposée par défaut aux conversations commencées depuis
  (`Meta::prompt` 8) ; une conversation commencée avant garde ses outils. L'utilisateur la coupe ou l'allume pour une
  conversation depuis la palette de la fenêtre et du terminal (`Meta::web`, commande de l'hôte `set_web`) : ses outils
  changent une fois. Les compactions, les titres et la question à côté n'ont aucun outil.
- **Les étapes** : une recherche se compte « 1 recherche web » dans la ligne des étapes et se déplie en « Web : sa
  requête », puis les pages qu'elle a lues (`activity::unfold::Step`, la même lecture pour chaque interface) : dans la
  fenêtre, cinq liens (son titre, puis son domaine en petit ; un clic l'ouvre, son adresse en info-bulle), puis « et N
  autres pages », qui les montre toutes d'un clic ; dans le terminal, toutes, chacune son titre et son adresse en lien
  (OSC 8, Ctrl et un clic, « Ouvrir un lien »). Le téléphone ne déplie pas les étapes.

### 6.19 Les images faites par un fournisseur

`generate_image` (`MEMORY.md` §7.14) passe par les connecteurs qui font des images (`alpaa_connectors::image_gen`) :
une clé d'OpenAI, par son API Images (developers.openai.com, guide de la génération d'images et référence de l'API, lus
le 2026-11-12), et un serveur de l'utilisateur fait du préréglage d'un service dont l'API d'images prend le même point
d'entrée et la même réponse (`Maker::of_preset`) : xAI et Google Gemini, avec sa clé ; et un compte ChatGPT, par
l'outil d'images propre de Codex (ci-dessous). Together AI n'est pas relié : son API d'images prend d'autres champs
(`width`, `height`,
`response_format: "base64"`) ; aucun autre préréglage ne documente ce point d'entrée. Un serveur fait de zéro n'en fait
pas : rien ne dit qu'il en a.

- **Qui la fait** (« Modèle d'image », Réglages, section Modèles, la palette de la fenêtre et celle du terminal ;
  `image_order` dans le fichier de config, absent : automatique, le défaut) : automatique, le connecteur de la
  conversation d'abord s'il en fait (celui des réglages pour une conversation qui n'en a pas choisi), puis les autres
  dans l'ordre des connecteurs ; « Mon ordre » (les flèches des Réglages, « X d'abord » dans les palettes) vaut tel
  quel, celui de la conversation à sa place dedans, et ceux qu'il ne nomme pas viennent après lui dans l'ordre des
  connecteurs ; un connecteur retiré en sort, et un ordre qui n'en nomme plus aucun redevient automatique. Un
  connecteur à sa limite est sauté. La section ne se montre que si un connecteur fait des images (une ligne qui le
  nomme quand il est seul), « Automatique » et « Mon ordre » disant lequel vaut ; les palettes ne proposent pas le
  choix en vigueur. Commande de l'hôte `set_image_order` (protocole 106) ; un client, qui ne reçoit aucune clé, sait
  par `ConnectorView::images` quels connecteurs en font.

- **La requête** : `POST /images/generations`, `{"model", "prompt", "size", "n": 1}`, la taille parmi `auto`,
  `1024x1024`, `1536x1024`, `1024x1536` ; l'image revient en base64 (`data[0].b64_json`, toujours pour un modèle GPT
  Image), PNG. Le modèle : `gpt-image-2.6-flare` (celui que le guide nomme pour une nouvelle intégration, lu le
  2026-11-12), puis `gpt-image-2.5-flare`, `gpt-image-2`, `gpt-image-1.5` et `gpt-image-1-mini` quand la clé n'a pas le
  précédent (404 « does not exist », ou 403 « does not have access ») ; une clé qui n'en a aucun passe au connecteur
  suivant, jamais dite comme un refus.
- **xAI** (docs.x.ai, référence de l'API des images et page des modèles, lues le 2026-11-12) : la même adresse sous
  celle du serveur, `"response_format": "b64_json"`, la taille dite en rapport (`aspect_ratio` `1:1`, `3:2`, `2:3`,
  `auto` envoyé tel quel ; aucun `size`) ; `grok-imagine-image-2.0` puis `grok-imagine-image`. Le coût est celui que la
  réponse compte (`usage.cost_in_usd_ticks`, 10 000 000 000 au dollar), sinon le prix de la page (0,04 et 0,02 dollar
  l'image). L'image peut revenir en JPEG.
- **Google Gemini** (aistudio.google.com, compatibilité OpenAI, guide de la génération d'images et page des prix, lus
  le 2026-11-12) : `prompt`, `model`, `n` et `"response_format": "b64_json"` ; aucune taille envoyée (les valeurs de
  `size` ne sont dites nulle part, et `aspect_ratio` passe par `extra_body` sous une forme que la page ne montre pas :
  à essayer pour de vrai avant de l'envoyer) ; `gemini-nano-banana-2.1` (que le guide
  recommande), puis `gemini-3.1-flash-image`, `gemini-3.1-flash-lite-image`, `gemini-3-pro-image` et
  `gemini-2.5-flash-image` (arrêté le 2027-03-15). La réponse ne dit pas ses tokens : l'image compte au prix de la page
  pour 1K (0,0336 dollar ; 0,067 pour `3.1-flash-image`, 0,134 pour `3-pro-image`, 0,039 pour `2.5-flash-image`), sans
  l'entrée. Aucun point d'entrée d'édition n'est documenté : pour une image d'après d'autres, il est écarté avant
  que les images soient lues (et si aucun connecteur ne peut, l'agent l'entend).
- Les en-têtes du serveur partent avec la requête, un nom qu'a1pa envoie déjà (`authorization`, `content-type`)
  remplacé ; un serveur xAI ou Gemini sans clé ne fait pas d'images.
- **Un compte ChatGPT, par Codex** (`CodexCli::make_image`, `cli/codex_image.rs` ; source de Codex 0.166 lue, puis
  essai réel du 2026-11-12) : l'app-server de Codex n'a aucune demande d'image à lui ; son outil d'images
  (`image_generation`, stable et actif par défaut, son extension d'images) demande `gpt-image-2` au service du compte
  avec sa connexion, garde l'image sous `CODEX_HOME/generated_images/<fil>/<appel>.png` et le dit par un élément
  `imageGeneration` (`status`, `savedPath`, `result` en base64, `failure`, qui ne dit qu'une limite). a1pa lance donc
  un app-server sur le dossier du compte, avec les réglages d'un chat (nos instructions à la place de celles de
  Codex, ses serveurs MCP et son `notify` coupés, jamais de demande, sandbox en lecture seule, dans un dossier
  temporaire à lui), ses outils coupés sauf l'outil d'images et le mode code, allumés en toutes lettres
  (`--enable`, le `config.toml` du compte pouvant les couper ; `codex_args::image_args`) : chaque modèle du catalogue
  de Codex déclare ses outils `code_mode_only` (sa liste des modèles), et sans l'hôte du mode code un tel modèle n'en
  atteint aucun (vu à l'essai : le tour finit par « done » sans image). Un fil éphémère (60 s pour l'ouvrir), puis un
  tour (le temps d'une image, 300 s) sur le modèle léger du compte (celui par défaut si le compte liste ses modèles
  sans lui) à l'effort « low » (`serviceTier` `default`, le `config.toml` du compte pouvant fixer un niveau plus
  cher), dont l'entrée donne la description, la forme en mots (l'outil ne prend aucune taille : `auto` toujours) et
  les chemins des images dont partir (`referenced_image_paths`, 5 au plus : `Way::most_images` ; PNG, JPEG, WebP ou
  GIF, ce que Codex lit : pour une image d'un autre type, le compte est écarté, et Codex lit lui-même le fichier, qu'a1pa
  ne lit alors que pour son type). Les instructions demandent, en cas d'échec de l'outil, son message d'erreur mot
  pour mot. Dès que l'élément arrive terminé, a1pa interrompt le tour (`turn/interrupt`) et ferme l'entrée : la
  suite (l'image renvoyée au modèle, une réponse) ne coûterait que de l'usage. L'image est lue dans `savedPath`,
  sinon dans `result` ; le dossier du fil sous `generated_images` (un fil éphémère d'a1pa) est retiré, et
  `generated_images` s'il reste vide. Aucun coût compté (l'abonnement) ; les fenêtres du compte sont relues ensuite.
  Une limite de l'élément (`failure.type` `usageLimitExceeded`, `resetsAt`) passe au suivant, donne l'heure du retour,
  et le compte n'est plus demandé avant elle (en mémoire, `Resting` : une limite d'images ne lie aucun tour) ; un
  échec dont les mots parlent des règles de contenu est un refus, transmis ; un autre échec de l'outil est une panne
  (redemandée 2 puis 8 secondes plus tard) ; un tour fini sans image (l'outil absent, une image dont partir que
  Codex n'a pas pu lire) passe au suivant, ses mots dits, comme une image faite qu'a1pa ne peut pas lire. Un compte
  dont le plan dit Free n'a pas l'outil : il ne compte pas parmi ceux qui font des images (`image_gen::makes`, qui
  dit aussi `ConnectorView::images`). Un compte déconnecté, sur une clé d'API, ou sans Codex installé passe au
  suivant. L'essai : une image faite en 24 s, une autre d'après elle en 20 s, sur le modèle léger à « low » ; rien
  n'est resté dans le dossier du compte.
- **D'après des images** (`images`, de 1 à 16, `MEMORY.md` §7.14) : la même requête part à `POST /images/edits`, les
  images dans le corps JSON en adresses `data:` (`"images": [{"image_url": "data:image/png;base64,..."}]`, jusqu'à 16
  images pour un modèle GPT Image ; chez xAI une dans `image`, plusieurs dans `images`, 5 au plus ; un connecteur qui en
  prend moins est écarté, 20 971 520 caractères au plus pour une, les mêmes tailles et la même réponse ; référence de l'API,
  lue le 2026-11-12). Une image plus lourde que ce qu'une adresse de cette longueur porte (15 Mio moins sa tête) est
  réduite avant l'envoi ; PNG, JPEG et WebP gardent leur type, GIF, BMP et TIFF partent en PNG ; une image qui ne peut
  pas être rendue assez petite n'est pas envoyée, et l'agent l'entend. Elle est préparée une fois pour tous les
  connecteurs et les modèles demandés. Les mêmes modèles, dans le même ordre ; un refus, l'image donnée, se dit « this
  request (its description or its image) ».
- **Le coût** : ses tokens (`usage.input_tokens_details.text_tokens` et `image_tokens`, `output_tokens`) aux prix de la
  page (texte en entrée 5 dollars le million, image en entrée 8, image en sortie 30, 32 pour `gpt-image-1.5` ;
  `gpt-image-1-mini` 2, 2,50 et 8), comptés pour la conversation comme un appel « autre » du connecteur
  (`Inner::count`, le relevé).
- **Les échecs** : un refus pour le contenu (une erreur 4xx qui le dit : « safety », « moderation », « content
  policy ») revient à l'agent dans les mots du fournisseur ; toute autre erreur 4xx (une clé que Gemini refuse par un
  400 `API key not valid`, une taille qu'un modèle ne prend pas) passe au connecteur suivant, ses mots lus aussi dans
  une liste d'erreurs ;
  une panne (pas de réponse, un fournisseur occupé ou en échec) est redemandée au même connecteur 2 puis 8 secondes plus
  tard, puis passe au suivant, comme une limite, une clé refusée ou sans crédit ; un connecteur à sa limite est sauté,
  et la réponse dit l'heure du premier retour connu.
  Quand aucune image ne se fait, le résultat est une erreur (il commence par `error:`, le mot d'a1pa pour un résultat
  en échec ; `is_error` chez Anthropic, `isError` par le serveur MCP local) : une phrase qui dit pourquoi, et l'heure
  du retour d'un connecteur à sa limite ; les interfaces marquent l'étape en échec (« 1 image non faite »). Dans la
  boucle d'a1pa, toute réponse d'un outil qui commence par `error:` part ainsi en échec dans le protocole du fournisseur,
  ses mots gardés. Une démo ou une capture ne joint jamais un fournisseur : une image à elle tient lieu de réponse.
  Un Stop de la conversation arrête l'image en route, sa requête avec elle, aussi quand un CLI l'a demandée par le
  serveur MCP local (le jeton de l'appel en cours) : un appel déjà arrêté n'en fait aucune.
- **L'affichage** : le résultat de l'outil dit où l'image est gardée (son chemin sur la machine pour le modèle,
  `files/<id>.png` dans le journal, `.jpg` ou `.webp` pour une image de ce type, lu dans ses premiers octets ; l'id
  dans le champ `images` de l'écho) ;
  `Activity::made` le lit, et l'image se montre sous la ligne des étapes, pliées ou non : dans la fenêtre en vignette
  qu'un clic agrandit, dans le terminal son chemin en lien que le système ouvre, au téléphone en vignette.

### 6.20 Un cache plus long (*écart validé*)

« Cache d'une heure des clés Anthropic » (Réglages, section Mémoire, la palette de la fenêtre et celle du terminal ;
`long_cache = true` dans le fichier de config, absent : coupé, le défaut) garde le cache des clés d'API plus longtemps,
là où le fournisseur l'offre, pour qu'une pause ne le fasse pas expirer ; c'est un écart du §6 de `MEMORY.md` (« pas
d'entrées d'une heure »), validé par l'utilisateur le 2026-11-12 sur ses mesures (`MEMORY.md` §12.2). Changé, il
vaut dès le tour suivant, sans redémarrage (les connecteurs sont construits de nouveau).

- **Anthropic** : chaque marque du cache demande une heure (`"cache_control": {"type": "ephemeral", "ttl": "1h"}`),
  toutes à la fois, puisqu'une entrée d'une heure doit précéder celles de cinq minutes ; l'écriture coûte 2 fois
  l'entrée au lieu de 1,25, la lecture ne change pas ; l'usage dit la part écrite pour une heure
  (`usage.cache_creation.ephemeral_1h_input_tokens`). Platform.claude.com, prompt caching, lu le 2026-11-12.
- **OpenAI** : pas allumé par `long_cache` : mesurées de la même façon (`cache_kept_twelve_hours`, lecture à 0,05 fois
  l'entrée pour gpt-6.1-sol et terra, à 0,1 pour astra et luna, écriture à 1,25 pour trente minutes et à 2,5 pour douze
  heures), ses douze heures ne gagnent rien avec une pause de 10 minutes tous les dix tours (tours 98,23 % lus depuis
  le cache pour trente minutes, 98,27 % pour douze heures, de 1,18 à 1,30 fois le coût du préfixe ; compactions
  96,46 % et 96,47 %, de 1,17 à 1,26 fois), ses trente minutes couvrant déjà la pause ; avec des pauses de 45 minutes
  ou de 2 heures, les tours passent de 95,82 % à 98,27 % pour 0,92 à 0,96 fois le coût, mais les compactions coûtent
  1,07 à 1,10 fois plus. La construction des connecteurs ne le donne donc qu'aux clés d'Anthropic. Prêt dans le connecteur : la requête demande douze heures (`prompt_cache_options.ttl = "12h"`, pour ses marques et la marque
  implicite), seulement pour un modèle du catalogue d'a1pa (tous d'après GPT-5.6, qui seuls l'acceptent dans l'API
  Responses ; un modèle que seule la liste de la clé nomme garde ses trente minutes) ; l'écriture coûte 2,5 fois
  l'entrée au lieu de 1,25 ; l'usage dit la part écrite pour douze heures
  (`usage.input_tokens_details.cache_write_tokens_details.ttl_12h_tokens`). Developers.openai.com, prompt caching, lu
  le 2026-11-12.
- **Le coût** se voit comme tout autre : chaque modèle connu a son prix d'écriture longue (`Rate::long_write`), compté
  sur la part que l'usage dit écrite longtemps (`Usage::cache_write_long`, jamais écrit sur le disque) ; un prix de
  l'utilisateur (`[prices."modèle"]`) compte ces écritures à son prix d'écriture. Les économies du cache de la page
  Analytics, calculées à la lecture sur les tokens du relevé, ne voient pas cette part : elles restent celles d'une
  écriture courte.
- **Le vol unique** compte une entrée vivante une heure ou douze, et les capacités du modèle le disent (`ttl_ms`).
- Les comptes et les agents gardent le cache de leur CLI ; un serveur de l'utilisateur ne dit rien d'un cache plus
  long. Aucune requête de maintien n'est envoyée pendant une pause : elle demanderait de refaire le préfixe d'un tour au
  repos, et l'entrée longue suffit.

### 6.21 Les sous-agents propres à un CLI

**Limites de la famille et délégation par a1pa** (2026-11-16, `MEMORY.md` §7.2) : dès qu'une limite choisie par
l'utilisateur est active, les nouveaux appels de code retirent les outils natifs de délégation et passent par les
sous-conversations d'a1pa. Même chemin sans limite avec « Sous-agents par a1pa seulement ». Un appel déjà ouvert
achève son travail avec ses outils d'avant ; les sous-agents observés restent comptés jusqu'à leur fin. Aucun
arrêt ni redémarrage de cet appel pour changer le réglage. Claude Code reçoit `--disallowedTools Agent Task` ;
Codex reçoit `agents.enabled=false`, `features.multi_agent=false` et `features.multi_agent_v2=false`, après les
arguments du compte pour que sa configuration ne contourne pas le choix de l'utilisateur. Les outils d'a1pa et le
prompt système restent inchangés. Le changement des outils natifs réécrit leur préfixe au premier appel réglé ;
aucune entrée de cache n'est réécrite par une limite qui n'a pas changé. Les plafonds documentés par session
(`CLAUDE_CODE_MAX_CONCURRENT_SUBAGENTS`, et `agents.max_concurrent_threads_per_session`, ancien nom `max_threads`)
ne garantissent pas une limite commune à plusieurs processus : ils ne servent donc pas à promettre cette garantie.
Sources officielles relues : [sous-agents de Claude Code](https://code.claude.com/docs/en/sub-agents),
[options du CLI](https://code.claude.com/docs/en/cli-reference),
[configuration de Codex](https://github.com/openai/codex/blob/main/codex-rs/config/src/config_toml.rs).

**Usage observé (2026-11-16, Claude Code).** Les requêtes d'un enfant sont attribuées au compte du
processus qui l'a lancé et au modèle nommé par la réponse, même après le tour ou un changement de compte.
Le relevé existant les compte une fois. Les copies des blocs `assistant` sont dédupliquées par `message.id` ;
leur sortie provisoire ne vaut pas une mesure. Le flux détaillé donne la sortie ; une interruption garde
seulement les compteurs reçus. Chaque fil affiche, par modèle, ses requêtes observées, son trafic, ses
premiers et derniers contextes, son pic et les requêtes dont la sortie reste incomplète. Ces compteurs,
propres au fil sans ses enfants, sont gardés dans sa tête compressée, versions anciennes lisibles
(`STORAGE.md` §8). Une correction après la fin s'applique dans l'ordre du flux, pendant une reprise ou
une écriture aussi, puis le fichier est réécrit. La vitesse du parent ne devient pas celle de l'enfant.

Les agrégats `result.modelUsage` sont un livre distinct : cumulatifs de session, enfants et appels internes
compris, à la différence de `result.usage` (fil principal du tour). Ils ne valent ni contexte ni nombre de
requêtes. À la fin du processus seulement, un dernier agrégat couvrant les observations complète le relevé,
après normalisation des alias explicitement donnés par le SDK. Sans attribution fiable du modèle racine,
ou si des compteurs sont arrivés après cet agrégat, seul l'observé est retenu : le complément interne est
inconnu. Sur reprise sans snapshot antérieur, le premier agrégat sert de base, compteurs déjà reçus des
requêtes en vol compris ; son intervalle ne récupère que l'observé. Les suivants peuvent compléter la suite,
jamais recompter le passé. Ce sont des mesures partielles, sans conversion en quota d'abonnement.
Source : [compteurs du SDK](https://code.claude.com/docs/en/agent-sdk/cost-tracking), lue le 2026-11-16.

Le skill de travail parallèle demande un périmètre, un livrable, une preuve de fin et les règles applicables,
sans recopier systématiquement le contexte du parent. Quand seul un résultat reste attendu, l'agent rend
la main au moteur, qui le livre ; il ne boucle pas sur un état inchangé. Une reprise regarde les résultats
et fichiers existants avant de recommencer. Aucun budget ni conseil d'économie ne passe dans son prompt.

Les sous-agents que Claude Code lance lui-même (son outil `Agent`, `Task` avant) sont suivis dans leur conversation,
en direct puis au rejeu (point 3 de la liste tirée de Paseo, `alpaa_connectors::cli::claude_subagents`,
`alpaa_engine::cli_agents`) ; lu dans le binaire de Claude Code 2.1.322 et essayé en vrai avec lui (2026-11-12).

- **Ce qui vient** : la requête `initialize` d'un agent de code porte `forwardSubagentText` (un champ de son schéma ;
  une version qui ne l'a pas le laisse sans lire) : chaque réponse, appel d'outil et résultat d'un sous-agent arrive
  alors en message à lui, `parent_tool_use_id` posé sur l'appel qui l'a lancé ; ses pensées ne sont jamais gardées,
  comme celles d'un tour (le champ fait aussi écrire à Claude Code les résumés de pensée de ses sous-agents, qu'a1pa
  laisse). Un sous-agent naît de cet appel (sa `description`, son `subagent_type`, aucune sorte quand l'appel
  n'en nomme pas, son `prompt`, la tâche qui ouvre son fil) et n'est dit qu'une fois qu'il tourne :
  `system`/`task_started` lie sa tâche à l'appel, ou un message à lui arrive d'abord ; un appel refusé avant que son
  sous-agent tourne (l'utilisateur l'a refusé, l'outil a échoué) n'est jamais dit et n'a pas de fil. Il dit s'il
  tourne en arrière-plan (`is_backgrounded`, plus tard un `task_updated`, ou l'appel répondu `async_launched`, le
  premier qui le dit ; `Subagent::Background` quand il y passe après son début). Au premier plan, il finit avec le résultat de son appel ; en arrière-plan (le défaut de
  Claude Code), avec la notification de sa tâche, l'appel répondu tout de suite : le
  processus gardé pour le travail en arrière-plan (§6.15) continue de lire ses messages après la fin du tour. Un
  sous-agent qu'un sous-agent lance arrive de même, son appel parmi ceux du premier, et finit de même. Le rapport
  d'un sous-agent en mode auto, par son outil `SubagentHandback` (son `message`), se montre comme sa réponse. Le
  résultat d'un outil d'un sous-agent est dit avant la fin que ce résultat apporte (celle du sous-agent qu'il avait
  lancé, puis la sienne s'il n'attendait que lui). Les identifiants de tâche valent pour la session : un sous-agent à
  qui l'agent donne encore du travail (son `SendMessage`) revient par `task_started` sous l'identifiant de sa tâche et
  celui d'un autre appel, autre nom du premier ; il repart en arrière-plan (`Subagent::Resumed`, le message qui le
  relance en tête), son fil relu de son fichier et tenu de nouveau, puis réécrit en entier quand il finit. Un message
  sous un appel jamais dit (une session reprise) n'a pas de fil : un sous-agent relancé par un processus qui ne l'a
  pas lancé (Smart-Compact coupé, un tour suivant) travaille sans fil, sa ligne reste « fini » et son travail se montre
  parmi les travaux en arrière-plan ; un processus qui s'en va finit ceux qui tournaient
  encore, en échec.
- **Son travail en arrière-plan** : un sous-agent en arrière-plan est aussi un travail en arrière-plan de Claude Code
  (`local_agent`, §6.15) ; ce travail porte l'appel du sous-agent (`Job::agent`, posé dès que le sous-agent est dit,
  même si l'ensemble des travaux l'annonce avant). Les interfaces le montrent dans la piste, avec son fil, jamais
  parmi les travaux en arrière-plan au-dessus du composer ; le moteur le compte toujours comme un travail qui tourne
  (le processus gardé, le rapport de sa fin, la ligne de l'état du tour suivant), et la palette garde son « Arrêter ».
- **Ce qui est gardé** : le fil d'un sous-agent en cours est tenu en mémoire et dit aux interfaces à chaque entrée
  (`EngineEvent::CliAgent` pour sa ligne quand il commence, passe en arrière-plan, finit ou repart ; `CliAgentEntry`
  pour chaque entrée, avec sa place dans le fil, si bien qu'une interface qui vient de lire le fil ne prend que la
  suite et relit le fil si une entrée lui manque ou arrive pendant qu'elle le lit ; une interface qui retrouve
  l'hôte oublie les sous-agents qu'elle croyait au travail, l'hôte lui redit ceux qui tournent ; protocole de l'hôte
  relevé à 105) ; une fois fini, il est écrit en entier à côté de la conversation (`agents/<appel>.zst`, `STORAGE.md` §8), une écriture à la fois (celle qui n'est
  plus le dernier état de son fil, repris entre-temps, est laissée) et lâché. Jamais dans le journal de la conversation, jamais lu par un modèle : le journal garde
  l'appel qui l'a lancé et son résultat, comme tout appel d'outil. Un appel d'un de ses outils et sa sortie sont coupés
  comme la sortie d'un tour (`clip_output`, sa tête et sa queue) : ils ne sont que montrés, et c'est ce qui borne un
  fil tenu pendant qu'il tourne ; ses réponses restent entières. Un sous-agent fini reste tenu jusqu'à ce que son
  fichier soit écrit. `Engine::cli_agents` donne les sous-agents d'une conversation (ceux gardés, la tête de leur
  fichier seule, puis ceux en cours), `Engine::cli_agent` le fil d'un sous-agent, lus hors du fil de l'appelant ; un
  client de l'hôte les demande par les commandes `cli_agents` et `cli_agent`, et un client qui rejoint reçoit la
  ligne de chaque sous-agent qui tourne (`Mirror`).
- **Ce qui se montre** (`subchats::track::agents`, les mêmes règles dans les trois interfaces, copie fidèle
  `web/track.js`) : la piste d'une conversation montre, après ses enfants, ceux qui tournent puis ceux du dernier tour
  (commencés depuis le dernier message de l'utilisateur que l'interface a chargé), les plus récents d'abord ; sa ligne
  compte ceux au travail (« 1 sous-agent au travail »), et seuls les autres quand elle n'a pas d'enfants. Une ligne
  par sous-agent : ce qu'on lui a demandé (sinon sa sorte), puis ce qu'il fait d'abord (au travail, fini, pas fini),
  « en arrière-plan », sa sorte, sous le titre qui nomme son CLI (« Sous-agents de Codex » ; « Sous-agents » seul
  pour ceux de deux CLI, une conversation passée de l'un à l'autre par la bascule ; le terminal, sans titre au-dessus,
  ajoute « Sous-agent de Codex » à la fin). Chaque sous-agent porte le nom de son CLI (`CliAgent::cli`, dit par le
  connecteur qui le suit, gardé dans la tête de son fichier, `STORAGE.md` §8). Rien d'un sous-agent ne remonte à la liste : ce que son CLI demande
  arrive à la conversation elle-même. Un clic (Entrée dans le terminal, un appui sur le téléphone) ouvre son fil en
  lecture seule, sans champ : sa tâche, ses réponses en Markdown, une ligne calme par étape (l'appel, puis la première
  ligne de son résultat), en direct pendant qu'il tourne, relu de son fichier ensuite ; un sous-agent au travail en
  arrière-plan s'y arrête (« Arrêter », Suppr dans le terminal, par son travail en arrière-plan ; la palette n'offre
  pour ce travail que son arrêt, jamais sa sortie). Dans la fenêtre, un dialogue au-dessus de la
  conversation (Échap ou un clic à côté le ferment) ; dans le terminal, un dialogue de la piste (les flèches et les
  pages défilent) ; sur le téléphone, une feuille qui prend la place de celle de la piste.
- **Après une limite** (point 51 de la liste de reprises) : les sous-agents lancés par l'appel en cours
  (`ChatState::agents_now`, avec celui qui a lancé chacun ; jamais ceux d'un processus gardé après son appel) et
  qu'il finit en échec sont notés (`agents_failed`) ; si l'appel finit à une limite d'usage, ils passent à la
  conversation (`agents_cut`), sauf ceux qu'un autre sous-agent coupé avait lancés (son travail tient le leur), et
  chaque appel suivant les nomme avec l'état du tour (`cli_agents::cut_block` : après la vue en mode Smart-Compact,
  avec l'objectif devant les nouveaux messages sans lui ; jamais avec une commande du CLI envoyée seule) : « The last
  turn was cut off before these subagents finished: », une ligne chacun, puis « Their work is still to do. The rest of
  that turn's work is in the conversation. ». Un fait que l'agent pèse contre la conversation, jamais un ordre ni la
  raison de la coupure : rien de son usage (AGENTS.md §3). La note tombe dès qu'un appel qui l'a portée répond, est
  coupé par la limite de sortie ou arrêté par l'utilisateur ; une panne ou un refus la gardent pour l'essai suivant
  (un autre modèle compris). En mémoire : après un redémarrage, rien ne les nomme.
- **Codex** (`codex_app::agents`, essayé en vrai avec son app-server 0.166 le 2026-11-13, les flux gardés dans
  `D:\a1pa-notes\trials\` : `p20-codex-subagents.jsonl`, `p21-codex-v1.jsonl`). Deux façons de lancer un
  sous-agent, toutes deux vues à l'essai et suivies :
  - un modèle dont le multi-agent est `v2` (`Model::multiAgentVersion`), sur un fil ouvert par `thread/start` : le
    sous-agent est dit sur le fil du tour par un élément `subAgentActivity` `started` (son fil, `agentThreadId`, et son
    chemin, `/root/read_readme`, dont la dernière partie le nomme : « read readme »), puis `completed` ; sa tâche n'est
    pas dite ;
  - un modèle dont le multi-agent est `v1` (`gpt-5.6-luna` à l'essai), et tout modèle dans le tour de code d'a1pa, qui
    reprend le fil de sa conversation (`codex_app::session`, Smart-Compact allumé : `gpt-6.1-sol`, pourtant `v2` au
    catalogue, l'a fait ainsi) : un `collabAgentToolCall` `spawnAgent`, dont la fin nomme le fil du sous-agent
    (`receiverThreadIds`) et dit sa tâche (`prompt`, sa première phrase en titre, la tâche entière en tête de son
    fil) ; sa fin est celle de son propre tour.

  Dans les deux cas, son fil arrive sur la même connexion, sous son id, comme celui d'un tour (son tour, sa commande,
  sa sortie, sa réponse ; un `userMessage` de sa tâche en `v1`, déjà dite) ; la fin de son tour est sa fin, et un tour
  à lui après sa fin le relance (`Subagent::Resumed`, au premier plan comme au départ). L'attendre est un
  `collabAgentToolCall` `wait`. Le journal de la conversation garde son lancement comme une étape du tour (par son
  chemin, ou l'appel `spawnAgent` et sa tâche) ; sa fin et l'attente sont la tenue des comptes de Codex, rien à garder.
  Archiver puis supprimer le fil du tour emporte ceux de ses sous-agents (vu à l'essai). Lu dans le schéma, pas vu :
  `interrupted` à sa fin, `interacted` quand on lui redonne du travail, plusieurs sous-agents, celui qu'un sous-agent
  lance (dit sur le fil de son parent), ses appels d'outils MCP et ses fichiers modifiés ; ses pensées ne sont jamais
  gardées. Codex ne lance aucun sous-agent depuis un fil éphémère (« no rollout found ») : le tour de code qui ne peut
  pas reprendre le fil de sa conversation (sans clé, ou Codex qui refuse la reprise) n'en a pas. La fonction
  `multi_agent` reste coupée dans un chat et une compaction (`OWN_TOOLS`), allumée dans un tour de code. Un sous-agent
  encore au travail quand l'appel finit (sa fin, un Stop, un silence, une sortie fermée) part avec son processus, pas
  fini. Les interfaces le montrent comme ceux de Claude Code, sous « Sous-agents de Codex » ; dans la fenêtre, son
  état reste entier et un titre trop long est coupé avant lui (`MenuItem::state`). Ses fils ne restent pas chez Codex
  (`codex_app::tidy`) : l'appel fini, en arrière-plan et sans que la réponse l'attende, un app-server à a1pa (lancé
  dans un dossier fixe d'a1pa, les serveurs MCP du compte coupés, jamais l'app de l'utilisateur) archive puis supprime
  chacun (`thread/archive`, puis `thread/delete`, qui ne prend qu'un fil archivé), jamais en écrivant dans la base de
  Codex, que l'app de l'utilisateur peut tenir ouverte ; un fil qu'il ne peut pas retirer reste tel quel, dit au
  journal (archivé si seule la suppression a échoué). Le fil de la conversation, lui, reste (il porte le cache de ses tours) ; avec Smart-Compact coupé, ses
  sous-agents restent aussi (le fil est celui de Codex, son historique gardé : un tour suivant peut leur parler).

### 6.22 Les règles qu'un projet ne garde que dans un outil

Certaines règles d'un projet ne vivent que dans un outil : la mémoire automatique de Claude Code d'un dossier
(`<config>/projects/<son nom>/memory/*.md`, son index `MEMORY.md` à part, l'en-tête `name` et `description` de
chaque fichier lu ; une mémoire `type: user`, qui parle de l'utilisateur et pas du projet, à part), et les fichiers
d'instructions qu'un seul outil lit (`CLAUDE.md`, `.claude/CLAUDE.md`, `GEMINI.md`,
`.github/copilot-instructions.md` ; `CLAUDE.local.md`, personnel, à part) quand le dossier a aussi `AGENTS.md` et
qu'ils disent plus qu'un renvoi vers lui. Les autres agents travaillent sans elles. `alpaa_engine::tool_rules` les
trouve (dans le dossier de chaque compte Claude et celui de l'utilisateur, le même texte une fois ; une mémoire ou
un fichier de plus de 64 Kio n'est pas une règle), sans rien écrire ; ce qu'« Optimiser les instructions » regarde
les porte (`Instructions::rules`, la règle avec le dossier où elle va), celles qu'`AGENTS.md` dit mot pour mot à
part. **Le nom**, tel que Claude Code 2.1.322 le fait (lu dans son binaire installé, 2026-11-12 ; 2.1.323 de même,
`tool_rules::claude_project`) : la mémoire suit la racine du dépôt git où est le chemin réel du dossier (ses liens
suivis ; le premier dossier au-dessus de lui qui a un `.git`, dossier ou fichier), celle de la copie de travail
principale pour une copie liée (son `.git` est un fichier qui nomme son dossier dans les `worktrees` du dépôt, qui
la nomme en retour ; un chemin de périphérique, un chemin réseau d'un autre serveur, un fichier de ces noms qui est
un lien ne sont pas suivis ; les liens le long de ces chemins, que Claude Code regarde aussi, ne sont pas vérifiés
ici), sinon ce chemin réel lui-même ; ce chemin, chaque unité UTF-16 hors lettres et chiffres ASCII changée en
tiret, est le nom ; au-delà de 200 unités, les 200 premières, un tiret, et l'empreinte du chemin (chaque unité
ajoutée à 31 fois l'empreinte, sur 32 bits, sa valeur absolue) en base 36. Des dossiers d'un même dépôt partagent
cette mémoire : elle est proposée une fois, pour le premier. Ce qui déplace la mémoire (`autoMemoryDirectory` dans
ses réglages, un nom imposé par `CLAUDE_CODE_PROJECT_DIR_NAME`, un dossier de mémoire donné par une variable) n'est
pas suivi : seul l'endroit par défaut est lu.

- **Les fichiers d'un seul outil** : ce qu'ils disent au-delà de leurs renvois (`@AGENTS.md`, une courte ligne qui
  ne fait qu'y envoyer : « voir », « lire », « suivre »), paragraphe par paragraphe : seuls ceux qu'`AGENTS.md` ne
  tient pas mot pour mot font la règle (un fichier qui recopie `AGENTS.md` n'en donne aucune, un fichier plus complet
  ne donne que ce qui manque), sans rien demander à un modèle ; un texte qu'une mémoire dit déjà n'est pas repris.
- **Ce qui manque d'une mémoire** (`tool_rules::judge`, choix de l'utilisateur du 2026-11-12) : une comparaison au
  mot près montrerait presque toutes les règles comme manquantes, une mémoire disant une règle avec ses propres mots.
  Un modèle léger des connecteurs de l'utilisateur (celui du connecteur de la conversation d'abord, puis ceux des
  autres, ceux à leur limite à part ; sur un serveur de la machine, le modèle de la conversation seul) reçoit
  `AGENTS.md` et les règles numérotées, et répond les numéros de celles que le fichier ne dit pas encore, en aucun
  mot, ou `none` (toute autre réponse n'est pas un verdict). Chaque règle est jugée une fois tant que son texte et
  `AGENTS.md` ne changent pas ; quand `AGENTS.md` a changé hors d'a1pa, toutes ses règles sont jugées de nouveau, en
  un seul appel : une règle manquante a pu y être écrite avec les mots de l'utilisateur, une règle dite a pu s'y
  perdre (elle redevient manquante et se propose de nouveau ; décision du 2026-11-13). Les changements d'a1pa lui-même
  gardent les verdicts (ses ajouts et leur Annuler, `Verdicts::moved`). Rien n'est envoyé tant qu'aucune règle n'est à juger (pas de mémoire, rien de nouveau) ; un dossier sans
  `AGENTS.md` ne dit aucune règle, sans rien demander. Le jugement tourne en tâche de fond, lancé par le regard
  d'« Optimiser les instructions » (conversation montrée, palette ouverte), et les interfaces regardent de nouveau
  quand il finit (`EngineEvent::RulesJudged`) ; un jugement que personne n'a pu rendre est redemandé 15 minutes plus
  tard, jamais en boucle. Sur le disque (`STORAGE.md`) : `<data>/optimize/rules.bin`, 18 octets par dossier jugé plus
  9 par règle.
- **Ajouter** : la palette de la fenêtre propose « Ajouter les N règles à AGENTS.md » (aussi en tête quand elle
  s'ouvre vide, `suggest::Suggestion::AddRules`) et « Ajouter à AGENTS.md : <règle> » pour chacune, trouvée par ses
  mots ; le menu du dossier du composer a une ligne qui les ajoute toutes, celui du panneau Git celles du dossier
  montré ; la palette du terminal les mêmes entrées, trouvées par leurs mots (celle qui les ajoute toutes est aussi au
  bout de la liste sans rien taper). Le titre montré passe par les mots simples (`words::plain`), le fichier reçoit la
  règle telle qu'elle est. Elles vont à la fin d'`AGENTS.md` (fait s'il manque), chacune sous un titre (ce que la
  mémoire dit d'elle, sinon son nom) ; ce que le fichier tenait est gardé à l'octet près, et les lignes ajoutées
  prennent sa fin de ligne la plus fréquente ; une règle que le fichier dit déjà mot pour mot n'y va pas deux fois ;
  plusieurs dossiers : tous les fichiers ou aucun ; un ajout ou un Annuler à la fois. La notice dit « N règles
  ajoutées à AGENTS.md » avec Annuler (Ctrl+Z dans le terminal), qui rend chaque fichier tel qu'il était tant qu'il
  tient ce qu'a1pa a écrit (un fichier changé depuis est laissé, et dit) ; plusieurs ajouts regroupés dans la notice
  sont défaits ensemble, le dernier d'abord. Le diff se voit dans le panneau Git comme toute modification. Commandes de
  l'hôte `add_tool_rules` et `tool_rules_undo` (protocole 107).
- **L'import** : une conversation importée (de Claude Code ou d'ailleurs) est liée à son dossier ; ouverte, ses
  règles sont jugées et proposées comme partout. Rien n'est jugé d'avance pour les dossiers d'un import : un dossier
  que l'utilisateur n'ouvre pas ne coûte rien.
- La mémoire de Codex (`CODEX_HOME/memories`) est globale, pas propre à un projet : elle n'en est pas.

### 6.23 Python seul

Cette variante garde les connecteurs et leurs comptes, et remplace la surface d'exécution par un
noyau Python persistant par conversation, en Accès complet, avec Smart-Compact conservé.
Son contrat de mémoire, d'instructions, de vie des processus, d'outils et de transport est dans
[`PYTHON.md`](PYTHON.md). Les API et Claude exposent une définition Python ; Codex peut garder
`exec` et `wait` comme transport, écart accepté explicitement par l'utilisateur le 2026-11-16.

### 6.24 Le banc d'applications

Sous Windows, les appels de Claude Code, Codex, des agents ACP et de Pi liés à des dossiers
partent sur le bureau séparé d'a1pa. Un seul bureau sert l'application ; la liste des fenêtres est
filtrée par les PID des jobs de la conversation, descendants compris après la fin du CLI. Un
échec d'attribution Windows est dit sur place, sans exposer les fenêtres d'un autre fil. Le noyau
Python y part aussi ; ses sous-processus
l'héritent. La connexion d'un compte et la lecture de son état gardent leur lancement normal.
Un agent joint sur un serveur HTTP déjà lancé ne peut pas hériter du bureau d'a1pa : ses apps
restent là où ce serveur tourne. Le réglage `agent_apps_on_desktop = true` choisit le bureau
habituel pour les prochains appels ; absent, le banc sous Windows, le bureau habituel ailleurs.
Une forme inconnue de ce réglage est conservée telle quelle.

Stable Rust ne fournit pas le champ `STARTUPINFO.lpDesktop`. Le binaire d'a1pa sert donc de
petit lanceur (`--a1pa-bench-launch`) : il crée sa deuxième étape sur le bureau nommé, avec les
mêmes pipes, puis cette étape lance le CLI par `std::process::Command`. Les règles de Rust
pour les arguments et les fichiers `.cmd` ou `.bat` sont ainsi conservées. Le lanceur attend
le CLI et rend son code de sortie ; tout reste dans la garde des processus du même appel.
Un hôte qui emploie seulement la bibliothèque et n'enregistre pas ce point d'entrée conserve
son lancement normal. Aucun message de plus ne demande au modèle de choisir un bureau.

Six outils fixes du serveur MCP local, pour les conversations commencées avec `Meta::prompt`
16 ou plus : `bench_windows`, `bench_capture`, `bench_click`, `bench_type`, `bench_key`,
`bench_close`. Une conversation plus ancienne garde ses outils. La conversation est celle de
l'URL du serveur : aucun paramètre ne permet d'en viser une autre. Les captures sont des PNG
en mémoire, leurs coordonnées des pixels de la capture, cadre de fenêtre compris. Les clics et
touches ne visent que la fenêtre vérifiée sur ce bureau. Une capture qui ne revient pas en
deux secondes le dit ; elle ne crée pas d'autres fils en attendant la précédente. Le panneau,
ses limites de compatibilité et les autres plateformes sont décrits dans `INTERFACE.md`.

Les contrôles Win32 et WinForms vérifiés reçoivent les clics et les touches simples par leur
propre file, sans état de modificateur temporaire. Les mnémoniques Alt avec une lettre ou un
chiffre passent par `WM_SYSCHAR`, même si la pompe de messages tarde à reprendre. Maj+Tab
emploie `WM_NEXTDLGCTL` dans un vrai dialogue Win32 (`#32770`) ; WinForms ne traite pas ce
message, donc cette combinaison y rend une erreur explicite, avec Tab ou le clic comme
alternatives. Un clic ou Tab dont le changement de focus n'est pas encore observé rend aussi
un état explicite. Le texte suivant attend cette observation ou un nouveau clic au lieu
d'entrer dans l'ancien champ. Aucun délai augmenté ni fil abandonné ne simule une réussite.

## 7. La vitesse d'un modèle

Normal, puis **Rapide** et **Ultra rapide**, seulement pour un modèle qui déclare ces vitesses (`Offering::speeds` :
ce que le compte a dit, sinon le catalogue d'a1pa, sinon les réglages d'un modèle de serveur) ; jamais d'après le nom
du fournisseur. Le mot d'a1pa est `fast` ou `ultrafast` (`alpaa_core::FAST`, `ULTRAFAST`) ; chaque connecteur le
traduit dans le réglage de son fournisseur ; un niveau d'un autre genre que Codex liste garde son mot. Elle vit dans le
choix de la conversation (`Pick::speed`), comme l'effort : la changer n'est pas changer de modèle (aucune ligne dans la
conversation), elle est gardée par conversation et reprise pour les nouvelles, et elle ne touche à rien de ce qui
précède la vue (`MEMORY.md` §6) ; seul le cache du fournisseur est séparé d'une vitesse à l'autre (Anthropic le dit :
« Requests at different speeds do not share cached prefixes »). Une vitesse que le modèle ne déclare plus (une offre qui
a changé) n'est pas envoyée (`Inner::runnable`) ; un modèle dont rien ne parle encore (celui d'un compte avant que son
offre soit relue, après un redémarrage) la garde, et son fournisseur dit ce qu'il a servi. Elle sert aux tours et aux
questions à côté ; les résumés, les titres et les messages de commit qui prennent le modèle de la conversation le
prennent à la vitesse normale (personne ne les regarde s'écrire), sauf le résumé qu'un tour attend, Smart-Compact
coupé, qui fait partie du tour.

Ce que dit la documentation de chaque voie, lue le 2026-11-09, et ce qu'a1pa en fait :

| Voie | Comment l'activer | Modèles | Prix |
|---|---|---|---|
| **API Anthropic** ([fast mode](https://platform.claude.com/docs/en/build-with-claude/fast-mode)) | `speed: "fast"` dans la requête ; l'en-tête `anthropic-beta: fast-mode-2026-02-01` n'est exigé que pour Opus 5 et Opus 4.8 (envoyé quand même, sans effet ailleurs) | Opus 5.5 ; Opus 5 et 4.8 en aperçu (4.8 retiré le 2026-11-30) | 8 $ et 40 $ par million de tokens sur Opus 5.5, 2 fois le prix normal, sur toute la fenêtre ; les multiplicateurs du cache s'y ajoutent |
| **Compte Claude, Claude Code** ([fast mode](https://code.claude.com/docs/en/fast-mode)) | en mode `-p`, seulement par `--settings '{"fastMode": true}'` (v2.1.205 ou plus) ; a1pa joint `fastMode` aux réglages de l'appel (un seul `--settings`), `false` pour Normal, au-dessus d'un `fastMode` des réglages de l'utilisateur | les Opus qui l'ont (`supportsFastMode` dans la réponse à `initialize`) | payé sur les crédits d'usage du compte, hors des limites du plan, même s'il en reste ; sans crédits d'usage activés, refusé |
| **API OpenAI** ([Fast mode](https://developers.openai.com/api/docs/guides/fast-mode.md), [Ultrafast mode](https://developers.openai.com/api/docs/guides/ultrafast-mode.md), [pricing](https://developers.openai.com/api/docs/pricing.md)) | `service_tier: "fast"` (ou `priority`, le même) ; `service_tier: "ultrafast"` ; `default` pour Normal, dit en toutes lettres (le défaut de l'API, `auto`, prend le niveau du projet, qui peut être plus cher que ce que montre la conversation) | Fast : tous les modèles du catalogue ; Ultrafast : GPT-6 Astra et GPT-6.1 Sol | 2 fois le prix normal (Fast), 6 fois (Ultrafast), chaque sorte de token |
| **Compte ChatGPT, Codex** ([Speed](https://learn.chatgpt.com/docs/agent-configuration/speed), protocole de l'app-server de Codex 0.166) | `serviceTier` de `turn/start` : l'identifiant que la liste des modèles donne (`priority` pour Fast, `ultrafast`), et `default` pour Normal, toujours envoyé (le `config.toml` du compte peut fixer `service_tier`) | Fast : avec une connexion ChatGPT ; Ultrafast : GPT-6 Astra et GPT-6.1 Sol, sur les plans qui l'ont (Pro 500 $, Enterprise et Edu éligibles) : a1pa ne le propose que si la liste des modèles du compte le donne | Fast : 2,5 fois l'usage du plan, 2 fois sur des crédits achetés ; Ultrafast : 8 fois, 6 fois |
| **Serveur** | un modèle réglé à la main déclare ses vitesses (`speeds`, par le mot de son serveur) ; elles partent dans le champ du protocole : `service_tier` (Chat Completions, Responses), `speed` (Messages) | ceux qui en déclarent | aucun prix connu, rien n'est dit |

- **Ce qui a tourné** : la vitesse que le fournisseur dit avoir servie est lue (`Event::Speed`) : `usage.speed` d'Anthropic
  (`fast` ou `standard`), `service_tier` de la réponse d'OpenAI (`default` quand une requête Fast a été servie à la vitesse
  normale), `fast_mode_state` et `fast_mode_disabled_reason` du `result` de Claude Code (`on`, `off`, `cooldown` après sa
  propre limite ; la raison, parmi les valeurs que listent les types des messages de son SDK, `free`, `preference`,
  `extra_usage_disabled`, `network_error`, `unknown`, `not_first_party`, `disabled_by_env`, `model_not_allowed`,
  `sdk_opt_in_required`, `pending`, lus dans Claude Code 2.1.x). Quand les crédits d'usage s'épuisent pendant un tour,
  Claude Code renvoie les requêtes à la vitesse normale et laisse le mode rapide allumé : son avis
  (`system`/`notification`, clé `fast-mode-overage-rejected`, une fois par tour) fait compter le tour comme servi à la
  vitesse normale, quoi que dise `fast_mode_state`. Le coût d'une requête est compté à la vitesse qui a tourné ; un
  compte n'a pas de prix (un abonnement, pas une facture), quel que soit le modèle que son CLI nomme. Plus lente que
  demandée, une ligne sous le composer le dit, avec la raison dans les mots d'a1pa (`speed::ran_slower`), tant que la
  conversation demande cette vitesse (`EngineEvent::SpeedRan`). Codex ne dit pas la vitesse servie : rien n'est
  affiché.
- **Ce que voit l'utilisateur** : un seul bouton dans le composer, le modèle et l'effort en force (« Opus 5.5 Élevé »),
  un éclair pour Rapide (doublé d'un écho pour Ultra rapide) et un chevron ; il ouvre le panneau du modèle (Ctrl+/ aussi),
  au-dessus du champ, jamais dessus. En haut à gauche, l'éclair : un clic passe à la vitesse suivante que le modèle
  déclare, son info-bulle dit la vitesse en force et ce qu'elle coûte en une ligne, sans avertissement ; sans vitesse à
  choisir, sa place reste vide. En haut à droite, revenir aux défauts : l'effort par défaut du modèle et la vitesse
  normale. Au centre, l'effort en grand (couleur et graisse du texte), et dessous le nom du modèle, qui ouvre la liste
  des modèles (un par ligne). En bas, une glissière à crans, un cran par niveau. Ctrl+Maj+F (Cmd+Maj+F sous macOS) passe
  à la vitesse suivante, partout ; la palette a « Vitesse suivante » et une entrée par vitesse. La phrase qui nommait une
  autre voie pour une vitesse absente (`Offering::elsewhere`) n'a plus de place dans le panneau : elle n'est plus
  montrée. L'icône des clés API reste une clé, pour ne pas confondre avec l'éclair. L'usage du jour d'un connecteur API
  dit la part prise par les vitesses plus rapides (`ConnectorUsage::today_speed_micros`, rien d'écrit tant que tout
  tourne en normal).
- **L'effort, toujours un vrai niveau** : il n'y a pas de niveau « par défaut ». Un modèle qui prend des niveaux tourne
  au niveau choisi s'il le prend, sinon à son niveau par défaut (`Offering::effort_in_force`) : celui que dit le compte
  (`defaultReasoningEffort` de la liste des modèles de Codex ; pour Claude Code, que sa réponse à `initialize` ne le dit
  pas, celui de sa documentation : moyen pour Opus 5.5, Sonnet 5.5 et Haiku 5.5, très élevé pour Opus 4.7, élevé
  ailleurs), sinon celui que documente le fournisseur (catalogue d'a1pa : sur l'API d'Anthropic, moyen pour Opus 5.5 et
  Haiku 5.5, élevé pour Sonnet 5.5 ; sur l'API d'OpenAI, moyen pour GPT-6.1 Sol, GPT-6 Sol et GPT-6 Luna, pages lues le
  2026-11-09), sinon « medium » s'il le prend, sinon le niveau du milieu (le plus bas des deux). Il est montré et envoyé
  par son nom (`Inner::runnable`), même quand la conversation n'en a choisi aucun ; une conversation enregistrée sans
  niveau montre et envoie celui-là. Revenir aux défauts enregistre « aucun » : le niveau suit alors le défaut du modèle.
- **Terminal** : le même panneau en caractères simples (Ctrl+P, ou un clic sur le modèle de la carte) : la vitesse en
  force et Défauts en haut, ce que coûte la vitesse, l'effort en gras sur le nom du modèle, la glissière en tirets et en
  lettres o (le niveau en force un O majuscule) ; Gauche et Droite changent l'effort, F la vitesse, R revient aux
  défauts, Entrée ouvre la liste (Alt+1 à 9, connecteur de la conversation d'abord ; Échap y revient au panneau), Alt+.
  et Alt+, (ou . et ,) changent de modèle. La carte du composer dit l'effort en force et la vitesse après le nom, en
  mots.
- **Téléphone** : le même panneau en feuille (la puce du modèle l'ouvre) : l'éclair et revenir aux défauts en haut,
  l'effort en grand, le nom du modèle qui ouvre la liste, la glissière (un `range` natif sur ses crans). La ligne
  `Phone` porte pour chaque modèle ses vitesses nommées et chiffrées, ses niveaux d'effort nommés dans la langue du PC
  (`efforts`) et son niveau par défaut (`effort`), et les autres ids qui le nomment (`aka` : l'alias `opus`, le
  `default` de Claude Code), qu'un choix plus ancien peut tenir.
