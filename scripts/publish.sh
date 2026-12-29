#!/usr/bin/env bash
# Puts NosySnooper on GitHub and publishes release 1.0.0.
#
# In ~/Downloads you need:
#   publish-nosysnooper.sh  (this file)
#   NosySnooper-1.0.0.zip
#
# The phone app's signing key, nosysnooper-release.keystore, is made there on the
# first run, with a password that you choose.
#
# Run it as yourself:   bash ~/Downloads/publish-nosysnooper.sh
# It asks for your Git email once, and for the key's password. If a step fails, fix it and run it again.
set -euo pipefail

NAME="Khavish Auckaloo"
USER_NAME="khavishauckaloo"
REPO="$USER_NAME/nosysnooper"
ABOUT="Catches the nosy ones. Tells you when someone touches your Linux computer while you are away, with pictures, an alarm and phone alerts."
WEBSITE="https://khavishauckaloo.github.io/"
TOPICS="linux,gnome,ubuntu,security,privacy,intrusion-detection,rust,tauri,react,android"

DOWNLOADS=$(xdg-user-dir DOWNLOAD 2>/dev/null || echo "$HOME/Downloads")
# xdg-user-dir answers with the home folder itself when no Downloads folder is set up.
if [ ! -d "$DOWNLOADS" ] || [ "${DOWNLOADS%/}" = "${HOME%/}" ]; then DOWNLOADS="$HOME/Downloads"; fi
ZIP="$DOWNLOADS/NosySnooper-1.0.0.zip"
KEY="$DOWNLOADS/nosysnooper-release.keystore"
WORK="$DOWNLOADS/nosysnooper-publish"
SRC="$WORK/nosysnooper"

step() { printf '\n==> %s\n' "$*"; }
fail() { printf '\nStopped: %s\n' "$*" >&2; exit 1; }

[ "$(id -u)" != 0 ] || fail "run this as yourself, without sudo."
[ -f "$ZIP" ] || fail "$ZIP is not there."

# Asked for at the start, so that the long steps can then run unattended.
email=${GIT_EMAIL:-$(git config --global user.email 2>/dev/null || true)}
if [ -z "$email" ]; then
    read -rp "Your Git email: " email
fi
[[ "$email" == *@*.* ]] || fail "that is not an email address."
echo "Commits will be signed: $NAME <$email>"

step "1/8 Tools (asks for your password)"
sudo apt-get update
sudo apt-get install -y git gh unzip curl build-essential pkg-config libclang-dev libgtk-3-dev libwebkit2gtk-4.1-dev \
    librsvg2-dev libayatana-appindicator3-dev default-jdk-headless libnotify-bin pipewire-bin pulseaudio-utils xdg-user-dirs xdg-utils
# For tests. One at a time: a package your Ubuntu lacks only skips that check here; GitHub runs all.
for p in python3-cryptography python3-pil libandroid-json-org-java xvfb xauth xdotool dbus-x11 \
    libglib2.0-bin aapt apksigner zipalign dalvik-exchange android-sdk-platform-23 libzxing-core-java; do
    sudo apt-get install -y "$p" || echo "Not available: $p"
done

step "2/8 Rust and Node.js"
[ ! -f "$HOME/.cargo/env" ] || . "$HOME/.cargo/env"
rust_ok() {
    command -v cargo >/dev/null && cargo clippy --version >/dev/null 2>&1 &&
        rustc --version | awk '{ split($2, v, /[.-]/); exit !(v[1] > 1 || v[2] >= 92) }'
}
if ! rust_ok; then
    if ! command -v rustup >/dev/null; then
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
        . "$HOME/.cargo/env"
    fi
    rustup toolchain install stable --profile minimal --component clippy
    rustup default stable
    PATH="$HOME/.cargo/bin:$PATH"
    hash -r
    rust_ok || fail "Rust 1.92 or newer with clippy is needed."
fi
node_ok() {
    command -v npm >/dev/null && node -e 'const [a,b]=process.versions.node.split(".").map(Number); process.exit(a>22||(a===22&&b>=12)?0:1)'
}
if ! node_ok; then
    sudo snap install node --classic --channel=22 || sudo snap refresh node --channel=22 --classic
    PATH="/snap/bin:$PATH"
    hash -r
    node_ok || fail "Node 22.12 or newer is needed."
fi

step "3/8 Your Git name and GitHub sign-in"
git config --global user.name "$NAME"
git config --global user.email "$email"
git config --global github.user "$USER_NAME"
git config --global init.defaultBranch main
# "workflow" lets the push include the test and release workflows.
if ! gh auth status >/dev/null 2>&1; then
    echo "Sign in as $USER_NAME in the browser window that opens."
    gh auth login --hostname github.com --git-protocol https --web --scopes workflow
elif ! gh auth status 2>&1 | grep -q workflow; then
    gh auth refresh --hostname github.com --scopes workflow
fi
who=$(gh api user --jq .login)
[ "$who" = "$USER_NAME" ] || fail "GitHub is signed in as $who. Run 'gh auth logout', then this script again."
gh auth setup-git

step "The phone app's signing key"
if [ -f "$KEY" ]; then
    read -rsp "Password of the signing key: " NOSYSNOOPER_KEY_PASS; echo
