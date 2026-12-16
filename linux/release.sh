#!/bin/bash
# The final release of the Linux version, in one command. Checks that
# everything it needs is there, runs the tests, makes the archive of the
# source that people install from and that installed copies update from,
# and tries that archive as a user would: unpacked, built and installed by
# its own install script, in a home folder of its own.
#
#   linux/release.sh [--skip-tests] [--skip-trial] [--allow-changes]
#
#   --skip-tests     leaves out the tests, when they have just run.
#   --skip-trial     leaves out the build from the archive, which takes
#                    several minutes.
#   --allow-changes  for a trial: goes on with changed license texts, or a
#                    version that was released already. The archive is made
#                    from the last commit in any case.
#
# Writes target/linux/Dodavo-<version>-linux.tar.gz and its .sha256, and
# what each step printed to target/linux/release.log. Publishes nothing:
# linux/publish.sh does that.
#
# It needs cargo-about (cargo install cargo-about --locked --features cli).
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"

run_tests=1
run_trial=1
allow_changes=0
for option in "$@"; do
    case "$option" in
    --skip-tests) run_tests=0 ;;
    --skip-trial) run_trial=0 ;;
    --allow-changes) allow_changes=1 ;;
    *)
        echo "Unknown option $option. Use --skip-tests, --skip-trial or --allow-changes." >&2
        exit 2
        ;;
    esac
done

stop() {
    echo >&2
    echo "Stopped: $1" >&2
    exit 1
}

# True when something differs from the last commit. Line ends do not count.
has_changes() {
    ! git diff --ignore-cr-at-eol --quiet HEAD || [ -n "$(git ls-files --others --exclude-standard)" ]
}

# What the release needs is looked at first, so that it stops at once, and
# not after the tests and the build.
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
for manifest in crates/dodavo-ffi/Cargo.toml crates/dodavo-linux/Cargo.toml; do
    other=$(sed -n 's/^version = "\(.*\)"/\1/p' "$manifest" | head -1)
    [ "$version" = "$other" ] || stop "Cargo.toml says version $version, and $manifest says $other. Make them the same."
done

# The archive is the last commit, so what is not committed is not in it.
if has_changes; then
    stop "there are uncommitted changes. A release is made from what is committed. Commit them first."
fi
if [ "$allow_changes" = 0 ]; then
    if tagged=$(git rev-parse -q --verify "refs/tags/v$version^{commit}") && [ "$tagged" != "$(git rev-parse HEAD)" ]; then
        stop "v$version is already tagged on another commit, so this version has been released. Set a new version in the Cargo.toml files."
    fi
fi
cargo about --version >/dev/null 2>&1 \
    || stop "cargo-about is missing. Install it: cargo install cargo-about --locked --features cli"

mkdir -p target/linux
log="$root/target/linux/release.log"
: >"$log"
archive="target/linux/Dodavo-$version-linux.tar.gz"

# Says what is going on, and keeps what the step prints for when it fails.
step() {
    local what="$1"
    shift
    echo "$what"
    {
        echo
        echo "=== $what"
    } >>"$log"
    if ! "$@" >>"$log" 2>&1; then
        echo >&2
        tail -n 25 "$log" >&2
        stop "that step failed. All that it printed is in target/linux/release.log."
    fi
}

check_licenses() {
    linux/licenses.sh || return 1
    if ! git diff --ignore-cr-at-eol --quiet -- res/third-party-licenses-linux.txt; then
        echo "res/third-party-licenses-linux.txt has changed: dependencies or Rust were updated. Commit it first."
        return 1
    fi
}

make_archive() {
    git archive --format=tar.gz --prefix="Dodavo-$version/" -o "$archive" HEAD || return 1
    (cd target/linux && sha256sum "Dodavo-$version-linux.tar.gz" > "Dodavo-$version-linux.tar.gz.sha256")
}

# The archive as a user gets it: unpacked somewhere else, built by its own
# install script with what is in it and nothing of this folder, installed
# into a home folder of its own, and removed again.
try_archive() {
    local work
    work=$(mktemp -d) || return 1
    # shellcheck disable=SC2064
    trap "rm -rf '$work'" RETURN
    mkdir -p "$work/home" "$work/src" || return 1
    tar -xzf "$archive" -C "$work/src" || return 1
    local source="$work/src/Dodavo-$version"
    [ -x "$source/linux/install.sh" ] || { echo "The archive has no linux/install.sh that can be run."; return 1; }
    env HOME="$work/home" XDG_DATA_HOME= XDG_CONFIG_HOME= XDG_CACHE_HOME= \
        CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" \
        CARGO_TARGET_DIR="$work/target" \
        sh "$source/linux/install.sh" --update --report "$work/report.txt" --log "$work/build.log" || {
        cat "$work/report.txt" 2>/dev/null
        tail -n 40 "$work/build.log" 2>/dev/null
        return 1
    }
    [ -x "$work/home/.local/bin/dodavo" ] || { echo "The install script did not install the program."; return 1; }
    if command -v desktop-file-validate >/dev/null; then
        desktop-file-validate "$work/home/.local/share/applications/com.hrvojekatic.dodavo.desktop" || return 1
    fi
    env HOME="$work/home" XDG_DATA_HOME= XDG_CONFIG_HOME= XDG_CACHE_HOME= \
        sh "$work/home/.local/bin/dodavo-uninstall" --purge || return 1
    [ ! -e "$work/home/.local/bin/dodavo" ] || { echo "The uninstaller left the program."; return 1; }
}

step "Checking the third-party licenses…" check_licenses
if [ "$run_tests" = 1 ]; then
    # One at a time: the network tests start real iroh endpoints.
    step "Running the tests…" cargo test --workspace -- --test-threads=1
    step "Running the tests of the install script…" sh linux/tests/install_test.sh
fi
step "Making the archive…" make_archive
if [ "$run_trial" = 1 ]; then
    step "Building and installing from the archive, as a user would. This takes several minutes…" try_archive
fi

echo
echo "Done: $archive"
echo "Publish it with linux/publish.sh."
