# Guide complet

[← Retour au README](../README.fr.md)

## Utilisation

Le jeu doit être en mode **fenêtré sans bordure** : en plein écran exclusif, Windows n'affiche rien par-dessus. L'outil a deux fenêtres :

- Le **tableau de bord** : quêtes par marchand ou par carte, dossier de chaque quête, arbre des prérequis et des suites, profil et marchands, réglages. Le fermer quitte l'application ; le réduire suffit pour jouer. Les pages sont dans la barre du bas ; celle du haut porte retour, accueil, « Ouvrir la carte », ⟳, ⚙ et les boutons de la fenêtre. Elle sert aussi à déplacer la fenêtre, et un double clic l'agrandit.
- La **carte**, par-dessus le jeu. Elle s'ouvre quand une partie se charge, avec `F3`, ou depuis une quête avec « Voir sur la carte ». Elle peut se fermer seule en fin de partie (réglages).

| Action | Commande |
|---|---|
| Afficher / masquer la carte | `F3` (modifiable) |
| Verrouiller / déverrouiller la fenêtre | `F4` (modifiable), ou le cadenas |
| Cacher / remontrer les prix | `F2` (modifiable), si l'option est activée |
| Zoom, déplacement | molette, glisser |
| Changer d'étage | boutons en bas à droite, ou `Page préc.` / `Page suiv.` |
| Voir une quête | clic sur un marqueur ou sur un nom dans la liste |

### Clic droit

Les actions rares sont dans un menu, au clic droit :

- **une quête**, dans la liste, l'arbre, ou sur la carte : l'accepter ou la valider, la voir sur la carte, ne montrer qu'elle, la masquer, son arbre, sa page du wiki. Le bouton « … » de son dossier ouvre le même menu ;
- **un repère de la carte** : masquer ce type de repère, ce boss ou ces conteneurs ; ouvrir la fiche de la clé d'une porte ;
- **le fond de la carte** : voir toute la carte, choisir ce qui est affiché, effacer le trajet, remettre les quêtes masquées ;
- **un objet** de l'encyclopédie : ses endroits sur la carte, suivre son prix, sa page du wiki ;
- **une partie** de l'historique : corriger le camp ou l'issue, la retirer.

### Encyclopédie et besoins

