# a1pa sur le téléphone

Continuer ses conversations depuis son téléphone, sans compte. Décisions de l'utilisateur (2026-11-08) : comme
Paseo, une voie directe et un relais chiffré de bout en bout ; une app web servie par le PC ; un appairage par QR
code une seule fois. Comparaison avec l'app Claude, le contrôle à distance de Claude Code et Paseo : §6.

## 1. Le principe

- **Le téléphone est un client du moteur du PC**, comme le terminal (un seul moteur par dossier de données :
  `INTERFACE.md` §2). Le moteur reste sur le PC : mémoire, journaux, agents de code, comptes. Rien de tout cela
  ne part sur le téléphone, sauf ce qu'il affiche.
- **Il faut donc que le PC soit allumé, avec a1pa ouvert** (ou un terminal qui héberge le moteur). Sous Windows, un
  téléphone appairé suffit à garder a1pa au travail quand on ferme sa fenêtre : elle se cache, un signe dans la zone
  de notification le dit (Ouvrir, Quitter), et le téléphone le joint toujours (`INTERFACE.md` §2). Une vraie
  synchronisation, avec un moteur sur le téléphone, est un autre chantier, contraire à la règle d'un seul processus
  par conversation (`docs/MEMORY.md`) ; elle n'est pas prévue.
- Ce qui arrive sur le PC arrive sur le téléphone en direct (streaming, messages, file, demandes d'approbation des
  agents de code), et inversement : on écrit des deux côtés, sans verrou.

## 2. Le côté téléphone : une app web, la même chez le PC et sur le relais

- Le moteur du PC sert une app web légère (HTML, CSS, JS, sans framework lourd) et le même protocole que le terminal,
  sur WebSocket. Pas de store, pas d'installation : sur le téléphone, on l'ajoute une fois à l'écran d'accueil (iOS
  et Android). Hors de la maison, l'hôte du relais sert le même paquet, en HTTPS (§2.1). La version est toujours
  celle du PC.
- Le design suit le système visuel d'`AGENTS.md` §4 : les CSS sont générés depuis les tokens du thème (`crates/ui`),
  sombre par défaut, clair au choix, mêmes textes en français et en anglais (`texts!`).
- Ce qu'on y trouve : la liste des conversations, le fil (streaming par mots entiers, comme partout), le composer
  avec la file, le choix du modèle et du compte avec la jauge d'usage, les demandes d'approbation des agents de code,
  les images qu'un agent montre (`show_image`, `MEMORY.md` §7.16 : des miniatures, dont la place vient de leur taille
  avant qu'elles chargent, et qu'un toucher ouvre en grand, en 1 024 px au plus que le PC réduit, leurs voisines à
  deux boutons et aux flèches ; `INTERFACE.md` §3), la recherche, et dans la feuille Usage (en tête de la liste), les agents tout faits, en lecture et en changement
  (`INTERFACE.md` §4). Le panneau Git et les autres réglages avancés restent sur le PC.
