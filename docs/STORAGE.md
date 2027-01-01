# Stockage disque : optimisé au maximum, toujours

> **Priorité de premier rang.** Chaque octet écrit doit être justifié. L'optimisation n'est pas faite
> une fois pour toutes : elle continue en tâche de fond tant que l'app vit (§5).
> **Ce sujet demande du temps** : le format se conçoit par la mesure, pas par l'intuition. On prototype,
> on mesure sur de vrais corpus, puis on gèle une version (§7). On ne bâcle jamais cette phase pour avancer
> plus vite ailleurs.
>
> Ce document définit l'**encodage physique**. Le **modèle logique** (ce qui est stocké et ce que l'on
> garantit) est celui de [`MEMORY.md`](MEMORY.md) §2. Le format JSONL par jour reste lisible à l'import.

---

## 1. Objectifs, par ordre de priorité

1. **Durabilité et intégrité.** Rien n'est jamais perdu ; un crash ne corrompt rien ; une corruption est
   détectée. Ce point n'est **jamais** sacrifié à la taille.
2. **Taille minimale sur disque.**
3. **Lectures rapides** (rappel des messages, ouverture) et **écritures légères** (pas d'amplification).
4. **Peu de fichiers, peu de flushes.**
5. **Évolutif sans friction** : format versionné, migration automatique en tâche de fond, jamais de question
   posée à l'utilisateur.

## 2. Invariants hérités de MEMORY.md (non négociables)

- **Logiquement, on ne fait qu'ajouter**. Un message enregistré ne change jamais de contenu.
- Accès en O(1) à la position d'un message par son identifiant `i`.
- Group commit : un crash du processus ne perd rien, un crash machine perd au plus le dernier flush.
- Une fin incomplète (enregistrement tronqué, somme de contrôle fausse) est détectée, ignorée et réparée
  automatiquement.
- Un seul écrivain par conversation.
- Lecture à la demande avec un cache de taille bornée.

**Seule réécriture physique autorisée : le réencodage d'un segment scellé** (§3.1, §5). Le nouveau fichier
est écrit à côté, **vérifié** (son décodage redonne exactement le contenu d'origine, sommes de contrôle
comprises), flushé, puis mis en place par un renommage atomique ; l'ancien n'est supprimé qu'ensuite. Chaque
étape résiste à un crash. Le contenu décodé reste identique à l'octet près.

## 3. Architecture de départ (à valider par les mesures du §6)

### 3.1 Des segments, pas un fichier par jour

Chaque conversation garde ses messages dans le journal `main`, une suite de
segments `NNNNNN.seg` de taille cible fixe (de l'ordre de 8 à 64 Mio, à régler). La date est dans chaque
enregistrement : découper par jour ne sert à rien et multiplie les fichiers.

- **Segment actif** : ajout seulement ; enregistrements bruts ou petites frames.
- **Segment scellé** (plein) : réencodé en frames zstd indépendantes d'environ 64 Kio (à régler entre 16 et
  256 Kio), chacune avec sa somme de contrôle, et une table des frames en fin de fichier (format « seekable »).
- Candidat à comparer : compresser chaque frame dès qu'elle est pleine, en ne gardant brute que la frame de queue.

### 3.2 Enregistrements binaires

En-tête de segment : magic, version du format, identifiant du dictionnaire zstd (s'il y en a un).
Enregistrement : `varint longueur` + `crc32c` + charge utile.

| Champ | Message |
|---|---|
| Identifiant | varint, après l'octet de type |
| Kind | u8 |
| Drapeaux | u8 avec `imported`, `more` et `images` |
| Date | varint, millisecondes depuis l'époque Unix |
| Texte | varint longueur + UTF-8 |
| Ancien champ `line` | si le masque `0x04` est présent, sauter la longueur et les octets avant de lire les images |
| Images | si drapeau, nombre + hash 128 bits chacun |
| `size` | recalculé en octets de `show` |

Jamais de clés répétées, jamais de JSON dans les journaux.

### 3.3 Compression

- zstd par frames indépendantes. Niveau rapide pour le segment actif, niveau élevé au scellement (à régler
  par la mesure).
- Candidat : un **dictionnaire zstd entraîné sur les données de l'utilisateur** (stocké une fois, versionné,
  référencé par son identifiant), très efficace sur les petites frames. On le garde si la mesure le justifie.
- Lecture aléatoire : l'index donne la position, on décompresse une seule frame (un cache LRU garde les frames
  décompressées récemment), puis on lit l'enregistrement.

### 3.4 Index

- **Dérivés et reconstructibles** : un index absent ou incohérent est reconstruit automatiquement.
- `main` : les messages étant séquentiels, un **index creux** (une entrée par frame : premier `i` et position)
  suffit probablement, ce qui ramène son coût à presque rien. À comparer avec un index dense compact.
- La position logique se traduit en (segment, frame) grâce à de petites tables gardées en RAM.

### 3.5 Reprise de l'index

`main.state` contient la signature `ALPJ`, la version 0, la fin logique indexée et le nombre de pages (varints),
la longueur en varint et les octets de l'état opaque éventuel, puis le CRC-32C en petit-boutiste.
L'écrivain publie le fichier entier par renommage et le confie au prochain lot de synchronisation.
À l'ouverture, l'index reprend après cette position si elle est valide. Une reconstruction lit les identifiants
des messages et écrit les positions par lots de 4 096 au plus.

En l'absence de `main.state`, la lecture d'un ancien `view.bin` récupère seulement cette position et l'état
opaque. Elle vérifie la somme de contrôle et saute les anciens champs sans les interpréter. Les anciens
`tree/`, `tree.idx` et `summary.json` restent sur disque, sans lecture, réécriture ni entretien.
Le journal `main/`, son index `main.idx` et les identifiants des messages gardent leur format.

### 3.6 Images

- **Un seul magasin global, adressé par contenu** (hash 128 bits), partagé par toutes les conversations et
  branches : une image collée dix fois est stockée une fois.
- **Les originaux sont gardés à l'octet près**, jamais réencodés avec perte.
- La copie redimensionnée pour les modèles (§2.5 de MEMORY.md) est produite à la demande et gardée dans un cache
  borné et purgeable, ou stockée dans un format plus compact accepté par tous les fournisseurs visés (à vérifier
  dans leur doc, puis à mesurer).
- Une image n'est supprimée que lorsque plus rien ne la référence (après passage par la corbeille).

État au 2026-11-09 (`crates/engine/src/files.rs`) : un fichier par contenu dans `<data>/files/<id>`, l'id étant
les 128 premiers bits du SHA-256 en hexadécimal (32 caractères), écrit à côté puis renommé (un crash ne laisse
jamais un demi-fichier sous son id). Le même magasin garde tout fichier joint à un message : une image est
référencée par son id dans l'enregistrement du message (le champ `images` du §3.2, 16 octets par image) ; un
fichier texte entre dans le texte du message, entier (sa copie du magasin reste, voir plus bas) ; un autre fichier
(un PDF, une archive) est nommé dans le texte par son chemin depuis le dossier de données, sous sa propre extension
(`files/<id>.pdf`, un lien physique vers le fichier gardé : aucun octet de plus), et le chemin de la machine n'est
donné qu'au modèle, à chaque appel : le journal ne garde aucun chemin propre à une machine. La sortie entière d'une
commande `!` que son message coupe (`MEMORY.md` §7.13) y est gardée de même, nommée `files/<id>.txt` : écrite à côté
(`.w.*`) pendant que la commande tourne, seulement passé `CAP` octets, puis gardée par son contenu à sa fin, ou
retirée si son message ne l'a pas coupée ; une sortie courte ne coûte aucun octet. Elle tient en 64 Mo au plus par
commande : ses 32 premiers Mo, une ligne qui compte le milieu, ses 32 derniers Mo, ceux-ci écrits pendant qu'elle
tourne dans un fichier tournant de 32 Mo à côté (`.w.*.t`), recopié à la fin et retiré (96 Mo sur le disque le
temps de cette recopie, puis 64). Une image qu'un agent montre (`show_image`, `MEMORY.md` §7.16) y est gardée comme
une image faite, à l'octet près, lue par morceaux depuis son chemin et nommée `files/<id>.<ext>` par son type ; sa
taille est lue dans son en-tête, rien n'est décodé ni réencodé. Le fichier est écrit sur
le disque (`sync_data`) avant d'être renommé, lu par morceaux quand il vient d'un chemin (sa taille ne passe jamais
en mémoire), jamais renommé par-dessus le même contenu déjà gardé (un fichier gardé de nouveau par son chemin laisse
celui qui l'est tel quel, et sa copie de passage part avant d'être mise sur le disque : renommé par-dessus, il laissait
son lien `files/<id>.<ext>` tenir une seconde copie sur le disque), et relu contre son id : un fichier dont les octets ont changé sur le disque est retiré, puis réécrit
au prochain ajout du même contenu. Ce qu'un écrivain interrompu laisse à côté (`.w.*`) part au démarrage suivant,
au bout d'une heure. Une image copiée en bitmap
(Windows) est gardée en PNG, sans perte. La copie réduite pour un modèle est faite à chaque appel, en mémoire,
jamais écrite. En attendant l'envoi, les fichiers du brouillon sont listés dans la méta de la conversation
(`files`, `[id, nom]` chacun, rien quand il n'y en a pas), et ceux d'un message en file avec lui. Un fichier que plus
rien ne nomme (celui d'une conversation supprimée pour de bon, un fichier retiré d'un brouillon avant l'envoi, la copie
d'un fichier texte envoyé) part au ramassage qui suit une suppression définitive (§8, « Corbeille et suppression
définitive »), un jour au moins après qu'il a été gardé pour la dernière fois : garder de nouveau un fichier déjà
gardé le date de nouveau (sa date de modification), si bien qu'un fichier en route vers un message, un brouillon ou une
file n'est jamais pris.

### 3.7 Branches

Une branche ne copie rien de son parent (2026-12-17, choix de l'utilisateur) : son dossier tient ses seules pages,
écrites après la coupe et numérotées à partir de zéro dans son propre journal, et `base`, la coupe (8 octets, petit
boutiste, écrit à côté, rendu durable puis renommé, avant toute page). Ses pages d'avant la coupe se lisent dans le
journal de son parent, ouvert avec elle (une branche de branche lit à travers les deux) ; le verrou d'une branche est
toujours pris avant celui de son parent, jamais l'inverse. Un parent qui n'est pas ouvert l'est en journal seul (aucun
tour, aucune file ne se réveille ; il est scellé au repos comme les autres), et sa conversation reprend ce même journal
si on l'ouvre ensuite. Avant d'écrire `base`, le journal du parent est rendu durable jusqu'à la coupe et la méta de la
branche est écrite sur disque : une coupure de la machine ne laisse ni une coupe au-delà de ce que le parent a gardé,
ni un journal de branche sans la méta qui nomme son parent. Seul, le journal d'une branche ne s'ouvre pas (ses numéros
seraient faux). Une branche faite avant garde sa copie, lue comme avant. Un parent supprimé pour de bon pendant
qu'une branche lit son passé garde son journal (§8, « Corbeille et suppression définitive »). Les fichiers des pièces
jointes restent dédupliqués.

### 3.8 Index dérivés SQLite (recherche de l'UI)

Tables FTS5 *external content* ou *contentless* : **le texte n'est jamais dupliqué** dans SQLite. On utilise
`auto_vacuum = INCREMENTAL` et un nettoyage incrémental à l'arrêt ou au repos. Tout reste reconstructible
à partir des journaux.

État au 2026-11-08 (`crates/engine/src/search`, `data/search.db`) : une table FTS5 sans contenu (`content=''`),
tokenizer `unicode61 remove_diacritics 2`, `detail=none`, `columnsize=0`, rowids denses dans l'ordre
d'indexation et une petite table `span` qui les ramène à (conversation, index). Seules les pages de
l'utilisateur et de l'agent sont indexées ; le passé d'une branche l'est une fois, chez le parent. Mesuré sur
la vraie conversation (83 550 messages, journal de 52,2 Mo) : **410 Ko au repos, 0,76 % du journal**, contre
1,75 % avec les positions et 8,8 % en trigram. `detail=none` perd la recherche de phrase exacte (chaque mot
tapé reste exigé). Un index absent, abîmé ou d'un autre schéma se refait tout seul ; un journal plus court que
l'index le fait refaire aussi. Les pages `ai` et `note` des conversations importées sont indexées aussi (schéma 3) :
0,36 Mo pour les pages user/agent (2,35 Mo de texte), plus 2,11 Mo pour 13,5 Mo de réponses importées.

Entretien au repos (2026-11-11, décision du même jour) : 30 s après la dernière écriture, l'index fusionne ses morceaux
(segments FTS5) puis rend ses pages libres et vide son journal. Il ne les fusionne tous en un seul qu'après un
rattrapage, un import ou un index refait (2 048 pages indexées au moins depuis le repos précédent), ou quand l'index a
grossi d'un quart depuis sa dernière fusion entière (dans ce lancement), pour que ses morceaux restent une petite part
de lui au fil des mois ; après quelques messages, seulement ceux qui se sont accumulés (la commande `merge` de FTS5 au
compte positif : un niveau qui en tient quatre, ou une fusion restée à moitié faite). Les pages comptées le restent
jusqu'à ce que leur fusion soit finie : une fusion coupée (le plafond de pas, une fermeture, un disque qui refuse)
reprend au repos suivant. Avant, chaque repos qui suivait une écriture réécrivait l'index entier.
Mesuré (`search::measure`, retiré après la mesure : un index de 30 000 messages synthétiques, puis une journée de 400
messages en 40 rafales, un repos après chacune) : la journée écrivait 247,6 Mo dans le journal de l'index, 15,9 Mo
maintenant (15,6 fois moins) ; au repos après le rattrapage, 4 382 Ko les deux fois ; en fin de journée, 4 440 Ko
avant et 4 521 Ko maintenant (1,8 % de plus, des morceaux pas encore fusionnés) ; les mêmes résultats aux mêmes
requêtes, en 2,72 ms avant et 2,71 ms maintenant. Sur le rejeu du §12 de `docs/MEMORY.md` (3 000 messages), le
processus écrivait 266,0 Mo avec l'index et 5,5 Mo sans, 47,2 Mo maintenant avec (l'index : de 260 à 42 Mo, six fois
moins ; le reste vient de ce que chaque message s'indexe dans sa propre transaction).

### 3.9 Écritures et flushes

- Un seul group commit pour tous les fichiers modifiés depuis le flush précédent (sous Windows, un
  `FlushFileBuffers` par fichier modifié, par lot).
- Écritures en ajout uniquement, en tampon ; jamais de petite écriture synchrone par champ.
- Un petit fichier partagé (méta, réglages, usage) est écrit à côté, flushé, puis mis en place par un renommage :
  un arrêt de la machine ne le laisse jamais rempli de zéros.
- Candidat : préallouer les segments pour limiter la fragmentation (la fin est alors détectée grâce au cadrage
  longueur + crc).

## 4. Pensées, journaux d'agents, sorties d'outils

Même format de segments compressés, chacun dans son propre flux. Les sorties d'outils (logs, code) se
compressent très bien : c'est souvent là que se joue l'essentiel du gain. Le fil d'un sous-agent d'un CLI, écrit
une seule fois quand il finit et jamais réécrit, est une seule frame zstd plutôt qu'un flux de segments (§8).

## 5. Optimisation continue (« toujours »)

Import : une conversation créée par l'import est scellée en entier (5,8 Mo au lieu de 9,4 Mo sur les sessions de la
machine de dev) ; une conversation qui grandit par import attend 256 Kio, comme au repos.

