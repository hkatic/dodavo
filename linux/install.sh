#!/bin/sh
# Builds Dodavo on this computer and installs it for the user who runs this,
# on any Linux distribution. It also updates a copy that is installed, and
# uninstalls it.
#
#   linux/install.sh                build and install, or update
#   linux/install.sh --uninstall    remove Dodavo; --purge also its settings
#   dodavo-uninstall                the same, from the installed copy
#
# Nothing is installed outside the user's home folder, and nothing needs an
# administrator, except the packages the build needs when they are missing:
# the script then shows the command that installs them, and runs it only
# when the user says so.
#
# What it installs (the folders follow XDG_DATA_HOME where that is set):
#   ~/.local/bin/dodavo                     the program
#   ~/.local/bin/dodavo-uninstall           this script
#   ~/.local/share/applications/…desktop    the entry in the applications menu
#   ~/.local/share/icons/hicolor/…          the icon
#   ~/.local/share/doc/dodavo/              the license texts
#
# Dodavo itself runs this with --update to install a new version (see
# crates/dodavo-linux/src/update.rs), and tells installed copies apart from
# others by dodavo-uninstall beside the program. Keep the options that the
# program passes, and the exit codes, as they are: a released copy runs the
# script of the version that follows it.
#
# Exit codes: 0 done, 1 another failure, 2 wrong options, 3 the build lacks
# something, 4 the build failed, 5 the files could not be installed.
#
# Written for any POSIX shell (dash, busybox, bash).

set -u

APP_ID=com.hrvojekatic.dodavo
MIN_GTK=4.14
MIN_ADWAITA=1.5

here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
root=$(dirname -- "$here")

# --- Texts, in the languages of Dodavo. ---------------------------------

text_en() {
    case "$1" in
    usage) echo "Usage: install.sh [options]

Builds Dodavo on this computer and installs it for you. Run it again with a
newer copy of Dodavo's source to update.

  --uninstall     remove Dodavo from this computer
  --purge         with --uninstall: also delete your settings, your Contact ID
                  and your conversations
  --yes           answer yes to every question
  --lang CODE     the language of this script: en, hr, sr-Latn or sl
  --binary FILE   install this built program and build nothing
  --prefix DIR    install below DIR instead of ~/.local
  --help          show this text" ;;
    unknown_option) echo "Unknown option: %s" ;;
    option_needs_value) echo "The option %s needs a value." ;;
    as_root) echo "Run this as yourself, not as root or with sudo: Dodavo is installed for one user." ;;
    no_source) echo "The source of Dodavo is not beside this script (no Cargo.toml in %s)." ;;
    checking) echo "Checking what the build needs…" ;;
    missing) echo "To build Dodavo, this computer still needs:" ;;
    need_cc) echo "a C compiler (cc)" ;;
    need_pkg_config) echo "pkg-config" ;;
    need_gtk) echo "the development files of GTK %s or later" ;;
    need_adwaita) echo "the development files of libadwaita %s or later" ;;
    old_gtk) echo "GTK %s or later (this system has GTK %s, which is too old for Dodavo)" ;;
    old_adwaita) echo "libadwaita %s or later (this system has libadwaita %s, which is too old for Dodavo)" ;;
    too_old) echo "Dodavo needs a newer system: Ubuntu 24.04, Linux Mint 22, Debian 13, Fedora 40, or a later one." ;;
    command_is) echo "This command installs them:" ;;
    run_command) echo "Run it now? It asks for your password." ;;
    run_as_admin) echo "Run it as an administrator, then run this script again." ;;
    use_package_manager) echo "Install them with the package manager of your system, then run this script again." ;;
    packages_failed) echo "The packages could not be installed." ;;
    no_rust) echo "Dodavo is written in Rust, and this computer has no Rust." ;;
    old_rust) echo "Dodavo needs Rust %s or later to be built. This computer has Rust %s." ;;
    offer_rustup) echo "Install the current Rust now, for you alone, with rustup (https://rustup.rs)? It takes about 1 GB in your home folder." ;;
    offer_rustup_update) echo "Update Rust now with rustup?" ;;
    rustup_needs_curl) echo "Installing Rust needs curl or wget. Install one of them, or install Rust %s or later yourself (https://rustup.rs), then run this script again." ;;
    rust_failed) echo "Rust could not be installed." ;;
    rust_yourself) echo "Install Rust %s or later (https://rustup.rs), then run this script again." ;;
    building) echo "Building Dodavo %s. This can take several minutes…" ;;
    build_failed) echo "Dodavo could not be built." ;;
    build_log) echo "What the build said is in: %s" ;;
    no_binary) echo "There is no built program at %s." ;;
    install_failed) echo "Dodavo could not be installed: %s could not be written." ;;
    installed) echo "Dodavo %s is installed." ;;
    find_it) echo "You find it in the applications menu, or start it with: %s" ;;
    restart) echo "Dodavo is running. Quit it and start it again to use the new version." ;;
    quit_first) echo "Dodavo is running. Quit it first (File > Quit Dodavo), then run this again." ;;
    not_installed) echo "Dodavo is not installed in %s." ;;
    uninstalled) echo "Dodavo is uninstalled." ;;
    kept) echo "Your settings, your Contact ID and your conversations are still in %s. Run this with --uninstall --purge to delete them too." ;;
    ask_purge) echo "Delete your settings, your Contact ID and your conversations in %s too? This cannot be undone." ;;
    purged) echo "Your settings, your Contact ID and your conversations are deleted." ;;
    yes_no) echo "[y/N]" ;;
    generic_name) echo "File Transfer" ;;
    comment) echo "Send files and folders directly between computers and phones" ;;
    esac
}

