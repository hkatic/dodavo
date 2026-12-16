"""Goes through the screens of the Linux app with the keyboard alone, as a
blind user would, and checks at each step what Orca says and what assistive
technology is told. Run it through ../screens.sh, which starts it in the room.

With --network it also sends a file to a peer without a user interface
(examples/peer) and receives one from it, which needs the internet."""

import os
import re
import subprocess
import sys
import time

from room import ROOM, Room, Atspi

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
TARGET = os.environ.get("CARGO_TARGET_DIR", os.path.join(REPO, "target"))
APP = os.path.join(TARGET, "debug", "dodavo-linux")
PEER = os.path.join(TARGET, "debug", "examples", "peer")
NETWORK = "--network" in sys.argv[1:]
SOMEONE = "01" + "0" * 62

# What a user works with: each needs a name that a screen reader can say.
NAMED = {
    "button", "toggle button", "check box", "radio button", "text", "password text",
    "combo box", "menu item", "spin button", "slider", "switch", "page tab", "link",
}

failures = []
room = None


def step(label, said):
    print(f"--- {label}\n    " + " | ".join(said), flush=True)
    return " | ".join(said)


def check(condition, message):
    if condition:
        print(f"    ok: {message}", flush=True)
    else:
        print(f"    FAILED: {message}", flush=True)
        failures.append(message)


def said_has(said, *parts):
    for part in parts:
        check(part in said, f"Orca says “{part}”")


def wait_for(what, condition, seconds=20):
    end = time.time() + seconds
    while time.time() < end:
        if condition():
            check(True, what)
            return True
        time.sleep(0.3)
    check(False, what)
    return False


def audit(where):
    """Every control of the active window that a user works with has a name,
    of its own or from the label that stands for it."""
    nameless = []

    def walk(node):
        if node is None:
            return
        states = node.get_state_set()
        if not states.contains(Atspi.StateType.SHOWING):
            return
        role = node.get_role_name()
        if role in NAMED and not (node.get_name() or "").strip():
            labelled = any(
                relation.get_relation_type() == Atspi.RelationType.LABELLED_BY
                for relation in node.get_relation_set()
            )
            if not labelled and states.contains(Atspi.StateType.FOCUSABLE):
                nameless.append(role)
        for index in range(node.get_child_count()):
            walk(node.get_child_at_index(index))

    application = room.application()
    count = 0
    if application:
        for index in range(application.get_child_count()):
            window = application.get_child_at_index(index)
            if window.get_state_set().contains(Atspi.StateType.ACTIVE):
                count += 1
                walk(window)
    check(count == 1, f"{where}: one window of Dodavo is the active one")
    check(not nameless, f"{where}: every control has a name" + (f" (without: {nameless})" if nameless else ""))


def active():
    return next((title[1:] for title in room.windows() if title.startswith("*")), None)


def stand_in_browser():
    """A browser of the room's own, which only fetches the address that it is
    given: the help is opened in the default browser."""
    home = os.environ["HOME"]
    apps = os.path.join(home, ".local/share/applications")
    os.makedirs(apps, exist_ok=True)
    script = os.path.join(ROOM, "browser.sh")
    with open(script, "w") as out:
        out.write(
            "#!/bin/sh\n"
            f'curl -s -o "{ROOM}/page.html" "$1"\n'
            f'curl -s -o /dev/null -w "%{{http_code}}" "${{1}}secret.key" > "{ROOM}/other"\n'
            f'echo "$1" > "{ROOM}/opened"\n'
        )
    os.chmod(script, 0o755)
    with open(os.path.join(apps, "roombrowser.desktop"), "w") as out:
        out.write(
            "[Desktop Entry]\nType=Application\nName=Room Browser\n"
            f"Exec={script} %u\nMimeType=x-scheme-handler/http;x-scheme-handler/https;text/html;\n"
        )
    os.makedirs(os.path.join(home, ".config"), exist_ok=True)
    with open(os.path.join(home, ".config/mimeapps.list"), "w") as out:
        out.write(
            "[Default Applications]\nx-scheme-handler/http=roombrowser.desktop\n"
            "x-scheme-handler/https=roombrowser.desktop\ntext/html=roombrowser.desktop\n"
        )


def start():
    said = step("Dodavo starts", room.said(4) + room.wake())
    said_has(said, "Dodavo", "Add Recipient… button")
    audit("main window, no recipients")


