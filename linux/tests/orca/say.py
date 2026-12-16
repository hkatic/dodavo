#!/usr/bin/python3
"""Prints what Orca says of a program, step by step, for trying things out:

    linux/tests/room.sh linux/tests/orca/say.py "<command>" [step ...]

A step is a key ("tab", "f10", "alt+f", "ctrl+shift+o"), "type:<text>",
"wait:<seconds>" or "sh:<shell command>"."""

import shlex
import subprocess
import sys
import time

from room import Room

room = Room()
try:
    room.start(shlex.split(sys.argv[1]), "app")
    print("--- window opens\n    " + " | ".join(room.said(4)))
    print("--- first key\n    " + " | ".join(room.wake()))
    for step in sys.argv[2:]:
        if step.startswith("type:"):
            said = room.type(step[5:])
        elif step.startswith("wait:"):
            said = room.said(float(step[5:]))
        elif step.startswith("sh:"):
            subprocess.run(step[3:], shell=True, check=False)
            said = room.said(2)
        else:
            said = room.press(step)
        print(f"--- {step}\n    " + " | ".join(said))
finally:
    room.close()
