"""Runs the test program `look` (look.h) on emulated Amigas. A game imports this; `python emulate.py <look> <roms> <machine> <disk> <orders> <out>`
runs one that has no more to say.

The ROMs are AROS (free, AROS Public License), from the emulator's own sources; they are fetched for the test and never shipped."""
import struct
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

# This AROS does not start on 1 MB, so an A500 gets 2 MB more; the boot block puts the program into the slow memory all the same.
AROS = "aros-20260820"
# The older AROS starts on 1 MB, but takes half of it.
SMALL = "aros-svn55696"
MORE = {"a500": 2048, "aga": 0}
# When this AROS takes the processor from a task and an interrupt wakes another one just then, it can lose one of the two for ever: the
# game stands still if it is the task of the drive. AROS has mended it on 2026-11-12 (d0b5fa16ab, "mask interrupts while Switch()
# requeues the outgoing task"); until the emulator brings a newer one we close the same gap, in the copy for the test only.
SWITCH = bytes.fromhex("46fc 2000 2f0d 4e6d 48e5fffe 2b5f0034 3b1f 2b1f 2f0d 4eb9")


def mended(rom, to):
    was = rom.read_bytes()
    if rom.name == "aros-20260820-rom.bin":
        if was.count(SWITCH) != 1:
            sys.exit(f"{rom.name} is not the AROS that is mended here")
        was = was.replace(SWITCH, bytes.fromhex("46fc 2700") + SWITCH[4:])
    (to / rom.name).write_bytes(was)


def png(ppm):
    head, size, dots = ppm.read_bytes().split(b" ", 1)[0], *ppm.read_bytes().split(b" ", 1)[1].split(b"\n", 1)
    wide, high, _ = map(int, size.split())
    rows = b"".join(b"\0" + dots[y * wide * 3 : (y + 1) * wide * 3] for y in range(high))
    part = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    ppm.with_suffix(".png").write_bytes(
        b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", wide, high, 8, 2, 0, 0, 0))
        + part(b"IDAT", zlib.compress(rows, 9)) + part(b"IEND", b""))
    ppm.unlink()


def look(program, machine, roms, disk, orders, out, rom=AROS, fast=None, hard=None):
    """What the program returns, 0 when all is well, and what it said. The pictures are in `out` as PNG. `disk`: None for an empty drive;
    `hard`: the image of a hard disk."""
    out.mkdir(parents=True, exist_ok=True)
    command = [program, machine, roms / f"{rom}-rom.bin", roms / f"{rom}-ext.bin", str(MORE[machine] if fast is None else fast), disk or "-", orders, out]
    try:
        done = subprocess.run(command + ([hard] if hard else []), timeout=900, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
        code, said = done.returncode, done.stdout
    except subprocess.TimeoutExpired as e:
        code, said = "too slow", (e.stdout or b"").decode(errors="replace")
    for ppm in out.glob("*.ppm"):
        png(ppm)
    return code, said


def main():
    if len(sys.argv) != 7:
        sys.exit("python emulate.py <look> <roms> <a500|aga> <disk> <orders> <out>")
    program, roms, machine, disk, orders, out = sys.argv[1:]
    with tempfile.TemporaryDirectory() as copies:
        for rom in Path(roms).glob("*.bin"):
            mended(rom, Path(copies))
        code, said = look(program, machine, Path(copies), disk, orders, Path(out))
    print(said)
    sys.exit(code)


if __name__ == "__main__":
    main()
