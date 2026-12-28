#!/bin/sh
# Installs or updates NosySnooper on Ubuntu, including everything needed to build
# it. Run as your normal user: ./install.sh
set -eu
cd "$(dirname "$0")"
step() { printf '\n==> %s\n' "$*"; }
fail() { echo "install: $*" >&2; exit 1; }
[ "$(id -u)" != 0 ] || fail "run as your normal user, without sudo. It asks for your password when needed."
command -v apt-get >/dev/null || fail "this installer supports Ubuntu and other apt-based systems."
if dpkg-query -W -f='${Status}' nosysnooper 2>/dev/null | grep -q "install ok installed"; then
    fail "the .deb package is installed. Remove it first: sudo apt purge nosysnooper"
fi
state=""
command -v nosysnooper >/dev/null 2>&1 && state=$(nosysnooper --json status 2>/dev/null || true)
case "$(printf %s "$state" | tr -d ' \n')" in
    *'"state":{"name":"disarmed"'*|"") ;;
    *'"state":'*) fail "protection is on. Disarm first, then run this again." ;;
esac

step "1/5 System packages (asks for your password)"
sudo apt-get update
sudo apt-get install -y curl build-essential pkg-config libclang-dev libgtk-3-dev libwebkit2gtk-4.1-dev \
    librsvg2-dev libayatana-appindicator3-dev libnotify-bin pipewire-bin pulseaudio-utils xdg-user-dirs xdg-utils

step "2/5 Rust and Node.js"
[ ! -f "$HOME/.cargo/env" ] || . "$HOME/.cargo/env"
rust_ok() { command -v cargo >/dev/null && cargo --version | awk '{split($2,v,"."); exit !(v[1]>1 || v[2]>=85)}'; }
if ! rust_ok; then
    if command -v rustup >/dev/null; then
        rustup update stable && rustup default stable
    else
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
        . "$HOME/.cargo/env"
    fi
fi
node_ok() {
    command -v npm >/dev/null && node -e 'const [a,b]=process.versions.node.split(".").map(Number); process.exit(a>22||(a===22&&b>=12)||(a===20&&b>=19)?0:1)'
}
if ! node_ok; then
    command -v snap >/dev/null || fail "Node 22.12+ is needed. Install it, then run this again."
    if snap list node >/dev/null 2>&1; then
        sudo snap refresh node --channel=22 --classic
    else
        sudo snap install node --classic --channel=22
    fi
    PATH="/snap/bin:$PATH"
    hash -r 2>/dev/null || true
    node_ok || fail "Node is still too old. Remove the older copy from your PATH."
fi

step "3/5 Building (several minutes the first time)"
cargo build --release
(cd apps/desktop && npm ci && npm run build)
(cd apps/desktop/src-tauri && cargo build --release)

step "4/5 Installing"
completions=$(mktemp -d)
target/release/nosysnooper completions bash > "$completions/bash"
target/release/nosysnooper completions zsh > "$completions/zsh"
target/release/nosysnooper completions fish > "$completions/fish"
# A copy of the app that is still running would otherwise stay in front.
pkill -x nosysnooper-des 2>/dev/null || true
sudo groupadd -f --system nosysnooper
sudo install -m 755 target/release/nosysnooper target/release/nosysnooper-input target/release/nosysnooperd \
    target/release/nosysnooper-relay apps/desktop/src-tauri/target/release/nosysnooper-desktop /usr/local/bin/
sudo install -m 755 scripts/nosysnooper-reset-pin /usr/local/sbin/
sudo install -D -m 755 packaging/uninstall.sh /usr/local/lib/nosysnooper/uninstall.sh
sudo install -D -m 755 packaging/uninstall-root.sh /usr/local/lib/nosysnooper/uninstall-root.sh
sudo install -m 644 packaging/nosysnooper-input.service /etc/systemd/system/
sudo install -D -m 644 packaging/nosysnooperd.service /usr/local/lib/systemd/user/nosysnooperd.service
sudo install -D -m 644 packaging/io.github.khavishauckaloo.nosysnooper.policy /usr/share/polkit-1/actions/io.github.khavishauckaloo.nosysnooper.policy
sudo install -D -m 644 packaging/nosysnooper.desktop /usr/local/share/applications/nosysnooper.desktop
sudo install -d -m 755 /usr/local/share/icons/hicolor/512x512/apps
sudo install -m 644 apps/desktop/src-tauri/icons/icon.png /usr/local/share/icons/hicolor/512x512/apps/nosysnooper.png
# A cache left by another program would hide new icons.
if [ -e /usr/local/share/icons/hicolor/icon-theme.cache ]; then
    sudo gtk-update-icon-cache -f -t /usr/local/share/icons/hicolor || true
fi
sudo update-desktop-database /usr/local/share/applications 2>/dev/null || true
sudo install -D -m 644 "$completions/bash" /usr/local/share/bash-completion/completions/nosysnooper
sudo install -D -m 644 "$completions/zsh" /usr/local/share/zsh/site-functions/_nosysnooper
sudo install -D -m 644 "$completions/fish" /usr/local/share/fish/vendor_completions.d/nosysnooper.fish
rm -r "$completions"
sudo systemctl daemon-reload
sudo systemctl enable nosysnooper-input.service
sudo systemctl restart nosysnooper-input.service
sudo usermod -aG nosysnooper "$(id -un)"
systemctl --user daemon-reload
# The alarm goes back to full volume with every install.
mkdir -p "${XDG_DATA_HOME:-$HOME/.local/share}/nosysnooper"
touch "${XDG_DATA_HOME:-$HOME/.local/share}/nosysnooper/set-volume"
systemctl --user try-restart nosysnooperd.service

step "5/5 Desktop shortcut"
desktop=$(xdg-user-dir DESKTOP 2>/dev/null || echo "$HOME/Desktop")
if [ -d "$desktop" ] && [ "$desktop" != "$HOME" ]; then
    install -m 755 packaging/nosysnooper.desktop "$desktop/nosysnooper.desktop"
    # GNOME only launches desktop files that are marked as trusted.
    gio set "$desktop/nosysnooper.desktop" metadata::trusted true 2>/dev/null || true
    echo "Added $desktop/nosysnooper.desktop"
else
    echo "No desktop folder found; open NosySnooper from the app grid."
fi

printf '\nInstalled.\n'
if ! id -nG | tr ' ' '\n' | grep -qx nosysnooper; then
    echo "Reboot once so your user joins the 'nosysnooper' group."
fi
echo "Using a firewall? Allow phones on your network:  sudo ufw allow from 192.168.0.0/16 to any port 47600 proto tcp"
