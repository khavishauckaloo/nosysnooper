#!/bin/sh
# Removes NosySnooper and reports each step. Run as your normal user; it asks for
# an administrator password. Add --delete-data to erase incidents and photos.
set -u
exec 2>&1
wipe=no
[ "${1:-}" != "--delete-data" ] || wipe=yes
# A copy of the icon, so the last notification still has it after removal.
icon=$(mktemp --suffix=.png)
cp /usr/local/share/icons/hicolor/512x512/apps/nosysnooper.png "$icon" 2>/dev/null || true
note() { notify-send --app-name=NosySnooper "--icon=$icon" -- "$1" "$2" >/dev/null 2>&1 || true; }
step() { printf '%s\n' "- $*"; }
[ "$(id -u)" != 0 ] || { echo "Run as your normal user, not as root."; exit 1; }
root_script="$(cd "$(dirname "$0")" && pwd)/uninstall-root.sh"

note "Uninstalling NosySnooper" "Removal has started."
step "Uninstall started. Asking for administrator permission."
# A terminal gets a sudo prompt; the desktop app gets the system dialog.
elevate=${NOSYSNOOPER_ELEVATE:-}
if [ -z "$elevate" ]; then
    if [ -t 0 ]; then elevate=sudo; else elevate=pkexec; fi
fi
if ! $elevate "$root_script"; then
    step "Stopped. NosySnooper was not removed."
    note "NosySnooper was not removed" "Permission was refused or a step failed."
    exit 1
fi

step "Stopping the background service"
systemctl --user stop nosysnooperd.service >/dev/null 2>&1
config=${XDG_CONFIG_HOME:-$HOME/.config}
data=${XDG_DATA_HOME:-$HOME/.local/share}
rm -f "$config/systemd/user/graphical-session.target.wants/nosysnooperd.service"
systemctl --user daemon-reload >/dev/null 2>&1
# NosySnooper's two keyboard shortcuts. Any others are left as they are.
media=org.gnome.settings-daemon.plugins.media-keys
base=/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings
if list=$(gsettings get $media custom-keybindings 2>/dev/null); then
    for id in open arm; do
        gsettings reset-recursively "$media.custom-keybinding:$base/nosysnooper-$id/" 2>/dev/null
    done
    kept=$(printf %s "$list" | grep -o "'[^']*'" | grep -v "/nosysnooper-" | paste -sd, -)
    if [ -n "$kept" ]; then kept="[$kept]"; else kept="@as []"; fi
    gsettings set $media custom-keybindings "$kept" 2>/dev/null &&
        step "Removed NosySnooper's keyboard shortcuts"
fi
remove() {
    if [ -e "$1" ]; then
        rm -rf -- "$1" && step "Removed $1"
    fi
}
desktop=$(xdg-user-dir DESKTOP 2>/dev/null || echo "$HOME/Desktop")
remove "$desktop/nosysnooper.desktop"
remove "$config/autostart/nosysnooper-tray.desktop"
remove "$data/io.github.khavishauckaloo.nosysnooper"
remove "${XDG_CACHE_HOME:-$HOME/.cache}/io.github.khavishauckaloo.nosysnooper"
if [ "$wipe" = yes ]; then
    remove "$data/nosysnooper"
else
    step "Kept your incidents and photos in $data/nosysnooper"
fi
step "Finished. NosySnooper has been removed."
note "NosySnooper has been removed" "Uninstall finished."
