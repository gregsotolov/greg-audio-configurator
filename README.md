# Greg Audio Configurator

A small, fast Windows 11 tray app for switching your default speakers, microphone and
communication devices with **presets**: one click on the tray icon, one hotkey, or
automatically when you plug a device in.

- **Presets** remember your output, input and communications devices, with optional
  volume and mute for each. Every slot takes an ordered list of devices, so if your
  headset isn't connected the next device in the list is used instead.
- **Quick switcher.** Left-click the tray icon for a flyout with your presets and the
  current output and input, with volume sliders.
- **Hotkeys.** Give each preset its own hotkey (by default `Ctrl+Alt+1` to `Ctrl+Alt+8`).
  `Ctrl+Alt+0` moves to the next preset and `Ctrl+Alt+9` to the previous one. They work in
  every app, including full-screen games.
- **Tray icon.** Middle-click to cycle presets; double-click to open the main window. A coloured dot on the icon
  shows the active preset, and the tooltip names it.
- **Rules.** "When my headset connects, apply Gaming; when it disconnects, apply
  Speakers." You can also apply a preset when the app starts.
- **Live device list** with Set default, Set communications, volume and mute for every
  device, and a play button that sounds a test chime on that device.
- **Confirmation** through a Windows notification and a short chime on the new output.
  Both can be turned off.
- Follows Windows' light or dark theme and your accent colour.
- One portable `.exe`, with no installer and no runtime to install.

## Performance

Measured on Windows 11 with 35 audio endpoints, release build:

| | |
|---|---|
| Launch to tray icon | about 60 ms |
| Applying a preset | 1 to 40 ms (roles that are already set are skipped) |
| Memory in the tray | about 3 MB private (15 MB working set) |
| Memory with the window open | about 70 to 80 MB extra, mostly the graphics driver, freed when it closes |
| CPU while idle | 0 (no polling; everything is event driven) |
| Exe size | about 5.6 MB |

The window runs in a second copy of the exe that is started when you open it and exits
90 seconds after you close it. Graphics drivers keep their memory (80 MB or more on
NVIDIA) for as long as a process lives once it has drawn a window, so this is what keeps
the tray app at a few megabytes. Opening the window from cold takes about 0.3 seconds;
reopening it within 90 seconds is instant.

## Install

1. Build it (below) or download `GregAudioConfigurator.exe` from the Releases page.
2. Run `.\scripts\install.ps1` (or `.\scripts\install.ps1 -Source path\to\GregAudioConfigurator.exe`
   for a download). It copies the exe to `%LOCALAPPDATA%\Programs\GregAudioConfigurator\`
   and starts it in the tray, closing a running copy first, so the same command updates it.
   You can also put the exe anywhere and run it yourself.
3. On first run it creates a **Current setup** preset from the devices you're using now.

From then on it stays available:

- **Start menu:** it adds a *Greg Audio Configurator* shortcut, so searching "greg audio"
  finds it. If you move the exe, the shortcut follows the next time it runs.
- **Starts with Windows**, straight into the tray.
- **Tray icon on the taskbar:** Windows 11 hides new tray icons behind the ^ arrow; the app
  pins its own icon once. If you hide it again in Settings, Personalization, Taskbar, it
  stays hidden.
- **Restarts after a crash:** Windows relaunches it if it ever crashes or hangs.
- Closing the window only hides it. The app ends only when you choose **Quit** in the tray
  menu.

Each of the first two can be turned off in Settings.

Windows SmartScreen may warn about an unsigned app the first time. Choose **More info**,
then **Run anyway**.

## Use

| Action | Result |
|---|---|
| Left-click the tray icon | Quick switcher (or the menu, if you choose that in Settings) |
| Right-click the tray icon | Menu: presets, next preset, open, start with Windows, quit |
| Double-click the tray icon | Open the main window |
| Middle-click the tray icon | Next preset |
| A preset's hotkey | Apply that preset |
| `Ctrl+Alt+0` / `Ctrl+Alt+9` | Next / previous preset |

Closing the window hides it to the tray. Quit from the tray menu.

### Command line

```
GregAudioConfigurator.exe --apply "Gaming"
GregAudioConfigurator.exe --next
GregAudioConfigurator.exe --prev
GregAudioConfigurator.exe --flyout
GregAudioConfigurator.exe --show [presets|devices|rules|settings]
GregAudioConfigurator.exe --minimized
GregAudioConfigurator.exe --list
GregAudioConfigurator.exe --test-sound "<device id from --list>"
GregAudioConfigurator.exe --quit
```

When the app is already running, these commands are passed to it, so they work well for
desktop shortcuts or a Stream Deck. `--list` prints every audio device and its id.

## Where settings live

`%APPDATA%\GregAudioConfigurator\config.json` holds your presets, rules and settings,
next to a backup (`config.json.bak`) and a log (`log.txt`). For a fully portable setup,
put a `config.json` next to the exe; the app then uses that folder instead.

To remove the app completely: untick **Start with Windows** and **Show in the Start menu**,
quit, then delete the exe and the `%APPDATA%\GregAudioConfigurator` folder.

## Build

Requires Rust (stable, MSVC toolchain) and the Visual Studio C++ build tools.

```
cargo build --release
```

The exe is `target\release\GregAudioConfigurator.exe`. `cargo test` runs the unit tests
for the preset engine, rules, config and hotkey parsing.

## How it works

- **Rust** with [egui](https://github.com/emilk/egui) (through eframe, OpenGL renderer) for
  the window, [tray-icon](https://github.com/tauri-apps/tray-icon) for the tray, and
  [global-hotkey](https://github.com/tauri-apps/global-hotkey) for hotkeys.
- Devices, volumes and change notifications use Windows Core Audio through Microsoft's
  [`windows`](https://github.com/microsoft/windows-rs) crate.
- Changing the default device uses `IPolicyConfig`, the interface Windows' own Sound
  settings use. It is undocumented but has been stable since Windows 7, and tools such as
  SoundSwitch and EarTrumpet rely on it. It lives in a single file,
  `src/audio/policy_config.rs`.
- The tray process has an audio service thread that owns all COM objects and the config,
  and a shell thread for the tray icon and hotkeys. Switching never waits on the window.
- The window process (`--ui-host`, started by the tray process) receives state snapshots
  on stdin and sends commands back on stdout as JSON lines (`src/ipc.rs`).

The original build plan is in [`docs/plan.html`](docs/plan.html).

## License

[MIT](LICENSE)
