#!/bin/sh
# Builds dist/nosysnooper_<version>_<arch>.deb. Needs what install.sh needs to
# build, plus dpkg-dev.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
arch=$(dpkg --print-architecture)
export NOSYSNOOPER_PREFIX=/usr
export CARGO_TARGET_DIR="$PWD/target/deb"
cargo build --release
(cd apps/desktop && { [ -d node_modules ] || npm ci; } && npm run build)
(cd apps/desktop/src-tauri && cargo build --release)

root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
chmod 755 "$root"
bin=$CARGO_TARGET_DIR/release
put() { install -D -m "$1" "$2" "$root$3"; }
for f in nosysnooper nosysnooper-input nosysnooperd nosysnooper-relay nosysnooper-desktop; do
    put 755 "$bin/$f" "/usr/bin/$f"
done
put 755 scripts/nosysnooper-reset-pin /usr/sbin/nosysnooper-reset-pin
# The text files name /usr/local, which is where a source install goes.
here() { mkdir -p "$(dirname "$root$3")"; sed 's#/usr/local/#/usr/#g' "$2" > "$root$3"; chmod "$1" "$root$3"; }
here 755 packaging/uninstall.sh /usr/lib/nosysnooper/uninstall.sh
here 755 packaging/uninstall-root.sh /usr/lib/nosysnooper/uninstall-root.sh
here 644 packaging/nosysnooper-input.service /usr/lib/systemd/system/nosysnooper-input.service
here 644 packaging/nosysnooperd.service /usr/lib/systemd/user/nosysnooperd.service
here 644 packaging/io.github.khavishauckaloo.nosysnooper.policy /usr/share/polkit-1/actions/io.github.khavishauckaloo.nosysnooper.policy
here 644 packaging/nosysnooper.desktop /usr/share/applications/nosysnooper.desktop
put 644 apps/desktop/src-tauri/icons/icon.png /usr/share/icons/hicolor/512x512/apps/nosysnooper.png
put 644 LICENSE /usr/share/doc/nosysnooper/copyright
for shell in bash:/usr/share/bash-completion/completions/nosysnooper zsh:/usr/share/zsh/vendor-completions/_nosysnooper fish:/usr/share/fish/vendor_completions.d/nosysnooper.fish; do
    mkdir -p "$(dirname "$root${shell#*:}")"
    "$bin/nosysnooper" completions "${shell%%:*}" > "$root${shell#*:}"
done

# Library dependencies are worked out from the programs themselves.
mkdir "$root/debian"
printf 'Source: nosysnooper\n\nPackage: nosysnooper\nArchitecture: any\n' > "$root/debian/control"
libs=$(cd "$root" && dpkg-shlibdeps -O usr/bin/* 2>/dev/null | sed -n 's/^shlibs:Depends=//p')
rm -r "$root/debian"
[ -n "$libs" ] || { echo "Could not work out the library dependencies." >&2; exit 1; }

mkdir "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<CONTROL
Package: nosysnooper
Version: $version
Architecture: $arch
Maintainer: Khavish Auckaloo <khavishauckaloo@users.noreply.github.com>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $libs, libayatana-appindicator3-1, libnotify-bin, libglib2.0-bin, pipewire-bin, pulseaudio-utils, xdg-user-dirs, xdg-utils, pkexec
Section: utils
Priority: optional
Homepage: https://khavishauckaloo.github.io/
Description: Catches the nosy ones
 Tells you when someone touches your computer while you are away, with
 pictures, an alarm and alerts on your phone.
CONTROL
cp packaging/deb/preinst packaging/deb/postinst packaging/deb/prerm packaging/deb/postrm "$root/DEBIAN/"
chmod 755 "$root/DEBIAN/"p*
mkdir -p dist
dpkg-deb --root-owner-group --build "$root" "dist/nosysnooper_${version}_${arch}.deb"
