#!/bin/sh
# Install wdock for the current user only (nothing outside $HOME):
#   ~/.local/bin/wdock, its .desktop file, and start it with the session (~/.config/autostart).
# It restarts a running wdock with the new build, so no need to log out and in again.
# On KDE Plasma it also makes the Meta (Super) key alone open wdock's Start menu.
# Usage: ./install.sh               (build + install + autostart + Meta key)
#        ./install.sh --no-autostart --no-meta --no-restart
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
    # Plasma 6: Meta alone is a normal global shortcut (kglobalaccel, inside KWin) held by
    # plasmashell's launcher, which wins over kwinrc [ModifierOnlyShortcuts]. Move it to a command
    # shortcut that runs `wdock --toggle-start`; the launcher keeps Alt+F1.
    # undo: System Settings → Shortcuts: give Meta back to "Activate Application Launcher".
    cat > "$data/applications/wdock-toggle-start.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=wdock Start menu
Exec=$bin/wdock --toggle-start
StartupNotify=false
NoDisplay=true
X-KDE-GlobalAccel-CommandShortcut=true
EOF
    kwriteconfig6 --file kwinrc --group ModifierOnlyShortcuts --key Meta --delete
    kga() { busctl --user call org.kde.kglobalaccel /kglobalaccel org.kde.KGlobalAccel "$@" >/dev/null 2>&1; }
    # Qt key codes: Alt+F1 = 150994992, Meta alone = 16777250
    if kga allMainComponents; then   # KWin running: change it live, KWin saves kglobalshortcutsrc
        kga setForeignShortcutKeys 'asa(ai)' 4 plasmashell "activate application launcher" plasmashell \
            "Activate Application Launcher" 1 4 150994992 0 0 0
        kga doRegister as 4 wdock-toggle-start.desktop _launch "wdock Start menu" "wdock Start menu"
        kga setShortcutKeys 'asa(ai)u' 4 wdock-toggle-start.desktop _launch "wdock Start menu" \
            "wdock Start menu" 1 4 16777250 0 0 0 4
    else
        kwriteconfig6 --file kglobalshortcutsrc --group plasmashell --key "activate application launcher" \
            "Alt+F1,Meta\tAlt+F1,Activate Application Launcher"
        kwriteconfig6 --file kglobalshortcutsrc --group services --group wdock-toggle-start.desktop \
            --key _launch Meta
    fi
    echo "Meta key opens the Start menu"
fi
command -v kbuildsycoca6 >/dev/null && kbuildsycoca6 >/dev/null 2>&1 || true
echo "Installed: $bin/wdock"
# Restart the dock now so the new build is used without logging out: stop the running one (old
# binary, its per-screen children too), wait until it has let go of its D-Bus name, start the new one
# outside this terminal so closing the terminal does not take it down.
case " $* " in *" --no-restart "*) restart=0 ;; *) restart=1 ;; esac
if [ "$restart" = 1 ] && [ -n "${WAYLAND_DISPLAY:-}" ]; then
    if pkill -u "$(id -u)" -x wdock; then
        i=0
        while pgrep -u "$(id -u)" -x wdock >/dev/null && [ $i -lt 30 ]; do sleep 0.1; i=$((i + 1)); done
        pkill -9 -u "$(id -u)" -x wdock 2>/dev/null || true
    fi
    if command -v systemd-run >/dev/null && systemd-run --user --quiet --collect \
        --unit="wdock-$(date +%s)" -E WAYLAND_DISPLAY -E XDG_RUNTIME_DIR -E DISPLAY \
        -E XDG_CURRENT_DESKTOP -E APP_LANG -E LANG "$bin/wdock" 2>/dev/null; then :
    else
        setsid -f "$bin/wdock" >/dev/null 2>&1 </dev/null
    fi
    echo "wdock restarted with the new build"
fi
