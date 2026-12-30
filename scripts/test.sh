#!/usr/bin/env bash
# Every check, in one place: the pre-push hook and GitHub both run this.
#
#   scripts/test.sh              run everything
#   scripts/test.sh --coverage   also measure coverage (needs cargo-llvm-cov)
#
# A check whose tools are missing is listed as SKIPPED. On GitHub (CI=true)
# that counts as a failure.
set -euo pipefail
cd "$(dirname "$0")/.."
coverage=no
[ "${1:-}" != "--coverage" ] || coverage=yes
[ ! -f "$HOME/.cargo/env" ] || . "$HOME/.cargo/env"

# Tests work in a folder of their own, so the real settings and data are out of reach.
unset XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME
# Test runners do not allow the browser engine its own sandbox.
[ "${CI:-}" != true ] || export WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1

skipped=()
step() { printf '\n==> %s\n' "$*"; }
skip() {
    if [ "${CI:-}" = true ]; then echo "Missing on CI: $*" >&2; exit 1; fi
    skipped+=("$*")
}
has() { command -v "$1" >/dev/null 2>&1; }

step "Screens: install, tests, build"
(cd apps/desktop && npm ci --no-fund --no-audit && if [ $coverage = yes ]; then npm run coverage; else npm test; fi && npm run build)

step "Lints"
if cargo clippy --version >/dev/null 2>&1; then
    cargo clippy --all-targets -- -D warnings
    (cd apps/desktop/src-tauri && cargo clippy --all-targets -- -D warnings)
else
    skip "lints (rustup component add clippy)"
fi

# Coverage instruments everything built from here on, so the end-to-end runs count.
if [ $coverage = yes ]; then
    eval "$(cargo llvm-cov show-env --sh)"
    cargo llvm-cov clean --workspace
fi

step "Unit tests"
cargo test
step "Build for the end-to-end tests"
cargo build --features nosysnooper-daemon/test-hooks

if python3 -c 'import cryptography, PIL' 2>/dev/null; then
    step "End to end"; python3 tests/e2e.py
    step "Command line"; python3 tests/cli.py
    step "Every arming route against every setting"; python3 tests/matrix.py
    if has javac && [ -f /usr/share/java/json-android.jar ]; then
        step "Phone app protocol"; python3 tests/android_protocol.py
        step "Phone protecting itself"; python3 tests/phone_guard.py
    else
        skip "phone protocol test (default-jdk-headless libandroid-json-org-java)"
    fi
else
    skip "end-to-end tests (python3-cryptography python3-pil)"
fi

if [ $coverage = yes ]; then
    step "Coverage"
    mkdir -p target/coverage
    cargo llvm-cov report --json --summary-only --output-path target/coverage/rust.json
    cargo llvm-cov report --summary-only
    python3 scripts/coverage_badge.py
    unset RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER LLVM_PROFILE_FILE RUSTFLAGS CARGO_LLVM_COV __CARGO_LLVM_COV_RUSTC_WRAPPER __CARGO_LLVM_COV_RUSTC_WRAPPER_RUSTFLAGS
fi

step "Desktop app"
(cd apps/desktop/src-tauri && cargo build --release)

if has xvfb-run && has xdotool && has dbus-run-session && python3 -c 'import cryptography' 2>/dev/null; then
    step "Real window and tray icon"
    # The test needs the service built with its test hooks.
    cargo build --features nosysnooper-daemon/test-hooks
    xvfb-run -a dbus-run-session -- python3 tests/window.py
else
    skip "window test (xvfb xdotool dbus)"
fi

if has aapt && has apksigner && has zipalign && has dalvik-exchange && [ -f /usr/share/java/core.jar ]; then
    step "Phone app build"; ./apps/android/build.sh
else
    skip "phone app build (Android packaging tools)"
fi

if [ ${#skipped[@]} -gt 0 ]; then
    printf '\nSKIPPED, so not checked here:\n'
    printf '  - %s\n' "${skipped[@]}"
    printf 'GitHub runs all of them.\n'
fi
printf '\nAll checks that ran passed.\n'
