# Tarkov Raidbook

[English](README.md) · **Français**

Le carnet de raid pour *Escape from Tarkov* : cartes par-dessus le jeu, quêtes au bon endroit, objets à réunir, et une progression qui se met à jour toute seule. PvP et PvE.

![Carte de Douanes avec les quêtes en cours](docs/images/map.webp)

L'outil ne touche pas au jeu : ni lecture mémoire, ni injection. Il lit l'écran, les journaux du jeu et le nom des captures. [Détails et limites](#sécurité-et-limites).

## Ce qu'il fait

- **Carte** : toutes les cartes de tarkov.dev, par étage, en plan ou en satellite. Extractions, transits, boss, portes à clé, caches et objectifs de quête, à filtrer. Elle s'ouvre sur le bon lieu quand une partie se charge.
- **Quêtes** : par marchand, avec objectifs, images de repérage, objets à emmener, récompenses et arbre des prérequis.
- **Suivi automatique** : les quêtes prises, rendues ou échouées sont reprises des journaux du jeu.
- **Extractions de la partie** : la liste affichée par le jeu est lue à l'écran, et seules celles-là restent sur la carte.
- **Position** : la touche de capture d'écran du jeu suffit à se situer, avec la direction et le trajet.
- **Objets** : pour une clé, sa porte, ce qu'il y a derrière, où la trouver, son prix et les quêtes liées.
- **Besoins** : tout ce qu'il faut réunir pour les quêtes en cours et à venir.

| Quêtes | Objets |
|---|---|
| ![Dossier d'une quête](docs/images/quests.webp) | ![Fiche de la clé RB-VO](docs/images/items.webp) |
| **Besoins** | **Premier lancement** |
| ![Objets à réunir](docs/images/needs.webp) | ![Vérification du profil](docs/images/setup.webp) |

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
| Zoomer, déplacer | molette, glisser |
| Changer d'étage | `Page préc.` / `Page suiv.` ou les boutons à droite |
| Replier la liste des quêtes | `Q` |

Tout le reste est dans le **[guide complet](docs/guide.fr.md)**.

## Mises à jour

L'outil cherche une nouvelle version dans les releases du dépôt GitHub public, au lancement puis toutes les 6 heures, et propose de l'installer. Rien n'est installé sans un clic ni pendant une partie. Le fichier est vérifié, et les profils et réglages sont gardés. La recherche se désactive dans les réglages, « Application ».

## Sécurité et limites

- L'outil n'accède pas au processus du jeu. Il ne simule aucune touche.
- Aucun overlay tiers n'est approuvé par Battlestate Games : son usage reste aux risques de l'utilisateur.
- Les images de l'écran ne sont ni enregistrées ni envoyées.
- Profils et réglages restent sur le PC, dans `%LOCALAPPDATA%\TarkovRaidbook`. Le token TarkovTracker, facultatif, y est en clair et n'est envoyé qu'à TarkovTracker.
- Les textes du wiki sont en grande partie en anglais.

## Compiler

```sh
scripts/build.sh
```

Contrôles, tests, `.exe` Windows dans `dist/`, puis nettoyage (`--keep` pour garder `target/` et recompiler vite). Il faut Rust stable, la cible `x86_64-pc-windows-gnu` et mingw-w64.

## Crédits et licence

Données et cartes : [tarkov.dev](https://tarkov.dev) et Shebuka. Images et textes : [wiki Escape from Tarkov](https://escapefromtarkov.fandom.com). Progression : [TarkovTracker](https://tarkovtracker.org).

Code sous [licence MIT](LICENSE). Les cartes et les images du wiki ont la leur, non commerciale : voir [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Escape from Tarkov est une marque de Battlestate Games. Ce projet n'y est pas affilié.
