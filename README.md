# wdock

Windows 11 style dock for Linux on Wayland, built on [w11ui](https://github.com/xhkzeroone/w11ui) + egui.
KDE Plasma first, but it uses no KDE or Qt library: it is a `wlr-layer-shell` surface drawn with
EGL, and it follows windows through the compositor's own Wayland protocol.

| Compositor | Windows tracked through |
|---|---|
| KWin (Plasma 6) | `org_kde_plasma_window_management` |
| Sway, Hyprland, niri, Wayfire, labwc, river… | `zwlr_foreign_toplevel_manager_v1` |

GNOME (Mutter) has no layer-shell, so wdock does not run there.

- Pinned apps and running apps (grouped by their `.desktop` file), with a separator between them.
- Click: open the app; one window → raise it, or minimize it when it is already active; several
  windows → raise the last used, click again to cycle. Middle click: new window.
- Right click on an icon: its windows, New window, Pin / Unpin, Close. Right click on the bar:
  auto-hide, reserve space, show running apps, magnify, icon size, edit config, quit.
- Drag a pinned icon to reorder it. Icons magnify under the pointer; launching icons bounce until
  their window shows up; minimizing flies to the icon.
- Light / dark theme and accent colour from `kdeglobals`; fractional scaling.
- English and Vietnamese (`APP_LANG=vi`).

## Build, run, install

```sh
git clone --recursive https://github.com/xhkzeroone/wdock.git   # w11ui is a submodule
cd wdock
cargo run --release
./install.sh          # ~/.local/bin/wdock + autostart with the session
```

## Start menu and the Super key

`wdock --toggle-start` (or the D-Bus method `io.github.xhkzeroone.wdock.Dock.ToggleStart` on
`/Dock`) opens and closes the Start menu. On KDE Plasma `install.sh` binds the Meta key alone to it
(`kwinrc`, `[ModifierOnlyShortcuts]`); to give Meta back to Plasma's launcher:

```sh
kwriteconfig6 --file kwinrc --group ModifierOnlyShortcuts --key Meta --delete
dbus-send --session --type=method_call --dest=org.kde.KWin /KWin org.kde.KWin.reconfigure
```

On Sway, Hyprland and others bind a key to `wdock --toggle-start`.

## Config

`~/.config/wdock/config.json` (rewritten when you pin, unpin or change a setting from the menu;
edits by hand are picked up within a second):

```json
{
  "pinned": ["fexplorer.desktop", "firefox.desktop", "wterminal.desktop"],
  "icon_size": 32.0,
  "magnify": 1.3,
  "hover": "grow",
  "radius": 12.0,
  "opacity": 0.72,
  "blur": true,
  "previews": true,
  "margin": 6.0,
  "reserve_space": true,
  "autohide": false,
  "show_running": true,
  "dark": null
}
```

All of it can also be changed live from the bar's right-click menu → Dock settings.
`hover` is `grow`, `highlight`, `both` or `none`; `blur` needs a compositor with
`ext-background-effect` (KWin 6.5+); `dark` null follows KDE.
