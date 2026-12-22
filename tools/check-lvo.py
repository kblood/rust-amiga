"""Compares every `library!` binding with the function tables (*.fd) that amitools brings.

usage: python tools/check-lvo.py FOLDER_WITH_FD_FILES
Each function must stand in some table with the same offset and the same registers in the same order.
"""
import pathlib
import re
import sys


def tables(folder):
    known = {}
    for path in sorted(pathlib.Path(folder).glob("*_lib.fd")):
        offset = 30
        for line in path.read_text("latin-1").splitlines():
            line = line.strip()
            if line.startswith("##bias"):
                offset = int(line.split()[1])
            elif line and line[0] not in "*#":
                m = re.fullmatch(r"(\w+)\s*\((.*?)\)\s*\((.*?)\)\s*", line)
                if not m:
                    sys.exit(f"{path.name}: cannot read {line!r}")
                regs = [r.lower() for r in re.split(r"[/,]", m[3]) if r]
                known.setdefault(m[1], []).append((path.stem, -offset, regs))
                offset += 6
    return known


def bindings():
    root = pathlib.Path(__file__).parent.parent
    for path in sorted(root.glob("crates/*/src/**/*.rs")):
        text = re.sub(r"//.*", "", path.read_text("utf-8"))
        for block in re.finditer(r"\blibrary!\s*\{\s*\[(.*?)\]\s*\n(.*?)\n\}", text, re.S):
            for m in re.finditer(r"\bfn (\w+)\s*\((.*?)\)\s*(?:->[^=;]*)?=\s*(-\d+);", block[2], re.S):
                yield path.name, m[1], int(m[3]), re.findall(r'=\s*"(\w+)"', m[2]), m[2].count(": ")


known, count, wrong = tables(sys.argv[1]), 0, 0
for file, name, offset, regs, arguments in bindings():
    count += 1
    found = known.get(name, [])
    if not found:
        print(f"{file}: {name} at {offset} with {regs} stands in none of these tables")
        count -= 1
    elif len(regs) != arguments or not any(o == offset and r == regs for _, o, r in found):
        wrong += 1
        print(f"{file}: {name} at {offset} with {regs}, tables say {found}")
print(f"{count} functions compared, {wrong} wrong")
sys.exit(wrong > 0 or count == 0)
