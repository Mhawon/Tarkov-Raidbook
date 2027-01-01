# Tarkov Raidbook

**English** · [Français](README.fr.md)

Your raid book for *Escape from Tarkov*: maps on top of the game, quests in the right place, items to gather, and progress that keeps itself up to date. PvP and PvE.

![Customs map with active quests](docs/images/map.webp)

The tool does not touch the game: no memory reading, no injection. It reads the screen, the game's log files and the names of its screenshots. [Details and limits](#safety-and-limits).

## What it does

- **Map**: every tarkov.dev map, floor by floor, drawn or satellite. Extracts, transits, bosses, locked doors, stashes and quest objectives, all filterable. It opens on the right location when a raid loads.
- **Quests**: by trader or by map, with objectives, location pictures, items to bring, rewards and the prerequisite tree.
- **Story**: chapters and their steps, read from the screen as you open each chapter in the game, with the wiki guide.
- **Automatic tracking**: quests you accept, hand in or fail are picked up from the game's logs, and completed steps from its on-screen notifications. What needed an extraction is completed or not from the end of raid screen. The map never asks anything: doubts are left to the raid summary. Out of raid, a short summary shows each quest you take or hand in.
- **Extracts for this raid**: the list shown by the game is read from the screen, and only those stay on the map, along with the time left.
- **Travel times**: hovering an exit or a quest spot shows the distance and the estimated time, walking and running, from the measured speed of the character.
- **Raid summary**: PMC or Scav is detected, and the game's end screens are read: outcome, kills, experience, statistics. A timeline shows who was killed and when. Every raid goes into a history with your survival rate.
- **End of the Line**: all six levels as flat plans with walls, doors and stairs, named laboratory rooms, exits, spawns and bosses.
- **Position**: press the game's own screenshot key to see where you are, which way you face and your trail.
- **Right click**: on a quest, a map marker, an item or a raid, a menu holds the less common actions (show only one quest, hide it, its tree, its wiki page…).
- **Encyclopedia**: items sorted by category, and one page per boss with health and armor for each body part, the best ammo to use, equipment and spawns. For a key, its door, what is behind it, where to find it, its price and related quests.
- **Ammo, armor and grenades compared**: by caliber or type, with the chance to pierce each armor class, and what can be bought at the current trader levels.
- **In-game prices** (optional): inspect an item to see, on top of the game, what it is worth to traders and on the flea market.
- **Market**: 48-hour rises and falls, deals, watched items with a curve and a price alert, quest costs.
- **Hideout**: the level of every station, read in the game when you open the hideout, and what the next one needs.
- **Cultists**: the special recipes of the hideout circle, with the worth of items given and received, and the cheapest 14-hour sacrifices at current prices.
- **Needs**: everything to gather for current and upcoming quests.

| Quests | Encyclopedia |
|---|---|
| ![Quest page](docs/images/quests.webp) | ![Keycard page](docs/images/items.webp) |
| **Needs** | **First launch** |
| ![Items to gather](docs/images/needs.webp) | ![Checking the profile](docs/images/setup.webp) |

The interface is available in English and French; these screenshots are in French.

![Story chapter](docs/images/story.webp)

![Ammo table](docs/images/ammo.webp)

![Boss page](docs/images/boss.webp)

![Market page](docs/images/market.webp)

![Hideout page](docs/images/hideout.webp)

![Cultists page](docs/images/cultists.webp)

![Raid report](docs/images/report.webp)

![Price of an inspected item](docs/images/price.webp)

## Installation

1. Get `tarkov-raidbook.exe` from the [latest release](../../releases/latest). It is a single file, nothing to install. 64-bit Windows.
2. Run it. It is not signed: if SmartScreen shows up, click **More info**, then **Run anyway**.
3. Set the game to **borderless windowed**: in exclusive full screen, Windows shows nothing on top.

On first launch, pick **PvP or PvE**, then open your task lists in the game: the tool reads your progress on screen and checks it against the logs. Nothing is saved before the final check.

## Controls

| Action | Control |
|---|---|
| Show or hide the map | `F3` (configurable) |
| Lock or unlock the window | `F4` (configurable) or the padlock |
| Hide or show the prices | `F2` (configurable), once the option is on |
| Zoom, move | mouse wheel, drag |
| Change floor | `Page Up` / `Page Down` or the buttons on the right |
| Fold the quest list | `Q` |

Everything else is in the **[full guide](docs/guide.fr.md)** (in French).

## Updates

The tool looks for a new version in the public GitHub repository's releases, at launch and then every 6 hours, and offers to install it, with what is new in every version you skipped. The first time the new version starts, a page sums them up point by point. Nothing is installed without a click, or during a raid. The file is verified, and your profiles and settings are kept; if the new version does not start, the old one is put back. You can turn the check off in the settings, under "Application".

## Safety and limits

- The tool does not access the game's process. It never simulates a key press.
- Battlestate Games approves no third-party overlay: use it at your own risk.
- Screen images are neither saved nor sent.
- Profiles and settings stay on your PC, in `%LOCALAPPDATA%\TarkovRaidbook`. The optional TarkovTracker token is stored there in plain text and is only sent to TarkovTracker.

## Reporting a problem

"Settings", "Application", "Create the report" puts a `.zip` on the Desktop, for you to send: tool log, texts read on screen, errors, settings, quests and raids. The TarkovTracker token, the Windows account name and the character identifiers are removed; nicknames read on the end of raid screens stay in it.

## Building

```sh
scripts/build.sh
```

Runs the checks and tests, puts the Windows `.exe` in `dist/`, then cleans up (`--keep` leaves `target/` in place for faster rebuilds). It needs rustup, which installs the Rust version set in `rust-toolchain.toml`, Python 3 and mingw-w64.

## Credits and licence

Data and maps: [tarkov.dev](https://tarkov.dev), Shebuka and [Tarkov Map Pro](https://tarkovmappro.com) (End of the Line). Pictures and texts: [Escape from Tarkov Wiki](https://escapefromtarkov.fandom.com). Progress: [TarkovTracker](https://tarkovtracker.org).

Code under the [MIT licence](LICENSE). Maps and wiki pictures have their own non-commercial licence: see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Escape from Tarkov is a trademark of Battlestate Games. This project is not affiliated with it.
