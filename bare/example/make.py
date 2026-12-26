#!/usr/bin/env python3
"""Builds the example and tries it.

    python make.py code [a500] [aga]        Rust to assembler, into made/
    python make.py disk                     made/ to target/example.adf, one disk for both machines
    python make.py test <look> <roms>       the disk in an emulator, see ../README.md; pictures in target/pictures

What it needs for that stands at the head of ../build.py.
"""
import sys
import tempfile
from pathlib import Path

HOME = Path(__file__).resolve().parent
# In a repository of its own a game asks `cargo metadata` where the crate `amiga-bare` lies: its folder's parent is this one.
BARE = HOME.parent
sys.path[:0] = [str(BARE), str(BARE / "test")]
sys.dont_write_bytecode = True
from build import MACHINES, Game, run  # noqa: E402
import emulate  # noqa: E402

GAME = Game(HOME, "example-game", "example", {m: (m, ["aga"] if m == "aga" else []) for m in MACHINES})
DISK = GAME.target / "example.adf"


def disk():
    folders = [GAME.program(m) for m in MACHINES]
    run("cargo", "run", "--release", "--locked", "-p", "example-pack", "--", *folders, DISK, cwd=HOME)


def test(look, roms):
    bad = 0
    with tempfile.TemporaryDirectory() as copies:
        for rom in Path(roms).glob("*.bin"):
            emulate.mended(rom, Path(copies))
        for machine in MACHINES:
            code, said = emulate.look(Path(look).resolve(), machine, Path(copies), DISK, HOME / "test.orders", GAME.target / "pictures" / machine)
            print(f"== {machine}: {'good' if code == 0 else code}\n{said}")
            bad += code != 0
    sys.exit(bad)


what, *names = sys.argv[1:] or ["help"]
if what == "disk":
    disk()
elif what == "test" and len(names) == 2:
    test(*names)
elif not GAME.main(what, names):
    sys.exit(__doc__)