- Hors ligne : la dernière vue chargée reste lisible ; ce qu'on écrit est gardé sur le téléphone et part tout seul
  au retour du lien (« ne jamais perdre ce que l'utilisateur a tapé »).
- Les mêmes principes : aucune friction, rien ne bouge sous le doigt, une action principale par écran, cibles
  tactiles de 44 px au moins.
- Fichiers : `crates/engine/web/` (HTML, CSS, JS, tweetnacl 1.0.3 tel que publié), intégrés au moteur
  (`crates/engine/src/phone/web.rs`) ; le moteur écrit lui-même `theme.css` (les tokens de `palette`, avec la
  couleur signature par défaut ; celle de l'utilisateur arrive par la ligne `Phone` et la page s'en souvient),
  `boot.js` (la version et tous les textes, `phone/texts.rs` : même forme que ceux de la fenêtre et mêmes règles
  vérifiées, deux langues et mêmes trous ; une macro à part, qui en garde la table entière pour l'envoyer), la page
  avec l'empreinte de chaque fichier qu'elle charge, et le manifeste `bundle.txt` (§2.1). L'exemple `phone-web`
  (`target/debug/examples/phone-web.exe [--relay] <dossier>`, après `cargo build --workspace --all-targets`)
  écrit le paquet entier, tel que le PC le sert, ou dans `<dossier>/<id>/` tel que le relais le sert.

### 2.1 D'où vient l'app web

**Décision de l'utilisateur (2026-11-08) : hors de la maison, l'app est servie par l'hôte du relais, en HTTPS, à
`https://relay.noalpa.com/app/`** (VM 708, derrière le tunnel Cloudflare) ; sur le réseau local, le PC la sert
lui-même. Le code de l'app web est la racine de confiance du téléphone (§8.6) : qui le sert peut le changer, et lire
les conversations.

| | Servie par le PC (réseau local) | Servie par l'hôte du relais (`https://relay.noalpa.com/app/<paquet>/`) |
|---|---|---|
| Racine de confiance | le PC | le serveur de l'utilisateur (VM 708), et Cloudflare, qui termine le TLS devant lui, au premier chargement (puis voir plus bas) |
| Hors de la maison | impossible sans Tailscale ou VPN : le relais ne transporte que des WebSocket | partout, rien à installer |
| Écran d'accueil, hors-ligne | non : pas de service worker en HTTP (sauf `localhost`) ; la page ne se rouvre que si le PC répond | oui (HTTPS) : l'app s'ouvre depuis sa copie vérifiée |
| Adresse de la page | `http://<IP du PC>:<port>` : si le DHCP donne une autre IP au PC, c'est une autre origine, donc un autre stockage, et il faut rescanner | une seule origine, stable |
| Route directe depuis la page | oui | non : une page HTTPS ne peut pas ouvrir `ws://` (contenu mixte) ; tout passe par le relais, même à la maison (64 ms d'aller-retour mesurés) |
| Version | toujours celle du PC | celle du PC aussi, si elle a été déployée sur le relais (chaque version y a son adresse) ; sinon le QR code ouvre l'adresse locale |

**Un paquet par version, adressé par son contenu** (`alpaa_relay::app`, `phone/web.rs`). Les fichiers de l'app
forment un paquet : ceux de `crates/engine/web/`, `theme.css` et `boot.js` écrits par le moteur, et la page, dont le
moteur ajoute à chaque script, module (`modulepreload`) et feuille de style son empreinte (`integrity`,
Subresource Integrity). Son manifeste, `bundle.txt`, liste chaque fichier avec son SHA-256 (`sha256-<base64>
<nom>`, triés par nom) ; l'id du paquet est fait des 16 premiers octets du SHA-256 du manifeste (22 caractères
base64url). Un id ne peut donc désigner qu'un seul ensemble d'octets, et plusieurs versions vivent côte à côte sous
`/app/<id>/`. Le paquet est le même, octet pour octet, servi par le PC ou par le relais : ce qui diffère d'un
utilisateur à l'autre (sa couleur signature) passe par la ligne `Phone` (§8.3), jamais par un fichier.

**Le relais sert le paquet** (`--app-dir`, `A1PA_RELAY_APP_DIR`) : HTTP simple derrière le proxy, la requête lue à
la main comme le reste (`alpaa_relay::http`), aucun serveur HTTP en plus. Il lit un paquet en entier à sa première
demande, vérifie que le manifeste donne l'id et chaque fichier sa ligne, puis le garde en mémoire (16 paquets au
plus) ; un paquet manquant, abîmé ou déployé à moitié est un 404, jamais un mélange de versions ; un nom qui n'est
pas dans le manifeste aussi (aucun chemin ne sort du dossier du paquet : ni `/`, ni `..`, ni `%`). En-têtes : le
type exact, `ETag` (tiré de l'empreinte) et 304, `Cache-Control: public, max-age=31536000, immutable,
no-transform` (rien sur le chemin ne peut réécrire un fichier : `no-transform` coupe les réécritures de
Cloudflare), une politique de contenu stricte (`alpaa_relay::app::CSP` : scripts et styles de l'origine,
images de l'origine ou Blob décodé localement pour le navigateur partagé,
seulement, rien en ligne, rien en cadre, `ws:` et `wss:` pour le lien), `nosniff`, `Referrer-Policy: no-referrer` ;
`sw.js` porte `Service-Worker-Allowed: ../`. Un 404 est `no-store`. Le PC sert le même paquet, avec la même
politique, sur son réseau local.

**Le QR code** (`pairing_url` dans `phone/mod.rs`) :

- relais activé, et son hôte sert le paquet du PC : `https://relay.noalpa.com/app/<id>/#v=1&r=…&s=…&k=…&t=…&o=1`,
  sans routes locales (la page HTTPS ne peut pas les ouvrir) ;
- relais activé, mais son hôte n'a pas ce paquet, ou n'a pas répondu : l'adresse locale (`http://<IP du
  PC>:<port>/#…&l=…&o=1`), et les réglages le disent en une ligne (« Connecté au relais, qui n'a pas l'app de cette
  version : le QR code ouvre l'adresse locale. ») ;
- relais désactivé : l'adresse locale.

Le PC le demande à l'hôte du relais (`GET /app/<id>/bundle.txt`, dont il vérifie l'empreinte ; une requête neuve à
chaque fois, qu'aucun cache ne sert) quand la route du relais démarre, de nouveau à chaque ouverture de « Connecter
un téléphone » si la réponse était non, et quand le relais revient s'il était injoignable. Le QR code attend la
réponse 3 s au plus, à la place du code. Sa sorte (la copie du relais ou l'adresse locale) est décidée une fois par
code et gardée tant qu'il s'affiche : un code ne change jamais sous l'appareil photo, sauf si l'utilisateur coupe
le relais. Un relais qui ne répond plus à ce moment donne l'adresse locale.

**Ce que vérifie le téléphone** (`web/sw.js`, `web/bundle.js`, `web/hosted.js`) :

- Le QR code, montré sur l'écran du PC (un canal de confiance), porte l'id du paquet dans son chemin.
- Au premier chargement, la page vient du réseau ; chaque script et feuille de style qu'elle charge est vérifié par
  le navigateur contre l'empreinte qu'elle porte, et chaque module aussi là où `modulepreload` est pris en charge
  (Chrome, Safari 17 et après, Firefox 115 et après).
- Le service worker (un seul pour tous les paquets, portée `/app/`) récupère alors le manifeste, vérifie qu'il
  donne l'id, puis chaque fichier contre sa ligne, et garde la copie. Ensuite il sert l'app depuis cette copie, sans
  réseau : le relais n'est plus consulté pour le code, et l'app s'ouvre hors ligne.
- Il ne prend un nouveau paquet que si le PC l'annonce dans le canal chiffré de bout en bout : `bundle` dans la ligne
  `Phone` (même protocole : pris tout de suite depuis le relais, ouvert au démarrage suivant) ou dans `OtherBuild`
  (autre protocole : pris, puis la page l'ouvre). Il le vérifie en entier contre cet id avant de le servir ; un
  paquet qui ne correspond pas est refusé, l'ancien reste. Il garde le paquet courant et le précédent (une page
  encore ouverte).
- Une page servie par le relais et d'un autre protocole reçoit, juste avant `OtherBuild`, le paquet du PC lui-même
  dans le canal chiffré (ligne `App` : l'id, le manifeste, chaque fichier en base64) : le service worker le vérifie
  contre l'id et le garde, avec la politique de la copie courante. La page suit donc le PC sans que le relais ait sa
  version, et la racine de confiance de ce nouveau paquet est le PC. Seulement sans paquet remis (un PC plus ancien)
  et sans copie sur le relais, la page le dit en une ligne (« Le relais n'a pas encore l'app de cette version :
  redéploie-le, ou scanne le QR code du PC sur son réseau local. ») et réessaie à chaque rechargement.
- Un chargement à l'adresse d'un autre paquet (un vieux raccourci d'écran d'accueil, un lien reçu, le QR code d'un PC
  plus récent) est renvoyé au paquet courant, fragment compris, dès qu'un service worker est actif : son code ne
  s'exécute pas. L'offre d'appairage est donc lue par le code vérifié, qui apprend ensuite du PC, dans le canal
  chiffré, le paquet à prendre.
- Tous les téléphones servis par le relais partagent une origine : un lien peut y porter l'offre d'un autre PC.
  Une telle offre est essayée pour la page seulement ; l'appairage gardé et ce qu'il a gardé (fils, brouillons,
  messages en attente) restent intacts jusqu'à ce que ce PC laisse entrer le téléphone (READY). Refusée, illisible
  pour son PC, ou sans réponse en 30 s, la page revient à son propre PC ; une offre sans jeton est ignorée.

**Ce que ça protège, et ce que ça ne peut pas protéger.**

- Protégé : tout changement d'un fichier de l'app après le premier chargement, par l'hôte du relais ou par
  Cloudflare, tant que le service worker reste le sien (un script injecté, une réécriture, un cache empoisonné, un
  paquet déployé à moitié) : refusé, la copie vérifiée reste. Un lien vers un autre paquet n'exécute jamais son code.
  Les versions du PC et du relais ne se mélangent jamais : chaque version a son adresse.
- Pas protégé, par la nature du web, et dit tel quel :
  - Le tout premier chargement. La page elle-même vient du réseau sans vérification possible : c'est du code web
    ordinaire, de confiance au premier usage. Les fichiers qu'elle charge sont vérifiés contre ce qu'elle dit.
  - Le service worker lui-même (`sw.js` et le `bundle.js` qu'il importe), et l'origine entière. Le navigateur
    relit ces scripts chez l'hôte au moins une fois par jour, et installe ce qu'il reçoit s'ils ont changé ; aucune
    page ne peut l'en empêcher. Et
    tout code que sert l'origine `relay.noalpa.com`, à n'importe quel chemin, partage le stockage de l'app, donc la
    clé du téléphone. Un hôte qui veut délibérément servir un autre code le peut donc, au prochain contrôle du
    navigateur ; la vérification lui retire seulement de le faire en changeant un fichier de l'app : il doit changer
    le service worker, ou servir une autre page sur l'origine. Contre cela, seule la confiance dans l'hôte (le
    serveur de l'utilisateur) et dans Cloudflare tient ; sur le réseau local, le PC.
  - Les anciens paquets restent servis (pour les PC d'autres versions) : un défaut d'un ancien paquet resterait
    joignable sur l'origine par un navigateur sans service worker actif.
  - En somme : la vérification ferme la porte aux altérations de passage, aux déploiements ratés, aux réécritures et
    aux caches, aux liens vers d'autres versions et à l'écart de versions ; elle ne fait pas d'un hôte hostile un
    hôte inoffensif.

**Comment les paquets arrivent : sur le relais par le déploiement, sur un téléphone déjà servi par lui aussi par le
PC, dans le canal chiffré ; jamais sur le relais par le PC.**

- (a), retenu : `deploy.ps1` écrit le paquet de la version en cours (`phone-web --relay`) et l'envoie avec les
  sources ; `install.sh` l'ajoute à `/usr/local/share/a1pa-relay/app/` (copié à côté, puis déplacé d'un coup, jamais
  modifié) ; les anciens restent, pour les PC d'autres versions.
- (b), écarté : le PC enverrait son propre paquet par sa socket de contrôle authentifiée. Mais la preuve
  `a1pa-owner` ne prouve que la possession d'une session, que n'importe qui crée sans compte : (b) ferait du relais
  un hébergeur ouvert à quiconque lance a1pa, sur le domaine de l'utilisateur (pages d'hameçonnage, contenus
  quelconques, disque et mémoire à borner). Pire, une page déposée ainsi serait de la même origine que l'app des
  téléphones de l'utilisateur : ouverte depuis un lien sur un téléphone sans service worker actif, elle lirait sa
  clé. (a) ne sert que ce que l'utilisateur a déployé.
- (c), ajouté après la revue : le PC remet son paquet au téléphone lui-même, dans le canal chiffré (ligne `App`, plus
  haut). Rien n'est déposé sur le relais, donc rien d'ouvert à d'autres ; la racine de confiance est le PC ; et un
  téléphone déjà servi par le relais suit chaque nouvelle version tout seul, sans redéploiement (principe zéro).
- Ce qui reste à (a) : le premier chargement d'un nouveau téléphone depuis le relais. Une version d'a1pa dont le
  paquet n'a pas été déployé (une version de développement, une mise à jour sans redéploiement du relais) n'a pas de
  copie sur le relais ; le PC le voit, son QR code ouvre l'adresse locale et les réglages le disent.

## 3. Les chemins d'accès, comme Paseo

Deux familles, comme Paseo : les routes directes, et un relais chiffré de bout en bout pour joindre le PC de partout
sans rien installer.

| Route | Quand | Ce qu'il faut |
|---|---|---|
| Réseau local | le téléphone sur le même réseau que le PC | rien |
| Tailscale | de partout | Tailscale de l'utilisateur sur le PC et le téléphone (le HTTPS vient avec `tailscale serve`) |
| VPN de l'utilisateur | de partout | une adresse d'écoute réglable (WireGuard, ZeroTier, VPN du routeur…) |
| Tunnel SSH | de partout | un accès SSH au PC |
| Relais a1pa, chiffré de bout en bout | de partout, sans VPN ni port ouvert | rien sur le téléphone ; le moteur du PC ouvre une connexion sortante vers le relais (§3.1) |

- Le PC connaît plusieurs routes ; le téléphone les essaie dans l'ordre et prend la première qui répond, puis
  revient à la route prioritaire dès qu'elle répond de nouveau.
- Par défaut, seul le réseau local est ouvert, et seulement après l'appairage d'un premier téléphone (et pendant
  que le code d'appairage se montre sur sa page : il sert la page). Les autres routes s'ouvrent d'un geste dans les
  réglages. Aucune n'appelle un service tiers sans ce geste.
- Réglages (`[phone]` dans la config, sans secret) : `relay` (désactivé par défaut), `relay_address` (absent :
  `wss://relay.noalpa.com`), `lan` (absent : ouvert dès qu'un téléphone est appairé), `listen` (l'adresse où
  écoute la route directe, celle d'un VPN ou de Tailscale ; absent : toutes les interfaces).
- Route directe : un petit serveur HTTP et WebSocket du moteur, sur un port tiré une fois entre 20000 et 39999
  (sous la plage dynamique, où Windows réserve des blocs pour ses machines virtuelles) ; il sert les fichiers de
  l'app et, sur `/ws`, la même poignée de main et les mêmes enregistrements que le relais
  (`alpaa_relay::client::accept_direct`) : la confidentialité ne dépend jamais de HTTPS. Requête lue à la main
  (`alpaa_relay::http`, `httparse`), comme le relais : aucun serveur HTTP en plus. Un port pris plus d'une
  minute est tiré de nouveau et gardé.

### 3.1 Le relais

- Comme celui de Paseo : le moteur du PC ouvre une connexion sortante vers le relais, le téléphone l'y rejoint ;
  aucun port n'est ouvert sur le PC, aucun réglage de box.
- **Chiffré de bout en bout** : le PC garde une paire de clés ; le QR code d'appairage porte sa clé publique ;
  téléphone et PC établissent une clé de session (Curve25519, puis un chiffrement authentifié de type NaCl `box`)
  et tout ce qui passe est chiffré avant d'atteindre le relais. Le relais ne peut lire aucun message : il voit
  seulement les adresses IP, les horaires, les tailles et un identifiant de session. Il ne stocke rien.
  Protocole, poignée de main, vecteurs de test et déploiement : §8 (`crates/relay`).
- **Désactivé par défaut**, activé d'un geste dans les réglages ou au moment de connecter un téléphone.
- **Code ouvert et hébergeable par l'utilisateur** : le relais est un petit programme publié avec a1pa ; l'adresse
  du relais est un réglage. Le relais par défaut est **`relay.noalpa.com`**, sur le serveur de l'utilisateur :
  VM 708 « a1pa-relay » (Debian 13) sur hermes-06, adresse interne 10.77.20.18, port 8787, publiée par le tunnel
  Cloudflare de l'hôte (Cloudflare termine le TLS ; le contenu reste chiffré de bout en bout).
- C'est une entorse assumée à « pas de serveur à nous » (`AGENTS.md` §1) : le relais transporte, il ne voit ni ne
  garde le contenu, et l'app marche entièrement sans lui.

## 4. L'appairage : un QR code, une fois

Ouvrir le moteur au-delà du PC permettrait à quiconque sur ce réseau de lire les conversations et de lancer des
agents de code sur le PC (en accès complet). Ce n'est pas de la sécurité de façade : c'est la seule protection, et
elle coûte un geste.

- Sur le PC : « Connecter un téléphone » (palette, réglages, ou l'icône du téléphone dans la rangée d'icônes du
  pied de la liste) affiche un QR code qui contient les routes et un jeton à usage unique ; le code ne vit que sur
  cette page (point 24 de la liste tirée de Paseo : le pied de la liste n'est plus qu'une rangée d'icônes). L'icône
  dit « Connecter ton téléphone » tant qu'aucun téléphone n'est appairé, puis « 1 téléphone connecté », et ouvre la
  même page (la liste des téléphones et « Connecter un autre téléphone ») ; elle se masque d'un clic droit
  (« Masquer », avec Annuler ; la palette la remontre), dans `hidden_entries` de la config.
- Dans le terminal, « Connecter un téléphone » (palette, `/telephone`) affiche le QR code en blocs, deux modules par
  case pour qu'ils restent carrés ; un terminal trop petit pour le code entier dit la taille qu'il lui faut. Client
  de l'hôte, il tient l'appairage ouvert le temps du dialogue (`open_pairing`, `close_pairing`) et reçoit, lui seul,
  le code et le téléphone qui attend (`EngineEvent::Pairing`) ; l'appairage reste ouvert tant qu'une interface le
  tient, et un client qui part lâche le sien. Un téléphone, client lui aussi, ne tient jamais l'appairage et ne répond
  jamais pour un autre ; les routes restent ouvertes tant qu'un téléphone attend la réponse, le code fermé ou non.
- **Un clic sur le PC accepte le téléphone.** Le jeton dépensé n'appaire pas encore : le téléphone attend la réponse
  de l'utilisateur, et une carte calme « Un téléphone veut se connecter » (le nom que donne l'appareil, « Accepter »
  en action principale, « Refuser ») se pose au-dessus de la rangée d'icônes du pied de liste. Elle ne prend ni le focus ni la
  touche Entrée. Rien n'est écrit sur le disque avant l'acceptation ; sans réponse en 5 minutes, le téléphone est
  refusé, comme par « Refuser ». C'est ce qui rend un code visible sans danger : qui le voit par un partage d'écran
  ou une photo n'obtient rien sans ce clic.
- Sur le téléphone : on le scanne avec l'appareil photo ; l'app web s'ouvre, échange le jeton contre une clé propre à
  ce téléphone, et s'en souvient. Plus jamais de question ensuite.
- Les téléphones appairés se voient et se retirent dans les réglages (avec Annuler, comme toute suppression).
- Pas de mot de passe, pas de compte, pas d'expiration arbitraire.
- Le QR code ouvre `http://<IP du PC>:<port>/#v=1&r=…&s=…&k=…&t=…&l=<routes directes>&o=<relais activé>`
  (§8.3), ou, relais activé et son hôte servant l'app de cette version, `https://relay.noalpa.com/app/<paquet>/#v=1&r=…&s=…&k=…&t=…&o=1`
  (§2.1). Le jeton vit tant que la page « Connecter un téléphone » est ouverte ou que le dialogue du terminal se
  montre, et 10 secondes après (une page quittée un instant garde son jeton et sa route) ; il change toutes les 3 minutes (un téléphone qui attend une réponse
  l'arrête), et il est révoqué dès que ni l'une ni l'autre ne se montre. Les routes qu'il a ouvertes se referment
  alors s'il n'y a toujours aucun téléphone.
- Sur le disque, `<data>/phones` : 1 octet de version, les 64 de l'identité du PC, 2 pour le port de la route
  directe, puis 36 par téléphone (sa clé, la seconde de son appairage, qui le distingue dans les réglages) :
  103 octets avec un téléphone. Aucun fichier avant le premier « Connecter un téléphone » ; le jeton n'est jamais
  écrit. Un fichier illisible est mis de côté (`phones.bad`) et les téléphones s'appairent de nouveau.
- Côté moteur, un téléphone admis est un client comme un terminal : le pont (`phone/bridge.rs`) frappe pour lui à
  la boucle locale de l'hôte, avec le jeton de `instance.port`, qui ne quitte jamais le PC ; il reçoit donc ce que
  reçoit un client, sans clé d'API. Un nouveau canal du même téléphone remplace l'ancien ; un téléphone retiré
  voit ses canaux fermés (« refusé », dans le canal chiffré). Le moteur de la fenêtre comme celui d'un terminal
  hôte sert les téléphones ; à un changement d'hôte, ils se reconnectent au suivant.

## 5. Points techniques à régler à l'implémentation

- **HTTPS** : un navigateur n'installe une app web (et n'active le hors-ligne) qu'en HTTPS, sauf sur `localhost`.
  Recommandation au §2.1 (l'hôte du relais) ; sur le réseau local, une page simple sans hors-ligne. Reste à mesurer
  ce que font iOS et Android avec `tailscale serve`.
- **Serveur HTTP et WebSocket** dans le moteur : fait sans nouvelle dépendance (§3).
- **Notifications** (seulement ce qui attend l'utilisateur, comme dans la fenêtre : une question ou une demande
  d'accord, jamais la fin d'un tour) : la notification web passe par les services d'Apple et de Google ; elle sera
  optionnelle, désactivée par défaut, et dite comme telle.
- **Coût** : rien ne tourne pour le téléphone tant qu'aucun téléphone ne peut se connecter (aucun appairé, page
  d'appairage fermée) ; ensuite, une socket qui écoute sur le réseau local, et la connexion au relais s'il est
  activé.
- **Pare-feu de Windows** : la première écoute de la route directe sur toutes les interfaces fait poser au système
  sa question (« autoriser a1pa sur les réseaux privés ») ; c'est le système qui demande, une fois. Refusée, ou sur
  un réseau marqué public, la page ne se charge pas : la page d'appairage le dit après 15 s sans chargement (« le
  pare-feu du PC laisse-t-il passer a1pa ? »).

## 6. Comment font les autres

| | App Claude (claude.ai) | Claude Code, contrôle à distance | Paseo |
|---|---|---|---|
| Où vivent les conversations | serveurs d'Anthropic | sur le PC ; transcription copiée chez Anthropic pendant la connexion | sur le PC (daemon) |
| Comment le téléphone joint le PC | il lit le cloud | le CLI se connecte en sortant à Anthropic, qui relaie | relais chiffré de bout en bout (désactivé par défaut) ou direct (réseau local, Tailscale, VPN) |
| PC allumé | non | oui, `claude` lancé | oui, daemon lancé |
| Appairage | compte claude.ai | compte claude.ai, lien ou QR code | QR code ou lien, sans compte |
| Téléphone | app native | app Claude ou navigateur | app native, ou web servie par le daemon |

Sources : code.claude.com/docs/en/remote-control.md, paseo.sh/docs/connectivity.md et security.md.

## 7. Ordre

Après la session partagée entre la fenêtre et le terminal (même protocole), et après la phase 2 des agents de code
(les approbations doivent arriver sur le téléphone). Chantier lancé le 2026-11-08.

### 7.1 Liste à cocher

« Fait » : écrit et couvert par ses tests ; « Vérifié » : vu tourner pour de vrai (bout en bout, captures).

| Élément | Fait | Vérifié |
|---|---|---|
| Échauffement : un texte propre à une conversation qui ne s'ouvre pas (`FailureKind::Unreadable`, FR et EN, fenêtre, terminal, téléphone) | [x] | [ ] |
| Échauffement : une fenêtre lancée à côté d'un a1pa figé s'affiche tout de suite, calme, puis devient l'hôte ou se ferme (`host::claim_window`) | [x] | [x] |
| Identité du PC créée au premier « Connecter un téléphone » et gardée (`<data>/phones`) | [x] | [x] |
| Téléphones appairés persistés derrière `Admission` ; jeton en mémoire seulement | [x] | [x] |
| Réglages `[phone]` : relais (désactivé, adresse), réseau local (automatique), adresse d'écoute | [x] | [x] |
| Relais : `PcEndpoint` seulement relais activé et téléphone appairé, ou page d'appairage ouverte | [x] | [x] |
| Chaque téléphone admis branché sur le protocole distant (`into_io`, client de la boucle locale) | [x] | [x] |
| Un canal plus récent du même téléphone remplace l'ancien ; retirer un téléphone ferme ses canaux | [x] | [x] |
| Route réseau local : fichiers de l'app et `/ws`, même poignée de main que le relais | [x] | [x] |
| Page « Connecter un téléphone » (palette, réglages) : QR code, jeton révoqué à la fermeture | [x] | [x] |
| Téléphones listés dans les réglages, retrait immédiat avec Annuler | [x] | [x] |
| Rien ne tourne pour le téléphone tant qu'aucun ne peut se connecter | [x] | [x] |
| App web : liste, fil (mots entiers), composer et file, sélecteur avec jauges, approbations, recherche | [x] | [x] |
| App web : hors-ligne (dernière vue, messages gardés puis envoyés), reconnexion à délai croissant | [x] | [x] |
| App web : poignée de main et enregistrements vérifiés sur les vecteurs du §8.7 (`node --test "crates/engine/web/test/*.test.mjs"`) | [x] | [x] |
| App web : CSS depuis les tokens, sombre par défaut, clair, couleur signature ; textes FR et EN | [x] | [x] |
| Hébergement hors de la maison : décidé par l'utilisateur, l'hôte du relais en HTTPS (§2.1) | [x] | [x] |
| Le binaire du relais sert le paquet de l'app (`/app/<id>/`, types, `ETag` et 304, politique stricte, chemins hors du paquet refusés, paquet vérifié entier) | [x] | [x] |
| Un paquet par version, adressé par son contenu, le même chez le PC et sur le relais ; la couleur signature par la ligne `Phone` | [x] | [x] |
| Le téléphone vérifie : empreintes dans la page, service worker qui ne sert que des paquets vérifiés et n'en prend un nouveau que sur l'annonce du PC (`Phone`, `OtherBuild`), renvoi des autres adresses au paquet courant | [x] | [x] |
| Le QR code ouvre l'app du relais quand son hôte sert le paquet du PC, l'adresse locale sinon, et les réglages le disent | [x] | [x] |
| Paquets déployés par `deploy.ps1` (les anciens restent), jamais envoyés par le PC | [x] | [x] |
| Un téléphone servi par le relais suit le PC sans redéploiement : le PC lui remet son paquet (`App`), vérifié contre l'id (`web/test/skew.mjs`) | [x] | [x] |
| Une offre d'un autre PC ne remplace l'appairage qu'au READY de ce PC ; refusée, illisible ou sans réponse, rien ne change | [x] | [x] |
| Bout en bout à travers le vrai relais : `phone-demo --relay`, navigateur sans tête en 390×844, sombre et clair (`web/test/e2e.mjs --relay`) | [x] | [x] |
| Bout en bout sur cette machine : moteur (`phone-demo`), route locale sur la boucle, navigateur sans tête (`web/test/e2e.mjs`), captures téléphone (`target/phone-shots`) ; ouvrir un résultat de recherche a échoué une fois sur trois passages, non reproduit | [x] | [x] |
| Captures de la fenêtre : page d'appairage et téléphones dans les réglages, sombre et clair, taille normale et minimale ; fenêtre qui attend un a1pa figé | [x] | [x] |
| Revue adversariale (agent neuf, code, docs et captures) : points majeurs corrigés, voir ci-dessous | [x] | [x] |

Limites connues, gardées en connaissance de cause :

- La route directe donne au téléphone une seule adresse du PC, celle par laquelle le système sort (relue à
  chaque connexion et à chaque code affiché) ; un PC sur plusieurs réseaux n'est joint que par celui-là.
- Les modèles de chaque connecteur arrivent avec la ligne `Phone`, à la connexion : un connecteur ajouté
  pendant que le téléphone est connecté montre les siens à la connexion suivante.
- Ouvrir un résultat de recherche sur le téléphone a échoué une fois sur trois passages réels, sans se
  reproduire depuis ; `web/test/e2e.mjs` garde l'état de la page et une capture si cela revient.
- L'app servie par le relais ne fait confiance qu'au premier chargement et au service worker que lui sert l'hôte
  (§2.1, « Ce que ça ne peut pas protéger ») : la vérification ne fait pas d'un hôte hostile un hôte inoffensif.
- Un téléphone appairé par l'app du relais passe toujours par le relais, même à la maison : sa page HTTPS ne peut
  pas ouvrir `ws://`.
- Au tout premier chargement, avant le premier lien, la page montre la couleur signature par défaut ; ensuite celle
  de l'utilisateur, gardée pour les démarrages suivants.
- Non vérifié sur un vrai iPhone : une app ajoutée à l'écran d'accueil d'iOS a, à notre connaissance, un stockage
  séparé de Safari. Elle ne connaît alors pas l'appairage fait dans Safari, et l'appareil photo ouvre un
  QR code dans Safari, pas dans elle : il faudrait un moyen de lui donner l'offre de l'intérieur (coller le lien).
  Sur Android, l'app installée partage le stockage de Chrome.
- Cloudflare ajoute aux réponses du relais ses en-têtes de rapport d'erreurs réseau (`NEL`, `Report-To`) : un
  téléphone y signale ses pannes de réseau à Cloudflare. Ce réglage de la zone (« Network Error Logging ») se coupe
  dans le tableau de bord de Cloudflare ; le relais ne peut pas l'enlever.

## 8. Le relais : protocole et chiffrement

Normatif pour `crates/relay` (le relais `a1pa-relay`, la bibliothèque du PC, le téléphone de test) et pour l'app
web, qui le reproduit à l'octet près en JavaScript (§8.8).

### 8.1 Vue d'ensemble

```
PC (moteur) ── wss sortant ──> relais <── wss ── téléphone (app web)
  socket de contrôle, une par PC          une socket par connexion de téléphone
  socket de données, une par téléphone  <== trames binaires opaques ==>
```

- Le PC garde une socket de contrôle ouverte sur le relais, sous son identifiant de session. Quand un téléphone
  arrive, le relais le dit au PC (`open`) ; le PC ouvre une socket de données pour ce téléphone ; le relais les joint
  et passe les trames binaires de l'une à l'autre sans les lire.
- Une socket par téléphone plutôt qu'un multiplexage sur celle du PC : le contrôle de flux de TCP agit téléphone par
  téléphone (un téléphone lent ne freine pas les autres), et le relais n'a aucun en-tête à lire dans les trames.
- Repris de Paseo (relais du dépôt `getpaseo/paseo`, Apache-2.0 ; lu, aucun code copié) : cette forme (contrôle, puis
  une socket de données par client ouverte par le PC sur avis du relais ; premières trames du client gardées
  jusqu'à l'arrivée du PC ; une socket de contrôle plus récente remplace l'ancienne ; une socket de contrôle muette
  est réinitialisée), et des primitives NaCl que tweetnacl lit. Différences voulues : l'ancien canal de Paseo (`box`
  à nonce aléatoire, sans protection contre le rejeu ni authentification du téléphone) devient ici une poignée de
  main à authentification mutuelle et confidentialité persistante, avec compteurs implicites ; le PC prouve au
  relais qu'il possède sa session ; le relais ne lit aucun champ des trames ; une seconde socket de données pour un
  téléphone déjà joint est refusée (409) plutôt que de remplacer la première.

### 8.2 Le protocole du relais

HTTP/1.1 et WebSocket en clair sur un seul port (8787 par défaut) ; le TLS est le travail du proxy placé devant.

| Requête | Qui | Rôle |
|---|---|---|
| `GET /health` | tous | `200 {"status":"ok","version":"…","sessions":n,"sockets":n,"queued":octets}` |
| `GET /` | tous | `200 a1pa relay` |
| `GET /app/<paquet>/<fichier>` | tous | l'app web du téléphone, si le relais en a le dossier (§2.1) : fichiers statiques, jamais de donnée d'utilisateur |
| WS `/v1/pc/<session>`, en-tête `a1pa-owner` | PC | socket de contrôle |
| WS `/v1/pc/<session>/<conn>`, en-tête `a1pa-owner` | PC | socket de données du téléphone `conn` |
| WS `/v1/phone/<session>` | téléphone | une connexion |

- Le PC garde un secret de 32 octets, `owner`, et en tire un par relais :
  `owner_r = SHA-512("a1pa relay owner v1" || owner || relais)[0..32]`, où `relais` est l'adresse réglée (schéma et
  hôte en minuscules, sans `/` final). `<session>` : les 16 premiers octets de
  `SHA-512("a1pa relay session v1" || owner_r)`, en base64url sans remplissage (22 caractères). L'en-tête
  `a1pa-owner` porte `owner_r` en base64url ; le relais refait le hachage et compare : rien à stocker, seul le PC
  ouvre ses sockets (403 sinon), et aucun relais (ni rien entre lui et son proxy) n'apprend ce qui ouvre la session
  sur un autre. Les téléphones ne connaissent que l'identifiant.
- `<conn>` : 16 chiffres hexadécimaux en minuscules, donné par le relais à chaque socket de téléphone.
- Les mots du relais sont toujours des trames texte JSON ; les données de bout en bout, toujours binaires. Une trame
  texte venue d'un téléphone ou d'une socket de données ferme sa socket (1003) ; la socket de contrôle ne fait
  qu'écouter : une trame de données, texte ou binaire, la ferme (1008).
  - Au PC : `{"t":"open","conn":"…"}` (un téléphone attend : ouvrir sa socket de données) ;
    `{"t":"gone","conn":"…"}` (il est reparti avant).
  - Au téléphone : `{"t":"wait"}` (le PC n'est pas là ; la socket reste ouverte, la poignée de main passe dès qu'il
    revient).
- Ordre : le téléphone envoie HELLO dès la connexion ; le relais le garde jusqu'à la socket de données du PC, puis
  transmet tout dans l'ordre. Avant cela, seul HELLO est attendu : 4 trames et 2 Kio au plus (chaque trame comptée
  avec 64 octets de plus), sinon 1008. Quand la socket de contrôle se reconnecte, le PC reçoit un `open` pour chaque
  téléphone qui attend.
- Chaque fin est transmise à l'autre côté. Codes : 4000 remplacée par une socket de contrôle plus récente ; 4001 le
  côté PC est parti (le téléphone se reconnecte) ; 4002 le téléphone est parti ; 4003 le PC n'est pas revenu à
  temps ; 4004 trop de téléphones sur la session ; 4005 rien reçu ; 4100 à 4199 posés par le PC pour le téléphone
  et transmis tels quels (4100 : le PC n'a pas pu lire HELLO) ; 1001 le relais redémarre ; 1003 texte au lieu de
  binaire ; 1008 règle enfreinte ; 1009 trame trop grande ; 1011 socket de contrôle muette, réinitialisée ; 1013
  trop lent. En HTTP : 403 preuve absente ou fausse, 404, 405, 409, 426, 429 trop de connexions de cette adresse,
  431, 503 relais plein.
- Limites, aucune ne lit le contenu (celles marquées * se règlent par option ou variable) :
  - trame de 66 Kio au plus* (un enregistrement fait au plus 65 553 octets) ;
  - 2 048 connexions à la fois*, 64 par adresse* (un /64 en IPv6 compte pour une), 120 nouvelles par minute et par
    adresse* (429) ; face aux clients, sans proxy, le nombre par adresse compte dès l'ouverture, avant la requête ;
    les sockets du PC, prouvées par leur en-tête, ne dépensent pas le débit (une avalanche de téléphones sur sa
    session ne l'empêche pas de leur répondre) ;
  - 16 téléphones par session* ; une session pleine fait d'abord place en coupant son plus ancien téléphone qui n'a
    encore rien dit (un vrai téléphone dit HELLO tout de suite), et ne refuse (4004) que si tous ont parlé ;
  - ping toutes les 30 s*, socket muette fermée après 75 s* (sous la coupure de 100 s de Cloudflare) ; requête en
    10 s ; un téléphone attend son PC 5 min au plus* ; une socket de contrôle qui ne répond pas à un téléphone en
    20 s est réinitialisée ;
  - une file de 64 Kio par socket (jamais moins d'une trame), sans réserve commune : l'émetteur attend (contrôle de
    flux de bout en bout par TCP), et un destinataire qui ne fait pas de place pendant 30 s est coupé (1013) ; une
    socket qui ne lit rien ne retient donc jamais les autres ;
  - mémoire au pire : environ `connexions × (3 × trame + 8 Kio)`, soit 420 Mio avec les valeurs par défaut.
- Derrière un proxy (`--behind-cloudflare`, ou `--client-ip-header`), l'adresse du client vient de l'en-tête
  (`CF-Connecting-IP` : sa dernière occurrence, sa dernière valeur), pour les limites seulement, et seulement si la
  connexion vient d'un proxy de confiance (`--trusted-proxies`, par défaut la boucle locale et les réseaux privés) :
  qui joint le port en direct ne choisit pas l'adresse comptée.
- Journaux : jamais de contenu ; au niveau par défaut, ni adresse ni identifiant de session (le niveau `debug` les
  montre, pour un diagnostic ponctuel) ; « relais plein » au plus une fois toutes les 10 s.

### 8.3 L'offre d'appairage

Des paramètres d'URL, que le moteur place dans le fragment de l'adresse de l'app web (`#…`, jamais envoyé à un
serveur), à côté de ses autres routes : `v=1&r=<relais, encodé en pourcent>&s=<session>&k=<clé du PC>&t=<jeton>`.
Clé et jeton en base64url sans remplissage (43 et 22 caractères). Le jeton : 16 octets aléatoires, jamais tous nuls,
à usage unique. Tant que son jeton n'a pas servi, le QR code vaut un mot de passe. Le moteur y ajoute
`l=<hôte:port des routes directes, séparés par des virgules>` et `o=<1 si le relais est activé, sinon 0>` : le
relais n'est appelé que s'il est activé (le téléphone garde son adresse et sa session pour le jour où il l'est).

Après READY, sur le flux d'octets : le téléphone dit d'abord `{"a1pa":1,"as":"phone","build":"<version>","name":"<appareil>"}`
(avec `"bundle":"<id>"`, le paquet de sa page, quand l'hôte du relais l'a servie ; `name`, le nom que le navigateur
donne de l'appareil, « iPhone », « Pixel 8 », pour la carte du PC). Un téléphone qui vient de dépenser le jeton
reçoit `"Asking"` tout de suite puis toutes les 2 s, tant que l'utilisateur n'a pas répondu sur le PC (la page dit
« Accepte la connexion sur ton PC ») ; refusé, il reçoit une fin « refusé » dans le canal. Une autre version reçoit
`{"OtherBuild":{"build":"…","bundle":"<id>"}}` et le canal se ferme (la page se recharge, ou ouvre ce paquet sur
l'hôte du relais, §2.1) ; une page servie par le relais reçoit juste avant
`{"App":{"id":"<id>","manifest":"…","files":{"<nom>":"<base64>"}}}`, le paquet du PC lui-même. Sinon le PC dit
`{"Phone":{"lan":["hôte:port"],"relay":{"r":"…","s":"…"}|null,"models":{"<connecteur>":[{"id":"…","label":"…","aka":["…"],"speeds":[{"id":"…","label":"…","price":"…"}]}]},"bundle":"<id>","sig":["#rrggbb","#rrggbb"]}}`
(les routes, à garder pour la prochaine fois ; les modèles de chaque connecteur pour le sélecteur : ils
dépendent de sa config, un serveur à soi liste les siens, avec les autres ids qui nomment chacun et ses vitesses
au-delà de la normale, chacune nommée et chiffrée dans la langue du PC, `aka` et `speeds` absents quand ils sont
vides, `docs/CONNECTORS.md` §7 ; le paquet de l'app du PC, §2.1 ; la couleur signature, sombre et claire, ou
`transparent` quand elle est coupée),
puis exactement ce que reçoit un client du canal local (`Welcome`, `List`, les événements…), et le téléphone
envoie ses `Call`. `"Beat"` : le téléphone le demande quand il veut une preuve de vie, le PC le répond, et le dit
de lui-même après 20 s de silence (en fin de ligne seulement).

### 8.4 La poignée de main

Primitives, toutes dans tweetnacl : X25519 (`nacl.scalarMult`), SHA-512 (`nacl.hash`) et XSalsa20-Poly1305
(`nacl.secretbox`, étiquette de 16 octets en tête). Pas de WebCrypto : l'app web marche même hors contexte sécurisé
(HTTP sur le réseau local), où `crypto.subtle` manque ; `crypto.getRandomValues` suffit.

Clés : `s_pc`/`S_pc`, statique du PC (persistante ; la publique est dans le QR code) ; `s_ph`/`S_ph`, statique du
téléphone (créée à l'appairage, gardée par l'app web) ; `e_ph`/`E_ph` et `e_pc`/`E_pc`, éphémères, neuves à chaque
tentative. `DH(a, B)` est X25519 ; un résultat tout à zéro (point d'ordre faible) fait échouer. `nonce(n)` : `n` en
8 octets petit-boutistes, puis 16 zéros.

```
HELLO    téléphone -> PC   97 octets   0x01 || E_ph || secretbox(k1, nonce(0), S_ph || T)
WELCOME  PC -> téléphone   49 octets   E_pc || secretbox(k_pc2ph, nonce(0), statut)
CONFIRM  téléphone -> PC   17 octets   secretbox(k_ph2pc, nonce(0), 0x00)
READY    PC -> téléphone   17 octets   le premier enregistrement du PC (§8.5), de type 3, vide

es = DH(e_ph, S_pc)   ee = DH(e_ph, E_pc)   se = DH(s_ph, E_pc)   ss = DH(s_ph, S_pc)
k1      = SHA-512("a1pa relay v1 hello" || S_pc || E_ph || es)[0..32]
clés    = SHA-512("a1pa relay v1 keys" || S_pc || S_ph || E_ph || E_pc || T || es || ee || se || ss)
k_ph2pc = clés[0..32]    k_pc2ph = clés[32..64]
```

`T` : le jeton du QR code tant qu'aucune connexion n'a abouti, 16 zéros ensuite. Statut : 0 accepté, 1 refusé
(toute autre valeur vaut refus). Toutes les entrées ont une longueur fixe, la concaténation est donc sans ambiguïté.
Le PC calcule les mêmes valeurs de son côté : `es = DH(s_pc, E_ph)`, `ee = DH(e_pc, E_ph)`, `se = DH(e_pc, S_ph)`,
`ss = DH(s_pc, S_ph)`.

Décision du PC :

- À HELLO : téléphone connu (appairé, pas retiré) : accepté ; sinon, jeton valide et inutilisé : accepté ; sinon :
  refusé. Le refus voyage chiffré dans WELCOME : seul le vrai téléphone le lit, et il sait qu'il vient du PC.
- À CONFIRM, pour de bon : le jeton est consommé et le téléphone mis en attente de la réponse de l'utilisateur
  d'un seul geste, en mémoire seulement (un seul à la fois : un autre qui attendait est refusé) ; un téléphone
  retiré entre temps, ou un jeton pris par un autre téléphone, reçoit une fin « refusé » dans le canal ; un jeton
  pris par une autre connexion du même téléphone ne gêne pas (il attend, il est connu). Puis le PC envoie READY,
  et le téléphone attend le clic (§8.3) : accepté, il est retenu sur le disque ; refusé, ou sans réponse en
  5 minutes, il est oublié.
- Le téléphone ne se compte appairé (et n'oublie le jeton) qu'à READY. Une connexion perdue avant (WELCOME, CONFIRM
  ou READY perdus) revient avec le même jeton, et passe : il est encore valide, ou le téléphone est déjà connu.
- HELLO illisible (mauvaise clé du PC, octets abîmés, version inconnue) : le PC ferme sa socket avec 4100, que le
  relais transmet au téléphone ; ce code voyage en clair, l'app web ne demande donc de rescanner qu'après quelques
  essais. Un CONFIRM faux (le téléphone a pourtant lu WELCOME) ferme en 1008.

Ce que ça garantit :

- Confidentialité face au relais : les enregistrements passent sous des clés qui demandent `ee` et `es` ou `se`,
  donc une éphémère et un secret du PC ou du téléphone. HELLO, lui, ne dépend que de `es` : qui l'aurait gardé et
  volerait plus tard la clé du PC y lirait la clé publique du téléphone et un jeton déjà dépensé, rien de plus.
- Authentification mutuelle : WELCOME ne s'ouvre que si l'autre côté détient `s_pc` (`es`) ; CONFIRM prouve `s_ph`,
  fraîchement (`se` avec la nouvelle `E_pc`). Qui a vu le QR code peut écrire un HELLO au nom d'un téléphone
  appairé, mais ne lit pas WELCOME et ne peut pas confirmer. Même la clé du PC volée ne permet pas de se faire
  passer pour un téléphone auprès de lui (`se`).
- Confidentialité persistante des enregistrements : `ee`. Les éphémères disparaissent après la poignée de main, les
  clés dérivées à la fermeture (effacées de la mémoire).
- L'identité du téléphone reste cachée au relais : `S_ph` ne circule que chiffrée.
- Une poignée de main rejouée n'aboutit pas : un HELLO rejoué reçoit un WELCOME neuf (nouvelle `E_pc`), et sans
  `e_ph` aucun CONFIRM n'est possible.

### 8.5 Les enregistrements

Après CONFIRM, chaque message (de taille quelconque, 64 Mio au plus par défaut) est coupé en morceaux de 64 Kio au
plus, chacun dans sa trame binaire :

```
enregistrement = secretbox(k_sens, nonce(n), type || charge)      n = 1, 2, 3... dans chaque sens
type    0 morceau, la suite vient   1 dernier morceau d'un message   2 fin (charge : un octet de raison)
        3 READY : le premier enregistrement du PC, sans charge, et seulement lui
raison  0 normale   1 refusé (téléphone retiré, ou jeton pris par un autre)
```

Le compteur n'est jamais envoyé : chaque côté attend exactement le suivant. Un enregistrement rejoué, perdu,
réordonné ou injecté échoue à l'authentification et met fin à la connexion ; le téléphone se reconnecte, avec une
poignée de main neuve. Coût : 17 octets par enregistrement. Le numéro 0 de chaque sens a servi à WELCOME et à
CONFIRM : chaque clé ne voit jamais deux fois le même nonce. Une fermeture envoie d'abord tout ce qui était déjà
accepté, puis la fin : une fin normale vaut livraison complète.

### 8.6 Ce que voit le relais, et ce qui n'est pas protégé

- Il voit les adresses IP, les horaires, la taille de chaque trame (donc à peu près celle des messages),
  l'identifiant de session et ceux des connexions. Il ne voit ni les clés publiques, ni le jeton, ni le contenu. Il
  ne garde rien : aucun fichier, et des journaux qui par défaut ne nomment ni adresse ni session.
- Il peut couper, retarder, refuser, compter. Il ne peut ni lire, ni modifier, ni rejouer, ni injecter sans que ce
  soit détecté.
- Qui connaît l'identifiant de session (quiconque a vu un QR code, un téléphone retiré) peut occuper des places de
  téléphone sur cette session. Le relais coupe d'abord les places muettes, le PC refuse les inconnus en un aller et
  retour, et le débit par adresse borne le reste ; changer l'identifiant (un nouveau secret `owner`, annoncé aux
  téléphones dans le canal chiffré) reste à faire.
- Le code de l'app web est la racine de confiance du téléphone. Servi par l'hôte du relais (le serveur de
  l'utilisateur, §2.1), il est vérifié contre l'id que porte le QR code puis que le PC annonce, mais le premier
  chargement et le service worker restent de confiance au premier usage : ce que l'hôte et Cloudflare peuvent
  encore faire est dit au §2.1.

### 8.7 Vecteurs de test

Calculés indépendamment avec tweetnacl 1.0.3 (et le SHA-512 de Node pour la session), vérifiés par les tests de
`crates/relay` (`e2e::tests::the_handshake_matches_the_tweetnacl_vectors`, `each_relay_gets_its_own_owner_secret`).
PC : la clé d'Alice de la RFC 7748 ; téléphone : celle de Bob ; éphémères `11` et `22` répétés 32 fois ; jeton `01`
à `10` ; puis « bonjour » du téléphone, et du PC son READY, « salut » et une fin « refusé ». En hexadécimal :

| Valeur | Octets |
|---|---|
| `s_pc` | `77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a` |
| `S_pc` | `8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a` |
| `s_ph` | `5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb` |
| `S_ph` | `de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f` |
| `e_ph` | `11` répété 32 fois |
| `E_ph` | `7b4e909bbe7ffe44c465a220037d608ee35897d31ef972f07f74892cb0f73f13` |
| `e_pc` | `22` répété 32 fois |
| `E_pc` | `0faa684ed28867b97f4a6a2dee5df8ce974e76b7018e3f22a1c4cf2678570f20` |
| `T` | `0102030405060708090a0b0c0d0e0f10` |
| `k1` | `77d193853b02bb62a3445bb8e8d213bf4685293414de0f0c7d0b1f9ef5da99f2` |
| `k_ph2pc` | `79485bc1915a5db8b9d08943cc1fa2fb0c8bb024475306a8e629feb78c5d9fb8` |
| `k_pc2ph` | `da774bd43d2c22966b2396900a1dd7d99c2ef0ecb6b8d1dedbf8a897643192b7` |
| HELLO | `017b4e909bbe7ffe44c465a220037d608ee35897d31ef972f07f74892cb0f73f133415a436d31660fe10b2377c41a0b60cb0dfd1648c275258482de23de04095b44d9dcfaec521ed07e0d511ca1b648a7e9342bfc11d99049e4c3196da28854040` |
| WELCOME | `0faa684ed28867b97f4a6a2dee5df8ce974e76b7018e3f22a1c4cf2678570f20324b2363df050dd7c03fa9253d57150f50` |
| CONFIRM | `02ae6302dbbef6704ca51695b7bfdcec93` |
| « bonjour », téléphone, n = 1 | `dbda87a0e2fdb5f0b9f13d02edccc9acd03cb9e284f044e1` |
| READY, PC, n = 1 | `9e8e8caffb2edb1181e01d2369eeacb87e` |
| « salut », PC, n = 2 | `53873f6135dcd8ae319fca8e6221777ce530e63623ff` |
| fin « refusé », PC, n = 3 | `dbf10a81c33b7b85b8a2340abccb908c9e00` |
| session de `owner_r` = `07` répété 32 fois | `Xw8HUmiI-5Up22tK7UItgQ` |
| `owner_r` de `owner` = `07` répété 32 fois, relais `wss://relay.noalpa.com` | `zRq6-HKsf9O7yNJN4giJi7GxioZ434FIgMDNe-fVGA0` (base64url) |
| sa session | `nKVdt3X8oVGkBEKChRCzkw` |

### 8.8 Les bibliothèques

Côté PC (Rust, `alpaa_relay`), pour le moteur :

- `e2e::PcIdentity::generate()`, `to_bytes()` / `from_bytes()` (64 octets à garder dans le dossier de données, en
  clair comme les clés d'API), `session_for(relais)`, `key.public()`.
- `client::PcEndpoint::start(identité, admission, PcOptions { relay, .. })` sur le runtime tokio du moteur :
  `accept().await` donne un `Accepted { channel, phone, newly_paired }` par téléphone admis (un nouvel `Accepted`
  pour la même clé remplace le canal précédent de ce téléphone, à fermer) ; `status()` (en connexion, en ligne,
  nouvel essai, adresse invalide) pour une ligne calme dans les réglages ; « adresse invalide » est le seul état où
  l'utilisateur doit agir. Il se reconnecte seul, sans fin, et ne mène pas plus de 32 poignées de main à la fois.
- `client::Admission` : `knows`, `token_valid`, `redeem` (d'un seul geste) ; `client::Roster`, en mémoire, en est la
  version de référence.
- `client::Channel` : `send`, `recv` (fin : `Closed`, `Refused`, `Lost`, `Timeout`, `Tampered`, `TooLarge`), `split`,
  `close(CloseReason)` ; lâcher les deux moitiés ferme après avoir tout envoyé. `into_io()` en fait un flux d'octets
  (`AsyncRead + AsyncWrite`) pour un protocole qui se découpe lui-même : le protocole distant du moteur passe dessus
  tel quel, comme sur le canal local. Une fin normale s'y lit comme une fin de fichier, toute autre comme une erreur ;
  fermer l'écriture laisse lire les réponses ; lâcher le flux ferme le canal.
- `e2e::PairingOffer::to_query()` pour le QR code.
- La fonction `tls` (par défaut) donne `wss://` ; le binaire du relais s'en passe (ni ring ni code C).

Côté téléphone (JavaScript, tweetnacl) : la même chose, à l'octet près ; `client::connect_phone` en est la référence.

```js
const nonce = n => { const b = new Uint8Array(24); new DataView(b.buffer).setBigUint64(0, BigInt(n), true); return b; };
const seal = (key, n, type, payload) => nacl.secretbox(concat(Uint8Array.of(type), payload), nonce(n), key);
const open = (key, n, record) => nacl.secretbox.open(record, nonce(n), key); // null : fin de la connexion
```

La socket en `binaryType = "arraybuffer"` ; le texte vient du relais (`wait` : « PC hors ligne », calme) ; le jeton
reste dans HELLO jusqu'au premier READY ; toute fin autre qu'un refus authentifié se répare seule (reconnexion à
délai croissant) ; un refus demande de rescanner le QR code. Un navigateur ne peut pas envoyer de ping WebSocket :
le relais pinge (le navigateur répond seul), et le protocole distant porte son propre battement pour voir une
connexion morte.

### 8.9 Déploiement

- Relais par défaut (§3.1) : `crates/relay/deploy/deploy.ps1`, lancé depuis Windows, copie la crate, le `Cargo.lock`
  et la chaîne d'outils sur la VM (fins de ligne Unix), y compile en release sans la fonction `tls` (rustup, et un
  fichier d'échange temporaire de 2 Gio pour l'édition de liens avec 1 Gio de RAM ; la chaîne d'outils et le dossier
  de compilation restent pour un déploiement suivant rapide), installe `/usr/local/bin/a1pa-relay` (l'ancien gardé
  en `.prev` et remis si le nouveau ne répond pas), l'unité systemd `a1pa-relay.service` (utilisateur créé par
  systemd, aucun droit d'écriture, redémarrage sans limite, mémoire plafonnée à 768 Mio, journal) et
  `/etc/a1pa-relay.env` (`0.0.0.0:8787`, derrière Cloudflare ; une version modifiée sur place est gardée, datée),
  puis vérifie `/health`. La compilation se fait sur la VM : rien à installer sur Windows pour une cible Linux.
  Avec un rebond SSH, l'appeler dans le même PowerShell (`& ./crates/relay/deploy/deploy.ps1 -SshArgs
  @('-o','ProxyJump=hermes-06')`) : `powershell -File` passe `-SshArgs` en une seule chaîne.
- L'app web (§2.1) voyage avec : `deploy.ps1` construit le workspace, écrit le paquet de la version en cours
  (`phone-web --relay`) dans `app/<id>/` à côté des sources ; `install.sh` l'ajoute à
  `/usr/local/share/a1pa-relay/app/` (copié à côté puis déplacé d'un coup ; un paquet déjà là n'est pas touché ;
  les anciens restent), que le service lit en lecture seule (`A1PA_RELAY_APP_DIR`), puis vérifie que le relais sert
  `/app/<id>/bundle.txt`. Contrôle public : `https://relay.noalpa.com/app/<id>/`.
- Vérification de bout en bout, à travers le tunnel : `tools/cargo.ps1 run -p relay --example live --
  wss://relay.noalpa.com` (un PC et un téléphone de passage s'appairent, échangent dans les deux sens, 300 Ko
  compris, puis le téléphone revient sans jeton). Déployé le 2026-11-08 sur la VM 708 : PC en ligne en 130 ms,
  appairage en 370 ms, aller-retour en 64 ms.
- Sur n'importe quel petit serveur : le binaire seul, ou `crates/relay/deploy/Dockerfile`, derrière Caddy
  (`reverse_proxy 127.0.0.1:8787`, HTTPS automatique, WebSocket transmis tels quels, `--client-ip-header
  X-Forwarded-For`).
- Cloudflare Workers avec Durable Objects (offre gratuite) : le protocole s'y transpose. Un Durable Object par
  session (`idFromName(session)`), les sockets étiquetées (`control`, `phone:<conn>`, `pc:<conn>`) avec l'API
  d'hibernation, la preuve du PC par `crypto.subtle.digest("SHA-512", …)`, HELLO gardé dans l'attachement de la
  socket du téléphone (97 octets, sous la limite de 2 Kio) pendant l'hibernation. Une différence : le relais n'y
  pinge pas (chaque ping le réveillerait) ; les clients Rust pingent déjà d'eux-mêmes, et l'app web compte sur le
  battement du protocole distant. Grille gratuite publiée en novembre 2026 : 100 000 requêtes par jour, les messages
  WebSocket entrants comptés à un pour vingt, sortants et pings gratuits, aucune durée facturée en hibernation :
  largement assez pour un utilisateur. Ce port (en TypeScript) n'est pas écrit.

### 8.10 Reste à faire

- Moteur : fait (`crates/engine/src/phone`, §4 et §7.1).
- App web : fait (`crates/engine/web`, §7.1).
- Relais : l'app servie par son hôte, faite (§2.1) ; changer l'identifiant de session sans réappairer (§8.6).