text_hr() {
    case "$1" in
    usage) echo "Upotreba: install.sh [mogućnosti]

Izgrađuje Dodavo na ovom računalu i instalira ga za vas. Pokrenite ponovno s
novijom kopijom izvornog koda aplikacije Dodavo da biste ga ažurirali.

  --uninstall     uklanja Dodavo s ovog računala
  --purge         uz --uninstall: briše i vaše postavke, vaš ID kontakta
                  i vaše razgovore
  --yes           odgovara potvrdno na svako pitanje
  --lang KOD      jezik ove skripte: en, hr, sr-Latn ili sl
  --binary DAT    instalira ovaj izgrađeni program i ne izgrađuje ništa
  --prefix MAPA   instalira u MAPU umjesto u ~/.local
  --help          prikazuje ovaj tekst" ;;
    unknown_option) echo "Nepoznata mogućnost: %s" ;;
    option_needs_value) echo "Mogućnost %s treba vrijednost." ;;
    as_root) echo "Pokrenite ovo kao vi, a ne kao root ili sa sudo: Dodavo se instalira za jednog korisnika." ;;
    no_source) echo "Izvorni kod aplikacije Dodavo nije uz ovu skriptu (u %s nema datoteke Cargo.toml)." ;;
    checking) echo "Provjeravam što je potrebno za izgradnju…" ;;
    missing) echo "Za izgradnju aplikacije Dodavo ovom računalu još treba:" ;;
    need_cc) echo "prevoditelj za C (cc)" ;;
    need_pkg_config) echo "pkg-config" ;;
    need_gtk) echo "razvojne datoteke za GTK %s ili noviji" ;;
    need_adwaita) echo "razvojne datoteke za libadwaita %s ili noviju" ;;
    old_gtk) echo "GTK %s ili noviji (ovaj sustav ima GTK %s, koji je prestar za Dodavo)" ;;
    old_adwaita) echo "libadwaita %s ili novija (ovaj sustav ima libadwaita %s, koja je prestara za Dodavo)" ;;
    too_old) echo "Dodavo treba noviji sustav: Ubuntu 24.04, Linux Mint 22, Debian 13, Fedora 40 ili noviji." ;;
    command_is) echo "Ova ih naredba instalira:" ;;
    run_command) echo "Pokrenuti je sada? Zatražit će vašu lozinku." ;;
    run_as_admin) echo "Pokrenite je kao administrator, a zatim ponovno pokrenite ovu skriptu." ;;
    use_package_manager) echo "Instalirajte ih upraviteljem paketa svog sustava, a zatim ponovno pokrenite ovu skriptu." ;;
    packages_failed) echo "Pakete nije bilo moguće instalirati." ;;
    no_rust) echo "Dodavo je napisan u jeziku Rust, a na ovom računalu nema Rusta." ;;
    old_rust) echo "Za izgradnju aplikacije Dodavo treba Rust %s ili noviji. Ovo računalo ima Rust %s." ;;
    offer_rustup) echo "Instalirati sada najnoviji Rust, samo za vas, pomoću alata rustup (https://rustup.rs)? Zauzima oko 1 GB u vašoj osobnoj mapi." ;;
    offer_rustup_update) echo "Ažurirati Rust sada pomoću alata rustup?" ;;
    rustup_needs_curl) echo "Za instalaciju Rusta treba curl ili wget. Instalirajte jedan od njih ili sami instalirajte Rust %s ili noviji (https://rustup.rs), a zatim ponovno pokrenite ovu skriptu." ;;
    rust_failed) echo "Rust nije bilo moguće instalirati." ;;
    rust_yourself) echo "Instalirajte Rust %s ili noviji (https://rustup.rs), a zatim ponovno pokrenite ovu skriptu." ;;
    building) echo "Izgrađujem Dodavo %s. To može potrajati nekoliko minuta…" ;;
    build_failed) echo "Dodavo nije bilo moguće izgraditi." ;;
    build_log) echo "Što je izgradnja ispisala nalazi se u: %s" ;;
    no_binary) echo "Na %s nema izgrađenog programa." ;;
    install_failed) echo "Dodavo nije bilo moguće instalirati: %s nije bilo moguće zapisati." ;;
    installed) echo "Dodavo %s je instaliran." ;;
    find_it) echo "Nalazi se u izborniku aplikacija, a možete ga pokrenuti i ovako: %s" ;;
    restart) echo "Dodavo je pokrenut. Zatvorite ga i ponovno pokrenite da biste koristili novu verziju." ;;
    quit_first) echo "Dodavo je pokrenut. Najprije ga zatvorite (Datoteka > Zatvori Dodavo), a zatim ovo pokrenite ponovno." ;;
    not_installed) echo "Dodavo nije instaliran u %s." ;;
    uninstalled) echo "Dodavo je deinstaliran." ;;
    kept) echo "Vaše postavke, vaš ID kontakta i vaši razgovori i dalje su u %s. Pokrenite ovo uz --uninstall --purge da biste izbrisali i njih." ;;
    ask_purge) echo "Izbrisati i vaše postavke, vaš ID kontakta i vaše razgovore u %s? To se ne može poništiti." ;;
    purged) echo "Vaše postavke, vaš ID kontakta i vaši razgovori su izbrisani." ;;
    yes_no) echo "[d/N]" ;;
    generic_name) echo "Prijenos datoteka" ;;
    comment) echo "Šaljite datoteke i mape izravno između računala i telefona" ;;
    esac
}

