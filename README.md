<p align="center">
  <img src="docs/img/logo.png" alt="NGU Idle" width="100%">
</p>

# NGU Idle Rust Engine

Play NGU Idle in a resizable window, with a controller, on Windows, Linux and macOS.

This is a new engine for the game, written in Rust. It runs the original code of **your own copy** of NGU Idle, so the rules, the numbers and the saves are those of the real game.

**[Download the latest release](https://github.com/vallfrr/nguidle-rust/releases)**

| Version | For | Where |
|:--|:--|:--|
| **PC** | Windows, Linux, macOS | This page |
| **Web** | Your own server, then any browser, phone or tablet | [nguidle-web](https://github.com/vallfrr/nguidle-web) |
| **PS Vita** | A hacked PS Vita | [nguidle-vita](https://github.com/vallfrr/nguidle-vita) |

**On this page:** [What you need](#what-you-need) · [Install](#install) · [Saves](#saves) · [Controls](#controls) · [Status](#status) · [Problems](#problems) · [Build from source](#build-from-source)

## What you need

- [NGU Idle on Steam](https://store.steampowered.com/app/1147690/NGU_IDLE/) (free), version **1.260**. No other version works.
- About 250 MB of free space.

The **Windows** version of the game is needed, on every system. On Linux, install it with Steam and Proton. On a Mac, copy the `NGU IDLE` folder from a Windows PC, or install it with CrossOver.

## Install

| Download | System |
|:--|:--|
| `NGUIdleRustEngine-windows.exe` | Windows |
| `NGUIdleRustEngine-macos-app.zip` | macOS, Intel and Apple Silicon (double-click) |
| `NGUIdleRustEngine-macos` | macOS (terminal) |
| `NGUIdleRustEngine-linux-x86_64.AppImage` | Linux x86-64 (double-click) |
| `NGUIdleRustEngine-linux` | Linux x86-64 (terminal) |

### Windows

1. Install NGU Idle with Steam.
2. Run `NGUIdleRustEngine-windows.exe`. If Windows shows a blue warning, click **More info**, then **Run anyway**: the program is not signed.
3. Click **Find my game**, then **Use this game**. If nothing is found, click **Choose a folder** and select the `NGU IDLE` folder, the one with `NGUIdle.exe`.
4. Wait for the end of the preparation, then click **Play**.

It is done only once. The program installs itself and puts a shortcut on your desktop, so you can delete the file you downloaded.

<p align="center">
  <img src="docs/img/setup.png" alt="The setup window, with the game found on the computer" width="60%">
</p>

### macOS

The app is not signed by Apple, so the first launch needs one extra step.

1. Download `NGUIdleRustEngine-macos-app.zip`, open it, then double-click `NGUIdleRustEngine`.
2. macOS says it cannot verify the developer. Open **System Settings > Privacy & Security** and click **Open Anyway**. On older versions of macOS, right-click the app and choose **Open**.

From a terminal:

```sh
chmod +x NGUIdleRustEngine-macos
xattr -d com.apple.quarantine NGUIdleRustEngine-macos
./NGUIdleRustEngine-macos
```

### Linux

Download `NGUIdleRustEngine-linux-x86_64.AppImage`, allow it to run (right-click > Properties > Permissions > **Allow executing as program**), then double-click it.

From a terminal:

```sh
chmod +x NGUIdleRustEngine-linux
./NGUIdleRustEngine-linux
```

Then follow steps 3 and 4 of the Windows guide.

### Updating

Download the new version and run it once. It replaces the old one and keeps your saves.

### Uninstalling

Delete the desktop shortcut and the `NGUIdleRustEngine` folder (see [Saves](#saves) for its place). Your saves are inside: copy them first if you want to keep them.

## Saves

The game has an autosave and five numbered slots. They are normal NGU Idle saves, so you can move them between Steam, PC, web and PS Vita.

| System | Saves folder |
|:--|:--|
| Windows | `%LOCALAPPDATA%\NGUIdleRustEngine\saves` |
| Linux | `~/.local/share/NGUIdleRustEngine/saves` |
| macOS | `~/Library/Application Support/NGUIdleRustEngine/saves` |

The **Open saves folder** button of the save pages opens it.

### Bring your Steam save

1. Close both games.
2. Copy `NGUSaveSteam.txt` from `%USERPROFILE%\AppData\LocalLow\NGU Industries\NGU Idle` to the saves folder above. This replaces the current autosave, if there is one.
3. Start the game and choose **Load Autosave**.

To keep your current autosave, copy the file as `slots/slot-1.txt` instead (1 to 5, pick a free one) and open it with **Load Game**.

### Go back to Steam

In **Load Game**, select a save and click **Export Save**. The file goes to the `export` folder, next to your saves. In the Steam version, click **Load Game** and choose that file.

Time away counts from the last save, as in the original. Play one copy at a time: saves are not synchronised.

## Controls

The mouse and the keyboard work as in the original game.

<table>
<tr>
<td valign="top" width="50%">

### Keyboard

| Key | Action |
|:--|:--|
| **F11** | Fullscreen |
| **F1** | Move the selection with the arrows, or go back to the game's shortcuts |
| **Enter** | Press the selection (after F1) |
| **Escape** | Back (after F1) |

</td>
<td valign="top" width="50%">

### Controller

| Button | Action |
|:--|:--|
| **D-pad / left stick** | Move the selection |
| **A / Cross** | Press |
| **B / Circle** | Back |
| **Right stick** | Scroll |
| **L / R** | Previous / next menu |

</td>
</tr>
</table>

For a TV or a small screen, turn on **Console Mode** in Settings, page 2: everything gets larger and the controller works as on the PS Vita. Its buttons are listed in the [PS Vita guide](https://github.com/vallfrr/nguidle-vita#controls).

<table>
<tr>
<td width="50%"><img src="docs/img/yggdrasil.png" alt="The Yggdrasil page"></td>
<td width="50%"><img src="docs/img/adventure.png" alt="The Adventure page"></td>
</tr>
</table>

## Status

| Area | State |
|:--|:--|
| Game | Every menu works, on saves from a new game to Sadistic |
| Windows | Tested |
| Linux | The published files start and run, little tested beyond that |
| macOS | Built, never tried on a real Mac. Feedback is welcome |
| Controller | Every control can be reached |

### What is different from the original

- The window, the save pages and the controller support are new. Enlarged images are sharper.
- Steam is not connected: no cloud save. Achievements are kept in the game (**Info 'n Stuff > Achievements**) and do not unlock on your Steam account.
- On the web and PS Vita versions, two gains of time away are closer to what the running game gives: augments, and AutoAdvance in Basic Training. The PC keeps the original calculation.

## Problems

| Symptom | Fix |
|:--|:--|
| The game is not found | Click **Choose a folder** and select the `NGU IDLE` folder, not `NGUIdle_Data`. |
| "This is not the supported NGU Idle build" | You need version 1.260. In Steam, right-click the game > Properties > Installed Files > **Verify integrity**, then try again. |
| "UnityPlayer.dll is missing" | Select the whole `NGU IDLE` folder, or verify the files in Steam. |
| The window does not open on Linux | The program needs OpenGL. Update your graphics driver, and try it from a terminal to read the error. |
| The game closes by itself | Open an [issue](https://github.com/vallfrr/nguidle-rust/issues) with `NGUIdleRustEngine.log`, from the folder that contains `saves`. |

## Build from source

You do not need this to play. [CONTRIBUTING.md](CONTRIBUTING.md) explains the setup and the commands.

| To | Read |
|:--|:--|
| Understand the code | [Architecture](docs/ARCHITECTURE.md) and [code map](docs/CODEMAP.md) |
| Work on the engine | [Development guide](docs/DEV.md) and [tests](docs/TESTING.md) |
| Port the game to another system | [Porting guide](docs/PORTING.md) and [engine API](docs/ENGINE-API.md) |
| See how close it is to the original | [Fidelity](docs/FIDELITY.md) |

| Folder | Content |
|:--|:--|
| `clr/` | The engine: interpreter, scene, interface, rendering and input |
| `crates/` | The PC program, the setup window and the preparation of the game files |
| `assets/ui/` | Art of the added screens |
| `tools/` | Build, comparison and check scripts |
| `docs/` | Documentation |

## License

The code is under the **GNU General Public License v3.0**. See [LICENSE](LICENSE). It does not cover NGU Idle or its art.

## Legal

NGU Idle belongs to 4G (somethingggg). This project is not affiliated with or endorsed by 4G or Valve.

- The game is not included in this repository or in the downloads. Only a few of its interface images are, for the added screens: borders, buttons and a background. The port only works with your own copy of the game, and checks it before doing anything.
- Your original game folder is only read, never changed.
- The logo, the banner and the art in the screenshots belong to their authors.
- Please do not ask for game files in the issues.

## Credits

- **NGU Idle**: 4G (somethingggg), with most of the art by Musluk. If you like the game, support its author.
- **Port and engine**: [vallfrr](https://github.com/vallfrr), with AI tools for most of the code.
- **Testing**: the friends who play it and report what breaks.
