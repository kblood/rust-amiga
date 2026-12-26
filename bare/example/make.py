#!/usr/bin/env python3
"""Builds the example and tries it.

    python make.py code [a500] [aga] [hdf-a500] [hdf-aga]   Rust to assembler, into made/
    python make.py disk                     made/ to target/example.adf and target/example.hdf, each for both machines
    python make.py test <look> <roms>       both in an emulator, see ../README.md; pictures in target/pictures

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

GAME = Game(HOME, "example-game", "example", {
    way + m: (m, (["aga"] if m == "aga" else []) + (["hdf"] if way else [])) for way in ("", "hdf-") for m in MACHINES})
# From a floppy and from a hard disk.
DISKS = {"": GAME.target / "example.adf", "hdf-": GAME.target / "example.hdf"}


def disk():
    for way, out in DISKS.items():
        folders = [GAME.program(way + m) for m in MACHINES]
        run("cargo", "run", "--release", "--locked", "-p", "example-pack", "--", *folders, out, cwd=HOME)


def test(look, roms):
    bad = 0
    with tempfile.TemporaryDirectory() as copies:
        for rom in Path(roms).glob("*.bin"):
            emulate.mended(rom, Path(copies))
        for name, (machine, _) in GAME.programs.items():
            disk, hard = (None, DISKS["hdf-"]) if name.startswith("hdf-") else (DISKS[""], None)
            pictures = GAME.target / "pictures" / name
            code, said = emulate.look(Path(look).resolve(), machine, Path(copies), disk, HOME / "test.orders", pictures, hard=hard)
            print(f"== {name}: {'good' if code == 0 else code}\n{said}")
            bad += code != 0
    sys.exit(bad)


what, *names = sys.argv[1:] or ["help"]
if what == "disk":
    disk()
elif what == "test" and len(names) == 2:
    test(*names)
elif not GAME.main(what, names):
    sys.exit(__doc__)
