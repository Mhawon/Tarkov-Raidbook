# Guide complet

[← Retour au README](../README.fr.md)

## Utilisation

Le jeu doit être en mode **fenêtré sans bordure** : en plein écran exclusif, Windows n'affiche rien par-dessus. L'outil a deux fenêtres :

- Le **tableau de bord** : quêtes par marchand, dossier de chaque quête, arbre des prérequis et des suites, profil et marchands, réglages. Le fermer quitte l'application ; le réduire suffit pour jouer. Les pages sont dans la barre du bas ; celle du haut porte retour, accueil, « Ouvrir la carte », ⟳, ⚙ et les boutons de la fenêtre. Elle sert aussi à déplacer la fenêtre, et un double clic l'agrandit.
- La **carte**, par-dessus le jeu. Elle s'ouvre quand une partie se charge, avec `F3`, ou depuis une quête avec « Voir sur la carte ». Elle peut se fermer seule en fin de partie (réglages).

| Action | Commande |
|---|---|
| Afficher / masquer la carte | `F3` (modifiable) |
| Verrouiller / déverrouiller la fenêtre | `F4` (modifiable), ou le cadenas |
| Zoom, déplacement | molette, glisser |
| Changer d'étage | boutons à droite, ou `Page préc.` / `Page suiv.` |
| Voir une quête | clic sur un marqueur ou sur un nom dans la liste |

### Objets et besoins

- **Objets** : recherche en français ou en anglais, sans se soucier des tirets ni des accents (« rbvo »). Une clé montre sa porte, ce qu'il y a derrière et où la trouver ; « Voir sur la carte » l'épingle sur la grande carte. Les textes du wiki sont en anglais, sauf les noms et les phrases courantes.
- **Besoins** : tout ce que demandent les quêtes en cours, disponibles, ou toutes celles à venir, additionné. Les objets déjà en réserve se comptent à la main, comme dans l'arbre.
- Sur la carte, survoler une porte à clé affiche sa photo ; un clic l'agrandit et donne accès à la fiche de la clé.

## Profil

Au premier lancement, le setup tient en trois étapes :

1. **Mode de jeu** : PvP ou PvE. Chacun a son profil.
2. **Lecture** : l'écran du jeu est lu, ce qui est reconnu s'affiche au fur et à mesure (voir « Lire les quêtes dans le jeu »).
3. **Vérification** : niveau, faction, quêtes et marchands à relire. « À confirmer » réunit les quêtes pour lesquelles l'écran n'a pas suffi, chacune avec l'état le plus probable déjà choisi, d'après les journaux du jeu. Rien n'est enregistré avant la fin.

« Personnage » permet de refaire la lecture à tout moment. L'écran l'emporte toujours ; les journaux, et TarkovTracker si un token est réglé, ne servent qu'à le vérifier.

« Acceptées dans le jeu, pas encore dans la base de quêtes » : ces quêtes sont trop récentes pour tarkov.dev. Il n'y a rien à faire ; une fois ajoutées à la base, une nouvelle lecture les reprendra.

**Wipe ou prestige** : le jeu ne l'écrit pas dans ses journaux. L'outil le déduit quand des quêtes déjà terminées sont reprises, ou quand le niveau lu à l'écran est plus bas qu'avant. Pendant l'utilisation, un bandeau propose alors de refaire le profil. À la vérification, seul ce qui suit la date trouvée compte ; « Tout garder » annule ce choix. Rien n'est effacé sans accord, et l'ancien profil est gardé en copie.