else
    # A second key would leave everyone who has the app unable to update it.
    if gh secret list --repo "$REPO" 2>/dev/null | grep -q '^ANDROID_KEYSTORE_BASE64'; then
        fail "$REPO already has a signing key. Put your copy of it at $KEY."
    fi
    echo "Choose a password of at least 12 characters and save it in a password manager. It cannot be recovered."
    read -rsp "New password: " NOSYSNOOPER_KEY_PASS; echo
    read -rsp "The same again: " again; echo
    [ "$NOSYSNOOPER_KEY_PASS" = "$again" ] || fail "the two passwords differ."
    [ ${#NOSYSNOOPER_KEY_PASS} -ge 12 ] || fail "the password is shorter than 12 characters."
    export NOSYSNOOPER_KEY_PASS
    (umask 077; keytool -genkeypair -keystore "$KEY" -storetype PKCS12 -storepass:env NOSYSNOOPER_KEY_PASS \
        -alias nosysnooper -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=NosySnooper")
    echo "Made $KEY. Back it up somewhere private."
fi
export NOSYSNOOPER_KEY_PASS
keytool -list -keystore "$KEY" -storepass:env NOSYSNOOPER_KEY_PASS -alias nosysnooper >/dev/null 2>&1 ||
    fail "that password does not open $KEY."

step "4/8 The project"
if [ ! -d "$SRC/.git" ]; then
    [ ! -e "$SRC" ] || fail "$SRC exists but is not a repository. Move it away and run again."
    mkdir -p "$WORK"
    unzip -q "$ZIP" -d "$WORK"
    [ -f "$SRC/Cargo.toml" ] || fail "the zip does not hold the project."
    git -C "$SRC" init -q -b main
fi
cd "$SRC"
git add -A
if ! git rev-parse -q --verify HEAD >/dev/null; then
    git commit -q -m "NosySnooper 1.0.0"
elif ! git diff --cached --quiet; then
    # A fix made here after a failed run.
    if git ls-remote --exit-code "https://github.com/$REPO.git" refs/heads/main >/dev/null 2>&1; then
        git commit -q -m "NosySnooper 1.0.0 fixes"
    else
        git commit -q --amend --no-edit
    fi
fi
if git ls-files | grep -qiE '\.(keystore|jks|pem)$'; then fail "a signing key is in the project folder. Remove it first."; fi

step "5/8 Tests (nothing goes to GitHub unless they pass; 20 to 40 minutes)"
scripts/test.sh
git config core.hooksPath .githooks

step "6/8 The GitHub repository"
if ! gh repo view "$REPO" >/dev/null 2>&1; then
    gh repo create "$REPO" --public --description "$ABOUT" --homepage "$WEBSITE"
fi
gh repo edit "$REPO" --description "$ABOUT" --homepage "$WEBSITE" --add-topic "$TOPICS"
base64 -w0 "$KEY" | gh secret set ANDROID_KEYSTORE_BASE64 --repo "$REPO"
printf %s "$NOSYSNOOPER_KEY_PASS" | gh secret set ANDROID_KEYSTORE_PASSWORD --repo "$REPO"
unset NOSYSNOOPER_KEY_PASS
git remote get-url origin >/dev/null 2>&1 || git remote add origin "https://github.com/$REPO.git"
# The tests have just passed on this exact commit, so the hook need not repeat them.
git push --no-verify -u origin main || fail "the push was refused. If $REPO already held other work, it was not touched."

# Waits for GitHub's run of one workflow on this commit, and stops if it fails.
watch_run() {
    local id=""
    for _ in $(seq 1 60); do
        id=$(gh run list --repo "$REPO" --workflow "$1" --commit "$(git rev-parse HEAD)" --limit 1 --json databaseId --jq '.[0].databaseId // empty')
        [ -z "$id" ] || break
        sleep 5
    done
    [ -n "$id" ] || fail "GitHub did not start $1. See https://github.com/$REPO/actions"
    gh run watch "$id" --repo "$REPO" --exit-status --interval 30 ||
        fail "$1 failed on GitHub. See: gh run view $id --repo $REPO --log"
}

step "7/8 The same tests on GitHub"
watch_run tests.yml

step "8/8 Release 1.0.0"
if ! gh release view v1.0.0 --repo "$REPO" >/dev/null 2>&1; then
    # A tag left by a failed release run has nothing published under it, so it
    # is moved to the commit that has just passed.
    if git ls-remote --exit-code origin refs/tags/v1.0.0 >/dev/null 2>&1; then
        git push --no-verify origin :refs/tags/v1.0.0
    fi
    git tag -f v1.0.0
    git push origin v1.0.0
    watch_run release.yml
fi
assets=$(gh release view v1.0.0 --repo "$REPO" --json assets --jq '.assets[].name')
for want in nosysnooper.apk nosysnooper_1.0.0_amd64.deb NosySnooper-1.0.0-setup.exe NosySnooper-1.0.0.zip SHA256SUMS; do
    grep -qx "$want" <<<"$assets" || fail "the release is missing $want."
done

printf '\nDone.\n  Repository: https://github.com/%s\n  Release:    https://github.com/%s/releases/tag/v1.0.0\n' "$REPO" "$REPO"
printf 'Your working copy is %s. Every push from it runs the tests first.\n' "$SRC"