Une maintenance en tâche de fond tourne quand l'app est au repos, avec une faible priorité d'IO :

- sceller et recompresser au niveau élevé les segments pleins ;
- fusionner les petits segments ;
- (ré)entraîner le dictionnaire quand le gain mesuré le justifie (les anciens segments restent lisibles) ;
- ramasser les images orphelines ;
- compacter les index SQLite (l'index de recherche : seulement ce qui s'est accumulé, §3.8).

Elle est interruptible à tout instant, résiste aux crashs, ne bloque jamais l'UI ni un tour, et ne
demande jamais rien à l'utilisateur.

## 6. Mesures (obligatoires)

Un banc d'essai (`crates/memory/benches` et une commande `disk-report`) rejoue des corpus réalistes :

- une vraie conversation au format JSONL importée, si elle est disponible ;
- des journaux Claude Code et Codex ;
- des conversations synthétiques de 100 000 et 1 000 000 de messages, avec un mélange réaliste : messages
  courts de l'utilisateur, longues réponses, sorties d'outils de 30 000 caractères, texte en français, images.

Le corpus de régression d'aujourd'hui est celui de `disk-report` sans argument : 30 000 messages synthétiques (le
mélange ci-dessus, sorties d'outils de 6 000 octets au plus, sans images ; les corpus de 100 000 et 1 000 000 de
messages restent à construire). Il est figé : chaque texte tire ses mots un par un, par son propre flux
pseudo-aléatoire (splitmix64, graine tirée de sa place), dans une table gelée à côté du binaire
(`crates/memory/src/bin/disk-report/words.txt` : les mots de `MEMORY.md` au 2026-11-09 avec leur fréquence, sans les
noms de la conception suivie et de son auteur ni la flèche de la note « Too long »). La ligne `corpus` finit par un
CRC-32C de tout ce qui est écrit : deux chiffres ne se comparent qu'au même CRC (et au même zstd, celui de
`Cargo.lock`). Jusque-là, les mots étaient tirés du document lui-même et parcourus par une marche dont les cycles
dépendaient de leur nombre : le corpus changeait à chaque modification du document, et le chiffre avec lui, pour le
même format (de 556,6 à 916,7 octets par message à quelques mots près, la marche tombant pour près d'une longueur sur
deux dans des cycles plus courts qu'un long message) ; et, même figée, une marche faisait de chaque texte une fenêtre
d'une seule période que tient presque une frame de 64 Kio, si bien que de plus grandes frames ou un dictionnaire
auraient paru plusieurs fois meilleurs que sur un vrai texte. Repère du 2026-11-09 (CRC-32C `94138832`) :
34 621 882 octets, 1 154,1 par message (messages 21 936 391, arbre 12 235 464, index 449 995, vues 32).
La table et le tirage des messages sont inchangés.

Le 2026-12-12, le banc mesure les seuls messages (CRC-32C `586cc75c`). L'ancien CRC incluait les 59 993
nœuds synthétiques retirés. Les empreintes SHA-256 de chacun des 54 fichiers de `main/` et de `main.idx`
sont identiques avant et après. Le journal de 30 000 messages occupe toujours 21 936 391 octets, l'index
150 000 et le fichier de reprise 17, soit **22 086 408 octets** au total (736,2 par message).
Ce corpus neuf prend 36,2 % de moins que celui avec l'arbre. Les anciens fichiers restent en place lors
d'une mise à jour. Mesures en release sur le poste de développement, ouverture en 1,4 ms, écriture en
13,3 µs par message avant flush, lecture au p99 en 104 µs au hasard et 4,6 µs en cache.

Le banc rapporte :

- les octets sur disque, par composant (`main`, index, état, images, SQLite) et par message ;
- le rapport à la taille du format JSONL sur le même corpus ;
- la latence d'écriture d'un message (p50, p99) ;
- la latence de lecture d'une page à froid et à chaud (p50, p99) ;
- le temps d'ouverture, la RAM, le nombre de flushes.

**Cibles initiales.** On les resserre après la première mesure, on ne les relâche jamais :

| Mesure | Cible |
|---|---|
| Disque total | ≤ 30 % du format JSONL sur le même corpus |
| Lecture à chaud, p99 | < 1 ms |
| Lecture à froid, p99 | < 10 ms |
| Ouverture d'une conversation de 1 M de messages | < 100 ms |
| Écriture d'un message (hors flush) | < 1 ms |

Tout changement du format ou de la maintenance est accompagné du rapport, avant et après.

## 7. Démarche, versions, migrations

1. **Phase stockage** : avant le code de persistance définitif, prototyper au moins deux candidats (par exemple
   A : segments bruts puis scellement zstd ; B : frames zstd au fil de l'eau avec un dictionnaire entraîné),
   les mesurer sur les corpus du §6, choisir, consigner le choix dans `DECISIONS.md` (section « Stockage et disque »), puis geler la v1.
2. Chaque fichier commence par un magic et une version. Toutes les anciennes versions restent lisibles.
3. Une migration vers une nouvelle version est automatique, en tâche de fond, résiste aux crashs (même règle que
   le réencodage, §2), et ne demande jamais rien.
4. **Import** : le format JSONL de référence s'importe sans perte. **Export** : un format portable et documenté
   (JSON). Les données appartiennent à l'utilisateur.

Dépendances candidates, soumises aux règles d'`AGENTS.md` et à vérifier au moment de les ajouter : `zstd`,
`crc32c`, `blake3`, `memmap2`.

---

## 8. État de la v0 (provisoire, non gelée)

**Corbeille et suppression définitive** (2026-12-17, `crates/engine/src/purge`, demande de l'utilisateur) : jusque-là,
rien ne quittait le disque. Une famille rangée depuis `trash_settled_days` jours (7 par défaut, rien d'écrit au
défaut ; 0 : jamais) va à la corbeille, et une conversation à la corbeille depuis `TRASH_DAYS` (30 jours) est supprimée
pour de bon, quelques minutes après le démarrage puis toutes les 6 heures, hors des fils des interfaces, une passe à
la fois ; « Vider la corbeille » le fait sur ce que la corbeille tenait au clic. Une conversation supprimée l'est en
entier : retirée de la liste (les interfaces l'apprennent par `Metas.gone`), les écritures en attente sous son dossier
abandonnées, son dossier déplacé d'un seul renommage dans `<data>/purging/<id>` puis effacé (un démarrage ne le liste
plus ; ce qu'un plantage ou un fichier tenu ouvert y laisse part à la passe suivante), puis sa session d'agent effacée
là où son CLI la garde, si aucune conversation restante ne la nomme : pour Claude Code, `<id>.jsonl` et `<id>/` dans
les `projects` des comptes ; pour Codex, le fil par son propre serveur d'application (`thread/archive` puis
`thread/delete`, jamais en écrivant dans ses fils : seules ses pages libres sont rendues au disque, plus bas) ;
pour agy, ses fichiers dans le dossier du compte Google, `brain/<id>` compris (ses artefacts appartiennent à la
conversation supprimée). La source d'une conversation importée est ensuite tenue hors des imports : une entrée
`"<clé>":18446744073709551615` dans `empty` d'`import.json` (une quarantaine d'octets par source). L'index de recherche
est refait depuis les journaux quand le quart au moins des conversations part en une fois ; sinon ses lignes restent,
jamais montrées. Enfin le ramassage des fichiers du magasin : chaque fichier gardé depuis plus d'un jour que rien ne
nomme part, avec ses liens `<id>.<ext>` ; est lu tout ce qui peut nommer un fichier (le journal de chaque
conversation, ses images et ses textes, les autres fichiers de son dossier, les fils des sous-agents décompressés, les
fichiers du dossier de données et `worklists/`), et toute suite d'exactement 32 chiffres hexadécimaux compte pour un
nom (un mot qui y ressemble garde un fichier, jamais l'inverse) ; un fichier vide ne nomme rien et n'est pas lu (les
verrous du dossier de données, `instance.lock` et `write.lock`, qu'a1pa tient verrouillés : leur lecture refusée
arrêtait chaque ramassage) ; un fichier illisible arrête le ramassage, qui ne retire rien et le dit dans `a1pa.log`
avec le nom du fichier et celui de son dossier. Le ramassage tourne après chaque passe qui supprime, et à la première
passe après le démarrage (puis à chaque passe) tant qu'aucun n'a abouti depuis le démarrage : ce qu'une suppression
d'un lancement précédent laisse n'attend pas la suivante. Le ramassage lit aussi les métas telles que la RAM les
tient, après avoir écrit ce qui attendait de l'être. Chaque passe efface aussi les sessions d'agy qu'aucune
conversation ne nomme (à la corbeille comprises) dans les dossiers Google qu'a1pa tient lui-même (`config_dir`
absent), une fois leurs fichiers intouchés depuis un jour : celles des agents de passage, d'une session remplacée,
d'une conversation supprimée avant cette règle. De même pour les fils de Codex, dans les dossiers des comptes ChatGPT
qu'a1pa tient lui-même et dans ceux qu'un compte retiré des réglages a laissés (un `auth.json` dedans) : par le
serveur d'application du compte, `thread/list` lu dans sa seule base (`useStateDbOnly`, toutes les sortes de fils,
archivés ou non), seuls les fils qu'a1pa a faits (leur `originator` est `a1pa` : le dossier partage les sessions de
l'utilisateur, et sa liste peut montrer les fils de l'utilisateur), qu'aucune conversation ne nomme, ni eux ni le fil
dont l'un est le sous-agent, et intouchés depuis un jour (`updatedAt`) ; chacun par `thread/archive` puis
`thread/delete`, qui prend aussi un fil dont le rollout n'existe plus (Codex refuse de l'archiver : « no rollout
found »). Codex garde les pages libérées dans ses bases (`thread_history_1.sqlite` surtout) : a1pa les rend au disque
(`CodexCli::reclaim_space`, après cette suppression, une fois par compte et par passe, dans les mêmes dossiers),
seulement quand rien n'utilise le dossier et qu'a1pa ne s'arrête pas : aucun tour d'a1pa sur le compte (ses
autres usages, lecture des fenêtres, suppression, remise, connexion, ne comptent pas), l'entretien de Codex à l'arrêt (son
`.sqlite-maintenance.lock`, pris sans attendre et tenu jusqu'à la fin), aucun processus qui tient une des bases
`*.sqlite` du dossier ouverte (sous Windows, un fichier qui ne s'ouvre pas sans partage ; ailleurs, le verrou de
SQLite seul le dit), le journal `-wal` de la base vide (ce qu'un Codex mort y a laissé, Codex le reprend), tout
revu avant chaque prise du verrou ; puis le verrou exclusif de SQLite pris sans attendre
avant toute écriture (`locking_mode=EXCLUSIVE`, réglage de la connexion seule) ; une base occupée reste telle
quelle, sans un mot, jusqu'à la passe suivante. Seulement une base en `auto_vacuum` incrémental (celles de Codex,
en WAL), par `incremental_vacuum`, par tranches de 4 Mio, le verrou rendu entre deux (le fichier est coupé au
point de contrôle qui ferme chaque prise) ; jamais de `VACUUM` complet (le fichier réécrit en entier, deux fois sa
place sur le disque, sous un verrou de plusieurs minutes), jamais un changement de schéma ni de réglage. Seulement
quand la place libre vaut la peine (`freelist_count` fois `page_size`) : 64 Mio, ou le quart du fichier et 1 Mio
au moins. Les liens du dossier (vers `~/.codex`) ne sont jamais suivis. Aucun octet de plus au repos : rien n'est écrit pour une conversation rangée ou à la corbeille, la date
de son rangement n'étant écrite nulle part (un rangement à la main compte depuis la dernière activité).
Une famille rangée et due part quel que soit l'état de la conversation qui l'a lancée (le rapport de l'enfant reste
dans le journal du parent), et emporte toujours ce qu'elle a lancé ; elle reste tant que quelque chose vit en elle ou
dans ce qu'elle a lancé, à toute profondeur : un tour au travail ou qui attend l'utilisateur, une question encore
posée ou une réponse pas encore transmise à son agent (les réponses déjà transmises, gardées en lignes discrètes,
ne retiennent rien), un réveil, un objectif, une file, un envoi, un salon, une épingle, un report. Un enfant vivant
garde ainsi tout son arbre. La règle vaut pour la mise à la corbeille de l'upkeep, la palette et l'ordre ci-dessous.
Un ordre d'une fois, `<data>/delete-settled` (un fichier vide), fait supprimer pour de bon toutes les conversations
rangées au démarrage suivant, sans attente à la corbeille (elles y passent un instant, pour que tout ce qu'elles font
s'arrête comme pour une mise à la corbeille), avec ce qu'elles ont lancé ; le fichier part une fois la suppression
faite, sessions et ramassage compris (un départ coupé avant le laisse, et le démarrage suivant reprend ce qui reste
rangé). Posé le 2026-12-17 pour les rangées d'avant cette règle, à la demande de l'utilisateur.
La mesure de l'espace disque (la section Conversations des réglages, `purge::measure`) lit seulement : le dossier de
données par sorte, les dossiers des comptes ChatGPT et Claude, les sessions de Claude Code des conversations d'a1pa
dans le dossier partagé (seulement celles-là) et les dossiers des comptes Google ; elle ne suit aucun lien et compte
une fois un fichier et ses liens. Le `disk-report` ne change pas : le format des journaux n'est pas touché.

**Journal gardé pour une branche** (2026-12-17, `purge::pasts`, `chat::past`) : une conversation supprimée pour de bon
dont une branche qui reste lit le passé (directement, ou par une branche de branche) n'est pas déplacée : elle quitte la
liste comme les autres, mais son dossier garde son journal (`main/`, `main.idx`, `main.state`, son `base` si elle-même
est une branche, `lock`) et `past.json` à la place de sa méta (`{"parent":{"id":…,"at":…}}`, rien pour une conversation
sans parent : de 2 à 70 octets), écrit et rendu durable avant que le reste du dossier parte. Lit son parent toute
branche ou tout fork dont le dossier n'est pas un journal à lui : `base` présent, ou rien encore (son journal se fait à
sa première ouverture). Aucune liste ne la montre
(un dossier sans méta mais avec `past.json` n'est pas une méta perdue) ; le moteur l'ouvre en journal seul quand une
branche le lit. À chaque passe qui supprime, ceux qu'aucune branche ne lit plus partent comme les autres.

**Diagnostics de latence** (2026-11-17, demandés par l'utilisateur) : `a1pa-latency.log` et
`a1pa-latency.old.log` ajoutent au plus 16 Mio de texte de diagnostic (8 Mio chacun), sans
modifier les fichiers des conversations. Un lot est écrit et flushé toutes les 250 ms au plus
quand des lignes arrivent, ou dès 64 Kio, hors du fil qui journalise. Les seules données
conservées sont les étapes, durées, identifiants locaux et occupations de places des CLI,
sans contenu ni sortie brute. La mémoire du tampon est bornée ; les lignes
perdues si le disque prend du retard sont comptées. Le flush vise la lecture rapide du
fichier et ne fait pas de synchronisation physique supplémentaire.

**Banc d'applications** (2026-11-16) : aucune capture ni liste de fenêtres n'est écrite sur
disque. Le panneau et les outils gardent seulement leurs images courantes en mémoire, partagées
dans le processus, encodées en base64 pour une interface distante. Le défaut n'écrit rien dans
la config ; choisir le bureau habituel ajoute la ligne `agent_apps_on_desktop = true` (29 octets
avec son saut de ligne). Les journaux et magasins de fichiers ne changent pas.
Un seul bureau privé Windows est retenu pour l'application, indépendamment du nombre de
conversations. UOI_HEAPSIZE rapporte 20 480 Kio sur ce poste (taille du tas de bureau annoncée
par Windows, pas une mesure d'octets effectivement engagés). Les handles des processus d'une
énumération sont relâchés à sa fin ; aucune ressource de bureau n'est ajoutée par conversation.

**Limites des sous-agents** (2026-11-16, `MEMORY.md` §7.2) : un choix de conversation dans `meta.json`
(`subagents`, absent quand elle hérite), deux nombres positifs facultatifs et `a1pa_only` (absent quand faux).
Un choix complet (`total = 3`, `each = 1`, `a1pa_only = true`) ajoute 50 octets à la méta ; un arrêt durable par
son parent, `ended = true`, 13 octets, rien tant qu'il n'est pas arrêté. Ces champs suivent la fusion des métas
partagées ; les mots non envoyés restent dans le brouillon existant. La config garde le choix global sans rien
écrire au défaut. Un reçu transitoire `sending` rendu au brouillon pendant sa journalisation prend la forme
`[at, texte, fichiers, appel, true]`, au lieu des formes courtes inchangées au cas normal. Le marqueur garantit
qu'un redémarrage ou un nouvel envoi ne rejoue pas ces mots ; il disparaît avec le reçu. Le bit RAM qui dit
qu'une lane l'a déjà remis au tour n'est jamais écrit. Le surcoût du reçu marqué est de 5 octets avec un appel,
10 sans appel avec fichiers, 13 sans appel ni fichiers. La config préserve les options et formes d'une version
ultérieure. Aucun changement des journaux ou
des vues. `disk-report` au même corpus synthétique (CRC-32C `94138832`) : 34 621 882 octets avant et après,
soit 1 154,1 octets par message (messages 21 936 391, arbre 12 235 464, index 449 995, vues 32).

Implémentée dans `crates/memory/src/store`. Revue le 2026-11-08 après une revue adversariale ; aucune donnée
d'utilisateur n'existait encore, le format a donc changé sans migration.

**Format**

- Segments `NNNNNN.seg` (bruts) et `NNNNNN.zst` (scellés), 1 Mio bruts chacun. En-tête de 22 octets : magic et
  version (8 octets), puis un **enregistrement de base** (14 octets, avec son crc32c) qui donne la position logique
  où le segment commence. Un segment perdu ou abîmé ne décale donc jamais les autres.
- Enregistrement brut : `varint longueur | crc32c | charge`. Dans une frame scellée : `varint longueur | charge`,
  car la somme de contrôle de la frame zstd couvre tout (environ 2 % gagnés, mesuré). Une étendue abîmée est
  gardée telle quelle dans la frame (enregistrement « junk ») : sceller ne perd ni ne déplace jamais un octet.
- Un message stocke son identifiant `i` (varint) : un index se reconstruit à partir des identifiants, jamais en
  comptant les enregistrements.
- Scellement en zstd **niveau 9**, frames de 64 Kio avec somme de contrôle et taille, puis la table des frames et
  son crc en fin de fichier. Mesuré sur la vraie conversation de 232 Mo : niveau 9 = 22,2 % du JSONL en 2,2 s,
  niveau 19 = 21,4 % en 51 s.
- L'ouverture vérifie la longueur de `main.idx` et la position du dernier message indexé (§3.5).
  Si la dernière frame est abîmée, une position valide préserve les numéros des pages perdues.

**Réparation à l'ouverture** (rien de lisible n'est jamais supprimé ; `Store::open` ne refuse jamais, sauf le
verrou d'un propriétaire vivant)

- Seule une queue déchirée est coupée : des dégâts qui vont jusqu'à la fin du segment actif. Un enregistrement
  abîmé ailleurs est sauté et le parcours reprend au suivant (à la fin que dit sa longueur, sinon au premier
  enregistrement entier trouvé octet par octet). Sa lecture renvoie `InvalidData` ; le moteur le remplace par
  `(unreadable: damaged on disk)` à la lecture. Une branche garde cet emplacement et les identifiants suivants.
- Un en-tête abîmé est réécrit sur place. Si l'enregistrement de base est perdu, la base est déduite du segment
  précédent et les index sont reconstruits.
- Un `.zst` dont la table est abîmée est mis de côté en `.zst.damaged` ; ses frames encore lisibles (repérées par
  le magic zstd) sont rescellées dans un nouveau `.zst`, puis les index sont reconstruits. S'il reste le `.seg`
  d'origine, c'est lui qui sert. Une frame abîmée dans une table saine ne rend illisibles que ses messages.

**Lecture sans moteur** (`alpaa_memory::store::messages_back`, `logs` de la ligne de commande quand aucun moteur ne
tient le dossier) : le journal d'une conversation est lu depuis sa fin, segment par segment (le `.zst` s'il se lit,
sinon le `.seg`), sans verrou ni réparation, et rien n'est écrit, créé ni renommé : ce qu'une ouverture réparerait
(une queue déchirée, un enregistrement ou une frame abîmés, un `.zst` illisible) est sauté comme un parcours le saute,
et la prochaine ouverture par le moteur répare comme d'habitude. `ls` lit de même les `meta.json` tels quels.

**Écritures**

- Une écriture qui échoue est annulée : le fichier revient à sa fin d'avant, et l'erreur remonte (`Memory::push`
  renvoie `Result`). Si l'annulation échoue aussi, l'écriture suivante ouvre un nouveau segment au-delà.
- Group commit : un lot au plus toutes les 500 ms (`BATCH`), flushé par des descripteurs à part. Sous Windows,
  flusher par le descripteur qui écrit fait attendre chaque écriture (mesuré : p99 de 88 à 107 ms, contre 10 à
  15 µs avec un descripteur à part). Un crash de la machine perd au plus les écritures des 500 dernières
  millisecondes et du lot en cours ; `Memory::flushed()` attend qu'elles soient sur disque.
- Une ouverture qui rattrape le journal, une branche et un import sur disque sauvegardent la position
  indexée dans `main.state`. L'ajout d'un message ne demande aucune réécriture de ce fichier.
- Le lot des petits fichiers (`saver` du moteur : méta, réglages, usage, fichiers d'état) écrit chacun en entier,
  à côté puis renommé. Un fichier que deux processus peuvent écrire (méta, réglages, usage) est relu juste avant,
  sous un verrou que les processus se passent, et fusionné avec ce qu'un autre y a écrit ; quand le disque tient
  déjà ce que l'écriture donnerait, rien n'est écrit (ce qu'un autre processus y a mis est pris en RAM tout de
  même). Mesuré sur le rejeu du §12.2 de `MEMORY.md`, où le faux fournisseur dit un usage nul : 386 des 387
  écritures de `usage.json` ne partent plus. En usage réel, l'usage change à chaque appel : ce qui ne part plus, ce
  sont les métas et les réglages réécrits sans changement.
- Ce qu'un autre processus a écrit n'est jamais perdu, ni le fichier de l'utilisateur remplacé par des défauts. Le
  moteur connaît les réglages et l'usage par les octets mêmes qu'il a lus au démarrage, une méta par ce qu'il en a
  lu, et chaque fichier partagé par ce qu'il y a écrit depuis : une écriture fusionne avec tout ce qui a changé
  après. Une lecture qui échoue autrement que par l'absence du fichier est refaite (trois lectures au plus, 20 ms
  entre deux), au démarrage comme avant une écriture. Au démarrage, le moteur part alors des défauts sans rien
  connaître du fichier : pour les réglages et l'usage, une écriture fusionnée de sa RAM part tout de suite, attend
  que le fichier se lise, et ce qu'il tient revient en RAM ; une méta est listée neuve, jamais écrite tant qu'elle
  ne s'est pas lue (elle est relue à l'ouverture de sa conversation), puis fusionnée depuis cette méta neuve. Un fichier partagé qui ne se lit pas n'est jamais
  réécrit : l'écriture échoue, journalisée une fois, et repart deux secondes après, jusqu'à ce qu'il se lise. Un
  fichier qui se lit mais pas comme le sien (une erreur de syntaxe, une version plus récente) est copié de côté
  (`<nom>.bad`) avant d'être réécrit s'il avait été lu ; jamais lu, il n'est pas réécrit. Ce qui vient d'un autre
  processus est pris en RAM, puis réécrit de là, et chaque écriture est mise en file sous le verrou de sa RAM : une
  modification mise en file avant son arrivée ne l'écrit jamais par-dessus.

**Ouverture et descripteurs** : seul le segment actif est relu en entier ; des autres, on ne lit que l'en-tête
(et la table pour un scellé). Les lectures ouvrent les segments à la demande, `FDS` = 8 au plus par journal (LRU),
en plus du segment actif.

**Maintenance au repos** : le moteur scelle les segments pleins d'une conversation au repos depuis 30 s (aucun
tour en cours), après avoir fermé son segment actif s'il dépasse 256 Kio. Le scellement tourne hors
des threads du runtime.

**Branches**. Par référence au parent depuis le 2026-12-17 (§3.7) : une branche neuve coûte son fichier `base`
(8 octets), l'en-tête de son segment, son index et son état, quelle que soit la longueur de son passé ; avant, elle
copiait les pages de son parent par lots de 256 (une conversation de 213,9 Mo de texte en recopiait autant, compressé,
à chaque branche). La coupe revient au début du message si elle tombe au milieu. Le verrou de la branche reste pris
jusqu'à sa fermeture, celui du parent aussi tant qu'une branche le lit.

**Écarts encore assumés** par rapport au §3 :

- **Dates absolues** (varint, en ms) plutôt qu'en delta : une lecture aléatoire reste en O(1) sans relire
  l'enregistrement précédent ; zstd absorbe la redondance des préfixes.
- **Index des messages dense** (5 octets par message) plutôt que creux : 0,4 Mo pour 83 243 messages.

Mesures historiques du `disk-report` sur une vraie conversation (83 243 messages, 166 478 nœuds, 213,9 Mo de
texte ; la mesure d'avant portait sur 82 620 messages) :

| Mesure | v0 du 2026-11-07 (niveau 19) | v0 du 2026-11-08 (niveau 9) | Cible |
|---|---|---|---|
| Disque total | 51,0 Mo, **21,6 %** du JSONL (235,4 Mo) | 52,1 Mo, **21,9 %** du JSONL (237,3 Mo) | ≤ 30 % |
| Fichiers | | 152 (messages) + 69 (arbre) | |
| Ouverture | 8 ms | 6,3 ms | |
| Ouverture, 1 M de messages (244 segments bruts) | 35 à 45 ms | 6 à 7 ms | < 100 ms |
| Lecture d'un message, frame en cache (p99) | 3,5 µs | 6,5 µs | < 1 ms |
| Lecture aléatoire, une frame à décompresser (p99) | 139 µs | 118 µs | < 10 ms |
| Lecture d'un nœud, zoom (p99) | 122 µs | 88 µs | < 10 ms |
| Écriture, par message en lots de 64 (hors flush) | 61 µs | 30 µs | < 1 ms |
| Écriture d'un message seul (p99 / max) | 62 µs / 14 ms | 29 à 36 µs / 0,3 ms | < 1 ms |
| `Memory::push` d'un message (p50 / p99 / max) | 50 µs / 20 ms / 300 ms | 20 µs / 0,3 à 0,7 ms / 2 à 3 ms | < 1 ms |
| Scellement (tâche de fond) | 83 s pour 217 Mo | 3,4 s pour 219 Mo | |

Pistes de la phase stockage : dictionnaire entraîné, taille des frames, index creux pour les messages, segments
plus grands (moins de fichiers), fusion des petits segments, branches par référence, priorité d'IO basse pour la
maintenance, tables des frames hors de la RAM pour les très longues conversations (24 octets par frame de 64 Kio
aujourd'hui).

**Session native**. La clé historique `smart.session` dans la méta conserve la session du fournisseur
(`[connecteur, id, jusqu'où, dossier]`, environ 80 octets avec un UUID et un dossier court).
Les anciens choix de compactage sont ignorés. Une API relit les messages récents dans le journal. Un fork
(`MEMORY.md` §8) y porte la session de l'originale avec `"fork":true` (12 octets) jusqu'à son premier appel, qui la
copie et garde la sienne à la place.

**Fork** (`MEMORY.md` §8) : `forked` dans la méta du fork seulement, `{"id":…,"at":…}` (une cinquantaine d'octets),
l'originale et la coupe où son journal lit son passé ; rien dans l'originale.

**Objectif d'une conversation** (`MEMORY.md` §7.3) : `goal` dans la méta, absent tant qu'aucun objectif n'est posé :
`{id, by, text, state, round, at, checking?, why?, next?, limit?, from, limited?}`, environ 100 octets plus
l'objectif et la dernière raison du relecteur, réécrit à chaque changement d'état (pose, vérification, tour, pause).
Un objectif atteint reste quelques secondes, le temps que les interfaces le disent, puis part de la méta ; un objectif
effacé part tout de suite. Les rapports du relecteur (`[Goal] …`) sont des messages `work` du journal, comme les
autres : quelques centaines d'octets par tour d'objectif, sans format nouveau.

**Mode Plan** (`CONNECTORS.md` §6.2, « Exécuter le plan ») : `plan` dans la méta, absent hors de Plan et pour une
conversation mise en Plan par a1pa : `[mode d'avant, réponse]`, de 13 à 25 octets (`"plan":[null,null]`,
`"plan":["supervised",41]`), écrit quand l'utilisateur passe en Plan et quand un tour en Plan finit sur un plan,
retiré quand Plan s'en va. Une conversation en Plan par les réglages (son mode absent) l'a aussi, écrit `[null,
réponse]` à la fin d'un tour en Plan, retiré quand les réglages quittent Plan. Une branche et une conversation reprise
à neuf gardent le mode d'avant, jamais la réponse.

**Reprise à neuf** (`MEMORY.md` §8 ter) : `carries_on` dans la méta de la nouvelle conversation seulement, l'id de
celle qu'elle continue (32 octets, `"carries_on":"019a7c3e5f2b4d1e"`) ; rien dans l'ancienne, qui trouve la
suivante en lisant la liste. Les points clés sont la `note` qui ouvre son journal, un message comme un autre ; ceux
qui s'écrivent vivent en mémoire seulement, dans chaque interface, et ne sont jamais écrits.

**Réveils d'une conversation** (`MEMORY.md` §7.5) : `wakes` dans la méta, absent sans réveil :
`[{name, every, text, left?, until?, next, late?}]`, 65 octets plus le nom et la consigne pour un réveil sans fin
(`{"name":"ci","every":{"minutes":10},"text":"Look.","next":1789000000000}`), une vingtaine de plus avec un nombre
et une fin ; posé par `/wake`, le nom est le début de la consigne. Réécrit à chaque passage (`next` avance), par le
lot des petits fichiers, une écriture de la méta par passage. Un réveil qui attend la fin d'un tour ne l'écrit pas
(`waiting` reste en RAM). Le message qu'il ramène est un message `work` du journal, sans format nouveau.

**Questions de l'agent** (`MEMORY.md` §7.7) : `questions` dans la méta, absent sans question :
`[{n, cli?, from_cli?, questions: [{question: {head?, text, context?, choices?, multi?, blocks?, secret?, closed?},
answer?, was?}], next?}]`,
environ 120 octets plus les mots pour une question à deux choix (`{"n":1789000000,"questions":[{"question":{"text":"…",
"choices":[{"label":"…","recommended":true},{"label":"…"}]}}]}`), une quarantaine de plus par réponse
(`"answer":{"answer":{"picked":[0]},"told":true}`), et `"secret":true` ou `"closed":true` (14 et 14 octets) pour
une question de Codex qui le dit. Écrit par le lot des petits fichiers quand une question arrive ou reçoit sa réponse,
gardé une fois ses réponses dites (en lignes calmes) et retiré au prochain message que l'utilisateur écrit lui-même.
« Toujours » n'écrit rien dans les données d'a1pa : une ligne dans le fichier d'instructions du dossier de
l'utilisateur. Le choix de « Décisions auto » pour une conversation, `auto_answers` (`true` ou `false`, 19 ou 20 octets), n'est écrit que s'il a été fait. Les
réponses elles-mêmes sont un message `user` du journal, sans format nouveau ; celle d'une question secrète n'y est
jamais écrite (une phrase fixe à sa place).

**Salons** (`MEMORY.md` §7.8). Un salon est une conversation et son fil utilise le format habituel du journal.
Sa méta porte `room`, absent pour toute autre conversation :
`{projects?, with?, without?, off?, read?}`, environ 60 octets pour un salon de projet
(`{"projects":["C:\\work\\app"]}`), une trentaine par conversation mise dans le salon, retirée ou déconnectée, et
autant par membre qui a lu (`read`, le nombre de messages du salon à sa dernière lecture). Rien n'est écrit pour un
projet dont personne n'a jamais posté.

**Tâches planifiées** (`MEMORY.md` §7.6, `crates/engine/src/schedules`) : `schedules.json` dans le dossier de données,
absent sans tâche : `[{id, name, when, every, text?, folders?, pick?, mode?, left?, until?, next?, paused?, settle?,
by?, late?}]`, environ 95 octets plus le nom, les mots de « quand » et la consigne pour une tâche sans dossier ni
modèle à elle (`{"id":"…","name":"Tri des issues","when":"chaque jour à 9h","every":{"cron":"0 9 * * *"},"next":…}`),
70 de plus avec un modèle. Écrit par le lot des petits fichiers à chaque changement et à chaque passage (`next`
avance), retiré quand la dernière tâche part. Une entrée d'une autre forme (une version plus récente) est gardée
telle quelle et réécrite après les autres ; un fichier qui ne se lit pas est mis de côté (`schedules.unread.json`,
journalisé), jamais écrasé. Chaque conversation ouverte par un passage porte `run` dans sa méta, `[tâche, moment, ranger]`
(environ 45 octets) : son reçu (un passage ne s'ouvre jamais deux fois pour un même moment, même quand le moteur
s'arrête avant d'avoir écrit la tâche), son historique (les passages d'une tâche se lisent dans la liste des
conversations, rien n'est copié), et s'il reste à ranger à la fin de son premier tour. Rien d'autre : la consigne
est le premier message du passage, journalisé comme un autre.

**Chantiers** (`MEMORY.md` §7.9, `crates/engine/src/worklists`) : `worklists/<id>.wl` dans le dossier de données, un
fichier par liste, absent sans liste. Un en-tête de 8 octets (`a1pawl`, puis la version), puis chaque événement
encadré comme les enregistrements de la mémoire (`varint longueur | crc32c | charge`), ajouté quand il arrive, jamais
réécrit. La charge est `u8 tassement | corps` : le corps tel quel (0), ou compressé en zstd niveau 9 (1) quand il
gagne au moins un quart (un corps de moins de 96 octets reste tel quel : la frame de zstd coûterait plus qu'elle ne
gagne). Le corps est `varint moment | u8 étiquette | champs`, les nombres en varint, les textes en `varint longueur |
UTF-8`, un texte ou un nombre absent en 0 et un présent décalé d'un. Les événements : la liste faite, renommée, ses
règles, combien à la fois, ses préréglages, sa coordinatrice, lancée ou en pause, sa passation, mise à la corbeille ;
un point ajouté, ses textes, ce qu'il attend, déplacé, pris, rendu, son état, une note, une question et sa réponse, sa
relecture (aucune, en cours avec son relecteur, en réponse, arrêtée : 0 à 3), retiré. Une relecture arrêtée coûte un
événement de quelques octets, à la place de l'ancienne remise à zéro : aucun octet de plus. La liste est ses événements rejoués dans l'ordre, au démarrage (quelques Ko par liste). Mesuré par
un test (`a_busy_list_stays_small`) : 29 995 octets pour 40 points de trois phrases chacun, avec chacun sa prise, trois
notes, une question et sa réponse, fait puis vérifié, soit 749 octets par point. Un événement abîmé ne coûte que lui
(le suivant entier est retrouvé octet par octet), une queue déchirée est coupée avant l'ajout suivant, un événement
d'une version plus récente (étiquette inconnue) est sauté et gardé, un fichier d'une version plus récente (le même
nom d'en-tête, une version au-dessus) est laissé tel quel sans être lu, et un fichier qui n'est pas des nôtres dès son
en-tête est mis de côté, jamais écrit par-dessus. Un événement qui ne change rien n'est pas écrit. Une écriture qui échoue est annulée et gardée en mémoire, écrite au
changement suivant ; la durabilité passe par le group commit de la mémoire. Une liste à la corbeille reste sur le
disque, comme les conversations. Rien dans les journaux des conversations : les rapports des points sont les messages
`work` du §7.2, et une question d'un point est une carte du §7.7 dans la coordinatrice (`questions`, avec `from`,
`[conversation, liste, point]`, environ 30 octets de plus).

**Question à côté** (`MEMORY.md` §8 bis) : `side.json` dans le dossier de la conversation, absent tant qu'aucune
question n'a été posée et dès qu'on l'efface : `[{"q": question, "a": réponse, "at": ms}]`, environ 30 octets plus
le texte de chaque échange. Rien dans le journal. Il est gardé en RAM une fois lu, et écrit par le lot des petits
fichiers à chaque question, réponse, retour ou effacement. Un échange sans réponse lu au chargement (l'app fermée
pendant qu'il s'écrivait) est laissé de côté : aucun appel n'y répond plus. Ce qu'un effacement retire reste en
RAM, pour « Annuler », jamais sur disque. Il peut se perdre sans dommage : seules les questions à côté
disparaissent, la conversation n'en dépend pas.

**Commentaires de revue** (`crates/engine/src/feedback`) : `feedback.json` dans le dossier de la conversation dont le
panneau Git montre le fichier commenté, absent tant qu'aucun commentaire n'attend : `[[n, dépôt, chemin, partie, côté,
de, à, mots, passage]]`, environ 45 octets plus le chemin du dépôt, celui du fichier, les mots et le passage du diff
(quelques centaines d'octets pour une ligne et ses trois voisines de chaque côté ; 100 lignes commentées et 500
caractères par ligne au plus). Écrit par le lot des petits fichiers à chaque frappe dans un commentaire et à chaque
commentaire retiré, et retiré dans le même pas que l'envoi des commentaires à l'agent. Un fichier illisible est mis de
côté (`feedback.bad.json`), jamais écrit par-dessus. Le message envoyé est un message de l'utilisateur comme un autre
(un fichier texte du magasin, journalisé tel quel).

**Copies de travail** (`crates/engine/src/copies`, point 9 de la liste tirée de Paseo) : une conversation qui
travaille dans une copie garde dans sa méta `copy` (`{repo, path, branch, base, at, named, given, pr, held, unprepared,
cut}`, environ 130 octets plus les chemins, l'empreinte du commit `at` en tête, et les chemins de Windows avec leurs
barres doublées par le JSON ; `given`, `pr` et `held` absents quand ils sont faux ou vides, soit une quinzaine d'octets de
plus pour la copie d'une PR venue d'un fork ; `unprepared` (18 octets) le temps que sa préparation tourne ou qu'un
nettoyage l'a défaite, pour qu'une préparation coupée par la fermeture d'a1pa reparte au démarrage, et `cut` (11 octets)
le temps qu'un retrait coupé en route (un fichier tenu ouvert, après avoir commencé à effacer) attende d'être fini au
démarrage ou défait par Annuler, absents le reste du temps ; absent
sans copie, rien d'écrit au repos), et la copie elle-même est un
`git worktree` dans `<data>/copies/<dépôt>-<empreinte>/<nom>` : les fichiers du dépôt de l'utilisateur, à lui, jamais
un format d'a1pa. Elle part quand la dernière conversation qui y travaille va à la corbeille (sa branche reste), et
revient avec Annuler ; le réglage `tidy_copies` (absent : coupé) la range aussi une fois son travail fusionné. Au
démarrage, une copie dont le dossier manque est refaite, et un dossier de `copies/` qu'aucune méta ne nomme part si sa
branche garde tout ce qu'il tient (sinon il reste, signalé dans la palette). Le `disk-report` ne change pas : la méta
d'une conversation sans copie a les mêmes octets.

**Entrées mises de côté** (`crates/git/src/aside.rs`, `GIT.md` §7) : ce que le panneau Git met à la corbeille attend
une minute dans `a1pa-trash` du dossier git commun du dépôt (au dépôt de l'utilisateur, hors du dossier de données),
ou, pour une copie de travail, dans `<data>/a1pa-trash/<groupe>/<copie>` (le volume des copies), un dossier
`<horodatage>/` par entrée, puis part à la corbeille du système. À côté de chaque dossier, des marques de quelques
octets : `.from` (le chemin d'origine, entier), `.sent` (partie de là où elle attendait, gardée 30 jours),
`.kept` (refusée par la corbeille, avec son poids en décimal, pesé une fois), `.played` (une démo). Un dossier vide
part dix minutes après son horodatage, avec ses marques, sauf pour une entrée envoyée : toutes ses marques restent 30 jours après l'envoi (la date de
`.sent`). Le `disk-report` ne change pas : rien de ce
qu'il mesure n'est touché.

**Synchronisation sans geste** (`crates/engine/src/git_sync`, `GIT.md` §8) : pendant qu'une synchronisation tourne,
`<data>/syncing/<empreinte du dépôt>` (16 chiffres hexadécimaux) tient la référence sous laquelle HEAD sera gardé,
écrite avant d'être posée (quelques dizaines d'octets ; suivie de `\tparked`, 7 octets, une fois l'intégration
laissée à l'utilisateur), puis, quand l'intégration s'arrête à moitié, son
relevé (`alpaa_git::Record`, des champs finis par un octet nul : la marque de l'opération, HEAD, l'entrée d'index de
chaque chemin qui diffère de HEAD, l'empreinte de chaque fichier en conflit et de chaque fichier qu'a1pa y écrit ;
environ 400 octets pour un conflit sur un fichier et deux fichiers apportés, de 50 à 150 de plus par chemin), écrit
d'un coup (`write_atomic`) ; il part à la fin, et celui qu'une fermeture d'a1pa a laissé fait reprendre la
synchronisation au regard suivant. Une demande d'intégration de copie ajoute dans la première ligne
`\tcopy=` puis un objet JSON compact : sa méta de copie, son HEAD demandé et, s'il est connu, l'id de la
conversation qui l'a demandée. La référence prévue et la demande sont publiées ensemble avant toute fusion ;
une panne de cette écriture empêche la mutation. La demande reste jusqu'à la fin de cette première fusion,
et pendant un retard de son résolveur, afin de reprendre la même révision après une coupure ; elle ne garde
aucune nouvelle image ni copie de fichier. Exemple ASCII mesuré : pour `refs/a1pa/before-1910000000000`,
les chemins `D:\main` et `D:\copy`, la branche `a1pa/task`, la base `main`, `at` vide, `pr` nul,
un HEAD de 40 caractères et l'id `chat`, la première ligne passe de 30 à 197 octets, soit 167 de plus.
Avec `\tparked`, les deux tailles passent à 37 et 204 octets ; le relevé binaire et sa séparation ne
changent pas. Le coût réel suit la longueur des chemins et de la méta, en UTF-8. La lecture qui conserve
cette demande ne décode que la première ligne, sans réallouer le relevé de conflits. Tout part avec la
note, rien au repos. La commande de fusion épinglée porte aussi son propre `GIT_REFLOG_ACTION` :
`a1pa-copy <référence gardée> <HEAD demandé>`. Avec la référence de 30 octets ci-dessus et un HEAD
SHA-1 de 40 caractères, ce marqueur fait 81 octets contre 46 pour `merge <HEAD>` : 35 octets de plus
par entrée de reflog, généralement 70 au total (HEAD et branche). Git garde ces entrées selon ses règles
habituelles d'expiration. Ce coût prouve la fusion achevée après une coupure, sans nouveau fichier ;
une dernière entrée changée ou absente ne permet pas de reconstruire son Annuler initial.
Le `disk-report` mémoire reste à 34 621 882 octets : cette note transitoire Git en
est distincte et son coût est compté ici. Une intégration laissée en cours pour ne rien perdre garde le sien jusqu'au regard
qui la voit finie ou abandonnée, même après un redémarrage, et celui d'un abandon dont ce qu'il gardait n'a pas pu
être réécrit, jusqu'à ce qu'il le soit. Rien au repos. Dans le dossier git du dépôt, le temps d'un appel : le journal
trace2 de git (`a1pa-trace2-<processus>-<n>-<moment>`, retiré après sa lecture ; un laissé par une coupure part une
heure plus tard), l'entrée, la sortie et les mots d'un git qui doit finir quoi qu'il arrive à a1pa (une intégration,
sa suite, un abandon : `a1pa-run-<processus>-<n>-<moment>.in`, `.out`, `.err`, retirés à sa fin ; laissés par une
coupure, partis une heure plus tard), ce qu'un abandon garde (`a1pa-sync-held` : chaque fichier gardé, déplacé là tel
quel, sa place vide le temps de l'abandon, et copié seulement quand il ne se déplace pas, le dossier git sur un autre
disque ou un programme qui le tient : aucun octet de plus sur le disque, là où une copie doublait le fichier ; et sa
liste, `manifest`, forme 3 : par chemin son genre, le chemin, l'entrée d'index à remettre et l'empreinte de ce qu'a1pa
y a laissé à chaque étape, sa place vide d'abord pour un fichier déplacé (2 octets), environ 80 octets par chemin plus
le chemin, écrite d'un coup avant que l'arbre soit touché, réécrite seulement si un fichier a dû être copié ; une liste
d'avant le déplacement se lit de même ; retiré une fois tout réécrit, laissé par un échec ou une fermeture jusqu'au
prochain regard). Une copie de repli attend sous `<n>.new` jusqu'à sa publication sous `<n>` : la reprise ignore
un fichier provisoire coupé. Les formes 2 se lisent encore avec leur ancien contrat de remise de l'index.
Avant de rendre un fichier, `<n>.back`, vide, distingue le fichier déjà rendu dont
l'index attend encore d'un fichier jamais gardé ; ces reçus partent avec la garde, rien au repos. Un retour sur
un autre volume copie d'abord dans le dossier de destination puis publie d'un seul déplacement ; `<n>.copy`
nomme ce provisoire pour le retirer à la reprise (le nom ASCII, environ 32 octets). Le pic ajoute la taille du
fichier le temps de la copie, pour ne jamais laisser un fichier utilisateur tronqué. `<n>.beside` garde le chemin
relatif de la version rendue à côté avant de la publier : une reprise ne la copie pas une deuxième fois.
Les noms des reçus se publient d'un coup, comme le manifeste. Une coupure entre la création
du provisoire et l'écriture du reçu peut laisser un fichier vide, jamais des données utilisateur partielles.
S'y ajoutent la marque d'un rebase de la synchronisation (`rebase-merge/a1pa-sync`, une trentaine d'octets, que
git retire avec le rebase) et celle d'un abandon de rebase commencé (`rebase-merge/a1pa-giving-up`, vide, partie avec
le rebase). La référence gardée vit dans le dépôt de
l'utilisateur (`refs/a1pa/before-<moment>`, les 20 dernières), hors du dossier de données ; le réglage coupé s'écrit
`"sync_off":true` dans `projects.json` (17 octets pour ce projet, rien au défaut). Une version gardée qu'un abandon
n'a pas pu remettre parce que quelqu'un a écrit à sa place depuis va à côté du fichier, dans la copie de travail de
l'utilisateur (`<nom>.kept.<ext>`, la taille du fichier), et la ligne le dit. Le `disk-report` ne change pas.

**Python privé** (`crates/engine/src/python/install.rs`) : rien si Python 3.10 ou plus est trouvé sur la machine.
Sinon, CPython portable 3.13.18+20261110, sans uv ni nouvelle dépendance Rust, dans le dossier de données local
de la machine (`own_git::place(data)/python/3.13.18+20261110`, le dossier de données fourni pour une démo).
L'archive officielle garde ses licences. Mesure Windows x64 : 22 367 730 octets téléchargés, 63 762 380 octets et
3 386 fichiers extraits ; après le premier chargement de la bibliothèque standard, 64 380 171 octets et
3 420 fichiers (les bytecodes créés par Python). Le pic des fichiers pendant l'installation est 86 747 901 octets,
archive comprise, puis l'archive part. Les tailles et SHA-256 des six paquets x64/arm64 Windows, macOS et Linux
glibc sont épinglés dans `python/install/packages.rs`.
Le banc local de l'extracteur de production donne 64 381 446 octets après le probe, en 2,401 s pour
extraction et probe ; la taille du bytecode dépend notamment du chemin où Python a été installé.
Une tentative a son propre `python/get-<processus>-<numéro>`, avec un fichier `owner` vide verrouillé : une
extraction qui finit après un Stop garde ce verrou et nettoie son dossier ; la tentative suivante retire les
stages abandonnés sans toucher à ceux encore verrouillés. Le chemin privé validé est gardé en RAM pour que
les autres conversations ne remplacent jamais l'interpréteur d'un noyau vivant. Aucun état du noyau n'est
sérialisé par cet installateur. Le `disk-report` de la mémoire ne change pas.

**Navigateur privé de secours** (`browser/download.rs`) : seulement si la machine n'a aucun Chromium.
Chrome headless shell 157.0.8103.78 est téléchargé chez Google, sans installateur système, dans
`browser/runtime/157.0.8103.78`. Les six archives ont leur taille et SHA-256 épinglés, leurs licences
restent sur disque. Mesure Windows x64 de l'extracteur de production : 126 047 001 octets téléchargés,
295 720 942 octets extraits ; pic logique 421 767 943 octets avec l'archive, retirée après publication.
Extraction et lecture de version : 2,697 s ; avec ouverture, lecture et capture d'une page CDP puis arrêt
du processus : 3,834 s. Les tentatives ont la même garde `owner` que Python : une extraction annulée
nettoie après sa fin, les stages abandonnés partent au prochain usage. Aucun cache d'images ou état de
conversation n'est écrit par l'installateur. Le `disk-report` de la mémoire ne change pas.

**Import de cookies du navigateur** (`browser/profiles`) : aucune liste de profils, base copiée,
clé ou base déchiffrée n'est conservée par l'import. Une transaction SQLite en lecture seule
voit aussi le WAL du profil source, puis les valeurs déchiffrées vivent seulement en RAM jusqu'à
leur passage à CDP. Chromium les écrit dans son magasin normal de `browser/profile`, sans magasin
parallèle. Les bilans sont des compteurs en RAM, sans noms de sites ou valeurs dans le protocole
des interfaces. Les tests synthétiques vérifient le fichier source à l'octet près et l'absence de
fichier de copie. Les journaux et leurs index ne changent pas.

**Médias du navigateur partagé** : les JPEG d'affichage restent en RAM, un seul par onglet, sans
cache historique. Les annotations et MP4 utilisent `files/` et `Meta::files`, avec le même adressage
par contenu que les autres pièces jointes. Le MP4 est lu en blocs de 64 Kio dans un fichier provisoire,
synchronisé puis adopté par renommage : aucune seconde copie complète. Mesure locale réelle sous
Windows, sans compte : capture visible de 750 x 485 pixels depuis le téléphone, PNG de 8 218 octets,
remarque et source de 122 octets, MP4 de 6 699 octets, soit 15 039 octets de fichiers ; le parcours natif
avec panneau affiché produit un MP4 de 7 514 octets. Une annotation identique ne crée pas d'autres
fichiers (test de déduplication). Ces médias sont volontaires et suivent la durée de vie habituelle
des pièces jointes ; ils ne modifient pas le format ni le `disk-report` du corpus mémoire.

**Volets côte à côte** (`crates/engine/src/panes`, `INTERFACE.md` §4) : `panes.json` dans le dossier de données,
absent tant qu'un seul volet est ouvert : `[["id","id"],actif,x,y,haut]`, les conversations dans l'ordre de
lecture, le volet actif, les deux séparations en millièmes et, pour trois volets, si le volet seul est en haut.
Mesuré : 57 octets pour deux volets, 95 pour quatre. Écrit par le lot des petits fichiers quand un volet
s'ouvre, se ferme ou devient actif, et à la fin du glisser d'une séparation (jamais à chaque mouvement), seulement
si la disposition a changé ; retiré quand il ne reste qu'un volet. Relu au démarrage, sans les conversations
parties. Il peut se perdre sans dommage : la fenêtre rouvre un seul volet.

**Endroit de lecture** (`crates/engine/src/reading.rs`) : `reading.json` dans le dossier de données, la position
de lecture de chaque conversation qui n'est pas lue à sa fin, pour qu'elle survive à un redémarrage ; une
conversation lue en bas n'y a pas d'entrée, et le fichier est absent quand tout est lu en bas. Écrit hors du fil de
l'appelant.

**Import en cours** (`crates/engine/src/import/job.rs`) : `import.json` dans le dossier de données tient ce qu'un
import doit faire tant qu'il n'est pas fini (l'import de masse ou une sélection), pour qu'un import coupé (un
plantage, une fermeture) reprenne au démarrage suivant ; absent au repos.

**Icône d'un projet** (`crates/engine/src/project_icon.rs`, la liste) : celle que le dossier du projet tient
(favicon, icône, logo) n'est jamais écrite, seulement lue et gardée en mémoire le temps du lancement (32 Ko au plus).
Celle que l'utilisateur choisit dans le menu du projet entre dans le magasin des fichiers joints (`files/`, adressée
par son contenu : la même image choisie deux fois n'y est qu'une fois) réduite au moment du choix : une image en
pixels (d'un ICO, sa plus grande trame PNG) à 64 px sur son plus grand côté, sa forme gardée (un JPEG reste un JPEG,
le reste devient un PNG ; une image déjà aussi petite et de 32 Ko au plus gardée telle quelle), quelques Ko au lieu
de ce que pesait le fichier (16 Mo lus au plus) ; un SVG tel quel, 512 Ko au plus. `projects.json` la nomme par son id :
`"icon":"<32 chiffres hexadécimaux>"`, 43 octets de plus pour ce projet, rien pour les autres. Retirée, le champ part
(Annuler le remet) ; l'image reste dans le magasin, comme un fichier joint.

**Fil d'un sous-agent d'un CLI** (`alpaa_memory::store::agents`, `crates/engine/src/cli_agents.rs`,
`CONNECTORS.md` §6.21) : jamais dans le journal de la conversation, jamais lu par un modèle. Tant qu'il tourne, son
fil est en mémoire seulement ; une fois fini, il est écrit en entier dans `agents/<appel>.zst` du dossier de la
conversation (écrit à côté puis renommé ; l'appel n'a que des lettres, des chiffres, `_` et `-`), et réécrit en
entier seulement si l'agent lui redonne du travail (`SendMessage`), une écriture à la fois : une seule
frame zstd de niveau 19 avec sa somme de contrôle (écrite une fois par fin : le niveau lent que le
scellement en tâche de fond ne peut pas se permettre) qui tient `A1AG`, la version (3), quand il a commencé et fini (varints, ms), comment il a fini
(un octet), ce qu'on lui a demandé en quelques mots, sa sorte et le nom de son CLI (longueur et UTF-8 ; la version 1,
sans le nom, se lit encore : son sous-agent est de Claude Code), puis chaque entrée comme un
enregistrement de message (`MsgRecord` : son indice, sa sorte, sa date, son texte), une longueur devant chacune ; ses
pensées n'y sont jamais. Un fil de plus de 256 Mio garde ses premières entrées (la lecture refuse ce qui prétend plus).
La version 3 ajoute avant les entrées un nombre de modèles en varint, puis pour chacun son nom
(longueur et UTF-8) et neuf varints : nombre de requêtes, premiers et derniers contextes, pic,
sorties incomplètes, entrées neuves, cache lu, cache écrit, sorties observées. Les versions 1 et 2 donnent
une liste vide, sans zéro présenté comme une mesure. Aucun fichier nouveau, aucune pensée ni copie de
texte supplémentaire. Une correction tardive réécrit la même frame, par l'écrivain qui sert déjà la fin
et la reprise. Mesure `disk-report` du 2026-11-16 (CRC-32C `94138832`) : messages, arbre, index et vues
inchangés, 34 621 882 octets (1 154,1 par message). Les 200 fils sans compteur passent de 3 006 847 à
3 007 103 octets, 256 de plus (1,28 par fil comprimé). Un modèle et ses compteurs ajoutent 8 910 octets
aux 200 fils, 44,5 par fil (3 016 013 en tout), pour retrouver le diagnostic après réouverture.
Rien sans sous-agent. Pas de nouvelle dépendance.
La liste des sous-agents d'une conversation ne décode que le début de chaque frame, jusqu'à la fin de la tête
(16 Kio au plus, sinon le fichier entier), sans vérifier la somme de contrôle, que la lecture du fil vérifie.
Rien pour une conversation sans sous-agent. Mesuré par le `disk-report` (200 fils de 20
entrées tirés du corpus figé) : 751,7 octets par entrée, somme de contrôle comprise (751,5 avant le nom du CLI : 845
octets de plus pour les 200 fils, 4 par fil une fois compressé), 40,6 % des mêmes entrées en
JSONL (773,0 au niveau 9 des segments, mesuré une fois en changeant le niveau) ; le reste du rapport est inchangé (1 154,1 octets par message). Un fil d'une session réelle de
Claude Code (une tâche, un `Glob`, sa sortie de 27 lignes, la réponse) : 597 octets pour 1 096 en clair.

**En production ou en développement** (`crates/engine/src/cutover.rs`, point 54 de la liste de reprises) : un projet
marqué « En développement » porte `"dev":true` dans `projects.json` (11 octets de plus pour ce projet, rien pour un
projet en production, le défaut) ; une conversation marquée « Feature pas encore en production » porte
`"unreleased":true` dans sa méta (18 octets, rien sinon), repris par ses branches et par « Repartir à neuf ».

**Textes effacés du champ** (`crates/engine/src/history`, l'historique de Ctrl+R) : `cleared.json` dans le dossier de
données, absent tant que l'utilisateur n'a vidé aucun champ d'un texte de 20 caractères ou plus : `[[ms, "texte"], …]`,
le plus récent en dernier, chaque texte une fois, 50 au plus et 1 Mio en tout, un seul texte plus gros gardé seul (les
plus anciens partent : contrairement à un brouillon mis de côté, un texte effacé l'a été exprès). Écrit par le lot des
petits fichiers à chaque texte gardé ; un fichier qui ne se lit pas comme du JSON est mis de côté sous un nom à lui, et un
fichier qu'un autre programme tient au démarrage n'est pas réécrit de tout le lancement. Les messages envoyés, eux, ne coûtent rien de plus : l'index de
recherche les trouve déjà, et le journal donne leurs mots.

**Les modèles des clés API** (`crates/engine/src/key_models`, `docs/CONNECTORS.md` §1.1) : `models.json` dans le
dossier de données, absent tant qu'aucune clé n'a été lue : `{"connecteur": [{"id", "name", "created", "context",
"max_output", "vision", "reasoning", "pdf", "efforts", "retiring"}]}`, la dernière liste que le fournisseur de chaque
clé a donnée, chaque modèle avec ce qu'elle en dit et rien de ce qu'elle ne dit pas. Estimé : environ 200 octets par
modèle d'Anthropic (une quinzaine, 3 Ko), environ 45 par modèle d'OpenAI, qui ne dit qu'un id et une date (quelques
dizaines, 3 Ko). Gardée entière, pas seulement ce que le sélecteur montre : un modèle ajouté à la main ou gardé par
une conversation tient ses capacités de cette liste. Écrit par le lot des petits fichiers après une lecture qui
change la liste, jamais sinon ; l'entrée d'une clé retirée ou changée part, et le fichier avec la dernière. Relu au
démarrage, avant qu'un tour reprenne, sans les connecteurs partis. Il peut se perdre sans dommage : la liste est
relue dans les minutes qui suivent, et la liste écrite dans a1pa tient en attendant.

**Les modèles des comptes** (`crates/engine/src/plans.rs`, `docs/CONNECTORS.md` §1.2) : `account-models.json` dans
le dossier de données, absent tant qu'aucun compte n'a donné sa liste : `{"connecteur": [{"id", "model", "name",
"about", "efforts", "default_effort", "speeds"}]}`, la dernière liste que le CLI de chaque compte a donnée, chaque
champ vide omis. Estimé : environ 200 octets par modèle, une dizaine par compte (2 Ko par compte). Écrit par le lot
des petits fichiers après une lecture qui change la liste, jamais sinon ; l'entrée d'un compte retiré part, comme
celle d'un compte où quelqu'un d'autre s'est connecté sans donner de liste, et le fichier avec la dernière. Relu
au démarrage, avant la fenêtre, sans les connecteurs partis : le sélecteur montre ces modèles en attendant la
lecture du lancement, qui se fait quand même. Il peut se perdre sans dommage : la liste écrite dans a1pa tient
jusqu'à la première lecture.

**Les dossiers des logins à part** (`crates/engine/src/connect/apart/folders.rs`, `docs/CONNECTORS.md` §1.2) :
`accounts/<id>.<n>`, ce que le CLI y écrit en se connectant (quelques Ko : sa connexion, ses premiers caches),
plus une marque vide (`.a1pa-login`, 0 octet de contenu) tant qu'aucun compte ne l'a pris. Un dossier qu'aucun
compte ne prend part tout de suite (login abandonné ou en échec), sinon au démarrage suivant ; un dossier pris
est celui du compte et vit comme `accounts/<id>`.

**Git Bash d'a1pa** (`docs/CONNECTORS.md` §6.10), sous Windows seulement, et seulement si l'utilisateur n'a pas son
propre Git for Windows : `git` dans le dossier de données de la machine (`LocalAppData`, jamais itinérant ni redirigé ; le dossier de données lui-même pour un `A1PA_DATA` jetable), le paquet portable officiel tel qu'il s'extrait (environ 407 Mo, 60 Mo
téléchargés), plus `.a1pa-version` (16 octets, la version épinglée, pour suivre l'épinglage). Rien n'en est retiré :
une copie élaguée à la main pourrait casser un outil dont un agent a besoin. Elle part au démarrage dès que
l'utilisateur a son propre Git for Windows. En chemin, au même endroit : `git-get` (le paquet vérifié, gardé d'un
essai à l'autre, puis la copie extraite qui attend sa place) et `git-trash` (ce qui attend d'être effacé, hors du chemin du démarrage) ; un essai coupé
y est effacé au démarrage suivant.

**Modèles de dictée** (`alpaa_engine::dictation::store`) : `speech/<fichier>.gguf` dans le dossier de
données de la machine (le même que le Git Bash d'a1pa, jamais itinérant), un fichier par modèle téléchargé sur le
geste de l'utilisateur, tel que le catalogue l'épingle (de 35 Mo à 26 Go ; deux modèles n'ont jamais le même nom de fichier), vérifié par sa taille et son SHA-256
pendant qu'il arrive. Un téléchargement en cours écrit `<fichier>.gguf.<processus>.part` (deux interfaces qui téléchargent le même modèle n'écrivent jamais le même fichier), renommé seulement une fois entier et
vérifié, effacé s'il s'arrête, et ce qu'un arrêt brutal en laisse est effacé à l'ouverture suivante (s'il n'a pas
bougé depuis 10 minutes : une autre interface peut télécharger au même moment). À côté, une fois un modèle
téléchargé, `silero-vad-v6.2-F32.gguf` (1,2 Mo, épinglé de même), le modèle qui retire les silences avant la
transcription, gardé même quand les modèles de dictée partent (il ne sert qu'avec eux, et coûte moins qu'un nouveau
téléchargement). Rien d'autre : le son n'est jamais écrit, et un modèle retiré dans les réglages part du disque. Absent tant qu'aucun modèle n'a été
téléchargé ; le `disk-report` ne le compte pas, ce ne sont pas des données de conversation.

**Journaux de l'app** (`AGENTS.md` §5, `crates/engine/src/logs.rs`) : `a1pa.log` dans le dossier de données, créé
seulement au premier avertissement, à la première erreur ou au premier plantage (rien n'est écrit tant que tout va
bien) ; une ligne datée par événement, une ligne répétée aussitôt comptée et non recopiée. Avant de dépasser 1 Mo, il
devient `a1pa.old.log` (l'ancien est remplacé) : 2 Mo sur disque au plus. Un plantage y est écrit tout de suite, par
le fil qui plante, en une ligne (fil, fichier et ligne, et son message quand c'est un texte fixe). La fenêtre et le terminal d'un même dossier y écrivent tous deux,
le fichier ouvert à chaque lot. Debug et info ne vont que dans un anneau de 64 Kio en mémoire, repris par le
diagnostic ; `trace` n'est gardé nulle part. Les deux fichiers peuvent se perdre sans dommage.

**Relevé de la consommation** (`crates/engine/src/tally`, la page Analytics) : ce que chaque appel a
consommé, jour par jour, agrégé par conversation, connecteur, modèle, vitesse et objet (tour ou autre),
le temps des agents ce jour-là, par part (`crates/engine/src/timing` : build et
tests, écriture du code, lecture et recherche, autres commandes, réflexion et réponse), en tout et pour
chaque conversation, et les revues qu'a1pa a lancées (`tally::Reviews`). Jamais de texte d'une conversation, seulement des nombres et des noms.

- `tally/day.bin` : le jour en cours, réécrit en entier (écriture atomique) quelques secondes après les appels
  (`GATHER`, 2 s : les requêtes d'un tour font une écriture). Quelques centaines d'octets.
- L'objet vaut 0 pour un tour et 2 pour les autres appels. À la lecture, les anciennes lignes d'objet 1
  s'ajoutent à celles d'objet 2 avec les mêmes clés. Les totaux historiques restent ainsi complets.
- `tally/<année>.bin` : les jours passés, un bloc par jour, ajouté une fois quand le jour suivant commence (au premier
  appel du nouveau jour, ou au démarrage), puis jamais réécrit. Flushé sur le disque à l'ajout (une fois par jour).
- Un bloc : `varint longueur | crc32c | varint jour | zstd(niveau 9)(noms, lignes)`, le cadrage des journaux de la
  mémoire. Les noms (conversations, connecteurs, modèles, vitesses) y sont listés une fois, et chaque ligne les
  désigne par leur numéro : `conversation | connecteur | modèle | vitesse | objet | entrée | lu du cache | écrit dans
  le cache | sortie | micro-USD`, tous en varint ; un jour où un agent a travaillé finit par son temps,
  `5 | secondes de chaque part`, en varint aussi (rien pour un jour sans), qu'une version qui ne le connaît
  pas laisse sans le lire (une version qui connaît moins de parts lit les siennes et laisse les autres), puis
  la part de chaque conversation, `nombre | 5 | (nom de la conversation | secondes de chaque part)` par
  conversation, dans l'ordre des numéros de leurs noms, sans celle dont toutes les secondes sont nulles ; une
  version qui ne la connaît pas s'arrête avant (choix de l'utilisateur, 2026-11-10 : compté par le moteur
  comme le temps du jour, la barre d'une conversation laisse de côté les attentes d'une limite ou d'un accord,
  ce que le journal ne voit pas ; elle remplace la relecture du journal ; un jour écrit avant elle n'a pas cette part,
  et le classement par build et tests ne montre rien pour lui). Puis, un jour où a1pa a relu le travail d'un agent,
  ses revues : `3 | lancées | points trouvés | traités` (les points d'une revue dont le tour qui répond a modifié des
  fichiers, chaque rapport compté une fois), un temps ou une liste qu'il n'a pas écrits `0` avant elles ; chaque compte
  est daté du jour où il arrive (une revue lancée avant minuit et rendue après compte sur les deux jours) ; une version
  qui connaît moins de comptes lit les siens et laisse les autres (décision de l'utilisateur, 2026-11-11 : environ 4
  octets par jour mesurés,
  `a_busy_year_stays_small` passe de 266 113 à 267 220 octets pour l'année, de 913 à 916 pour le jour en cours ; rien
  pour un jour sans revue). Ce qu'une version plus récente ajouterait viendrait après, `0` pour un temps ou une liste
  qu'un jour n'a pas. En-tête de fichier : `a1patly` et la version (8 octets).
- Réparation : un bloc abîmé ne coûte que son jour (le suivant est retrouvé octet par octet, comme dans les
  journaux) ; une queue déchirée est coupée avant l'ajout suivant ; un jour déjà présent dans l'année (un crash entre
  l'ajout et la réécriture de `day.bin`) n'est jamais compté deux fois ; un jour que le fichier de l'année refuse
  attend dans `day.bin`, avec le jour en cours, et le démarrage suivant le scelle ; un fichier d'année illisible
  dès son en-tête est mis de côté (`.bad`), jamais écrasé (rien n'est écrit tant qu'il n'a pu l'être). Un jour que
  zstd ne compresse pas reste en mémoire, réessayé. Quand le dossier part (fin, autre processus), le relevé est
  écrit une dernière fois puis fermé.
- RAM : le jour en cours, et les jours passés du mois (pour la dépense du mois d'une clé). Une lecture des Analytics
  relit les fichiers des années affichées (au plus deux, quelques centaines de Ko) sur le pool bloquant du moteur.
- Rien n'est estimé : un appel qui ne dit pas son usage n'ajoute rien. Rien ne quitte la machine. Le fichier peut
  se perdre sans dommage pour les conversations : seules les Analytics l'oublient.
- Ce qu'une conversation a consommé, tel que le relevé l'a compté depuis sa création (ses tokens, la part lue depuis le cache, son coût là où un
  appel avait un prix) est lu dans ce relevé, des fichiers des années depuis sa
  création, à la demande et hors du fil de l'interface (`Engine::used`) : aucun octet de plus.
- La dépense du mois d'une clé (Usage) est lue dans ce relevé : aucun octet de plus dans `usage.json`. Les resets
  en réserve d'un compte ChatGPT y sont gardés (`"resets":2`, une dizaine d'octets, seulement pour un compte qui en
  a eu). Qui un compte était avant qu'une autre identité arrive derrière lui y est gardé une semaine (`"was":[qui,
  quand]`, une quarantaine d'octets, seulement après un tel changement, retiré à la lecture suivante passé ce
  délai) : sa carte le dit (`CONNECTORS.md` §3). Les recherches web d'une clé n'y sont pas comptées : leur coût est dans celui de chaque ligne du relevé
  (`CONNECTORS.md` §6.18), et rien ne lit leur nombre à part.
- Mesuré (le test `a_busy_year_stays_small`, une année de travail soutenu : 300 jours d'activité, une vingtaine
  de conversations par jour sur trois connecteurs et cinq modèles, des tours, des résumés et des titres) : 214 849
  octets pour l'année scellée (718 par jour), 742 pour le jour en cours. Le test refuse plus de 500 Ko.
  Le temps des agents, chaque part de chaque jour remplie (jusqu'à deux heures chacune) : 218 509 octets
  pour la même année, 3 660 de plus, soit 12 octets par jour (730 par jour), et 754 pour le jour en cours.
  Le temps partagé entre les vingt conversations du jour, chacune dans chaque part (jusqu'à six minutes par
  part) : 218 653 octets sans la part de chaque conversation (731 par jour, 755 pour le jour en cours),
  266 113 avec (890 par jour, 913 pour le jour en cours), soit 47 460 de plus, 158 octets par jour, environ
  8 octets par conversation active et par jour (le cas le plus lourd : toutes les parts remplies pour toutes
  les conversations).

**Ce qu'un crash laisse en chemin** (aucun octet au repos) :

- `sending` dans la méta, seulement pendant qu'un message de l'utilisateur part vers le journal : `[[à, texte]]`
  (`[à, texte, fichiers]` pour un message avec des fichiers, `[à, texte, fichiers, [interface, appel]]` pour un
  message qu'un client de l'hôte a envoyé : le nom de son appel, environ 20 octets, pour qu'un appel renvoyé au
  prochain hôte le retrouve sans le confondre avec un message aux mêmes mots), où
  `à` est la longueur du journal juste avant lui (`null` tant que sa voie ne l'a pas atteint). Avant que le message
  entre au journal, la méta qui le porte est écrite seule et flushée jusqu'au disque (`Saver::flush_path`, un fsync) ;
  il n'en sort qu'une fois le journal flushé à son tour par son lot (`Memory::flushed`). Un arrêt de la machine
  trouve donc le message dans le journal, ou dans `sending`, jamais nulle part. Au démarrage suivant, un message que
  le journal tient à partir de `à` est fait, les autres partent, une fois. Le journal sert de reçu, rien n'y est
  ajouté. Un envoi coûte une écriture de la méta et un fsync de plus avant de partir (quelques ms sous Windows,
  sur le pool bloquant), puis une écriture de la méta quand le reçu sort.
- `ran` dans la méta, seulement pendant qu'une commande `!` qu'un client de l'hôte a envoyée tourne (`MEMORY.md`
  §7.13) : `[[interface, appel]]`, environ 10 octets par commande, écrits avant qu'elle parte ; sa fin passe ensuite
  dans le courrier de la conversation avec le nom de l'appel (`[à, texte, [interface, appel]]`) jusqu'à ce que le
  journal la tienne. Un appel renvoyé au prochain hôte (le premier a planté) trouve l'un ou l'autre et ne relance
  jamais la commande ; une trace laissée par un hôte parti sort de la méta à l'ouverture de la conversation (la
  commande est morte avec lui). Rien pour une commande de la fenêtre de l'hôte.
- `<data>/waits.json`, seulement pendant qu'un tour tourne ou attend : `{"conversation": {"wait": [[a, b]]}}`
  pour des messages qui attendent leur réponse, `"cut": true` en plus pour un appel en cours, que le démarrage
  suivant reprend (`MEMORY.md` §7). Trois écritures au plus par tour (son début, son appel, sa fin),
  regroupées par le lot quand elles se suivent de près. Pendant qu'un agent de code attend l'accord de
  l'utilisateur, `"asked"` garde ses demandes (outil, action, raison, sans leur entrée, qui peut contenir un fichier
  entier) : le démarrage suivant les repose au lieu de reprendre le tour. Une écriture de plus par demande, et une
  quand elle part.

**Le brouillon écrit dans l'éditeur de l'utilisateur** (le terminal, Alt+E, `crates/tui/src/own_editor.rs`) :
`<data>/edit/<conversation>-<ms>.md`, le texte du brouillon tant que l'éditeur est ouvert, retiré dès que son texte
est revenu dans le champ ; un éditeur qui rend la main tout de suite sans rien écrire (une fenêtre qu'il avait déjà)
le garde jusqu'au Alt+E suivant, qui reprend son texte. Rien au repos ; un plantage d'a1pa pendant que l'éditeur est
ouvert le laisse, avec ce que l'utilisateur y a enregistré, et la prochaine édition de la même conversation s'ouvre
avec lui (le plus récent), puis le retire : un fichier par édition, jamais réécrit.

**Les skills d'un agent de code** (`CONNECTORS.md` §6.12) : `<data>/skills/<empreinte>/a1pa/skills/<nom>/SKILL.md`,
un dossier par ensemble de skills distinct qu'un appel de Claude Code ou de Codex a chargé (5 à 30 Ko pour ceux
d'a1pa ; un skill de l'utilisateur y ajoute les fichiers à côté de son `SKILL.md`, 8 Mio au plus). Un cache : rien
n'y est la source de rien, et le démarrage retire les ensembles écrits il y a plus d'une heure (aucun agent ne
tourne alors), réécrits au premier appel qui les demande. Rien sans agent de code.

**Les fichiers d'avant d'une optimisation des instructions** (`crates/engine/src/optimize`, « Optimiser les
instructions ») : `<data>/optimize/<conversation>/`, un dossier par travail, fait juste avant que rien ne change :
`index.json` (chaque chemin gardé, et le fichier de la copie qui tient ce qu'il était, aucun pour un chemin qui
n'existait pas ; les dossiers `docs/` surveillés ; les dossiers de la conversation ; le moment du dernier échange) et
les fichiers `0`, `1`… tels qu'ils étaient, compressés en zstd (niveau 9) : les fichiers d'instructions, les
fichiers Markdown du dossier `docs/` à côté de chacun (là où le travail sort ce qu'il retire), 16 Mio au plus pour
ces derniers, au-delà les fichiers d'instructions seuls, et les docs qu'a1pa découpe lui-même, nommés comme des
fichiers qui n'existaient pas. Mesuré sur ce dépôt : un `AGENTS.md` de 270 Ko en garde 87 Ko, et avec ses 598 Ko de
`docs/`, 204 Ko (34 %). « Rendre les fichiers d'avant » échange la copie et les fichiers, tous ou aucun : ce qu'ils
tiennent alors est écrit dans le même dossier sous d'autres noms (`<ms>-0`, `<ms>-1`…), puis `intent.json` (les
fichiers à remettre et l'index qui suivra), les fichiers sont remis, l'index écrit et l'intention retirée avec ce que
l'index ne nomme plus ; coupé en route (un plantage, une machine qui s'arrête), l'échange est fini au geste suivant ou
au démarrage d'après l'intention, que remettre deux fois laisse pareil ; le même geste refait le travail ; un fichier écrit après la dernière activité du travail (et après le dernier échange), ou hors des
dossiers de la conversation, est laissé tel quel. Le démarrage retire les copies de plus de 30 jours (hors du
chemin du démarrage) ; rien sans optimisation. Les fichiers d'instructions tels qu'ils étaient (avant le découpage)
vont aussi, en clair, dans le magasin des fichiers joints (`<data>/files`, adressé par le contenu : le même fichier
une fois, quel que soit le nombre de travaux), une fois le découpage réussi, joints à la fin du message du travail
comme des fichiers (ils y vivent autant que lui), où l'agent et son relecteur les lisent sans demander pour comparer
(essai réel du 2026-11-10 : sans eux, l'agent gardait ses propres copies hors du dossier) ; un `AGENTS.md` de 284 Ko
en ajoute 284 Ko, le prix de la comparaison. Ce que chaque fichier optimisé pesait une fois le travail fini (ou ses
fichiers rendus), pour ne proposer l'action de nouveau que s'il a grossi d'un cinquième depuis :
`<data>/optimize/since.bin`, à côté des dossiers des copies, 12 octets par fichier optimisé un jour (jamais retiré :
les 8 premiers octets du SHA-256 de sa place, puis sa taille en `u32` petit-boutiste, pesée dans les dossiers du
travail à la fin de chaque appel de celui-ci et quand ses fichiers sont rendus ; `u32::MAX` du début du travail à la
fin de son premier appel, ou, si aucun ne finit, jusqu'au premier regard où aucun travail n'y écrit), réécrit en
entier à chaque changement, absent tant qu'aucun fichier n'a été optimisé ; illisible, il se lit vide (l'action se
propose comme pour un fichier jamais optimisé). La place d'un
fichier est son chemin dans son dépôt (celui d'une copie de travail d'a1pa est celui du dépôt : une optimisation vaut
dans chaque copie faite depuis), lu partie par partie, sans casse sous Windows. Ce que le juge des règles qu'un projet ne garde
que dans un outil a dit de chacune (`CONNECTORS.md` §6.22) : `<data>/optimize/rules.bin`, pour chaque dossier jugé
les 8 premiers octets du SHA-256 de son chemin, ceux du texte d'`AGENTS.md` tel qu'il était jugé et le nombre de ses
règles (`u16` petit-boutiste), puis pour chaque règle les 8 premiers octets du SHA-256 de son texte et son verdict
(1 : manquante, 0 : dite), soit 18 octets par dossier et 9 par règle, réécrit en entier à chaque changement, absent
tant que rien n'a été jugé ; seules les règles que le dossier tient encore sont gardées, et un dossier jugé y reste
(18 octets) ; le chemin est pris sans casse sous Windows ; illisible ou coupé, il se lit vide (ses règles sont jugées
de nouveau).

**Les commandes laissées en arrière-plan** (`CONNECTORS.md` §6.15, `crates/engine/src/longrun`) : un dossier par commande,
`<data>/background/<id>`, nommé par la conversation qui l'a lancée (`Meta::background`, de 150 à 500 octets par commande
selon sa longueur, coupée à 300 caractères ; rien sans commande).

- Pendant qu'elle tourne, son gardien y tient de petits fichiers (la ligne pour le shell, des verrous vides, `ready.json`,
  puis `end.json`), retirés une fois sa fin écrite dans la méta et ses fenêtres fermées. `spec.json`, qui porte ses variables, part dès que le gardien l'a lu.
- **Le journal est borné à 12 Mio par commande**, en texte simple que l'agent lit par son chemin : `output.log` jusqu'à
  4 Mio, qui devient alors `output.first.log` (le début, gardé), puis chaque morceau suivant `output.before.log` à la
  place du précédent. Les octets laissés au milieu sont comptés et dits. Un disque plein perd des lignes, il ne retient
  jamais la commande.
- **Les 20 dernières commandes finies** d'une conversation gardent leur journal ; il part avec elle. Un dossier qu'aucune
  conversation ne nomme part au démarrage, sa commande finie d'abord si elle tournait encore.

## 9. L'export de tout (`export-all`)

`a1pa-tui export-all <dossier>` écrit ce qu'a1pa garde, hors corbeille, pour un autre programme
(`crates/engine/src/export/all`). Il lit seulement : aucun moteur n'est demandé ni lancé, a1pa peut tourner, et rien
de ses données n'est écrit, créé, verrouillé ni réparé (le journal se lit vers l'avant, une frame ou un segment brut
à la fois, `alpaa_memory::store::messages_forth`). Un dossier dans les données d'a1pa est refusé.

- **`export.json`**, écrit en dernier et d'un seul renommage : un dossier qui le tient est entier. `format`
  (`a1pa-export`), `version` (1, relevée quand un champ change de sens ou part, jamais pour un champ de plus), puis
  les connecteurs (id, sorte, nom, `home` : le dossier du compte où vivent ses sessions), les projets, les
  conversations, les tâches planifiées, les préréglages, les agents changés, les réglages et les chantiers (en
  Markdown). Les moments sont en millisecondes depuis 1970. Une conversation porte son titre, ses dates, ses dossiers
  et son projet, son modèle et ses changements (`marks`), son mode, son état (`settled`, `pinned`, `snoozed`,
  `ended`), sa parenté (`branch_of`, `fork_of`, `launched_by`, `carries_on`), sa session native (`session` :
  connecteur, id, `upto` les pages qu'elle a vues, dossier, `to_copy` pour un fork qui n'a pas encore répondu), ses
  réveils, ses questions, son objectif, son salon, son brouillon et sa file. Ce que le prochain démarrage reprendrait y
  est aussi (`waits.json`, `sending`, `mail`) : un tour coupé (`cut`), les messages sans réponse (`waiting`, leurs `i`),
  ceux partis mais pas encore au journal (`unsent`, avant la file) et les rapports pas encore remis (`reports`). `pages` compte les pages de son journal,
  `file` nomme son fichier quand le dossier l'a.
- **`messages/<id>.jsonl.zst`** : un message par ligne, ses pages jointes, dans l'ordre : `i` (son identifiant),
  `kind` (`MEMORY.md` §2.3), `at`, `text` mot pour mot, `images` (des fichiers du dossier `files` de l'en-tête, jamais
  copiés), `imported`. Des pages illisibles sont dites à leur place : `{"i":…,"lost":n}`. Le fichier d'une branche
  tient aussi son passé, lu chez son parent. Le n-ième `echo` d'un tour répond à son n-ième `tool`.
- **Relancé** dans le même dossier, il ne réécrit que les conversations dont le journal a grandi (`pages`, lu à la fin du
  journal : l'index seul ignore un message que l'arrêt brutal de a1pa a laissé sans entrée). Des réglages illisibles sont
  lus pour ce qu'ils disent encore, sans copie à côté.
  `-c <id>`, répétable, n'écrit les messages que de celles-là ; `--header-only`, d'aucune. L'en-tête les liste
  toujours toutes.
- **Jamais une clé, un jeton ni une adresse de connexion** : chaque champ de l'en-tête est choisi par son nom. Le nom
  d'un connecteur qui contient `@` n'est pas dit, un serveur MCP n'est que nommé, et la réponse à une question
  secrète reste dans a1pa. Ce que l'utilisateur a lui-même écrit dans un message y est, mot pour mot.

## 10. Le travail confié à une autre application (`hand-over`)

`a1pa-tui hand-over` confie le travail d'a1pa à une autre application de cet ordinateur (Paseo, qui le demande d'un
geste de l'utilisateur), et `a1pa-tui take-back` le reprend (`crates/engine/src/moving.rs`). Jamais les deux au travail
en même temps, quoi qui s'arrête entre deux étapes :

- **Tenu** (`hold`) : aucun tour, file, rapport, réveil, tâche ni relecture d'objectif ne commence (une relecture en
  cours s'arrête : celui qui reprend relit) ; ce qui tourne va au bout, ce qui arrive est gardé où une fermeture le garde. La tenue dure 30 s et se redemande : si l'autre application
  meurt, a1pa continue seul. `--cancel` l'arrête tout de suite. Un message arrivé pendant la
  tenue est noté dans `waits.json` avant que son reçu parte ; si cette écriture échoue, le reçu reste. Un message du
  journal qu'aucun tour n'a pris est demandé au démarrage suivant. Chaque changement est dit en une ligne JSON : les tours
  en cours, ce que les agents ont laissé tourner (une commande, un script, un service : il s'arrête avec a1pa, sauf `goes_on`, une
  commande de `run_background`, qui continue sans lui et n'est pas attendue), les fenêtres de
  leur bureau. a1pa part une fois les deux premiers finis, puis ces fenêtres fermées, ou tout de suite avec `--now`, les
  fenêtres se fermant alors avec lui ; `--look` les dit sans rien
  retenir.
- **Parti** : `<data>/moved.json` (`at`, `open` : le programme qui montre l'autre application, `back` : celui qui lui
  redemande le travail), écrit et rendu durable
  par celui qui tient le dossier, puis a1pa se ferme comme à toute fermeture (`waits.json`, files, échéances restent).
  Tant que la marque est là, personne n'héberge le dossier (`Claim::Moved`, regardé une fois le verrou pris) ; a1pa
  lancé par habitude montre l'autre application. L'autre ne commence rien avant d'avoir vu la marque et le verrou libre.
  Une marque illisible compte.
- **Le verrou du travail** : `<data>/moved.lock.db`, une base SQLite vide dont la transaction exclusive est tenue par qui
  a le travail parti, ou le rend, tant que son processus vit (`lock_work`). L'autre application le prend une fois a1pa
  parti, ne lit la marque que sous lui, et le garde jusqu'à ce qu'a1pa ait repris.
- **Revenu** : un seul chemin, l'autre application rend le travail une fois arrêtée (`take-back --went-on <fichier>`).
  Tapée sans fichier, la commande lance le programme que la marque nomme (`back`), qui la démarre au besoin, pour cela
  seulement, et attend : il finit par 0 une fois la marque partie. Sinon a1pa le dit et ne reprend pas. `--without-paseo`
  reste pour une application qui ne démarre plus : a1pa reprend de ce qu'il a gardé, s'il obtient le verrou, et dit que ce
  qui s'est fait là-bas manquera ou sera refait. Le fichier devient `back.json`, puis la marque part. Le démarrage
  suivant le lit avant toute reprise :
  - `went_on` : les conversations où elle a travaillé. Leur tour coupé, leurs messages en attente, leur file et leurs
    rapports ne sont pas refaits, et une note le dit dans chacune ;
  - `to_send` : ce qui restait à demander là-bas, mis dans la file, derrière la note. Les anciennes attentes sont
    oubliées sur le disque avant que la conversation dise avoir pris sa part ;
  - `wakes` et `tasks` : la prochaine échéance et les passages restants de chaque réveil et de chaque tâche. Une tâche
    ne revient jamais à une échéance déjà passée là-bas.

  Ce que reçoit une conversation et la preuve qu'elle l'a reçu (`came_back` dans son `meta.json`, au nom du retour,
  `id`) sont une seule écriture, et `back.json` ne part qu'une fois tout sur le disque : coupé n'importe où, le
  démarrage suivant finit le reste, et rien n'est fait deux fois.
