#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["lizard==1.26.2"]
# ///
"""The four code rules of the mobile app. The shared Rust core is frozen and exempt.

    scripts/mobile/rules.py                       # rules 1 to 3, on every Swift file of the app
    scripts/mobile/rules.py --message <file>      # rule 4, on the staged files and commit message

1. A file has at most 500 lines, tests included.
2. A function has a complexity of at most 15.
3. A screen never writes into another screen's state: view state is private, a screen (a view named
   ...Screen) takes no writable reference, and shared objects are read-only from outside.
4. A file does not get a third fix commit in a row: stop and reorganise it.
"""

import re
import subprocess
import sys
from pathlib import Path

import lizard

ROOT = Path(__file__).resolve().parents[2]
APP = "apps/ios"
MAX_LINES = 500
MAX_COMPLEXITY = 15

OWNED = re.compile(r"@(?:State|StateObject|FocusState|GestureState|SceneStorage|AppStorage)\b")
BORROWED = re.compile(r"@(?:Binding|Bindable|ObservedObject|EnvironmentObject)\b")
SCREEN = re.compile(r"\bstruct\s+\w+Screen\b[^{]*\{")
TYPE = re.compile(r"\b(?:struct|class|enum|actor|extension|protocol)\s+\w+[^{;]*\{")
SHARED = re.compile(r"(?:@Observable\b[^{]*?\bclass\s+\w+|\bclass\s+\w+[^{]*\bObservableObject\b)[^{]*\{")
STORED = re.compile(r"^\s*(?:@\w+(?:\([^)]*\))?\s+)*(?:(?:public|internal|final|static|weak)\s+)*var\s+\w+")
TO_SCREEN = re.compile(r"\b\w+Screen\s*\([^{}]*?\$\w+", re.S)
GLOBAL = re.compile(r"^\s*(?:(?:public|internal|nonisolated\(unsafe\)|@MainActor)\s+)*static\s+var\s+\w+[^{]*$")


def git(*args: str) -> str:
    return subprocess.run(["git", *args], cwd=ROOT, check=True, capture_output=True, text=True).stdout


def blank(match: re.Match) -> str:
    return re.sub(r"[^\n]", " ", match[0])


def body(code: str, start: int) -> tuple[int, int]:
    """The span between the brace that ends at `start` and its closing one."""
    depth = 1
    for index in range(start, len(code)):
        depth += {"{": 1, "}": -1}.get(code[index], 0)
        if depth == 0:
            return start, index
    return start, len(code)


def members(code: str, start: int) -> list[tuple[int, str]]:
    """(offset, line) of the lines directly in the type whose body starts at `start`."""
    first, last = body(code, start)
    found, depth, offset = [], 0, first
    for line in code[first:last].splitlines(keepends=True):
        if depth == 0:
            found.append((offset, line))
        depth += line.count("{") - line.count("}")
        offset += len(line)
    return found


def state_errors(source: str) -> list[tuple[int, str]]:
    code = re.sub(r'//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\\n])*"', blank, source, flags=re.S)
    errors = []
    for match in OWNED.finditer(code):
        declaration = code[match.end() :].split("var ", 1)[0]
        if not re.search(r"\bprivate\b(?!\()", declaration):
            errors.append((match.start(), "view state must be private to its screen"))
    for screen in SCREEN.finditer(code):
        for offset, line in members(code, screen.end()):
            if BORROWED.search(line):
                errors.append((offset, "a screen must not receive a writable reference; pass a value or a closure"))
    for match in TO_SCREEN.finditer(code):
        errors.append((match.start(), "do not hand a screen a binding to this screen's state"))
    for shared in SHARED.finditer(code):
        for offset, line in members(code, shared.end()):
            if STORED.match(line) and "{" not in line and "private" not in line:
                errors.append((offset, "a shared object's state must be private(set)"))
    offset = 0
    for line in code.splitlines(keepends=True):
        if GLOBAL.match(line):
            errors.append((offset, "a global variable lets any screen write into another's state"))
        offset += len(line)
    return [(code.count("\n", 0, position) + 1, text) for position, text in errors]


def check_files() -> list[str]:
    listed = git("ls-files", "--cached", "--others", "--exclude-standard", "--", f"{APP}/*.swift")
    errors = []
    for name in listed.splitlines():
        path = ROOT / name
        if not path.exists():
            continue
        source = path.read_text()
        lines = len(source.splitlines())
        if lines > MAX_LINES:
            errors.append(f"{name}: {lines} lines, at most {MAX_LINES}")
        for function in lizard.analyze_file.analyze_source_code(name, source).function_list:
            if function.cyclomatic_complexity > MAX_COMPLEXITY:
                errors.append(
                    f"{name}:{function.start_line}: {function.name} has complexity "
                    f"{function.cyclomatic_complexity}, at most {MAX_COMPLEXITY}"
                )
        errors += [f"{name}:{line}: {text}" for line, text in state_errors(source)]
    return errors


def is_fix(subject: str) -> bool:
    return re.match(r"fix(\([^)]*\))?!?:", subject) is not None


def check_message(message: str) -> list[str]:
    subject = next((line for line in message.splitlines() if line.strip()), "")
    if not is_fix(subject):
        return []
    errors = []
    for name in git("diff", "--cached", "--name-only", "--diff-filter=M", "--", APP).splitlines():
        previous = git("log", "-2", "--format=%s", "--", name).splitlines()
        if len(previous) == 2 and all(map(is_fix, previous)):
            errors.append(f"{name}: third fix in a row. Stop and reorganise it instead.")
    return errors


def main() -> None:
    match sys.argv[1:]:
        case []:
            errors = check_files()
        case ["--message", path]:
            errors = check_message(Path(path).read_text())
        case _:
            sys.exit(__doc__)
    if errors:
        sys.exit("Mobile code rules (AGENTS.md):\n" + "\n".join(errors))


if __name__ == "__main__":
    main()
