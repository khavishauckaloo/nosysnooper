#!/usr/bin/env python3
"""A stand-in for gsettings that keeps what it is told in a JSON file beside it."""
import fcntl, json, os, sys

PATH = os.path.abspath(sys.argv[0]) + ".json"
MEDIA = "org.gnome.settings-daemon.plugins.media-keys"
# Real gsettings copes with several callers at once, so this has to as well:
# one call at a time, and the file is swapped in whole.
lock = open(PATH + ".lock", "w")
fcntl.flock(lock, fcntl.LOCK_EX)
try:
    data = json.load(open(PATH))
except FileNotFoundError:
    data = {}
command, schema, *rest = sys.argv[1:]
if command == "get":
    print(data.get(f"{schema} {rest[0]}", "@as []" if rest[0] == "custom-keybindings" else "''"))
elif command == "set":
    data[f"{schema} {rest[0]}"] = rest[1]
elif command == "list-recursively":
    for key, value in data.items():
        if key.split(" ")[0] == schema:
            print(key, value)
elif command == "reset-recursively":
    data = {k: v for k, v in data.items() if k.split(" ")[0] != schema}
if command in ("set", "reset-recursively"):
    with open(PATH + ".new", "w") as f:
        json.dump(data, f)
    os.replace(PATH + ".new", PATH)
