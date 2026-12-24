"""Run against the signed Release on an emulator with English AOSP LatinIME.

Pass the device-bound agent-device executable as the only argument. Start in
an empty scratch Markdown editor, keyboard visible, suggestions enabled.
"""
import json
import subprocess
import sys
import time


def device(*args):
    return subprocess.check_output([sys.argv[1], *args], text=True)


def snapshot(expected):
    rows = [json.loads(line) for line in device("snapshot", "--raw", "--force-full").splitlines()
            if line.startswith("{")]
    app = [row for row in rows if row.get("bundleId") == "build.mycelium.datalith"]
    field, = [row for row in app if row.get("editable") and row.get("focused")]
    if field.get("value", "") != expected:
        raise AssertionError(f"Expected {expected!r} in the scratch note")
    keys = {row["label"]: "@" + row["ref"] for row in rows if row.get("kind") == "key"
            and row.get("bundleId") == "com.android.inputmethod.latin"}
    return {row.get("label"): row for row in app}, field["rect"], keys


def tap(rect):
    device("press", str(rect["x"] + rect["width"] // 2), str(rect["y"] + rect["height"] // 2))


for index in range(20):
    _, _, keys = snapshot("")
    device("press", ",".join(keys[c] for c in "lake"), "--interval-ms", "80")
    controls, _, keys = snapshot("lake")
    toolbar = controls["Format"]["rect"]
    tap(toolbar)
    time.sleep(1)
    panel, field, keys = snapshot("lake")
    if keys or "Quote" not in panel or panel["Show keyboard"]["rect"]["y"] != toolbar["y"]:
        raise AssertionError(f"Panel did not stay open at keyboard height on tap {index + 1}")
    exit_action = ("toolbar", "back", "text")[index % 3]
    if exit_action == "toolbar":
        tap(panel["Show keyboard"]["rect"])
    elif exit_action == "back":
        device("back")
    else:
        tap(field)
    time.sleep(0.6)
    controls, _, keys = snapshot("lake")
    if "Quote" in controls or "Format" not in controls:
        raise AssertionError(f"Panel still open after {exit_action}")
    device("press", keys["s"])
    _, _, keys = snapshot("lakes")
    print(f"{index + 1}: {exit_action}, y={toolbar['y']}, lakes", flush=True)
    if index < 19:
        device("press", ",".join([keys["Delete"]] * 5), "--interval-ms", "100")