text_sr() {
    case "$1" in
    usage) echo "Upotreba: install.sh [opcije]

Gradi Dodavo na ovom računaru i instalira ga za vas. Pokrenite ponovo sa
novijom kopijom izvornog koda aplikacije Dodavo da biste ga ažurirali.

  --uninstall     uklanja Dodavo sa ovog računara
  --purge         uz --uninstall: briše i vaša podešavanja, vaš ID kontakta
                  i vaše razgovore
  --yes           odgovara potvrdno na svako pitanje
  --lang KOD      jezik ove skripte: en, hr, sr-Latn ili sl
  --binary DAT    instalira ovaj izgrađeni program i ne gradi ništa
  --prefix FASC   instalira u FASC umesto u ~/.local
  --help          prikazuje ovaj tekst" ;;
    unknown_option) echo "Nepoznata opcija: %s" ;;
    option_needs_value) echo "Opciji %s je potrebna vrednost." ;;
    as_root) echo "Pokrenite ovo kao vi, a ne kao root ili sa sudo: Dodavo se instalira za jednog korisnika." ;;
    no_source) echo "Izvorni kôd aplikacije Dodavo nije uz ovu skriptu (u %s nema datoteke Cargo.toml)." ;;
    checking) echo "Proveravam šta je potrebno za izgradnju…" ;;
    missing) echo "Za izgradnju aplikacije Dodavo ovom računaru još treba:" ;;
    need_cc) echo "prevodilac za C (cc)" ;;
    need_pkg_config) echo "pkg-config" ;;
    need_gtk) echo "razvojne datoteke za GTK %s ili noviji" ;;
    need_adwaita) echo "razvojne datoteke za libadwaita %s ili noviju" ;;
    old_gtk) echo "GTK %s ili noviji (ovaj sistem ima GTK %s, koji je previše star za Dodavo)" ;;
    old_adwaita) echo "libadwaita %s ili novija (ovaj sistem ima libadwaita %s, koja je previše stara za Dodavo)" ;;
    too_old) echo "Aplikaciji Dodavo je potreban noviji sistem: Ubuntu 24.04, Linux Mint 22, Debian 13, Fedora 40 ili noviji." ;;
    command_is) echo "Ova komanda ih instalira:" ;;
    run_command) echo "Pokrenuti je sada? Zatražiće vašu lozinku." ;;
    run_as_admin) echo "Pokrenite je kao administrator, a zatim ponovo pokrenite ovu skriptu." ;;
    use_package_manager) echo "Instalirajte ih menadžerom paketa svog sistema, a zatim ponovo pokrenite ovu skriptu." ;;
    packages_failed) echo "Pakete nije bilo moguće instalirati." ;;
    no_rust) echo "Dodavo je napisan u jeziku Rust, a na ovom računaru nema Rusta." ;;
    old_rust) echo "Za izgradnju aplikacije Dodavo potreban je Rust %s ili noviji. Ovaj računar ima Rust %s." ;;
    offer_rustup) echo "Instalirati sada najnoviji Rust, samo za vas, pomoću alata rustup (https://rustup.rs)? Zauzima oko 1 GB u vašoj ličnoj fascikli." ;;
    offer_rustup_update) echo "Ažurirati Rust sada pomoću alata rustup?" ;;
    rustup_needs_curl) echo "Za instalaciju Rusta potreban je curl ili wget. Instalirajte jedan od njih ili sami instalirajte Rust %s ili noviji (https://rustup.rs), a zatim ponovo pokrenite ovu skriptu." ;;
    rust_failed) echo "Rust nije bilo moguće instalirati." ;;
    rust_yourself) echo "Instalirajte Rust %s ili noviji (https://rustup.rs), a zatim ponovo pokrenite ovu skriptu." ;;
    building) echo "Gradim Dodavo %s. To može potrajati nekoliko minuta…" ;;
    build_failed) echo "Dodavo nije bilo moguće izgraditi." ;;
    build_log) echo "Ono što je izgradnja ispisala nalazi se u: %s" ;;
    no_binary) echo "Na %s nema izgrađenog programa." ;;
    install_failed) echo "Dodavo nije bilo moguće instalirati: %s nije bilo moguće upisati." ;;
    installed) echo "Dodavo %s je instaliran." ;;
    find_it) echo "Nalazi se u meniju aplikacija, a možete ga pokrenuti i ovako: %s" ;;
    restart) echo "Dodavo je pokrenut. Zatvorite ga i ponovo pokrenite da biste koristili novu verziju." ;;
    quit_first) echo "Dodavo je pokrenut. Prvo ga zatvorite (Datoteka > Zatvori Dodavo), a zatim ovo pokrenite ponovo." ;;
    not_installed) echo "Dodavo nije instaliran u %s." ;;
    uninstalled) echo "Dodavo je deinstaliran." ;;
    kept) echo "Vaša podešavanja, vaš ID kontakta i vaši razgovori su i dalje u %s. Pokrenite ovo uz --uninstall --purge da biste izbrisali i njih." ;;
    ask_purge) echo "Izbrisati i vaša podešavanja, vaš ID kontakta i vaše razgovore u %s? Ovo se ne može opozvati." ;;
    purged) echo "Vaša podešavanja, vaš ID kontakta i vaši razgovori su izbrisani." ;;
    yes_no) echo "[d/N]" ;;
    generic_name) echo "Prenos datoteka" ;;
    comment) echo "Šaljite datoteke i fascikle direktno između računara i telefona" ;;
    esac
}

