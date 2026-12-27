# Tarkov Raidbook

**English** · [Français](README.fr.md)

Your raid book for *Escape from Tarkov*: maps on top of the game, quests in the right place, items to gather, and progress that keeps itself up to date. PvP and PvE.

![Customs map with active quests](docs/images/map.webp)

The tool does not touch the game: no memory reading, no injection. It reads the screen, the game's log files and the names of its screenshots. [Details and limits](#safety-and-limits).

## What it does

- **Map**: every tarkov.dev map, floor by floor, drawn or satellite. Extracts, transits, bosses, locked doors, stashes and quest objectives, all filterable. It opens on the right location when a raid loads.
- **Quests**: by trader, with objectives, location pictures, items to bring, rewards and the prerequisite tree.
- **Automatic tracking**: quests you accept, hand in or fail are picked up from the game's logs.
- **Extracts for this raid**: the list shown by the game is read from the screen, and only those stay on the map.
- **Position**: press the game's own screenshot key to see where you are, which way you face and your trail.
- **Items**: for a key, its door, what is behind it, where to find it, its price and related quests.
- **Needs**: everything to gather for current and upcoming quests.

| Quests | Items |
|---|---|
| ![Quest page](docs/images/quests.webp) | ![RB-VO key page](docs/images/items.webp) |
| **Needs** | **First launch** |
| ![Items to gather](docs/images/needs.webp) | ![Checking the profile](docs/images/setup.webp) |

The interface is available in English and French; these screenshots are in French.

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
| Zoom, move | mouse wheel, drag |
| Change floor | `Page Up` / `Page Down` or the buttons on the right |
| Fold the quest list | `Q` |

Everything else is in the **[full guide](docs/guide.fr.md)** (in French).

## Updates

The tool looks for a new version in the public GitHub repository's releases, at launch and then every 6 hours, and offers to install it. Nothing is installed without a click, or during a raid. The file is verified, and your profiles and settings are kept. You can turn the check off in the settings, under "Application".

## Safety and limits

- The tool does not access the game's process. It never simulates a key press.
- Battlestate Games approves no third-party overlay: use it at your own risk.
- Screen images are neither saved nor sent.
- Profiles and settings stay on your PC, in `%LOCALAPPDATA%\TarkovRaidbook`. The optional TarkovTracker token is stored there in plain text and is only sent to TarkovTracker.

## Building

```sh
scripts/build.sh
```

Runs the checks and tests, puts the Windows `.exe` in `dist/`, then cleans up (`--keep` leaves `target/` in place for faster rebuilds). It needs stable Rust, the `x86_64-pc-windows-gnu` target and mingw-w64.

## Credits and licence

Data and maps: [tarkov.dev](https://tarkov.dev) and Shebuka. Pictures and texts: [Escape from Tarkov Wiki](https://escapefromtarkov.fandom.com). Progress: [TarkovTracker](https://tarkovtracker.org).

Code under the [MIT licence](LICENSE). Maps and wiki pictures have their own non-commercial licence: see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Escape from Tarkov is a trademark of Battlestate Games. This project is not affiliated with it.