def add_recipient(name, contact_id):
    said = step("Ctrl+N", room.press("ctrl+n", 2))
    said_has(said, "Add Recipient dialog", "Name")
    audit("Add Recipient")
    room.type(name)
    said = step("Tab", room.press("tab"))
    said_has(said, "Contact ID")
    room.type(contact_id, 0.5)
    said = step("Enter", room.press("enter", 2.5))
    said_has(said, "Recipients", name)
    audit("main window, one recipient")


def main_window():
    seen = []
    for _ in range(9):
        seen.append(step("Tab", room.press("tab", 0.9)))
    distinct = {text for text in seen if text}
    check(len(distinct) >= 5, "Tab goes through the list and the buttons")
    check(seen[0] in seen[1:], "Tab comes round again")
    for _ in range(12):
        if any("focused" in line and "list" in line for line in room.tree()):
            break
        room.press("tab", 0.5)
    said = step("Shift+F10 on the recipient", room.press("shift+f10", 2))
    said_has(said, "Send File…")
    step("Esc", room.press("esc", 1.5))
    said = step("F10", room.press("f10", 2))
    said_has(said, "File")
    step("Esc", room.press("esc", 1.5))
    said = step("Alt+F", room.press("alt+f", 2))
    said_has(said, "Send File…")
    step("Esc", room.press("esc", 1.5))
    check(active() == "Dodavo", "the main window is the active one again")


def preferences():
    said = step("Ctrl+,", room.press("ctrl+comma", 3))
    said_has(said, "Preferences", "Your name")
    audit("Preferences, General")
    for page in ["Transfers", "Receiving", "Chat", "Sounds", "Blocked"]:
        said = step("Ctrl+Page Down", room.press("ctrl+pagedown", 2))
        tree = "\n".join(room.tree())
        check(page in said or page in tree, f"Preferences shows the page {page}")
        audit(f"Preferences, {page}")
    step("Esc", room.press("esc", 2))
    check(active() == "Dodavo", "Esc closes Preferences")


def help_page():
    step("F1", room.press("f1", 1))
    if wait_for("F1 opens the help in the browser", lambda: os.path.exists(os.path.join(ROOM, "opened"))):
        page = open(os.path.join(ROOM, "page.html"), encoding="utf-8").read()
        check('<html lang="en">' in page and "<h1>Dodavo Help</h1>" in page, "the page is the help, in the app's language")
        check(open(os.path.join(ROOM, "opened")).read().startswith("http://127.0.0.1:"), "it comes from this computer")
        check(open(os.path.join(ROOM, "other")).read() == "404", "nothing else can be fetched there")


def about():
    step("Alt+H", room.press("alt+h", 2))
    said = step("A", room.press("a", 3))
    said_has(said, "About")
    audit("About")
    step("Esc", room.press("esc", 2))
    step("Alt+H", room.press("alt+h", 2))
    said = step("L", room.press("l", 3))
    said_has(said, "License")
    audit("License")
    step("Esc", room.press("esc", 2))
    check(active() == "Dodavo", "Esc closes About and License")


def chat(name):
    said = step("Ctrl+M", room.press("ctrl+m", 3))
    said_has(said, f"Chat with {name}", "Message")
    check(active() == f"Chat with {name}", "the chat window is the active one")
    audit("chat window")
    step("Esc", room.press("esc", 2))
    check(active() == "Dodavo", "Esc closes the chat window")


def send_with(name):
    path = os.path.join(ROOM, "a file.txt")
    with open(path, "w") as out:
        out.write("hello " * 1000)
    subprocess.run([APP, "--send", path], check=False)
    said = step("dodavo --send", room.said(3))
    check(active() == "Send with Dodavo", "Send with Dodavo opens in front")
    said_has(said, "Send with Dodavo")
    tree = "\n".join(room.tree())
    check("a file.txt" in tree and name in tree, "it lists the item and the recipient")
    audit("Send with Dodavo")
    step("Esc", room.press("esc", 2))
    check("Send with Dodavo" not in " ".join(room.windows()), "Esc closes it and sends nothing")


