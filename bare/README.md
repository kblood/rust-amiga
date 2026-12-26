# The Amiga without its operating system

For games that take the whole machine: a disk that starts by itself, on everything from an A500 with Kickstart 1.3 and 1 MB to an
A1200. One disk has a program for each of the two; the boot block asks the chips which one it has to load. The crates for programs
that run under AmigaOS (`../crates/amiga`) have nothing to do with this and are not needed.

| folder | crate | |
|---|---|---|
| `machine` | `amiga-bare` | memory in two pools, disk and parts of it, saved games, mouse, keys, time, the custom chips; words for a test in an emulator |
| `screen` | `amiga-bare-screen` | an upper picture that may scroll and a lower one with colours of its own; two copper lists by turns; the blitter; pointer; letters. Feature `aga`: 256 colours |
| `sound` | `amiga-bare-sound` | sounds and music on the four channels |
| `format` | `amiga-bare-format` | what the PC writes and the Amiga reads: disk, LZ4, pictures, letters, sounds |
| `pack` | `amiga-bare-pack` | runs on the PC: boot disks (ADF), hard disk images (HDF), pictures to bitplanes, recordings to samples, notes to music |
| `start` | | the boot block, the launcher for a hard disk, the start of the program, and how it is linked |
| `build.py` | | Rust to assembler to a program, for the `make.py` of a game |
| `test` | | plays a disk in the emulator vAmiga without a window: mouse, keys, pictures, words the program tells |
| `example` | | a small game with all of it, to copy |

## The example

A picture of two screens' width that scrolls, balls that fly over it, a panel, a sound and a tune. It draws its own pictures.

    cd example
    python make.py code         # Rust to assembler, for both machines
    python make.py disk         # target/example.adf and target/example.hdf

For that you need Python 3, Rust, and what `cargo amiga setup` fetches (see the [README above](../README.md)); without it, name the
tools in the environment as the head of `build.py` says. The disk starts in every emulator, and on a real Amiga from a real disk or a
drive with images.

To try it without a window, build the test program with the sources of [vAmiga](https://github.com/dirkwhoffmann/vAmiga) (tested:
commit 6691bdd8687f3762bad7cab25feca662964dfb01) and take the free AROS ROMs that lie there; `.github/workflows/bare.yml` does the same:

    cmake -S ../test -B look -DVAMIGA=<vAmiga> && cmake --build look --target look
    python make.py test look/look <folder with aros-20260820-rom.bin and -ext.bin>

`test.orders` says what is done and what must come out; the head of `test/look.h` explains the orders. A game that needs more of them
makes a program of its own on top of `look.h`.

## A game of its own

Copy `example`. In its `Cargo.toml` the crates come from this repository at a fixed commit:

    amiga-bare = { git = "https://github.com/kblood/rust-amiga", rev = "<commit>" }

`make.py` then finds this folder through cargo, so that the crates and the tools always belong together:

    told = subprocess.run(["cargo", "metadata", "--locked", "--format-version", "1"], cwd=HOME, check=True, stdout=subprocess.PIPE).stdout
    BARE = next(Path(p["manifest_path"]).parents[1] for p in json.loads(told)["packages"] if p["name"] == "amiga-bare")

What the game says by itself: its kinds of parts (the trait `format::disk::Kind`), how the screen is divided (`screen::copper::Layout`),
its programs and its name (`build.Game`). The assembler in `made/` may be kept in the game's repository: whoever only wants to make disks
then needs neither ir2c nor the nightly. It carries a stamp of its sources, and `make.py check` says whether it still belongs to them.

What to know:

- There is no allocator. Memory comes from the pools of `amiga_bare::Machine` and is given back in the order of a stack.
- Everything that the custom chips read lies in `machine.chip`. Only between `blit::own` and `blit::give` the blitter is ours, and
  meanwhile nobody may read from the disk.
- Whole numbers only: floats are calculated in software, on a processor of 7 MHz.
- Features of `amiga-bare`: `hdf` for a program that starts from a hard disk, see below; `two` uses a second drive.
- The program never gives the machine back.

## From a hard disk

The boot block of a floppy starts the game before AmigaDOS is there. A program built with the feature `hdf` is an ordinary program of
AmigaDOS instead, and its disks are files beside it:

| file | |
|---|---|
| `example` | small; finds out which machine it is and loads one of the next two |
| `example.a500`, `example.aga` | the game, one for each machine |
| `example-1.adf` to `-8.adf` | the game's disks, without programs; all of them are open at once, so nobody is asked to change a disk |
| `s/startup-sequence` | starts `example` |

`amiga_bare_pack::hdf::game` puts them on an image of a hard disk that starts by itself. The files may as well be copied into a folder of
another hard disk; the current folder must then be that one. Saved games are written into `example-1.adf`. The program still takes the
whole machine and never gives it back.

Tested in vAmiga with the free AROS ROMs. The first game made with this code, an adventure, also started from Kickstart 1.3 and 3.1
on a MiSTer; nobody has seen it, or the example, on a real Amiga yet.
