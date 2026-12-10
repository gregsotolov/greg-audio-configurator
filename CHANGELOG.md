# Changelog

## 0.1.2

- Devices page: a play button on each playback device sounds the chime on that device,
  even when it isn't the default.
- Command line: `--test-sound <device id>` does the same; `--quit` closes the running app.
- `scripts\install.ps1` now closes a running copy before updating it.
- Double-clicking the tray icon opens the main window. Middle-click still moves to the
  next preset.

## 0.1.1

- Adds a Start menu shortcut so the app can be found by searching (Settings: Show in the
  Start menu).
- Pins the tray icon to the taskbar once, instead of leaving it in the overflow menu.
- Windows restarts the app if it crashes or hangs.
- `scripts\install.ps1` installs or updates it in `%LOCALAPPDATA%\Programs` and starts it.

## 0.1.0

First release.

- Presets for default output, input and communications devices, with volume and mute,
  and ordered backup devices for when the first choice isn't connected.
- Tray icon with a quick switcher flyout, menu, middle-click and double-click cycling, and
  a coloured badge for the active preset.
- Global hotkeys per preset, plus next and previous preset.
- Live device list with set default, set communications, volume and mute.
- Rules that apply a preset when a device connects or disconnects, and an optional
  preset on startup.
- Windows notification and chime when a preset is applied.
- Start with Windows (on by default), light and dark theme, portable mode.
- Command line: `--apply`, `--next`, `--prev`, `--flyout`, `--show`, `--minimized`, `--list`.