text_sl() {
    case "$1" in
    usage) echo "Uporaba: install.sh [možnosti]

Zgradi Dodavo na tem računalniku in ga namesti za vas. Zaženite znova z
novejšo kopijo izvorne kode aplikacije Dodavo, da ga posodobite.

  --uninstall     odstrani Dodavo s tega računalnika
  --purge         z --uninstall: izbriše tudi vaše nastavitve, vaš ID stika
                  in vaše pogovore
  --yes           na vsako vprašanje odgovori pritrdilno
  --lang KODA     jezik tega skripta: en, hr, sr-Latn ali sl
  --binary DAT    namesti ta zgrajeni program in ne gradi ničesar
  --prefix MAPA   namesti v MAPO namesto v ~/.local
  --help          prikaže to besedilo" ;;
    unknown_option) echo "Neznana možnost: %s" ;;
    option_needs_value) echo "Možnost %s potrebuje vrednost." ;;
    as_root) echo "Zaženite to kot vi, ne kot root ali s sudo: Dodavo se namesti za enega uporabnika." ;;
    no_source) echo "Izvorne kode aplikacije Dodavo ni ob tem skriptu (v %s ni datoteke Cargo.toml)." ;;
    checking) echo "Preverjam, kaj je potrebno za gradnjo …" ;;
    missing) echo "Za gradnjo aplikacije Dodavo ta računalnik še potrebuje:" ;;
    need_cc) echo "prevajalnik za C (cc)" ;;
    need_pkg_config) echo "pkg-config" ;;
    need_gtk) echo "razvojne datoteke za GTK %s ali novejši" ;;
    need_adwaita) echo "razvojne datoteke za libadwaita %s ali novejšo" ;;
    old_gtk) echo "GTK %s ali novejši (ta sistem ima GTK %s, ki je za Dodavo prestar)" ;;
    old_adwaita) echo "libadwaita %s ali novejša (ta sistem ima libadwaita %s, ki je za Dodavo prestara)" ;;
    too_old) echo "Dodavo potrebuje novejši sistem: Ubuntu 24.04, Linux Mint 22, Debian 13, Fedora 40 ali novejšega." ;;
    command_is) echo "Namesti jih ta ukaz:" ;;
    run_command) echo "Ga želite zagnati zdaj? Vprašal bo za vaše geslo." ;;
    run_as_admin) echo "Zaženite ga kot skrbnik, nato znova zaženite ta skript." ;;
    use_package_manager) echo "Namestite jih z upraviteljem paketov svojega sistema, nato znova zaženite ta skript." ;;
    packages_failed) echo "Paketov ni bilo mogoče namestiti." ;;
    no_rust) echo "Dodavo je napisan v jeziku Rust, na tem računalniku pa Rusta ni." ;;
    old_rust) echo "Za gradnjo aplikacije Dodavo je potreben Rust %s ali novejši. Ta računalnik ima Rust %s." ;;
    offer_rustup) echo "Želite zdaj namestiti najnovejši Rust, samo za vas, z orodjem rustup (https://rustup.rs)? V vaši domači mapi zasede približno 1 GB." ;;
    offer_rustup_update) echo "Želite zdaj posodobiti Rust z orodjem rustup?" ;;
    rustup_needs_curl) echo "Za namestitev Rusta je potreben curl ali wget. Namestite enega od njiju ali sami namestite Rust %s ali novejši (https://rustup.rs), nato znova zaženite ta skript." ;;
    rust_failed) echo "Rusta ni bilo mogoče namestiti." ;;
    rust_yourself) echo "Namestite Rust %s ali novejši (https://rustup.rs), nato znova zaženite ta skript." ;;
    building) echo "Gradim Dodavo %s. To lahko traja nekaj minut …" ;;
    build_failed) echo "Aplikacije Dodavo ni bilo mogoče zgraditi." ;;
    build_log) echo "Kar je izpisala gradnja, je v: %s" ;;
    no_binary) echo "Na %s ni zgrajenega programa." ;;
    install_failed) echo "Aplikacije Dodavo ni bilo mogoče namestiti: %s ni bilo mogoče zapisati." ;;
    installed) echo "Dodavo %s je nameščen." ;;
    find_it) echo "Najdete ga v meniju aplikacij, zaženete pa ga lahko tudi tako: %s" ;;
    restart) echo "Dodavo se izvaja. Zaprite ga in ga znova zaženite, da boste uporabljali novo različico." ;;
    quit_first) echo "Dodavo se izvaja. Najprej ga zaprite (Datoteka > Zapri Dodavo), nato to zaženite znova." ;;
    not_installed) echo "Dodavo ni nameščen v %s." ;;
    uninstalled) echo "Dodavo je odstranjen." ;;
    kept) echo "Vaše nastavitve, vaš ID stika in vaši pogovori so še vedno v %s. Zaženite to z --uninstall --purge, da izbrišete tudi te." ;;
    ask_purge) echo "Želite izbrisati tudi svoje nastavitve, svoj ID stika in svoje pogovore v %s? Tega ni mogoče razveljaviti." ;;
    purged) echo "Vaše nastavitve, vaš ID stika in vaši pogovori so izbrisani." ;;
    yes_no) echo "[d/N]" ;;
    generic_name) echo "Prenos datotek" ;;
    comment) echo "Pošiljajte datoteke in mape neposredno med računalniki in telefoni" ;;
    esac
}

