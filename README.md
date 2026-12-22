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
- Processors with and without FPU.
- Bevy 0.20 without its renderer, window and sound: see `examples/bevy-ecs` and `examples/bevy-balls`.
- Rules and software renderer of a real game, unchanged: `examples/traffic` and `examples/city`; both with Bevy's
  entities in one program, cars driving through the drawn city: `examples/town`.

`selftest` compares 21 groups of results with those a PC computed and tests the system functions.

## What you need

| | Licence | |
|---|---|---|
| Rust nightly with `rust-src` and `llvm-tools` | MIT/Apache-2.0 | `rustup toolchain install nightly -c rust-src -c llvm-tools` |
| GCC 15 for `m68k-elf`, any build of it | GPL 3 with the runtime exception | checked with the one in [vscode-amiga-debug](https://github.com/BartmanAbyss/vscode-amiga-debug) 1.8.2: a `.vsix` is a zip; unpack its `bin/win32/opt` (or the Linux or macOS one) |
| [amitools](https://github.com/cnvogelg/amitools) 0.10.2 with the extra `vamos`, only to try programs on a PC | GPL 2 | `pip install "amitools[vamos]"` in a virtual environment |

Checked with rustc 1.103.0-nightly (bd0fb336e, 2026-12-21). The library sources are patched, so a much newer
nightly may need new patches; `cargo amiga std` says so if one does not fit.

No Commodore or Hyperion file is needed. The programs contain nothing of GCC or amitools: `memcpy`, software floats
and mathematics come from Rust's `compiler_builtins`. **A program made with this may be sold**; what it owes is
the usual notice for Rust's libraries (MIT or Apache-2.0) and for the crates it uses.

## From source to an Amiga program

    cargo build --release --manifest-path tools/cargo-amiga/Cargo.toml     # once: cargo-amiga and amiga-ld
    export PATH=$PATH:$PWD/tools/cargo-amiga/target/release
    export AMIGA_GCC=/path/to/m68k-amiga-elf-gcc

    cd examples/hello-std
    export AMIGA_LD_FLAGS="--cpu=68040"                                    # 68040/68060 with FPU: BigMig, PiStorm
    cargo +nightly amiga build --release

The program is `target/m68k-amigaos/release/hello-std`. Copy it to the Amiga and start it from a Shell.

| `AMIGA_LD_FLAGS` | for |
|---|---|
| `--cpu=68040` | 68040, 68060, Emu68 |
| `--cpu=68020 --fpu=no --atomics=forbid` | any 68020 or better, for example MiSTer's Minimig core |
| `--f32=stored` in addition | MiSTer's BigMig core, needed there by every program that uses `f32`. Its FPU rounds single precision only when it writes to memory ([example](faults/bigmig-single.s)); the option writes and reads back every `f32` result. Without it programs do not only differ in the last digit: GCC compares a number with its rounded copy to see whether it is NaN, and the two are not equal, so ordinary numbers are taken for NaN (`traffic` then places no car at all) |
| `--sqrt=software` in addition | the emulator vamos, whose `FSSQRT` and `FDSQRT` are wrong |

`amiga-ld --help` lists the rest. cargo does not notice a change of these flags: delete the program (or use another
`CARGO_TARGET_DIR`) before building it with other ones.

`cargo +nightly amiga run --release` starts the program in vamos (`AMIGA_VAMOS` names it if it is not on the PATH).
Programs with a window: `tools/vamos-display.py` writes what they show into PNG files.

To compare results with a PC's, the PC program needs the same sines and logarithms: `crates/same-maths` puts Rust's own
in the place of the PC's C library.

A crate that uses `amiga` together with `std` takes it with `default-features = false`.

## Folders

`tools/cargo-amiga` cargo command and linker · `ir2c` LLVM text to C, knows nothing of the Amiga · `std` AmigaOS
modules and patches for the standard library · `crates/amiga` runtime and system calls · `targets` target
description · `selftest` · `examples` · `faults` · `dist` ready programs (only the description is in git)

## Sources

System calls, structures and offsets were written from public documentation: the AmigaOS autodocs, the
CyberGraphX developer documentation and the AROS headers were read, not copied. `tools/check-lvo.py` compares
the offsets with the tables of amitools. The standard library's modules follow the shape of those in Rust itself.

MIT or Apache-2.0, as you like.
