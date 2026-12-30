#!/bin/sh
# Install wdock for the current user only (nothing outside $HOME):
#   ~/.local/bin/wdock, its .desktop file, and start it with the session (~/.config/autostart).
# On KDE Plasma it also makes the Meta (Super) key alone open wdock's Start menu.
# Usage: ./install.sh               (build + install + autostart + Meta key)
#        ./install.sh --no-autostart --no-meta
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
cargo build --release
bin="${XDG_BIN_HOME:-$HOME/.local/bin}"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
conf="${XDG_CONFIG_HOME:-$HOME/.config}"
mkdir -p "$bin" "$data/applications"
install -m 755 target/release/wdock "$bin/wdock"
# absolute Exec path: works even when ~/.local/bin is not in the session's PATH
sed "s|^Exec=wdock|Exec=$bin/wdock|" "$here/assets/wdock.desktop" > "$data/applications/wdock.desktop"
chmod 644 "$data/applications/wdock.desktop"
case " $* " in *" --no-autostart "*) autostart=0 ;; *) autostart=1 ;; esac
case " $* " in *" --no-meta "*) meta=0 ;; *) meta=1 ;; esac
if [ "$autostart" = 1 ]; then
    mkdir -p "$conf/autostart"
    cp "$data/applications/wdock.desktop" "$conf/autostart/wdock.desktop"
    echo "Starts with the session: $conf/autostart/wdock.desktop"
fi
if [ "$meta" = 1 ] && command -v kwriteconfig6 >/dev/null; then
    # undo: kwriteconfig6 --file kwinrc --group ModifierOnlyShortcuts --key Meta --delete
    kwriteconfig6 --file kwinrc --group ModifierOnlyShortcuts --key Meta \
        "io.github.xhkzeroone.wdock,/Dock,io.github.xhkzeroone.wdock.Dock,ToggleStart"
    dbus-send --session --type=method_call --dest=org.kde.KWin /KWin org.kde.KWin.reconfigure 2>/dev/null || true
    echo "Meta key opens the Start menu"
fi
command -v kbuildsycoca6 >/dev/null && kbuildsycoca6 >/dev/null 2>&1 || true
echo "Installed: $bin/wdock (run it now with: $bin/wdock &)"