# The language of a locale as the system writes it (hr_HR.UTF-8), or of a
# code as Dodavo writes it (sr-Latn).
language_of() {
    case "$1" in
    hr | hr[_.@-]*) echo hr ;;
    sr | sr[_.@-]*) echo sr ;;
    sl | sl[_.@-]*) echo sl ;;
    *) echo en ;;
    esac
}

lang=$(language_of "${DODAVO_LANG:-${LC_ALL:-${LC_MESSAGES:-${LANG:-en}}}}")

# The text of a key in the language that holds, as a printf format.
text() {
    "text_$lang" "$1"
}

# say KEY [values]: a line for the user.
say() {
    key=$1
    shift
    # The texts are the formats: they hold the only place for each value.
    # shellcheck disable=SC2059
    printf "$(text "$key")\n" "$@"
}

# The reason of a failure also goes where the program asked for it.
report=
fail() {
    code=$1
    shift
    say "$@" >&2
    if [ -n "$report" ]; then
        say "$@" >"$report" 2>/dev/null
    fi
    exit "$code"
}

# --- Options. ------------------------------------------------------------

mode=install
case "$(basename -- "$0")" in
dodavo-uninstall*) mode=uninstall ;;
esac
purge=0
assume_yes=0
binary=
prefix=
log=

while [ $# -gt 0 ]; do
    case "$1" in
    --uninstall) mode=uninstall ;;
    --update) mode=update ;;
    --purge) purge=1 ;;
    --yes | -y) assume_yes=1 ;;
    --help | -h)
        say usage
        exit 0
        ;;
    --lang | --binary | --prefix | --report | --log)
        [ $# -ge 2 ] || {
            say option_needs_value "$1" >&2
            exit 2
        }
        case "$1" in
        --lang) lang=$(language_of "$2") ;;
        --binary) binary=$2 ;;
        --prefix) prefix=$2 ;;
        --report) report=$2 ;;
        --log) log=$2 ;;
        esac
        shift
        ;;
    *)
        say unknown_option "$1" >&2
        say usage >&2
        exit 2
        ;;
    esac
    shift