- « Personnage » règle ensuite le niveau, la faction, et le niveau et la réputation de chaque marchand.
- Le dossier d'une quête réunit objectifs, aperçu de la carte, objets à emmener, récompenses et images du wiki.
- L'arbre s'ouvre par le bouton à droite de chaque quête, ou « Arbre » dans son dossier : prérequis à gauche, suites à droite, récompenses en icônes sur chaque quête (cadre doré : mis en vente chez un marchand). Glisser pour se déplacer, molette pour zoomer ; un clic sur une quête la met au centre, un second ouvre son dossier. Une quête sans prérequis montre ses « Conditions » : niveau, réputation, ou nombre de quêtes à finir chez le marchand ; les survoler liste les quêtes qui comptent. Le bouton est absent quand il n'y a vraiment rien à montrer. En bas, le total de la ligne.
- À droite de l'arbre, de quoi accomplir la quête : avancement, objectifs, et objets à réunir, pour elle et ses prérequis ou pour toute la ligne. Les objets déjà en réserve se comptent à la main ; valider une quête retire ceux qu'elle a consommés.
- En haut, les marchands avec leur niveau, leur réputation et le nombre de quêtes prises ; un clic filtre la liste : **prises**, **disponibles**, **verrouillées**, **terminées**. « À confirmer » : la quête dépend d'une condition absente des données publiques.
- Dans le jeu, les quêtes d'un marchand s'ouvrent par petits groupes : il faut en finir plusieurs de son niveau actuel, ou atteindre le niveau suivant. L'outil fait ce compte d'après le profil.
- Le niveau d'un marchand se calcule d'après sa réputation et le niveau du joueur. La réputation augmente avec chaque quête rendue et reste « estimée » tant qu'elle n'est pas corrigée avec la valeur du jeu. Le gain des dernières 24 heures est affiché.
- L'œil d'une quête ou d'un marchand les masque de la carte. Le viseur d'une quête fait l'inverse : la carte ne montre plus qu'elle.
- Dans une quête : « Prise », « Pas prise », « Échouée », « Rouvrir », et ce qui manque pour la prendre. « Prise » marque aussi ses prérequis.
- Un profil par mode de jeu, dans `%LOCALAPPDATA%\TarkovRaidbook\profiles`, avec 14 copies de secours journalières et une avant chaque import.

## Lire les quêtes dans le jeu

L'étape « Lecture » du setup, ou plus tard « Relire les quêtes à l'écran » dans « Personnage », relève le niveau, les réputations, les niveaux des marchands et l'état des quêtes :

1. Lancer la lecture, puis ouvrir « Marchands » dans le jeu, onglet « Quêtes », avec « Voir complétées » coché et « Voir verrouillées » décoché. Les quêtes verrouillées, en rouge, sont ignorées si elles sont affichées, mais elles allongent la liste.
2. Faire défiler lentement la liste de chaque marchand. Un petit panneau compte les quêtes lues.
3. Ouvrir ensuite « Personnage » dans le jeu, onglet « Quêtes », « Annexes », et faire défiler toute la liste. Elle contient toutes les quêtes acceptées, y compris celles du conducteur du BTR et de Lightkeeper, qui n'ont pas de page chez les marchands.
4. Revenir à l'outil et choisir « Vérifier ». Rien n'est enregistré avant la fin de cette dernière étape, et l'ancien profil est gardé en copie.

L'écran n'est lu que pendant cette lecture, hors partie, et si le jeu est au premier plan. Les images ne sont ni enregistrées ni envoyées. Une liste vue en partie suffit : seules les quêtes lues, et leurs prérequis, changent.

## Quêtes et fin de partie

