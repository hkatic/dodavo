#!/bin/bash
# Writes res/third-party-licenses-linux.txt: the licenses of every crate
# compiled into the Linux program, then those of the Rust standard library,
# and a word on the libraries of the system that the program uses. Run it
# after changing dependencies or toolchains, and commit the file together
# with Cargo.lock. Needs cargo-about
# (cargo install cargo-about --locked --features cli).
#
# What is accepted is in installer/about.toml, which lists the licenses for
# Windows. Written only when the text changes: cargo rebuilds on its
# modification time.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"

dest=res/third-party-licenses-linux.txt
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# The same configuration, for what is compiled for Linux, and the same
# layout, which says what comes last.
sed -e 's/^targets = .*/targets = ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"]/' \
    installer/about.toml > "$work/about.toml"
sed -e 's/^library, which every Rust program contains, follows at the end\.$/library, which every Rust program contains, follows them, and then the\
libraries of the system that Dodavo uses./' installer/about.hbs > "$work/about.hbs"
grep -q '^libraries of the system that Dodavo uses\.$' "$work/about.hbs"

cargo about generate --locked --fail -c "$work/about.toml" \
    -m crates/dodavo-linux/Cargo.toml "$work/about.hbs" | tr -d '\r' > "$work/crates.txt"

sysroot=$(rustc --print sysroot)
library="$sysroot/share/doc/rust/COPYRIGHT-library.html"
rust_version=$(rustc --version | cut -d' ' -f2)
{
    cat "$work/crates.txt"
    echo
    echo "================================================================================"
    echo "The Rust standard library ($rust_version)"
    echo "================================================================================"
    echo
    if [ -f "$library" ]; then
        sed -e 's/<[^>]*>//g' "$library"
    else
        echo "Rust is dual licensed under the MIT license and the Apache License, version 2.0."
        echo "See https://github.com/rust-lang/rust/blob/master/COPYRIGHT"
    fi
    echo
    echo "================================================================================"
    echo "The libraries of the system"
    echo "================================================================================"
    echo
    echo "Dodavo uses GTK 4 (https://gtk.org) and libadwaita"
    echo "(https://gnome.pages.gitlab.gnome.org/libadwaita/) for its windows, and the"
    echo "libraries that those two use. They are part of your system and are not"
    echo "included in Dodavo. Both are licensed under the GNU Lesser General Public"
    echo "License, version 2.1 or later; your system has the text of that license and"
    echo "of the licenses of its other libraries."
} > "$work/all.txt"

if ! cmp -s "$work/all.txt" "$dest"; then
    cp "$work/all.txt" "$dest"
fi
wc -c "$dest"
