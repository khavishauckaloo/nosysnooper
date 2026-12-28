#!/bin/sh
# The administrator part of uninstall.sh. NOSYSNOOPER_ROOT is for tests only;
# sudo and pkexec do not pass it through.
set -u
exec 2>&1
r=${NOSYSNOOPER_ROOT:-}
step() { printf '%s\n' "- $*"; }
failed=0
remove() {
    if [ -e "$r$1" ]; then
        if rm -rf -- "$r$1"; then step "Removed $1"; else step "Could not remove $1"; failed=1; fi
    fi
}
# Installed from the .deb, so the package system removes its own files.
if [ -z "$r" ] && dpkg-query -W -f='${Status}' nosysnooper 2>/dev/null | grep -q "install ok installed"; then
    step "Removing the nosysnooper package"
    apt-get purge -y nosysnooper >/dev/null || { step "Could not remove the package"; exit 1; }
    step "Removed the package"
    exit 0
fi

step "Stopping the input service"
systemctl disable --now nosysnooper-input.service >/dev/null 2>&1
for f in /usr/local/bin/nosysnooper /usr/local/bin/nosysnooper-input /usr/local/bin/nosysnooperd /usr/local/bin/nosysnooperctl \
    /usr/local/bin/nosysnooper-relay /usr/local/bin/nosysnooper-desktop /usr/local/sbin/nosysnooper-reset-pin \
    /etc/systemd/system/nosysnooper-input.service /usr/local/lib/systemd/user/nosysnooperd.service \
    /usr/share/polkit-1/actions/io.github.khavishauckaloo.nosysnooper.policy \
    /usr/local/share/applications/nosysnooper.desktop /usr/local/share/icons/hicolor/512x512/apps/nosysnooper.png \
    /usr/local/share/bash-completion/completions/nosysnooper /usr/local/share/zsh/site-functions/_nosysnooper \
    /usr/local/share/fish/vendor_completions.d/nosysnooper.fish /var/lib/nosysnooper /usr/local/lib/nosysnooper; do
    remove "$f"
done
if groupdel nosysnooper >/dev/null 2>&1; then step "Removed the 'nosysnooper' group"; fi
systemctl daemon-reload >/dev/null 2>&1
exit $failed