- **Encyclopédie** : catégories en haut (clés, munitions, quêtes, armes…), puis subdivisions, puis recherche en français ou en anglais, sans se soucier des tirets ni des accents (« rbvo »). Une clé montre sa porte, ce qu'il y a derrière et où la trouver ; « Voir sur la carte » l'épingle sur la grande carte. Les textes du wiki sont en anglais, sauf les noms et les phrases courantes.
- **Boss** (dans l'encyclopédie) : la silhouette du jeu donne la santé et la classe de protection de chaque partie du corps, et le nombre de tirs pour tuer en ne touchant qu'elle, avec la balle choisie à droite. Cliquer sur une partie classe les balles, la meilleure de chaque calibre. La tête et le torse tuent à zéro ; ailleurs, les dégâts en trop passent au reste du corps, multipliés par 0,49 (bras), 0,7 (jambes) ou 1,05 (ventre). C'est une estimation, pour la tenue habituelle et sans compter l'usure de la protection. Suivent les cartes où il vient, avec sa chance, et son équipement. Les gardes ont aussi leur fiche.
- **Prix** : sous le nom de l'objet, au marché, à la revente et à l'achat ; la liste montre celui du marché, sinon la meilleure revente. Un prix tiré de moins de trois offres est grisé dans la liste, et annoncé « peu sûr » dans la fiche.
- **Recherche de quête** : elle se limite au marchand, à la carte et à l'état choisis. Sans résultat, un bouton propose de chercher dans toutes les quêtes, s'il y en a ailleurs.
- **Munitions** et **Protections** s'ouvrent sur un tableau. Un clic sur un titre de colonne trie, un clic sur une ligne ouvre la fiche. Pour les munitions, choisir un calibre : trois cases donnent celle qui perce le mieux, celle qui blesse le plus sans protection et la meilleure en vente au niveau actuel. Les colonnes 1 à 6 sont la chance de percer une protection neuve de cette classe au premier tir ; c'est une estimation, le jeu ne publie pas sa formule. « Résistance » est la durabilité rapportée au matériau : à durabilité égale, l'aramide tient plus longtemps que la céramique. Les prix grisés demandent un niveau ou une quête de plus.
- **Besoins** : tout ce que demandent les quêtes en cours, disponibles, ou toutes celles à venir, additionné. Les objets déjà en réserve se comptent à la main, comme dans l'arbre.
- Sur la carte, survoler une porte à clé affiche sa photo ; un clic l'agrandit et donne accès à la fiche de la clé.

## Prix en jeu

Désactivé par défaut : « Réglages », « Prix », « Prix des objets ». Ensuite, inspecter un objet dans le jeu ouvre une petite fenêtre avec son prix ; elle se ferme quand l'objet n'est plus inspecté.

- Le meilleur marchand (en vert s'il donne au moins autant que le marché), le marché, le prix par case, la moyenne sur 24 heures, et le min et le max sur 24, 48 et 72 heures. Les prix du marché ne comptent pas sa commission.
- La punaise garde les prix affichés, jusqu'au prochain objet inspecté ; ✕ ferme la fenêtre. Un clic sur l'image de l'objet ouvre sa fiche dans le tableau de bord.
- La fenêtre se déplace en la faisant glisser. Ne pas la poser sur le nom de l'objet inspecté, qui ne serait plus lisible.
- `F2` (modifiable) cache ou remontre les prix. Cachés, l'écran n'est plus lu.
- Si le nom lu peut convenir à plusieurs objets, tous sont proposés.

Les prix viennent de tarkov.dev, pour le mode de jeu choisi (PvP ou PvE), et sont renouvelés toutes les 15 minutes. Ce sont des relevés, pas les offres du moment. L'écran n'est lu que si le jeu est au premier plan ; l'image n'est ni enregistrée ni envoyée. Un filtre d'image ou le HDR peuvent empêcher la lecture.

## Marché

Prix de tarkov.dev pour le mode de jeu choisi, renouvelés toutes les 15 minutes. Chaque ligne donne l'âge du relevé. Un clic ouvre la fiche de l'objet, l'étoile le suit.

- **Tendances** : plus fortes hausses et baisses du prix moyen sur 48 heures. Les variations absurdes (plus de 5 fois) et les armes montées sont écartées.
- **Bonnes affaires** : objets qu'un marchand rachète plus cher que l'offre la plus basse, et offres au moins 30 % sous le prix moyen. L'offre peut être déjà partie.
- « Offres » et « Prix moyen » règlent le minimum pour entrer dans ces classements. Avec peu d'offres, un prix ne veut pas dire grand-chose.
- **Suivis** : courbe sur 7 jours et alerte sous un prix choisi. Le nombre d'alertes atteintes s'affiche à côté de « Marché », dans la barre du bas ; il n'y a ni son ni message par-dessus le jeu. PvP et PvE ont chacun leurs objets suivis.
- **Coût des quêtes** : ce qu'il reste à acheter, au prix moyen, sans ce qui doit être trouvé en partie ni ce qui est déjà réuni dans « Besoins ».

## Planque

- À gauche, les constructions en trois groupes : à améliorer, pas encore construites (en rouge, sous cadenas), au niveau maximal. Dessous, ce qui manque pour le niveau suivant.
- Un objet est une case, avec le nombre réuni et celui demandé : cadre vert quand tout y est, « FIR » s'il doit être trouvé en partie. Au survol, « - » et « + » règlent le nombre, la coche réunit tout d'un coup.
- **Lecture dans le jeu** : hors partie, ouvrir la planque et la parcourir. Les pastilles visibles sont lues toutes seules : dessin, niveau, ou cadenas. Celles qui sont cachées par une autre ou hors de l'écran gardent leur niveau ; déplacer la vue suffit. Se désactive dans les réglages, « Niveaux de la planque ».
- **À la main** : « - » et « + » dans la fiche. Les constructions qu'un niveau demandait sont relevées aussi. Le mur abîmé n'est pas toujours visible dans le jeu : il se règle ainsi.
- **Pour le niveau suivant** : objets, argent, autres constructions, niveaux de marchands, compétences et durée. L'outil ne connaît ni l'argent ni les compétences : ils sont seulement rappelés.
- **C'est construit** : passe au niveau suivant et retire les objets utilisés de ceux réunis.
- **Tous les prochains niveaux** : les mêmes objets, rangés par construction ou additionnés. Le nombre réuni est le même que dans la page « Besoins ».

## Cultistes

Le cercle des cultistes de la planque, d'après le wiki.

- **Recettes spéciales** : objets donnés, durée, objets reçus. Le cercle à cocher retient celles qui sont faites ; la flèche en boucle marque celles qui peuvent se refaire. « Rentables d'abord » classe selon l'écart entre ce que valent les objets reçus et donnés, quand les deux sont connus et sans tirage au sort.
- **Sacrifice de 14 h** : combinaisons de 5 objets au plus, les moins chères pour atteindre 350 001 ₽ de valeur. C'est la valeur de base des objets qui compte, pas leur prix au marché. « Objets de quête » vise 400 000 ₽ : une chance sur quatre de recevoir des objets demandés par les quêtes en cours et la planque.
- Les prix sont ceux du marché (moyenne sur 24 heures) ou d'un marchand, au niveau atteint par le personnage. La croix écarte un objet et propose autre chose.
- « Amulette sacrée » compte ses 15 % de valeur en plus ; elle s'use à chaque sacrifice, et son prix n'est pas compté.
- Armes, protections et munitions sont laissées de côté : leur valeur dépend des pièces, de l'état ou du nombre. Les seuils et les chances viennent des joueurs, le jeu ne les publie pas.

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
- L'arbre s'ouvre par un clic droit sur une quête, ou par le menu « … » de son dossier : prérequis à gauche, suites à droite, récompenses en icônes sur chaque quête (cadre doré : mis en vente chez un marchand). Glisser pour se déplacer, molette pour zoomer ; un clic sur une quête la met au centre, un second ouvre son dossier. Une quête sans prérequis montre ses « Conditions » : niveau, réputation, ou nombre de quêtes à finir chez le marchand ; les survoler liste les quêtes qui comptent. Le bouton est absent quand il n'y a vraiment rien à montrer. En bas, le total de la ligne.
- À droite de l'arbre, de quoi accomplir la quête : avancement, objectifs, et objets à réunir, pour elle et ses prérequis ou pour toute la ligne. Les objets déjà en réserve se comptent à la main ; valider une quête retire ceux qu'elle a consommés.
- En haut, les marchands avec leur niveau, leur réputation et le nombre de quêtes prises ; un clic filtre la liste : **prises**, **disponibles**, **verrouillées**, **terminées**. « À confirmer » : la quête dépend d'une condition absente des données publiques.
- Le bouton étroit ⇄, à côté de « Histoire », remplace les marchands par les **cartes** : un clic sur une carte liste les quêtes qui y ont une étape, et leur dossier s'ouvre sur elle ; la petite icône en bas à droite de son image ouvre directement la fenêtre de la carte. Quand le jeu ne précise pas la carte, elle est déduite si elle ne fait pas de doute : Raiders et Renégats sont montrés sur les cartes où ils viennent, « s'extraire du lieu » là où se fait le reste de la quête. Une quête faisable sur n'importe quelle carte n'est dans aucune. « Toutes » et « Histoire » restent toujours affichées.
- En dessous, le type : **éliminer**, **récolter**, **poser** (cacher un objet ou poser une balise), **explorer**, **armes** (à assembler), **autres**. Il se combine avec l'état et le marchand ou la carte ; un second clic le retire. Une quête qui mêle plusieurs sortes d'étapes est dans chaque type.
- À droite de chaque quête, l'argent et la réputation qu'elle rapporte. Au survol, toutes les récompenses. Une colonne très étroite les cache.
- Dans le jeu, les quêtes d'un marchand s'ouvrent par petits groupes : il faut en finir plusieurs de son niveau actuel, ou atteindre le niveau suivant. L'outil fait ce compte d'après le profil.
- Le niveau d'un marchand se calcule d'après sa réputation et le niveau du joueur. La réputation augmente avec chaque quête rendue et reste « estimée » tant qu'elle n'est pas corrigée avec la valeur du jeu. Le gain des dernières 24 heures est affiché.
- « Voir sur la carte » ouvre la carte sur la quête. « Ne montrer qu'elle », au clic droit, n'y laisse qu'elle.
- Dans une quête : « Marquer comme prise » (ses prérequis aussi), « C'est fait », « Rouvrir », et ce qui manque pour la prendre. Le menu « … » contient le reste : arbre, page du wiki, masquer de la carte, échouée, retirer des quêtes prises.
- Un profil par mode de jeu, dans `%LOCALAPPDATA%\TarkovRaidbook\profiles`, avec 14 copies de secours journalières et une avant chaque import. Si le profil manque ou est illisible, la dernière copie lisible le remplace, et un message le dit.

## Lire les quêtes dans le jeu

L'étape « Lecture » du setup, ou plus tard « Relire les quêtes à l'écran » dans « Personnage », relève le niveau, les réputations, les niveaux des marchands et l'état des quêtes :

1. Lancer la lecture, puis ouvrir « Marchands » dans le jeu, onglet « Quêtes », avec « Voir complétées » coché et « Voir verrouillées » décoché. Les quêtes verrouillées, en rouge, sont ignorées si elles sont affichées, mais elles allongent la liste.
2. Faire défiler lentement la liste de chaque marchand. Un panneau, en bas à droite du jeu, suit la lecture : quêtes lues, terminées et en cours, dernières lignes reconnues, marchands déjà ouverts, et quoi ouvrir ensuite. Bleu : des lignes nouvelles arrivent ; vert : tout ce qui est à l'écran est lu ; doré : la page à lire n'est pas ouverte.
3. Ouvrir ensuite « Personnage » dans le jeu, onglet « Quêtes », « Annexes », et faire défiler toute la liste. Elle contient toutes les quêtes acceptées, y compris celles du conducteur du BTR et de Lightkeeper, qui n'ont pas de page chez les marchands.
4. Facultatif : dans « Histoire », ouvrir chaque chapitre l'un après l'autre (voir plus bas).
5. Revenir à l'outil et choisir « Vérifier ». Rien n'est enregistré avant la fin de cette dernière étape, et l'ancien profil est gardé en copie.

L'écran n'est lu que pendant cette lecture, hors partie, et si le jeu est au premier plan. Les images ne sont ni enregistrées ni envoyées. Une liste vue en partie suffit : seules les quêtes lues, et leurs prérequis, changent.

## Chapitres de l'histoire

La case « Histoire », à côté des marchands dans la page « Quêtes », montre les chapitres. « Avancement » donne les étapes à faire, les facultatives et le journal des étapes passées ; « Guide » donne la page du wiki, une partie à la fois.

Les journaux du jeu et tarkov.dev ne donnent pas l'avancement de l'histoire : il est relevé à l'écran.

1. Choisir « Histoire », puis « Lire dans le jeu ».
2. Dans le jeu, ouvrir « Personnage », onglet « Quêtes », puis « Histoire ».
3. Cliquer sur un chapitre, puis sur l'icône de liste à droite de ses objectifs pour déplier toutes les étapes. Faire défiler lentement jusqu'en bas, puis passer au chapitre suivant.
4. Revenir à l'outil et choisir « Terminer ». Chaque chapitre est enregistré dès qu'il est lu.

- Relire un chapitre le met à jour ; ce qui n'est pas à l'écran reste tel quel.
- Une case se corrige d'un clic. « … » marque le chapitre terminé, ou efface ce qui a été lu.
- Les étapes gardent les mots du jeu, qui les affiche parfois en anglais.
- Tiret rouge : étape laissée de côté. Croix rouge : étape échouée.
- Le guide est en anglais. Une étape que le jeu affiche aussi en anglais a un bouton « Guide » qui ouvre la bonne partie. « Toutes les étapes », à la fin du sommaire, dévoile la suite.

## Quêtes et fin de partie

- Sur la carte, `Q` replie ou déplie les noms des quêtes ; un clic sur un nom ou un marqueur ouvre la fiche.
- **C'est fait** : la quête est validée tout de suite, avec « Annuler », si rien ne dépend de l'extraction. Sinon elle attend la fin de la partie, même après un redémarrage.
- **Fin de partie** : l'issue est lue sur l'écran de résultat du jeu. Survivant, ce qui attendait est validé ; mort, c'est à refaire. Si l'issue n'a pas pu être lue, ou si elle ne suffit pas, « Sortie réussie ? » est posée dans le tableau de bord. La carte, elle, ne demande et n'annonce jamais rien. En attendant, dans le tableau de bord, « En attente de l'extraction » range les étapes sous leur quête ; un clic sur un nom ou une étape l'affiche sur la bonne carte.
- Un point de quête montre l'objet à poser ou à trouver, sinon la clé ou l'arme demandée.
- En haut à gauche, les objets à emmener pour les quêtes de la carte : clés, objets à poser, armes. La flèche à gauche les replie. Un « + » signale que d'autres objets conviennent.
- Barre du haut : la carte, « Affichage », « Tableau de bord », « Verrouiller », ⟳, ⚙ et la croix. Quand la fenêtre est étroite, les libellés deviennent des symboles.
- Une quête à plusieurs endroits a un numéro et un nom court par endroit, sur la carte comme dans la liste. Les points d'un même objectif ont le même numéro. Zoomer fait apparaître les noms qui manquent de place.
- Masquer une quête : « Masquer de la carte », au clic droit ou dans son menu « … ». Elle n'est plus sur la carte ni dans les objets à emmener ; elle reste estompée dans la liste de la carte, où son œil barré la remet.
- N'en montrer qu'une : « Ne montrer qu'elle », au clic droit sur la quête, sur la carte ou dans le tableau de bord. Un viseur doré la signale. Ses points et ses objets restent seuls ; un clic sur ce viseur, ou « Montrer toutes les quêtes », remet les autres. Elles reviennent aussi quand la quête est terminée.
- ⟳ resynchronise : progression TarkovTracker, carte de la partie et extractions.
- **Affichage** : un panneau de cases à image, à allumer ou éteindre d'un clic. `Échap` le ferme.
  - Plan ou satellite, quêtes montrées, opacité.
  - Sorties (PMC, Scav, communes, transits) et lieux (portes à clé, leviers, dangers, apparitions).
  - Dans le Labyrinthe, les apparitions PMC, les portes à clé, les leviers et les dangers s'allument à chaque arrivée sur la carte. Les éteindre ne vaut que jusqu'à la prochaine arrivée, et ne change rien aux autres cartes. Survoler une apparition PMC montre en images comment sortir de sa chambre : la pièce, chaque étape et les endroits où chercher l'objet, d'après les photos du wiki, éclaircies. Un clic garde la fiche à l'écran, où les photos s'agrandissent, et marque les points possibles sur la carte.
  - Boss, avec leur chance d'apparition selon le mode PvP ou PvE ; au survol, de jour et de nuit quand elle change. Un clic montre où ils apparaissent : portrait et chance dans chaque zone, points connus et rayon qui les contient.
  - Conteneurs (caches, sacs, caisses d'armes, coffres…), tous éteints au départ ; le nom s'affiche au survol. Survoler une cache sur la carte montre sa photo du wiki, un clic l'ouvre dans une petite fenêtre, sur Douanes, Phare, Littoral, Rues et Bois ; quelques caches de Douanes, trop proches les unes des autres pour être sûr, n'en ont pas.
- **Verrouillée**, la fenêtre ne bouge plus et n'a plus de barre, mais la carte reste utilisable ; le cadenas en haut à droite la déverrouille. Une option des réglages laisse en plus passer la souris à travers.
- **Compteurs** : « - » et « + » sous les objectifs à répéter. Les clics sont regroupés, puis envoyés après 4 secondes.
- Les objets nécessaires, avec leur icône, sont aussi dans la bulle des marqueurs et sous chaque objectif.

Quand une quête demande une extraction précise ou un transit, cette étape a son point sur la carte, comme les autres.

Sur la carte, la fiche d'une quête ne montre que les étapes de cette carte ; les autres (autre carte, remise à un marchand) sont dans le tiroir « Étapes hors de cette carte ».

### Étapes terminées en jeu

Un seul réglage, « Suivi automatique des quêtes », dans « Réglages », « Suivi automatique » : quêtes prises, rendues ou échouées, étapes terminées et lieux visités. Actif par défaut. Le bouton « Tester » mesure le temps d'une lecture sur ce PC.

- Pendant une partie, la notification « Objectif secondaire terminé : … », en bas à droite du jeu, est lue et l'étape validée, ou mise en attente s'il faut encore s'extraire.
- Le jeu donne le nom de la quête, pas l'étape. Si plusieurs peuvent convenir, une position récente (capture d'écran du jeu) les départage ; sinon, rien n'est validé, et le résumé de fin de partie met cette quête en tête pour cocher la bonne étape.
- La carte ne doit pas recouvrir la notification.

### Quêtes prises ou rendues hors partie

Quand les journaux du jeu annoncent une quête prise, terminée ou échouée hors partie, un résumé s'affiche une douzaine de secondes en bas à droite du jeu : étapes, cartes et objets à emmener pour une quête prise ; gains et quêtes ouvertes pour une quête terminée. Au-delà de deux quêtes à la fois, seuls leurs noms sont donnés. Il laisse passer la souris et s'efface seul. Désactivable dans « Suivi automatique ».

### Résumé de fin de partie

Quand les journaux du jeu annoncent la fin d'une partie, le tableau de bord affiche un résumé (voir plus bas), ce qui était en attente, ce qui a été validé pendant la partie, et ce qui restait à faire sur la carte. Dès que l'écran de résultat du jeu est lu, tout est validé ou non selon l'issue, sans rien demander :

- Cocher ou décocher une étape la change aussitôt.
- « Non, mort » ou « Non, extrait », dans la barre du bas, corrige une issue mal lue. Changer le camp, PMC ou Scav, en tient compte aussi.

Si l'issue n'a pas été lue, cocher ce qui a été fait, puis répondre à « Sortie réussie ? » :

- **Oui, extrait** : tout ce qui est coché est validé.
- **Non, mort** : seul ce qui reste acquis sans s'extraire est validé, parmi ce qui est coché.
- **Plus tard** : rien ne change, ce qui est en attente le reste.

La question reste aussi posée pour « Touriste », qui suffit à certaines étapes et pas à d'autres. Si l'issue est lue sans savoir si la partie était en PMC ou en Scav, il reste à cliquer sur « Valider ».

Si le jeu se ferme en pleine partie, celle-ci est considérée comme finie. Si l'outil la croit encore en cours, « Partie terminée », dans « Réglages », « Application », ou dans le tableau de bord quand une étape attend, la clôt.

Les éliminations et les statistiques sont à droite des quêtes. Le résumé ne passe pas devant le jeu. Réglable dans « Suivi automatique ».

### Résumé et historique des parties

- **PMC ou Scav** : déduit de ce que le jeu demande à ses serveurs avant la partie (le prix de l'assurance, jamais en Scav), du personnage nommé par les serveurs en ligne, et des extractions lues à l'écran : une seule sortie propre à un camp suffit. En cas d'erreur, choisir l'autre camp dans le rapport. En Scav, aucune étape de quête n'est validée, et la carte cache les extractions des PMC et montre celles des Scavs, même si leur case est décochée.
- **Écrans de fin** : les journaux ne disent ni l'issue ni les éliminations. L'outil lit donc à l'écran le résultat, la liste d'éliminations et les statistiques, pendant qu'ils sont affichés dans le jeu. Une à deux secondes sur chacun suffisent ; un écran passé trop vite manque simplement au résumé. Si la liste d'éliminations ou les statistiques dépassent l'écran, les faire défiler pour tout avoir. Le jeu cache le nom des PMC tués (« ??? »). Désactivable dans les réglages.
- **Boss et gardes** : la liste dit de quel boss un garde dépend (« Garde de Reshala »), et nomme les raiders, renégats, soldats RUAF et cultistes. Un clic sur la ligne ouvre leur fiche. Le jeu donne le rôle, le nom désigne le boss, d'après les listes du wiki ; si un nom convient à plusieurs, la carte de la partie tranche. Un nom inconnu reste « Garde », sans boss. Les parties déjà enregistrées en profitent aussi.
- **Frise** : sous les chiffres clés, chaque case est une élimination, à sa minute : casque doré pour un PMC, cagoule claire pour un Scav, lunette pour un tireur d'élite, et le visage des boss (bord rouge), des gardes (celui de leur boss, bord violet et bouclier) et des groupes spéciaux (bord bleu). L'issue est au bout de la ligne. Le détail s'affiche au survol, et la ligne du tableau s'éclaire, comme dans l'autre sens ; un clic sur un boss, un garde ou un groupe ouvre sa fiche. Dans le tableau, un crâne marque les tirs dans la tête.
- **Historique** : « Personnage », « Parties ». Taux de survie, durée moyenne et éliminations, en tout ou par camp ; un clic sur une partie montre son détail. Les parties jouées sans l'outil sont reprises des journaux encore présents dans le dossier du jeu, avec leur date, leur carte, leur camp et leur durée. Leur issue et leurs éliminations n'y sont pas écrites : l'issue peut être choisie à la main dans le détail de la partie. Les 1000 dernières parties sont gardées.

## Extractions de la partie

En début de partie, le jeu liste les extractions en haut à droite. L'outil lit cette liste à l'écran et ne montre plus que celles-là ; « Extractions de la partie » en bas à droite les remontre toutes. La carte ne doit pas couvrir la liste. Si elle n'a pas été vue : ⟳, puis deux fois `O` dans le jeu. L'image n'est ni enregistrée ni envoyée. Désactivable dans les réglages.

Le **temps restant** est lu au même moment, puis affiché en haut à droite de la carte, même quand elle est verrouillée : doré sous dix minutes, rouge sous cinq. Il n'apparaît qu'après deux lectures qui s'accordent. S'il manque ou semble faux : ⟳, puis deux fois `O` dans le jeu.

## Position du joueur

Appuyer sur la touche de capture d'écran **du jeu** (à vérifier dans ses réglages) : une flèche montre la position et la direction du regard, au bon étage, et les points précédents dessinent le trajet. Le jeu écrit ces informations dans le nom du fichier ; l'image n'est pas ouverte et l'outil n'appuie jamais sur une touche à la place du joueur.

La capture va ensuite à la corbeille. Seules sont concernées celles prises pendant que l'outil tourne et dont le nom contient une position. Les deux options se désactivent dans la page « Réglages ».

« Effacer le trajet », au clic droit sur la carte, repart de zéro. Le trajet s'efface aussi au chargement de chaque partie.

Une capture prise dans la zone d'un lieu à visiter valide cet objectif, si la quête est prise et la partie en cours. Un bouton « Annuler », dans le tableau de bord, permet de revenir en arrière. S'il faut aussi s'extraire, ou tout faire en une partie, l'objectif attend la fin de la partie. Réglable dans « Suivi automatique ».

### End of the Line

Les six étages ont un plan à plat : dépôt ferroviaire, passerelles, laboratoires, niveaux 03, 02 et 01, avec murs, portes, escaliers (en jaune), wagons et véhicules. Il est dessiné par [Tarkov Map Pro](https://tarkovmappro.com/maps/end-of-the-line/) (CC BY-NC-SA 4.0), téléchargé à la première ouverture de la carte puis gardé, et recoloré par l'outil. Le nom des salles des laboratoires, et celles où peut se trouver un serveur NODE-3, sont ajoutés par l'outil, à un ou deux mètres près.

Sans connexion à la première ouverture, un plan plus simple, des laboratoires seulement, le remplace. Les caisses et portes à cadenas tiennent lieu de conteneurs, pas encore publiés. Le fond et les conteneurs de tarkov.dev prendront la place tout seuls dès leur parution.

La ligne de quêtes qui l'ouvre, « The Guiding Hand », est chez Jaeger dans la page « Quêtes », avec les cinq quêtes qui la suivent chez les autres marchands. « Débloquer cette carte », en tête de la liste de la carte, montre l'arbre à suivre. Tarkov.dev ne les publie pas encore : elles sont décrites d'après le wiki, avec des points approximatifs, et les journaux ne les suivent pas. Les marquer à la main, ou lancer une lecture du jeu. L'avancement passera aux vraies quêtes dès leur parution.

### Temps de trajet

Au survol d'une sortie ou d'un point de quête : la distance, puis le temps estimé en marche et en course, d'après la dernière position. Pour une sortie, si le temps restant de la partie a été lu, un avertissement s'affiche quand elle est trop loin ou qu'il resterait moins de trois minutes.

La vitesse se mesure une fois par mode de jeu, dans « Réglages », « Trajets » : cliquer sur « Mesurer », puis suivre ce qu'affiche la carte, en bas à droite. Il faut deux captures du jeu en marchant, puis deux en courant, en ligne droite et sur terrain plat. La Force, le poids et l'équipement du moment sont ainsi compris dans la mesure.

- **Force** : à régler avant de mesurer. Montée ensuite, elle accélère les estimations sans refaire la mesure.
- **Endurance** : ne change pas la vitesse, mais la durée d'une course. À bout de souffle, l'estimation compte la marche nécessaire pour récupérer.
- **Marge pour les détours** : les distances sont à vol d'oiseau, 30 % leur sont ajoutés par défaut.

Ce sont des estimations : relief, blessures et surcharge ne sont pas comptés.

### Sorties sur la carte

Chaque extraction ou transit a son icône : porte, double flèche pour un transit, véhicule, train, fusée verte, ou deux personnages quand il faut un PMC et un Scav. Au survol : nom complet, distance si la position est connue, conditions (prix, clé, équipement interdit…) et photo du lieu, d'après le wiki. Un clic agrandit la photo.

Les sorties affichées mais hors de la vue sont signalées au bord de la carte par leur icône, dans leur direction, avec leur distance si la position est connue. Un clic sur le repère y amène la carte.

L'onglet « Carte » des réglages règle le nom des sorties sur la carte (aucun, court, complet) et celui des repères au bord (distance seule, avec le nom court ou complet).

## Images du wiki

Dans le dossier d'une quête, les images de sa page s'affichent avec leurs légendes (en anglais) ; un clic les ouvre en grand, les flèches passent de l'une à l'autre.

Sur la carte, « Images du wiki » ouvre ou ferme la liste des images de sa page, avec leurs légendes (en anglais). Survoler une légende affiche l'image ; un clic la garde ouverte dans une petite fenêtre.

## Quêtes suivies dans le jeu

Quand une quête est prise, rendue ou échouée, le jeu l'écrit dans ses journaux : l'outil met le profil à jour, même pour ce qui s'est passé pendant qu'il était fermé. Les objectifs faits en cours de partie n'y figurent pas et restent à cocher.

## Carte de la partie en cours

La carte s'ouvre sur le bon lieu dès que le jeu commence à la charger. L'outil lit pour cela les journaux que le jeu écrit dans son dossier `Logs`. S'il ne trouve pas le dossier du jeu, l'indiquer dans la page « Réglages ».

## Nouveautés

Au premier lancement d'une nouvelle version, une page dit ce qui a changé : nouveau, amélioré ou corrigé, une phrase par point, avec toutes les versions sautées depuis la dernière vue. « Continuer » ou Échap la ferme. Elle se rouvre dans les réglages, « Application », « Nouveautés ».

## Rapport de fonctionnement

« Réglages », « Application », « Créer le rapport » réunit dans un `.zip`, posé sur le Bureau, de quoi comprendre un problème sur un autre PC. L'outil ne l'envoie à personne.

- `resume.txt`, à lire en premier : version, Windows, écran, état de chaque partie de l'outil, derniers échecs, nombre de lectures par sujet.
- `journal/` : ce qui s'est passé dans l'outil, et tout texte lu à l'écran, avec l'heure. Il est tenu en continu dans le dossier de l'outil, 8 Mo au plus ; aucune image n'y est gardée.
- `quetes.txt` : état de chaque quête, et ce qui la bloque.
- `profils/`, `reglages.json`, `jeu/` : progression des deux modes et copies récentes, réglages, lignes utiles des journaux du jeu.

Retirés : tokens TarkovTracker, nom du compte Windows, adresse IP, identifiants de personnage. Les parties jouées et les pseudonymes lus sur les écrans de fin y sont.

## TarkovTracker (facultatif)

Un token sert à vérifier la lecture de l'écran avec la progression du site, puis à y recopier les quêtes et objectifs changés dans l'outil. Le site n'est pas relu ensuite : un changement fait là-bas demande une nouvelle lecture. Le niveau du joueur et les marchands ne sont pas envoyés.

Dans les réglages de tarkovtracker.org, créer un token avec le droit de lecture (GP), et d'écriture (WP) pour l'envoi. Le coller dans les réglages. Il y a un token par mode de jeu.

Le token est enregistré en clair dans `%LOCALAPPDATA%\TarkovRaidbook\settings.json` et n'est envoyé qu'à `api.tarkovtracker.org`.
