#!/bin/sh
# Tries linux/install.sh in a home folder of its own: that it installs what
# it says, that the entry in the applications menu is one the desktop takes,
# that it uninstalls all of it and nothing else, and that every text is
# there in every language. Builds nothing.
#
#   linux/tests/install_test.sh
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd)
script=$root/linux/install.sh
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
home=$work/home
mkdir -p "$home"

failed=0
check() {
    if ! "$@"; then
        echo "FAILED: $*" >&2
        failed=1
    fi
}
# The script in a world of its own: no settings of the user who runs the test.
run() {
    env -i PATH="$PATH" HOME="$home" "$@"
}

# Every text in every language, with the same places for values.
keys=$(sed -n '/^text_en() {$/,/^}$/s/^    \([a-z_]*\)) .*/\1/p' "$script")
check [ -n "$keys" ]
for language in en hr sr sl; do
    theirs=$(sed -n "/^text_$language() {\$/,/^}\$/s/^    \\([a-z_]*\\)) .*/\\1/p" "$script")
    check [ "$keys" = "$theirs" ]
    for key in $keys; do
        places=$(sed -n "/^text_en() {\$/,/^}\$/p" "$script" | sed -n "s/^    $key) //p" | grep -o '%s' | wc -l)
        there=$(sed -n "/^text_$language() {\$/,/^}\$/p" "$script" | sed -n "s/^    $key) //p" | grep -o '%s' | wc -l)
        check [ "$places" = "$there" ]
    done
done

# Installing a built program.
printf 'program' >"$work/built"
check run sh "$script" --binary "$work/built" >/dev/null
check [ "$(cat "$home/.local/bin/dodavo")" = program ]
check [ -x "$home/.local/bin/dodavo" ]
check [ -x "$home/.local/bin/dodavo-uninstall" ]
check [ -f "$home/.local/share/icons/hicolor/scalable/apps/com.hrvojekatic.dodavo.svg" ]
check [ -f "$home/.local/share/icons/hicolor/symbolic/apps/com.hrvojekatic.dodavo-symbolic.svg" ]
check [ -f "$home/.local/share/doc/dodavo/LICENSE" ]
entry=$home/.local/share/applications/com.hrvojekatic.dodavo.desktop
check grep -q "^Exec=\"$home/.local/bin/dodavo\" --send %F\$" "$entry"
if command -v desktop-file-validate >/dev/null 2>&1; then
    check desktop-file-validate "$entry"
fi

# Installing again replaces the program: that is an update.
printf 'newer' >"$work/built"
check run sh "$script" --update --binary "$work/built" >/dev/null
check [ "$(cat "$home/.local/bin/dodavo")" = newer ]

# What Dodavo wrote itself, beside what is the user's own.
scripts=$home/.local/share/nautilus/scripts
mkdir -p "$scripts" "$home/.config/autostart" "$home/.local/share/Dodavo"
printf '#!/bin/sh\n# com.hrvojekatic.dodavo\n' >"$scripts/Send with Dodavo"
printf '#!/bin/sh\n# mine\n' >"$scripts/My own script"
: >"$home/.config/autostart/com.hrvojekatic.dodavo.desktop"
: >"$home/.config/autostart/com.hrvojekatic.dodavo.profile_ana.desktop"
: >"$home/.config/autostart/another.desktop"
: >"$home/.local/share/Dodavo/config.json"

# Uninstalling, from the installed copy: the settings stay unless asked.
check run sh "$home/.local/bin/dodavo-uninstall" </dev/null >/dev/null
left=$(cd "$home" && find . -type f ! -name '*.cache' | sort | tr '\n' ' ')
check [ "$left" = "./.config/autostart/another.desktop ./.local/share/Dodavo/config.json ./.local/share/nautilus/scripts/My own script " ]
# Every folder that the program writes such entries to is one that the
# uninstaller looks in.
for folder in $(sed -n 's/^        \(data\|config\)\.join("\(.*\)"),$/\2/p' "$root/crates/dodavo-linux/src/shell.rs"); do
    check grep -q "remove_marked \"\$[a-z_]*/$folder\"" "$script"
done
check [ "$(sed -n 's/^const MARK: &str = "\(.*\)";$/\1/p' "$root/crates/dodavo-linux/src/shell.rs")" = "# com.hrvojekatic.dodavo" ]

# With --purge they go too. Nothing is installed by then, so install first.
check run sh "$script" --binary "$work/built" >/dev/null
check run sh "$script" --uninstall --purge >/dev/null
check [ ! -e "$home/.local/share/Dodavo" ]
check [ ! -e "$home/.local/bin/dodavo" ]
check [ ! -e "$home/.local/bin/dodavo-uninstall" ]

# What goes wrong says so by its exit code.
code=0
run sh "$script" --uninstall >/dev/null 2>&1 || code=$?
check [ "$code" = 1 ]
code=0
run sh "$script" --no-such-option >/dev/null 2>&1 || code=$?
check [ "$code" = 2 ]
code=0
run sh "$script" --binary "$work/missing" --report "$work/report" >/dev/null 2>&1 || code=$?
check [ "$code" = 5 ]
check [ -s "$work/report" ]

if [ "$failed" = 0 ]; then
    echo "install.sh: all checks passed"
else
    exit 1
fi