done

[ "$(id -u)" != 0 ] || fail 1 as_root

# An update that the program runs asks nothing: nobody sees the questions.
interactive=1
[ "$mode" = update ] && interactive=0

# confirm KEY [values]: asks a question whose answer is yes or no. No is the
# answer of who only presses Enter, and of a run that nobody watches.
confirm() {
    [ "$assume_yes" = 1 ] && return 0
    [ "$interactive" = 1 ] || return 1
    [ -t 0 ] || return 1
    key=$1
    shift
    # shellcheck disable=SC2059
    printf "$(text "$key") $(text yes_no) " "$@"
    read -r answer || return 1
    case "$answer" in
    [yYdD] | [yY][eE][sS] | [dD][aA]) return 0 ;;
    *) return 1 ;;
    esac
}

# --- Where things go. ----------------------------------------------------

user_share=${XDG_DATA_HOME:-$HOME/.local/share}
if [ -n "$prefix" ]; then
    share=$prefix/share
else
    prefix=$HOME/.local
    share=$user_share
fi
bin=$prefix/bin
config=${XDG_CONFIG_HOME:-$HOME/.config}
cache=${XDG_CACHE_HOME:-$HOME/.cache}
# Where Dodavo keeps the settings, the Contact ID and the conversations.
data=$user_share/Dodavo

program=$bin/dodavo
uninstaller=$bin/dodavo-uninstall
desktop=$share/applications/$APP_ID.desktop
icon=$share/icons/hicolor/scalable/apps/$APP_ID.svg
symbolic=$share/icons/hicolor/symbolic/apps/$APP_ID-symbolic.svg
docs=$share/doc/dodavo

# Whether a copy of Dodavo runs for this user.
running() {
    command -v pgrep >/dev/null 2>&1 && pgrep -u "$(id -u)" -x dodavo >/dev/null 2>&1
}

# --- Uninstalling. -------------------------------------------------------