- Sur la carte, `Q` replie ou déplie les noms des quêtes ; un clic sur un nom ou un marqueur ouvre la fiche.
- **Valider la quête** : tout ce qui reste est acquis dès que c'est fait (repérer, marquer, poser, éliminer). Validation immédiate, avec « Annuler ».
- **Pré-valider** : il faut encore sortir ou remettre un objet. La quête reste en attente, même après un redémarrage, jusqu'à « Partie réussie » (tout valider) ou « Partie perdue » (tout oublier). La liste « En attente » range les étapes sous leur quête ; un clic sur un nom ou une étape l'affiche sur la bonne carte.
- Un point de quête montre l'objet à poser ou à trouver, sinon la clé ou l'arme demandée.
- En haut à gauche, les objets à emmener pour les quêtes de la carte : clés, objets à poser, armes. La flèche à gauche les replie. Un « + » signale que d'autres objets conviennent.
- Barre du haut : la carte, « Affichage » (plan ou satellite, quêtes montrées, calques, opacité), « Tableau de bord », « Verrouiller », ⟳, ⚙ et la croix. Quand la fenêtre est étroite, les libellés deviennent des symboles.
- Une quête à plusieurs endroits a un numéro et un nom court par endroit, sur la carte comme dans la liste. Les points d'un même objectif ont le même numéro. Zoomer fait apparaître les noms qui manquent de place.
- Masquer des quêtes : dans le tableau de bord, l'œil à côté du nom d'un marchand masque ou montre toutes les siennes ; celui d'une quête ne masque qu'elle. Une quête masquée n'est plus sur la carte ni dans les objets à emmener. Masquée seule, elle reste estompée dans la liste de la carte, où son œil barré la réaffiche.
- N'en montrer qu'une : le viseur à côté de son nom, sur la carte ou dans le tableau de bord. Ses points et ses objets restent seuls ; un second clic, ou « Montrer toutes les quêtes », remet les autres. Elles reviennent aussi quand la quête est terminée.
- ⟳ resynchronise : progression TarkovTracker, carte de la partie et extractions.
- En bas à droite, deux tiroirs : les boss de la carte avec leur chance d'apparition (selon le mode PvP ou PvE, et de jour ou de nuit quand elle change ; un clic sur un boss montre ou cache ses lieux d'apparition, cachés par défaut : portrait et chance de le trouver dans chaque zone, points connus et rayon qui les contient), et un interrupteur par type de marqueur (sorties PMC, Scav, communes, transits, boss…).
- En bas à gauche, un bouton par type de conteneur (caches, sacs, caisses d'armes, coffres…), tous éteints au départ. Survoler une cache montre sa photo du wiki, un clic l'ouvre dans une petite fenêtre, sur Douanes, Phare, Littoral, Rues et Bois ; quelques caches de Douanes, trop proches les unes des autres pour être sûr, n'en ont pas.
- **Verrouillée**, la fenêtre ne bouge plus et n'a plus de barre, mais la carte reste utilisable ; le cadenas en haut à droite la déverrouille. Une option des réglages laisse en plus passer la souris à travers.
- **Compteurs** : « - » et « + » sous les objectifs à répéter. Les clics sont regroupés, puis envoyés après 4 secondes.
- Les objets nécessaires, avec leur icône, sont aussi dans la bulle des marqueurs et sous chaque objectif.

Quand une quête demande une extraction précise ou un transit, cette étape a son point sur la carte, comme les autres.

Sur la carte, la fiche d'une quête ne montre que les étapes de cette carte ; les autres (autre carte, remise à un marchand) sont dans le tiroir « Étapes hors de cette carte ».

### Étapes terminées en jeu

Désactivé par défaut : « Réglages », « Suivi automatique », « Étapes terminées en jeu ». Le bouton « Tester » mesure le temps d'une lecture sur ce PC.

- Pendant une partie, la notification « Objectif secondaire terminé : … », en bas à droite du jeu, est lue et l'étape validée, ou mise en attente s'il faut encore s'extraire.
- Le jeu donne le nom de la quête, pas l'étape. Si plusieurs peuvent convenir, une position récente (capture d'écran du jeu) les départage ; sinon, la carte demande laquelle est faite.
- La carte ne doit pas recouvrir la notification.

### Rapport de fin de partie

Quand les journaux du jeu annoncent la fin d'une partie, le tableau de bord affiche ce qui était en attente, ce qui a été validé pendant la partie, et ce qui restait à faire sur la carte. Cocher ou décocher, puis choisir :

- **Partie réussie** : tout ce qui est coché est validé.
- **Partie perdue** : seul ce qui reste acquis sans s'extraire est validé, parmi ce qui est coché.
- **Plus tard** : rien ne change, ce qui est en attente le reste.

