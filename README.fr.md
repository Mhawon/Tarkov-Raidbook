# Tarkov Raidbook

[English](README.md) · **Français**

Le carnet de raid pour *Escape from Tarkov* : cartes par-dessus le jeu, quêtes au bon endroit, objets à réunir, et une progression qui se met à jour toute seule. PvP et PvE.

![Carte de Douanes avec les quêtes en cours](docs/images/map.webp)

L'outil ne touche pas au jeu : ni lecture mémoire, ni injection. Il lit l'écran, les journaux du jeu et le nom des captures. [Détails et limites](#sécurité-et-limites).

## Ce qu'il fait

- **Carte** : toutes les cartes de tarkov.dev, par étage, en plan ou en satellite. Extractions, transits, boss, portes à clé, caches et objectifs de quête, à filtrer. Elle s'ouvre sur le bon lieu quand une partie se charge.
- **Quêtes** : par marchand ou par carte, avec objectifs, images de repérage, objets à emmener, récompenses et arbre des prérequis.
- **Histoire** : les chapitres et leurs étapes, relevés à l'écran en ouvrant chaque chapitre dans le jeu, avec le guide du wiki.
- **Suivi automatique** : les quêtes prises, rendues ou échouées sont reprises des journaux du jeu, et les étapes terminées de ses notifications à l'écran. Ce qui demandait une extraction est validé ou non d'après l'écran de fin de partie. La carte ne pose aucune question : les doutes vont dans le résumé de partie. Hors partie, un court résumé montre chaque quête prise ou rendue.
- **Extractions de la partie** : la liste affichée par le jeu est lue à l'écran, et seules celles-là restent sur la carte, avec le temps restant.
- **Temps de trajet** : au survol d'une sortie ou d'un point de quête, la distance et le temps estimé en marche et en course, d'après la vitesse mesurée du personnage.
- **Résumé de partie** : PMC ou Scav est reconnu, et les écrans de fin du jeu sont lus : issue, éliminations, expérience, statistiques. Une frise montre qui a été éliminé, et quand. Chaque partie rejoint un historique, avec le taux de survie.
- **End of the Line** : les six niveaux en plan à plat, avec murs, portes et escaliers, le nom des salles des laboratoires, les sorties, les apparitions et les boss.
- **Position** : la touche de capture d'écran du jeu suffit à se situer, avec la direction et le trajet.
- **Clic droit** : sur une quête, un repère de la carte, un objet ou une partie, un menu donne les actions rares (ne montrer qu'une quête, la masquer, son arbre, sa page du wiki…).
- **Encyclopédie** : les objets rangés par catégorie, et une fiche par boss avec la santé et la protection de chaque partie du corps, les meilleures balles, l'équipement et les apparitions. Pour une clé, sa porte, ce qu'il y a derrière, où la trouver, son prix et les quêtes liées.
- **Munitions, protections et grenades comparées** : par calibre ou par type, avec la chance de percer chaque classe de protection, et ce qui s'achète au niveau actuel des marchands.
- **Prix en jeu** (en option) : inspecter un objet affiche par-dessus le jeu ce qu'il vaut chez les marchands et au marché.
- **Marché** : hausses et baisses sur 48 heures, bonnes affaires, objets suivis avec courbe et alerte de prix, coût des quêtes.
- **Planque** : le niveau de chaque construction, lu dans le jeu en ouvrant la planque, et ce qu'il faut réunir pour le suivant.
- **Cultistes** : les recettes spéciales du cercle de la planque, avec ce que valent les objets donnés et reçus, et les sacrifices de 14 heures les moins chers aux prix du moment.
- **Besoins** : tout ce qu'il faut réunir pour les quêtes en cours et à venir.

| Quêtes | Encyclopédie |
|---|---|
| ![Dossier d'une quête](docs/images/quests.webp) | ![Fiche d'une carte d'accès](docs/images/items.webp) |
| **Besoins** | **Premier lancement** |
| ![Objets à réunir](docs/images/needs.webp) | ![Vérification du profil](docs/images/setup.webp) |

![Chapitre de l'histoire](docs/images/story.webp)

![Tableau des munitions](docs/images/ammo.webp)

![Fiche d'un boss](docs/images/boss.webp)

![Page Marché](docs/images/market.webp)

![Page Planque](docs/images/hideout.webp)

![Page Cultistes](docs/images/cultists.webp)

![Rapport de partie](docs/images/report.webp)

![Prix d'un objet inspecté](docs/images/price.webp)

## Installation

1. Télécharger `tarkov-raidbook.exe` depuis la [dernière version](../../releases/latest). Un seul fichier, rien à installer. Windows 64 bits.
2. Le lancer. Il n'est pas signé : si SmartScreen s'affiche, choisir **Informations complémentaires**, puis **Exécuter quand même**.
3. Mettre le jeu en **fenêtré sans bordure** : en plein écran exclusif, Windows n'affiche rien par-dessus.

Au premier lancement, choisir **PvP ou PvE**, puis ouvrir les listes de quêtes dans le jeu : l'outil lit la progression à l'écran et la vérifie avec les journaux. Rien n'est enregistré avant la vérification finale.

## Commandes

| Action | Commande |
|---|---|
| Afficher ou masquer la carte | `F3` (modifiable) |
| Verrouiller ou déverrouiller la fenêtre | `F4` (modifiable) ou le cadenas |
| Cacher ou remontrer les prix | `F2` (modifiable), une fois l'option activée |
| Zoomer, déplacer | molette, glisser |
| Changer d'étage | `Page préc.` / `Page suiv.` ou les boutons à droite |
| Replier la liste des quêtes | `Q` |

Tout le reste est dans le **[guide complet](docs/guide.fr.md)**.

## Mises à jour

L'outil cherche une nouvelle version dans les releases du dépôt GitHub public, au lancement puis toutes les 6 heures, et propose de l'installer, avec les nouveautés de toutes les versions sautées. Au premier lancement de la nouvelle version, une page les résume point par point. Rien n'est installé sans un clic ni pendant une partie. Le fichier est vérifié, et les profils et réglages sont gardés ; si la nouvelle version ne démarre pas, l'ancienne est remise en place. La recherche se désactive dans les réglages, « Application ».

## Sécurité et limites

- L'outil n'accède pas au processus du jeu. Il ne simule aucune touche.
- Aucun overlay tiers n'est approuvé par Battlestate Games : son usage reste aux risques de l'utilisateur.
- Les images de l'écran ne sont ni enregistrées ni envoyées.
- Profils et réglages restent sur le PC, dans `%LOCALAPPDATA%\TarkovRaidbook`. Le token TarkovTracker, facultatif, y est en clair et n'est envoyé qu'à TarkovTracker.
- Les textes du wiki sont en grande partie en anglais.

## Signaler un problème

« Réglages », « Application », « Créer le rapport » pose un `.zip` sur le Bureau, à envoyer soi-même : journal de l'outil, textes lus à l'écran, erreurs, réglages, quêtes et parties. Le token TarkovTracker, le nom du compte Windows et les identifiants de personnage en sont retirés ; les pseudonymes lus sur les écrans de fin de partie y restent.

## Compiler

```sh
scripts/build.sh
```

Contrôles, tests, `.exe` Windows dans `dist/`, puis nettoyage (`--keep` pour garder `target/` et recompiler vite). Il faut rustup, qui installe la version de Rust fixée dans `rust-toolchain.toml`, Python 3 et mingw-w64.

## Crédits et licence

Données et cartes : [tarkov.dev](https://tarkov.dev), Shebuka et [Tarkov Map Pro](https://tarkovmappro.com) (End of the Line). Images et textes : [wiki Escape from Tarkov](https://escapefromtarkov.fandom.com). Progression : [TarkovTracker](https://tarkovtracker.org).

Code sous [licence MIT](LICENSE). Les cartes et les images du wiki ont la leur, non commerciale : voir [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Escape from Tarkov est une marque de Battlestate Games. Ce projet n'y est pas affilié.