# The entries that Dodavo itself added to the file managers' menus (see
# crates/dodavo-linux/src/shell.rs): each carries the name of the application
# in a line of its own, by which it is told from the user's own files.
remove_marked() {
    [ -d "$1" ] || return 0
    for file in "$1"/*; do
        [ -f "$file" ] || continue
        if grep -q "^# $APP_ID\$" "$file" 2>/dev/null; then
            rm -f -- "$file"
        fi
    done
}

uninstall() {
    [ -e "$program" ] || [ -e "$desktop" ] || fail 1 not_installed "$prefix"
    running && fail 1 quit_first

    rm -f -- "$program" "$program.new" "$desktop" "$icon" "$symbolic"
    rm -f -- "$docs/LICENSE" "$docs/third-party-licenses.txt"
    rmdir -- "$docs" 2>/dev/null
    # What the program wrote: the start at login of each profile, and the
    # file managers' entries.
    rm -f -- "$config/autostart/$APP_ID.desktop" "$config/autostart/$APP_ID".profile_*.desktop
    remove_marked "$user_share/nautilus/scripts"
    remove_marked "$config/caja/scripts"
    remove_marked "$user_share/nemo/actions"
    remove_marked "$user_share/Thunar/sendto"
    remove_marked "$user_share/kio/servicemenus"
    remove_marked "$user_share/file-manager/actions"
    rm -rf -- "$cache/dodavo"
    refresh_menus

    say uninstalled
    if [ -d "$data" ]; then
        if [ "$purge" = 1 ] || confirm ask_purge "$data"; then
            rm -rf -- "$data"
            say purged
        else
            say kept "$data"
        fi
    fi
    # Last: the shell reads this script while it runs.
    rm -f -- "$uninstaller"
    exit 0
}

# The desktop reads its menus and icons again.
refresh_menus() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database -q "$share/applications" 2>/dev/null
    fi
    # A cache of the user's icons, where there is one, would hide a new icon.
    if [ -f "$share/icons/hicolor/icon-theme.cache" ] && command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -q -t -f "$share/icons/hicolor" 2>/dev/null
    fi
    [ -d "$share/icons/hicolor" ] && touch "$share/icons/hicolor" 2>/dev/null
    return 0
}

[ "$mode" = uninstall ] && uninstall

# --- What the build needs. -----------------------------------------------

[ -f "$root/Cargo.toml" ] || [ -n "$binary" ] || fail 1 no_source "$root"

version=
if [ -f "$root/Cargo.toml" ]; then
    version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1)
    min_rust=$(sed -n 's/^rust-version = "\(.*\)"/\1/p' "$root/crates/dodavo-linux/Cargo.toml" | head -n 1)
fi
min_rust=${min_rust:-1.92}

# at_least A B: whether version A is B or later, by their first two numbers.
at_least() {
    a_major=${1%%.*}
    a_rest=${1#*.}
    a_minor=${a_rest%%.*}
    b_major=${2%%.*}
    b_rest=${2#*.}
    b_minor=${b_rest%%.*}
    [ "$a_major" -gt "$b_major" ] 2>/dev/null && return 0
    [ "$a_major" -eq "$b_major" ] 2>/dev/null && [ "$a_minor" -ge "$b_minor" ] 2>/dev/null
}

# The command that installs what the build needs from the system, for the
# package manager that is here; empty for one this script does not know.
packages_command() {
    if command -v apt-get >/dev/null 2>&1; then
        echo "apt-get install -y build-essential pkg-config libgtk-4-dev libadwaita-1-dev"
    elif command -v dnf >/dev/null 2>&1; then
        echo "dnf install -y gcc pkgconf-pkg-config gtk4-devel libadwaita-devel"
    elif command -v pacman >/dev/null 2>&1; then
        echo "pacman -S --needed --noconfirm base-devel gtk4 libadwaita"
    elif command -v zypper >/dev/null 2>&1; then
        echo "zypper install -y gcc pkg-config gtk4-devel libadwaita-devel"
    elif command -v xbps-install >/dev/null 2>&1; then
        echo "xbps-install -y base-devel pkg-config gtk4-devel libadwaita-devel"
    elif command -v apk >/dev/null 2>&1; then
        echo "apk add build-base pkgconf gtk4.0-dev libadwaita-dev"
    fi
}

# Lists what is missing, one line each; nothing when all is there. A library
# that is too old is told apart: no package of this system mends that.
too_old=0
missing_packages() {
    command -v cc >/dev/null 2>&1 || command -v gcc >/dev/null 2>&1 || command -v clang >/dev/null 2>&1 ||
        say need_cc
    if ! command -v pkg-config >/dev/null 2>&1; then
        say need_pkg_config
        say need_gtk "$MIN_GTK"
        say need_adwaita "$MIN_ADWAITA"
        return
    fi
    if ! pkg-config --exists gtk4 2>/dev/null; then
        say need_gtk "$MIN_GTK"
    elif ! pkg-config --atleast-version="$MIN_GTK" gtk4; then
        say old_gtk "$MIN_GTK" "$(pkg-config --modversion gtk4)"
    fi
    if ! pkg-config --exists libadwaita-1 2>/dev/null; then
        say need_adwaita "$MIN_ADWAITA"
    elif ! pkg-config --atleast-version="$MIN_ADWAITA" libadwaita-1; then
        say old_adwaita "$MIN_ADWAITA" "$(pkg-config --modversion libadwaita-1)"
    fi
}

libraries_too_old() {
    command -v pkg-config >/dev/null 2>&1 || return 1
    { pkg-config --exists gtk4 2>/dev/null && ! pkg-config --atleast-version="$MIN_GTK" gtk4; } ||
        { pkg-config --exists libadwaita-1 2>/dev/null && ! pkg-config --atleast-version="$MIN_ADWAITA" libadwaita-1; }
}

check_packages() {
    missing=$(missing_packages)
    [ -z "$missing" ] && return 0

    say missing >&2
    printf '%s\n' "$missing" | sed 's/^/  - /' >&2
    if libraries_too_old; then
        fail 3 too_old
    fi
    command=$(packages_command)
    if [ -z "$command" ]; then
        fail 3 use_package_manager
    fi
    if command -v sudo >/dev/null 2>&1; then
        say command_is >&2
        printf '  sudo %s\n' "$command" >&2
        if confirm run_command; then
            # The words of the command are its arguments.
            # shellcheck disable=SC2086
            sudo $command || fail 3 packages_failed
            missing=$(missing_packages)
            [ -z "$missing" ] && return 0
            say missing >&2
            printf '%s\n' "$missing" | sed 's/^/  - /' >&2
            fail 3 packages_failed
        fi
        fail 3 use_package_manager
    fi
    say command_is >&2
    printf '  %s\n' "$command" >&2
    fail 3 run_as_admin
}

# The version of the Rust that is here, or nothing.
rust_version() {
    command -v cargo >/dev/null 2>&1 || return 0
    rustc --version 2>/dev/null | sed -n 's/^rustc \([0-9][0-9]*\.[0-9][0-9]*\).*/\1/p'
}

