"""Run against the installed simulator app. Pass the bound agent-device path and cycle count."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

device, count, *files = sys.argv[1:]
evidence = os.environ.get("FOLD_EVIDENCE")
bundle = "build.mycelium.datalith"


def run(*args):
    return subprocess.check_output([device, *args], text=True)


def snapshot():
    return json.loads(run("snapshot", "--json"))["data"]["nodes"]


def launch(name):
    key, data = ("documentation", "5b5d") if name == "Welcome.md" else (root.name, recent)
    args = ["-recents", "<" + data + ">", "-lastVault", key, "-lastFile:" + key, name, "-showFiles", "NO"]
    run("open", bundle, "--relaunch", "--no-snapshot", *("--launch-args=" + x for x in args))
    time.sleep(1)


def check(name, pose):
    nodes = snapshot()
    frame = nodes[0]["rect"]
    assert (frame["width"] < 600) == (pose == "closed"), (pose, frame)
    labels = {n.get("label") for n in nodes if n.get("hittable")}
    expected = {"Search"}
    if name.endswith(".todotxt"):
        expected.update(["Add", "Filter", "Sort"])
    elif name != "absent":
        expected.add("Share")
        if name != "Welcome.md":
            expected.add("Edit")
    missing = expected - labels
    print(name, pose, frame["width"], "missing " + str(missing) if missing else "OK", flush=True)
    if missing:
        print("Visible controls", sorted(filter(None, labels)), flush=True)
    return len(missing)


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    (root / "Atlas.md").write_text("A walk beside the river\n")
    (root / "Packing.todotxt").write_text("Pack a map\nBuy a ticket\n")
    for title, kind in [("Library", "table"), ("Projects", "kanban")]:
        (root / (title + ".base")).write_text(
            "filters: 'file.ext == \"md\"'\nviews:\n  - type: " + kind + "\n    name: " + title +
            "\n    order: [file.name]\n" + ("    groupBy: {property: status}\n" if kind == "kanban" else ""))
    recent = subprocess.check_output(["swift", "-", tmp], text=True, input="""
import Foundation
let root = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let item = ["id": root.lastPathComponent, "name": "Walks", "location": root.path,
            "bookmark": try root.bookmarkData().base64EncodedString()]
print(try JSONEncoder().encode([item]).map { String(format: "%02x", $0) }.joined())
""").strip()
    failures = 0
    launch("Atlas.md")
    for start, other in [("closed", "open"), ("open", "closed")]:
        run("fold", start)
        for file in files or ["Atlas.md", "Packing.todotxt"]:
            launch(file)
            failures += check(file, start)
            for cycle in range(int(count)):
                for posture in (other, start):
                    run("fold", posture)
                    time.sleep(0.7)
                    failures += check(file, posture)
                    if evidence and not cycle and posture != start:
                        run("screenshot", str(Path(evidence) / f"{file}-{start}-{posture}.png"))
    run("fold", "closed")
    launch("Welcome.md")
    sys.exit(bool(failures))
