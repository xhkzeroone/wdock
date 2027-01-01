# wdock

Windows 11 style dock for Linux on Wayland, built on [w11ui](https://github.com/xhkzeroone/w11ui) + egui.
KDE Plasma first, but it uses no KDE or Qt library: it is a `wlr-layer-shell` surface drawn with
EGL, and it follows windows through the compositor's own Wayland protocol.

| Compositor | Windows tracked through |
|---|---|
| KWin (Plasma 6) | `org_kde_plasma_window_management` |
| Sway, Hyprland, niri, Wayfire, labwc, river… | `zwlr_foreign_toplevel_manager_v1` |

GNOME (Mutter) has no layer-shell, so wdock does not run there.

### Dock

- Pinned apps and running apps (grouped by their `.desktop` file), with a separator between them
  and, optionally, one after the Start button.
- The frame never moves: the icon under the pointer grows upward out of the bar and the effect
  spreads to its neighbours with spring physics. Hover effect: grow, highlight, both or none.
- Icons are normalised: transparent margins in the icon theme are trimmed and sizes are balanced
  by visible area, so round, square and sparse icons look the same size.
- Click: open the app; one window → raise it, or minimize it when it is already active; several
  windows → raise the last used, click again to cycle. Middle click: new window.
- Launching icons bounce like on macOS (gravity hops, a small squash on landing) until the app
  opens a new window; apps started from the Start menu get a temporary cell while they load.
- Pointing at a running app shows live thumbnails of its windows (KWin screencast over PipeWire),
  with a close button on each; clicking an icon hides the preview until the pointer leaves it.
- Right click on an icon: its windows, New window, Pin / Unpin, Close, Dock settings. Right click on
  the bar or the Start button: Dock settings, edit config, quit.
- Trash at the end of the dock, after its own divider (empty / full icon, item count in the
  tooltip): click opens it in the file manager; right click → Open Trash, Empty Trash… (a dialog
  asks first, Cancel is the default button). Hidden with Settings → Behavior → Show Trash.
- Drag a pinned icon to reorder it. Minimizing flies to the icon.
- Glass bar with background blur (`ext-background-effect`), light / dark theme and accent colour
  from `kdeglobals`, fractional scaling.
- One screen, chosen by the compositor or by name, or every screen at once; follows monitors being
  plugged in and out.
- English and Vietnamese (`APP_LANG=vi`).

### Start menu

- Search as you type, diacritics ignored (`trinh duyet` finds *Trình duyệt*); typing Vietnamese
  works with fcitx5 / ibus through `text-input-v3`, including engines that rewrite text in place
  (Unikey, Bamboo, Areca, Lotus).
- First page: **Pinned** apps (their own list, starting from the dock's pins; right click → Pin to
  Start / Unpin / Move to front) and **Recommended**: newly installed apps and recently opened files
  (`recently-used.xbel`; right click → Open file location).
- **All apps** page: **Recently installed** apps on top (up to 3, installed in the last 30 days;
  new apps also get a dot in the grid), then every app in a grid with an `# A–Z` index beside it:
  point at a letter and it magnifies and the grid scrolls to the first app of that letter (Enter
  opens it). New apps are noticed while the dock runs (`~/.local/state/wdock/seen.json`).
- User name and a power menu (lock, sleep, sign out, restart, shut down) in the footer.

### Start screen (Windows 8.1 style)

Settings → Start menu → **Start: Full screen** swaps the menu for a full-screen Start screen with
Fluent tiles (rules: [`w11ui/docs/design/6-tiles.md`](w11ui/docs/design/6-tiles.md)):

- Groups of tiles side by side, scrolled sideways (the mouse wheel scrolls sideways too, a thin bar
  at the bottom can be dragged). Tiles come in four sizes, small 1×1, medium 2×2, wide 4×2 and
  large 4×4 on a 48 px grid; they fill each group in blocks of 6 columns, top to bottom.
- Click opens the app (an app with a window comes to the front). Right click: Open, Resize,
  Pin / Unpin from Start and dock.
- Drag a tile onto another tile to put it there, into a group's column to add it at the end, or
  past the last group to start a new group. Click a group's name to rename it.
- Typing searches right away. **All apps ↓** slides up the **Apps** page as in Windows 8.1:
  Recently installed, then #, A–Z, each group in columns of icon + name, scrolled sideways; click a
  group's letter to zoom out to a letter grid and jump to another letter. **Start ↑** (or Esc)
  goes back. The dock stays visible and usable below the Start screen.
- **Background**: a color (default), the desktop wallpaper (Plasma or GNOME, read again each time
  Start opens, so it follows WSlides), or a picture of your own (`start_background`,
  `start_picture`). On a picture the tiles are glass over the blurred picture: frosted (Acrylic
  style) or Liquid Glass, following the dock's style.
- The first time, the apps pinned to the Start menu become medium tiles in one group; after
  that the tiles are their own list (`tile_groups` in the config).
- **Live tiles**: an app (or its `--tile` command) writes
  `$XDG_CACHE_HOME/w11ui/tiles/<desktop-id>.json` with `w11ui::tile::publish`; the dock watches the
  folder and redraws at once. Frames from templates (`icon`, `text`, `big-text`, `image`, `peek`,
  `list`) turn every 6 s, sliding up (instantly when KDE animations are off, held while the pointer
  is on the tile), with a badge and the tile's accent; expired content goes back to the icon.
  `X-W11-Tile=<command>` / `X-W11-Tile-Interval=<seconds>` in the desktop entry lets the dock run the
  command on a schedule while the app is closed. Apps without a tile of their own get a **Recent**
  tile: the files they opened last (`recently-used.xbel`). Right click → Turn live tile off / on.

### Settings

Right click the bar → **Dock settings**. Changes apply live and are saved when the panel closes:

| Group | Options |
|---|---|
| Look | icon size, corner radius, background opacity, blur, divider after Start, theme |
| Hover | effect (grow / highlight / both / none), magnification, window previews |
| Start menu | style (menu / full screen), Start screen background (color / wallpaper / picture), show Recommended (off: the pinned apps take the whole first page) |
| Behavior | screen, show running apps, show Trash, auto-hide, reserve space, gap between maximized windows and the dock, distance from the screen edge |

**Restore defaults** resets everything except the pinned apps and the chosen screen.

## Build, run, install

```sh
git clone --recursive https://github.com/xhkzeroone/wdock.git   # w11ui is a submodule
cd wdock
cargo run --release
./install.sh          # ~/.local/bin/wdock + autostart, restarts a running dock with the new build
```

## Start menu and the Super key

`wdock --toggle-start` (or the D-Bus method `io.github.xhkzeroone.wdock.Dock.ToggleStart` on
`/Dock`) opens and closes the Start menu. On KDE Plasma `install.sh` moves the Meta key alone from
Plasma's launcher (which keeps Alt+F1) to a command shortcut running `wdock --toggle-start`
(`~/.local/share/applications/wdock-toggle-start.desktop`). To give Meta back to Plasma's launcher,
open System Settings → Shortcuts and set Meta on *Activate Application Launcher* again.

On Sway, Hyprland and others bind a key to `wdock --toggle-start`.

## Config

`~/.config/wdock/config.json` (rewritten when you pin, unpin or change a setting from the menu;
edits by hand are picked up within a second):

```json
{
  "pinned": ["fexplorer.desktop", "firefox.desktop", "wterminal.desktop"],
  "icon_size": 32.0,
  "magnify": 1.6,
  "hover": "both",
  "radius": 12.0,
  "opacity": 0.72,
  "blur": false,
  "previews": true,
  "start_divider": false,
  "margin": 3.0,
  "reserve_space": true,
  "window_gap": 1.0,
  "autohide": false,
  "show_running": true,
  "show_trash": true,
  "dark": null,
  "output": ""
}
```

All of it can also be changed live from the bar's right-click menu → Dock settings.

| Key | Meaning |
|---|---|
| `hover` | `grow`, `highlight`, `both` or `none` |
| `magnify` | size of the pointed icon, 1.05–1.6 |
| `blur` | needs a compositor with `ext-background-effect` (KWin 6.5+) |
| `window_gap` | space kept between maximized windows and the dock (with `reserve_space`) |
| `margin` | distance from the bottom edge of the screen |
| `dark` | `null` follows KDE, `true` / `false` forces dark / light |
| `output` | `""` lets the compositor choose, `"all"` shows a dock on every screen, or a connector name such as `"HDMI-A-1"` |

With `"output": "all"` one dock runs per screen (`wdock --output NAME --child`); the Super key
opens the Start menu of the dock on the first screen.

## Debugging

| Variable | Effect |
|---|---|
| `WDOCK_TRACE=1` | prints frames per second while drawing and the blur region |
| `WDOCK_OPEN=start` / `settings` | opens the Start menu or the settings panel at startup |
| `WDOCK_PREVIEW_TEST=1` | captures every window, to test the screencast → PipeWire path |