check_rust() {
    # Rust that rustup installed for this user is not on every shell's path.
    if [ -f "$HOME/.cargo/env" ]; then
        # shellcheck disable=SC1091
        . "$HOME/.cargo/env"
    fi
    have=$(rust_version)
    if [ -n "$have" ] && at_least "$have" "$min_rust"; then
        return 0
    fi
    if [ -z "$have" ]; then
        say no_rust >&2
    else
        say old_rust "$min_rust" "$have" >&2
    fi

    if command -v rustup >/dev/null 2>&1; then
        confirm offer_rustup_update || fail 3 rust_yourself "$min_rust"
        rustup update stable && rustup default stable || fail 3 rust_failed
    else
        if command -v curl >/dev/null 2>&1; then
            fetch="curl --proto =https --tlsv1.2 -sSf https://sh.rustup.rs"
        elif command -v wget >/dev/null 2>&1; then
            fetch="wget -qO- https://sh.rustup.rs"
        else
            fail 3 rustup_needs_curl "$min_rust"
        fi
        confirm offer_rustup || fail 3 rust_yourself "$min_rust"
        installer=$(mktemp) || fail 3 rust_failed
        # Fetched whole before any of it runs.
        # shellcheck disable=SC2086
        $fetch >"$installer" || {
            rm -f -- "$installer"
            fail 3 rust_failed
        }
        sh "$installer" -y --profile minimal --default-toolchain stable
        status=$?
        rm -f -- "$installer"
        [ "$status" = 0 ] || fail 3 rust_failed
        # shellcheck disable=SC1091
        [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
    fi
    have=$(rust_version)
    [ -n "$have" ] && at_least "$have" "$min_rust" || fail 3 rust_failed
}

# --- Building. -----------------------------------------------------------

build() {
    say checking
    check_packages
    check_rust

    say building "$version"
    target=${CARGO_TARGET_DIR:-$root/target}
    # No progress bar: a screen reader would read every step of it.
    export CARGO_TERM_PROGRESS_WHEN=never
    if [ "$interactive" = 1 ]; then
        (cd "$root" && cargo build --release --locked -p dodavo-linux) || fail 4 build_failed
    else
        log=${log:-$cache/dodavo/build.log}
        mkdir -p "$(dirname -- "$log")"
        if ! (cd "$root" && cargo build --release --locked -p dodavo-linux) >"$log" 2>&1; then
            say build_log "$log" >&2
            fail 4 build_failed
        fi
    fi
    binary=$target/release/dodavo-linux
}

# --- Installing. ---------------------------------------------------------

# A path as the Exec line of a desktop entry takes it: in double quotes,
# with what the quotes do not hold escaped.
quoted() {
    printf '"%s"' "$(printf '%s' "$1" | sed 's/[\\"`$]/\\&/g')"
}

# put FILE TO [MODE]: copies whole, so that TO is the old file or the new
# one at every moment; a program that runs keeps the file it started from.
put() {
    mkdir -p "$(dirname -- "$2")" &&
        cp -- "$1" "$2.new" &&
        chmod "${3:-644}" "$2.new" &&
        mv -f -- "$2.new" "$2" || {
        rm -f -- "$2.new"
        fail 5 install_failed "$2"
    }
}

write_desktop_entry() {
    mkdir -p "$(dirname -- "$desktop")" || fail 5 install_failed "$desktop"
    {
        echo "[Desktop Entry]"
        echo "Type=Application"
        echo "Name=Dodavo"
        echo "GenericName=$(text_en generic_name)"
        echo "GenericName[hr]=$(text_hr generic_name)"
        echo "GenericName[sr@latin]=$(text_sr generic_name)"
        echo "GenericName[sl]=$(text_sl generic_name)"
        echo "Comment=$(text_en comment)"
        echo "Comment[hr]=$(text_hr comment)"
        echo "Comment[sr@latin]=$(text_sr comment)"
        echo "Comment[sl]=$(text_sl comment)"
        # Items that are dropped on the icon, or opened with Dodavo, are
        # offered for sending.
        echo "Exec=$(quoted "$program") --send %F"
        echo "Icon=$APP_ID"
        echo "Terminal=false"
        echo "Categories=Network;FileTransfer;P2P;GTK;"
        echo "Keywords=send;receive;files;folders;transfer;share;"
        echo "StartupNotify=true"
        echo "StartupWMClass=dodavo"
    } >"$desktop.new" && mv -f -- "$desktop.new" "$desktop" || fail 5 install_failed "$desktop"
}

install_files() {
    [ -f "$binary" ] || fail 5 no_binary "$binary"
    was_running=0
    running && was_running=1

    put "$binary" "$program" 755
    put "$here/install.sh" "$uninstaller" 755
    write_desktop_entry
    put "$here/icons/$APP_ID.svg" "$icon"
    put "$here/icons/$APP_ID-symbolic.svg" "$symbolic"
    put "$root/LICENSE" "$docs/LICENSE"
    put "$root/res/third-party-licenses-linux.txt" "$docs/third-party-licenses.txt"
    refresh_menus

    say installed "$version"
    if [ "$mode" = install ]; then
        say find_it "$program"
        [ "$was_running" = 1 ] && say restart
    fi
    return 0
}

[ -n "$binary" ] || build
install_files