Le rapport ne passe pas devant le jeu ; la carte, si elle est ouverte, a un bouton qui y mène. Réglable dans « Suivi automatique ».

## Extractions de la partie

En début de partie, le jeu liste les extractions en haut à droite. L'outil lit cette liste à l'écran et ne montre plus que celles-là ; « Extractions de la partie » en bas à droite les remontre toutes. La carte ne doit pas couvrir la liste. Si elle n'a pas été vue : ⟳, puis deux fois `O` dans le jeu. L'image n'est ni enregistrée ni envoyée. Désactivable dans les réglages.

## Position du joueur

Appuyer sur la touche de capture d'écran **du jeu** (à vérifier dans ses réglages) : une flèche montre la position et la direction du regard, au bon étage, et les points précédents dessinent le trajet. Le jeu écrit ces informations dans le nom du fichier ; l'image n'est pas ouverte et l'outil n'appuie jamais sur une touche à la place du joueur.

La capture va ensuite à la corbeille. Seules sont concernées celles prises pendant que l'outil tourne et dont le nom contient une position. Les deux options se désactivent dans la page « Réglages ».

« Effacer le trajet », en bas de la carte, repart de zéro. Le trajet s'efface aussi au chargement de chaque partie.

Une capture prise dans la zone d'un lieu à visiter valide cet objectif, si la quête est prise et la partie en cours. Un bouton « Annuler » permet de revenir en arrière. S'il faut aussi s'extraire, ou tout faire en une partie, l'objectif reste « En attente » : « Partie réussie » le valide, « Partie perdue » l'oublie. Réglable dans « Suivi automatique ».

Chaque extraction ou transit a son icône : porte, double flèche pour un transit, véhicule, train, fusée verte, ou deux personnages quand il faut un PMC et un Scav. Au survol : nom complet, distance si la position est connue, conditions (prix, clé, équipement interdit…) et photo du lieu, d'après le wiki. Un clic agrandit la photo.

Les sorties affichées mais hors de la vue sont signalées au bord de la carte par leur icône, dans leur direction, avec leur distance si la position est connue. Un clic sur le repère y amène la carte.

Le menu « Affichage » règle le nom des sorties sur la carte (aucun, court, complet) et celui des repères au bord (distance seule, avec le nom court ou complet).

## Images du wiki

Dans le dossier d'une quête, les images de sa page s'affichent avec leurs légendes (en anglais) ; un clic les ouvre en grand, les flèches passent de l'une à l'autre.

Sur la carte, « Images du wiki » ouvre ou ferme la liste des images de sa page, avec leurs légendes (en anglais). Survoler une légende affiche l'image ; un clic la garde ouverte dans une petite fenêtre.

## Quêtes suivies dans le jeu

Quand une quête est prise, rendue ou échouée, le jeu l'écrit dans ses journaux : l'outil met le profil à jour, même pour ce qui s'est passé pendant qu'il était fermé. Les objectifs faits en cours de partie n'y figurent pas et restent à cocher.

## Carte de la partie en cours

La carte s'ouvre sur le bon lieu dès que le jeu commence à la charger. L'outil lit pour cela les journaux que le jeu écrit dans son dossier `Logs`. S'il ne trouve pas le dossier du jeu, l'indiquer dans la page « Réglages ».

## TarkovTracker (facultatif)

Un token sert à vérifier la lecture de l'écran avec la progression du site, puis à y recopier les quêtes et objectifs changés dans l'outil. Le site n'est pas relu ensuite : un changement fait là-bas demande une nouvelle lecture. Le niveau du joueur et les marchands ne sont pas envoyés.

Dans les réglages de tarkovtracker.org, créer un token avec le droit de lecture (GP), et d'écriture (WP) pour l'envoi. Le coller dans les réglages. Il y a un token par mode de jeu.

Le token est enregistré en clair dans `%LOCALAPPDATA%\TarkovRaidbook\settings.json` et n'est envoyé qu'à `api.tarkovtracker.org`.
