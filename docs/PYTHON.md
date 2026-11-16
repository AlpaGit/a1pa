# Python seul

Ce mode d'exécution est choisi par conversation depuis le menu Agent ou la palette, dans la fenêtre,
le terminal et le téléphone. Le noyau s'exécute sur le PC. Une conversation vide change directement ;
une conversation qui contient des messages continue dans une branche, avec un noyau neuf. L'original
et son journal restent intacts. Revenir aux outils habituels emploie le même geste de continuation.
Le profil du connecteur suit la branche. Ses réveils y sont transférés : l'ancien fil ne se réveille
plus seul, comme lors d'une continuation habituelle.

## Mémoire et instructions

La mémoire Smart-Compact reste active, même si le réglage général est coupé. Son journal, ses résumés,
ses vues, le prompt système et les appels neufs de chaque tour ne changent pas. Python expose `zoom`
et `date`, par les chemins existants du moteur. Un zoom entier reprend aussi les images du message
pour un modèle qui les lit. Le noyau n'a pas accès à la mémoire par un index de recherche.

Le noyau est un état externe, comme un processus ou un fichier de travail. Ses variables ne sont
jamais ajoutées au contexte automatiquement. Le modèle doit les consulter explicitement en Python.
Le début du tour dit, après la vue, si le noyau existe encore ou si le prochain appel en ouvre un neuf.
Les fichiers déjà écrits restent sur disque ; une cellule passée n'est jamais rejouée automatiquement.

Les règles utilisateur et les skills présents restent ceux du moteur. Les outils de chargement de
skills absents de cette variante ne sont pas annoncés. Les dossiers figurent dans l'état après la
vue, y compris pour une API. Le descriptif fixe de Python et l'état demandent de lire les instructions
du projet, leurs références et les instructions applicables des ancêtres et sous-dossiers avant
d'agir. Les API lisent ces fichiers avec Python ; les CLI gardent aussi leur chargement habituel
des instructions du dossier. Aucun bloc de règles tronqué n'est injecté avant la vue.

## Droits et fonctions

Cette première version travaille en Accès complet. Un noyau lancé par a1pa peut écrire des fichiers,
ouvrir le réseau et lancer des programmes ; le sandbox d'un CLI ne borne pas ce noyau. Les modes
Plan et Supervisé ne sont donc pas affichés comme des garanties pour Python.

Une seule définition d'outil : `python(code)`. La dernière expression est affichée, ainsi que les
impressions et les exceptions de la cellule. Les grandes sorties gardent leur tête et leur fin ;
les grandes valeurs peuvent rester dans les variables du noyau. Fonctions préimportées :

- `zoom(id, n=1, at=0)` et `date(id)`.
- `background(command, cwd=None, shell=False)`, `job_output(id)` et `stop_job(id)`. Préférer une liste
  d'arguments ; `shell=True` choisit explicitement le shell. La sortie est drainée, les commandes
  sont visibles dans la page des processus et leur fin arrive une seule fois par le courrier existant.
- `display_image(path)`, qui joint les octets de l'image au résultat de la cellule.
- `mcp.tools(server=None, tool=None)` et `mcp.call(server, tool, input={})`, pour les serveurs configurés
  dans a1pa. Les schémas sont lus seulement quand le modèle les demande.
- `ask(questions=[], next=None)`, par les cartes de questions existantes.
- `goal(objective=None, status=None, reason=None)`, qui garde le juge d'objectif existant.
- `set_wake(name, every, instruction, runs=None, until=None)` et `remove_wake(name)`.

Les sous-agents, salons, chantiers et outils du navigateur ne sont pas préimportés. Les revues
automatiques restent la préférence de la conversation, sans changement silencieux. Une exécution
Python compte comme une commande : ses fonctions peuvent avoir des effets que l'appel seul ne
permet pas de déduire. Un tour purement calculatoire peut donc aussi être relu si cette préférence
est active ; rien n'est relu quand elle est coupée.

## Vie du noyau et Stop

Un processus par conversation, lancé à la première cellule ; une cellule à la fois. Changer de modèle
ou de compte garde le noyau vivant. Une branche, un crash, Stop ou le redémarrage d'a1pa donne un
noyau neuf. Aucune sérialisation des variables, sockets ou tâches vivantes, aucun rejeu des cellules.

Le contrôle passe par un socket loopback dédié avec rendez-vous, jamais par stdout ou stderr. Le
bootstrap démarre avec `-I` : un `socket.py` du projet ne remplace pas la bibliothèque du protocole.
Une fois les modules du bootstrap chargés, les cellules peuvent importer le projet depuis le dossier
de travail. Les commandes en arrière-plan ont leur propre groupe de processus sous Unix. Un
`subprocess.Popen` qui crée un groupe distinct le fait enregistrer avant de rendre son objet à la
cellule : les descendants restent gardés même après la fin et la lecture du résultat de leur shell.
Ce suivi de processus ne constitue pas un sandbox contre du code qui cherche à s'en détacher.
Chaque connexion appartient à une seule génération du noyau ; ses requêtes portent leur identifiant, et
leurs réponses ne sont consommées que par ce noyau. Les impressions Python sont capturées
sur le fil qui exécute la cellule. Les écritures natives de descripteurs sont drainées séparément,
bornées, nommées comme sorties du noyau sans attribution à une cellule : un fil peut écrire en retard.

Stop n'attend pas une boucle Python coopérative : l'abandon de l'appel termine le processus et son
arbre gardé. Ce qui a déjà produit un effet n'est pas rejoué ; après une interruption incertaine,
le résultat demande de vérifier cet effet. Les processus du noyau sont aussi gardés jusqu'à la fin
d'a1pa, même après un crash. Le prochain tour annonce explicitement le noyau neuf.

## Connecteurs

Les API emploient la boucle existante avec la définition unique `python`. Claude Code reçoit le
même outil par MCP, avec ses outils intégrés coupés et ses propres serveurs MCP exclus ; les
arguments du compte ne peuvent pas réactiver une autre surface dans cette variante. Les comptes
restent connectés et pilotés par leurs CLI officiels.

Codex peut imposer `exec` et `wait` dans son transport selon le catalogue du modèle. L'utilisateur
a accepté cet écart le 2026-11-16 : ces deux outils servent seulement à atteindre Python ; le travail
se fait dans le noyau Python. L'état du tour et le choix du mode le disent. Il n'est pas annoncé
comme strictement mono-outil sur ces modèles. Les autres outils natifs et serveurs propres sont coupés.

## Installation et vérification

Python 3.10 ou plus sur la machine passe avant la copie privée. S'il manque, a1pa télécharge la
distribution épinglée, vérifie taille et SHA-256, puis installe sans droits administrateur ni PATH
modifié. La progression est visible sur le tour ; une panne est réessayée automatiquement. La
distribution, ses licences, les tailles mesurées et les règles d'extraction sont dans
[`STORAGE.md`](STORAGE.md), section du Python privé.

Le banc `python_kernel_lifecycle_measure`, sans fournisseur ni compte, vérifie persistance,
séparation des conversations, sortie native distincte du protocole, sortie d'un mégaoctet bornée,
Stop d'une boucle synchrone et reprise sans rejeu après écriture. Le banc `cache_with_python_only`
compare le même corpus synthétique de 3 000 messages et les octets réels des définitions d'outils.
Ces mesures locales ne prouvent pas la qualité d'un modèle. Les essais de tâches réelles et de
comptes demandent leur accord spécifique, puis un dossier jetable qui est son propre dépôt git.