def background(app):
    icon = room.tray()
    check(icon is not None, "Dodavo has an icon on the panel")
    if icon:
        check(bool(icon["said"]) and "Dodavo" in icon["said"], "the icon has a name for a screen reader")
        check("Open Dodavo" in icon["menu"] and "Quit Dodavo" in icon["menu"], "its menu opens and quits Dodavo")
    if active() != "Dodavo":
        subprocess.run([APP], check=False)
        room.said(2)
    room.notifications()
    step("Alt+F4", room.press("alt+f4", 3))
    check(not room.windows(), "closing the window hides it")
    check(app.poll() is None, "Dodavo keeps running")
    notes = room.notifications()
    check(any("keeps running" in note["text"] for note in notes), "a notification says that Dodavo keeps running")
    subprocess.run([APP], check=False)
    step("dodavo again", room.said(3))
    check(active() == "Dodavo", "a second start shows the window of the first")
    step("Ctrl+Q", room.press("ctrl+q", 2))
    wait_for("Ctrl+Q ends Dodavo", lambda: app.poll() is not None, 10)


def transfers():
    """A file to a peer and one from it, over the network."""
    out = os.path.join(ROOM, "peer.out")
    received = os.path.join(ROOM, "peer-out")
    peer = subprocess.Popen(
        [PEER, "--profile", "peer", "--out", received],
        stdin=subprocess.PIPE, stdout=open(out, "w"), stderr=subprocess.STDOUT, text=True,
    )
    room.started.append(peer)
    found = []
    wait_for("the peer starts", lambda: found.extend(re.findall(r"Contact ID: (\w+)", open(out).read())) or found, 30)
    if not found:
        return
    add_recipient("Peer", found[0])
    path = os.path.join(ROOM, "to-peer.txt")
    with open(path, "w") as file:
        file.write("to the peer " * 20000)
    subprocess.run([APP, "--send", path], check=False)
    step("dodavo --send", room.said(3))
    # Ana is the first of the list: the peer is the one below.
    step("Down", room.press("down", 1))
    step("Space", room.press("space", 1))
    step("Alt+S", room.press("alt+s", 3))
    arrived = os.path.join(received, "to-peer.txt")
    if wait_for("the peer receives the file", lambda: os.path.exists(arrived), 90):
        check(open(arrived).read() == open(path).read(), "what arrived is what was sent")
    said = step("the end of the send", room.said(3))
    tree = "\n".join(room.tree(active_only=False))
    check("Done!" in tree or "Done!" in said, "the progress window says that the peer has the file")
    audit("progress window")
    step("Esc", room.press("esc", 2))

    # The app's own Contact ID, as Copy My Contact ID tells it.
    step("Ctrl+Shift+C", room.press("ctrl+shift+c", 2))
    log = open(os.path.join(ROOM, "speech.jsonl"), encoding="utf-8").read()
    mine = [value for value in re.findall(r"\b[0-9a-f]{64}\b", log) if value not in (found[0], SOMEONE)]
    step("Enter", room.press("enter", 1.5))
    check(bool(mine), "Copy My Contact ID says the Contact ID")
    if not mine:
        return
    back = os.path.join(ROOM, "from-peer.txt")
    with open(back, "w") as file:
        file.write("from the peer " * 20000)
    room.notifications()
    peer.stdin.write(f"send {mine[0]} {back}\n")
    peer.stdin.flush()
    # The peer is a recipient, so its file starts by itself, into Downloads.
    saved = os.path.join(os.environ["HOME"], "Downloads", "from-peer.txt")
    if wait_for("the file from the peer is saved", lambda: os.path.exists(saved), 90):
        check(open(saved).read() == open(back).read(), "what was saved is what the peer sent")
    # Told in the window that is in front, or by a notification: never both.
    said = step("the receive", room.said(2))
    notes = [note["title"] for note in room.notifications()]
    check(
        ("Peer is sending you" in said) != ("Receiving" in notes),
        "the receive that started by itself is told once, by Orca or by a notification",
    )


def main():
    global room
    if not os.path.exists(APP):
        sys.exit(f"Build the app first: {APP} is not there.")
    if NETWORK and not os.path.exists(PEER):
        sys.exit(f"Build the peer first: {PEER} is not there.")
    os.environ["DODAVO_LANG"] = "en"
    os.makedirs(os.path.join(os.environ["HOME"], "Downloads"), exist_ok=True)
    stand_in_browser()
    room = Room()
    try:
        app = room.start([APP], "app")
        start()
        add_recipient("Ana", SOMEONE)
        main_window()
        preferences()
        help_page()
        about()
        chat("Ana")
        send_with("Ana")
        if NETWORK:
            transfers()
        background(app)
    finally:
        room.close()
    if failures:
        print(f"\n{len(failures)} failed:")
        for failure in failures:
            print("  " + failure)
        sys.exit(1)
    print("\nscreens: all checks passed")


main()
