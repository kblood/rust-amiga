# Rust for AmigaOS on 68k

Builds ordinary Rust programs, with the real standard library, for AmigaOS 3 on a 68020 or better: accelerated
Amigas, PiStorm (Emu68) and the Amiga cores of MiSTer.

LLVM's own m68k code generator makes wrong code today ([faults/](faults/README.md) shows it), so it is not used:

    rustc → LLVM bitcode → LLVM's optimiser → ir2c (C) → GCC for m68k → amiga-ld (Amiga executable)

## What works

- `std`: print, format, collections, files, folders, arguments, variables, time, threads (as tasks), locks,
  panic messages, exit codes. Networking and starting other programs are not there.
- Without `std`: the crate [`amiga`](crates/amiga) with start-up from Shell and Workbench, allocator, dos and exec.
- `amiga::display`: a picture in a window or on an own screen (256 colours or a graphics card), keyboard, mouse, joypad.
- `amiga::sound`: four tones at a time.
- Processors with and without FPU.
- Bevy 0.20 without its renderer, window and sound: see `examples/bevy-ecs` and `examples/bevy-balls`.
- Whole Bevy games with 3D pictures, through the repository `bevy-retro` ([below](#a-bevy-game)). Its example Skiff runs
  at 19.5 to 19.7 pictures a second on BigMig at 800 MHz (320x200, 256 colours, graphics card), and its pictures have
  the same checksums as the PC's.
- Without AmigaOS, from the A500 on: disks that start by themselves, with copper, blitter and sound, see [`bare`](bare/README.md).
- Rules and software renderer of a real game, unchanged: `examples/traffic` and `examples/city`; both with Bevy's
  entities in one program, cars driving through the drawn city: `examples/town`.

`selftest` compares 21 groups of results with those a PC computed and tests the system functions.

## From nothing to a running program

You need [rustup](https://rustup.rs) and this repository. One time:

    cargo install --path tools/cargo-amiga      # puts cargo-amiga and amiga-ld where cargo finds them
    cargo amiga setup                           # Rust nightly and GCC for m68k; 1.3 GB on the disk

`setup` installs a fixed nightly beside your toolchains and unpacks GCC to `~/.cargo/amiga`; nothing else on the
computer changes. It takes a few minutes. `cargo amiga doctor` says what is there and what is missing.

Then, for every program:

    cargo amiga new hello                       # with --window: one that shows a moving picture
    cd hello
    cargo amiga build --release

The program is `target/amiga/bigmig/hello`. Copy it to the Amiga, with the files that lie beside it, and start it from a
Shell or with a double click. A program that needs no window can be tried on the PC: `cargo amiga run --release`.

An existing project needs no change: the same commands work in its folder. What it may add to its `Cargo.toml`:

    [package.metadata.amiga]
    for = ["bigmig", "68020"]   # machines to build for; default: bigmig
    files = ["data"]            # what the program wants beside it; default: the folder `assets`, if there is one
    stack = 2097152             # bytes of stack; default: 1 MB
    flags = "--opt=Os"          # more options for the linker, all of them in `amiga-ld --help`

`--opt=Os` makes a program smaller and a little slower: the city demo 252 KB instead of 344 KB, and 6 % more time for
a picture on BigMig. `--heap-lists=2048` makes one that uses many large blocks hold less memory: freed blocks above
that size go back to AmigaOS.

| `--for` | |
|---|---|
| `bigmig` (default) | MiSTer's BigMig core; the program runs on every 68040 and 68060 with FPU too |
| `68040`, `pistorm`, `emu68` | 68040 with FPU, a little faster than the above, wrong on BigMig |
| `68060` | 68060 |
| `68020`, `a1200`, `minimig` | any 68020 or better, without FPU: slow with floats |
| `vamos` | the emulator vamos, what `run` takes |

Files: a program finds what lies beside it as `PROGDIR:name`, wherever it was started from; a name without `PROGDIR:`
is looked for in the Shell's current folder.

### A Bevy game

The repository `bevy-retro` makes one Bevy project run on the PC, on DOS and on the Amiga. Its
`docs/START.md` leads from an empty folder to a game, `docs/BEVY.md` says what of Bevy works. Put it beside this one:

    bevy-retro/
    rust-amiga/
    my-game/

With the one-time steps above done, in the folder of the game:

    retro build amiga                 # the program and its files are in retro/amiga
    retro test amiga                  # thirty pictures in vamos, without a window; prints a checksum

(`cargo install --path bevy-retro/tools/retro` gives you `retro`.) The first build compiles all of Bevy, which can take
half an hour; later ones compile only your game and link. Cargo's warning that the patch `retro-machine` "was not used" means
nothing: it speaks of Rust's own library, which is compiled along. The test's program does not go into `retro/amiga`.
`--cpu` takes the names of `--for` in the table above; without it you get the program for BigMig. Give it a machine with
FPU: Bevy calculates everything in floats.

What the game finds on an Amiga (`crates/retro-amiga`):

| | |
|---|---|
| Picture | an own screen with 256 colours, on the graphics card if there is one, else on the Amiga's own graphics; drawn by the processor |
| Keyboard, mouse | yes |
| Joystick, CD32 pad | in the second port; pad 0 for Bevy |
| `Sound` | the four voices of Paula |
| Files | the folder `assets` beside the program |

Every game takes the words `--size`, `--bench`, `--frames`, `--check`, `--log` and `--picture` that `docs/START.md` explains.

### Which crates work

Everything in Rust alone that is content with `std`, as long as it does not want the network, other programs or
the parts of one system. `cargo amiga` looks through all crates of a project before it compiles, and names those that
cannot work, who brought them in and what to do about it: windows and graphics of other systems (winit, wgpu), sound (cpal),
network (mio, socket2), and C libraries. `--no-check` tries nevertheless.

The random numbers of the crate `getrandom` (0.3 and 0.4) work without further ado. They come from clock, memory and
address of the program: good for games, not for keys.

### What the tools are

| | Licence | |
|---|---|---|
| Rust nightly with `rust-src` and `llvm-tools` | MIT/Apache-2.0 | from rustup |
| GCC 15 for `m68k-elf`, any build of it | GPL 3 with the runtime exception | `setup` takes the one in [vscode-amiga-debug](https://github.com/BartmanAbyss/vscode-amiga-debug) 1.8.2 for Windows, Linux or macOS; `AMIGA_GCC` names another one |
| [amitools](https://github.com/cnvogelg/amitools) 0.10.2 with the extra `vamos`, only for `run` | GPL 2 | `pip install "amitools[vamos]"` in a virtual environment; `AMIGA_VAMOS` names it if it is not on the PATH |

Tested with rustc 1.103.0-nightly (bd0fb336e, 2026-12-21). The library sources are patched in a copy, so a much newer
nightly may need new patches; the tool says so if one does not fit.

No Commodore or Hyperion file is needed. The programs contain nothing of GCC or amitools: `memcpy`, software floats
and mathematics come from Rust's `compiler_builtins`. **A program made with this may be sold**; what it owes is
the usual notice for Rust's libraries (MIT or Apache-2.0) and for the crates it uses.

### Good to know

- BigMig's FPU rounds single precision only when it writes to memory ([example](faults/bigmig-single.s)), so programs
  for it write and read back every `f32` result (`--f32=stored`). Without that they do not only differ in the last digit:
  GCC compares a number with its rounded copy to see whether it is NaN, and the two are not equal, so ordinary numbers
  are taken for NaN (`traffic` then places no car at all).
- vamos has a wrong square root; programs for it calculate it themselves. One built for a real machine can show a wrong
  picture there and still be right on the Amiga: Skiff for BigMig does.
- To compare results with a PC's, the PC program needs the same sines and logarithms: `crates/same-maths` puts Rust's own
  in the place of the PC's C library.
- Programs hold the names of source files, for the messages of a panic. `cargo amiga` shortens them, so your own folders
  are not in them (`cargo\registry\...`, `rust\library\...`).
- A crate that uses `amiga` together with `std` takes it with `default-features = false`.
- Programs with a window in vamos: `tools/vamos-display.py` writes what they show into PNG files.
- `File::set_len` needs a file system that can do it; that of MiSTer's shared folder cannot and says `Unsupported`.

## Folders

`tools/cargo-amiga` cargo command and linker · `tools/retro` and `crates/retro-amiga` the Amiga side of `bevy-retro` · `ir2c` LLVM text to C, knows nothing of the Amiga · `std` AmigaOS
modules and patches for the standard library · `crates/amiga` runtime and system calls · `targets` target
description · `selftest` · `examples` · `faults` · `dist` ready programs (only the description is in git)

## Sources

System calls, structures and offsets were written from public documentation: the AmigaOS autodocs, the
CyberGraphX developer documentation and the AROS headers were read, not copied. `tools/check-lvo.py` compares
the offsets with the tables of amitools. The standard library's modules follow the shape of those in Rust itself.

MIT or Apache-2.0, as you like.
