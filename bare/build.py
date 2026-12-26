#!/usr/bin/env python3
"""Rust to machine code for an Amiga without its operating system: from the A500 (68000) to the A1200 (68020).

A game has a small make.py of its own that imports this and says what it consists of, see `Game`; `example/make.py` is one. This file
does what is the same for all:

    code     Rust to assembler, into the game's folder made/ (needs ir2c and Rust's nightly)
    program  that assembler to an ELF file, and the boot block (needs only as and ld)
    check    whether made/ belongs to the sources as they are now

Rust's own compiler makes wrong code for these processors. So `code` lets rustc write LLVM's bitcode, joins it, lets ir2c turn it
into C and GCC turn that into assembler. The result can be kept in the game's repository, for a machine without ir2c.

Environment, all of it optional where `cargo amiga setup` has been run:
  AMIGA_GCC      folder with m68k-amiga-elf-as, -ld and -gcc (15.1, from the MIT/GPL package vscode-amiga-debug 1.8.2)
  AMIGA_RUST     folder of a nightly toolchain with rust-src and llvm-tools (tested: nightly-2026-12-22)
  AMIGA_IR2C     the program ir2c; else it is built from this repository
  CARGO_TARGET_DIR, CARGO_HOME as always; AMIGA_JOBS for cargo's -j (default 2)
"""
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
EXE = ".exe" if os.name == "nt" else ""
NIGHTLY = "nightly-2026-12-22"
MACHINES = {"a500": ["-m68000"], "aga": ["-m68020", "-msoft-float"]}
# What GCC may ask for and only Rust has.
KEEP = "amiga_main,vertical_blank,input_events,__muldi3,__udivdi3,__umoddi3,__divdi3,__moddi3,__ashldi3,__lshrdi3,__ashrdi3"
# The meaning of LLVM's code, not of C; the last four keep GCC from faults of its own on this processor.
FLAGS = """-O2 -ffreestanding -fwrapv -fno-strict-aliasing -fno-delete-null-pointer-checks -fno-math-errno
 -fno-finite-loops -fno-stack-protector -fno-tree-loop-distribute-patterns -fomit-frame-pointer -ffunction-sections
 -fdata-sections -fno-common -w -fno-auto-inc-dec -fno-caller-saves
 -fno-forward-propagate -fno-fold-mem-offsets""".split()


def run(*command, **more):
    command = [str(c) for c in command]
    print("+", " ".join(command)[:200], flush=True)
    subprocess.run(command, check=True, **more)


def gcc(name):
    """A program of GCC for the 68000."""
    folder = os.environ.get("AMIGA_GCC")
    if not folder:
        folder = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "amiga/gcc/bin"
        if not folder.is_dir():
            sys.exit("AMIGA_GCC is not set, see the head of rust-amiga/bare/build.py")
    return Path(folder) / f"m68k-amiga-elf-{name}{EXE}"


def nightly():
    folder = os.environ.get("AMIGA_RUST")
    if not folder:
        try:
            folder = subprocess.run(["rustc", f"+{NIGHTLY}", "--print", "sysroot"], check=True, capture_output=True, text=True).stdout.strip()
        except (OSError, subprocess.CalledProcessError):
            sys.exit(f"AMIGA_RUST is not set and there is no {NIGHTLY}, see the head of rust-amiga/bare/build.py")
    return Path(folder)


def right(steps):
    """GCC can load a number of 8 bytes behind the place that reads a half of it. The flags above keep it from that; this looks."""
    for f in steps.read_text(errors="replace").split("\n;; Function ")[1:]:
        steps = [s for s in f.split("\n(") if s.startswith("insn")]
        for one, two in zip(steps, steps[1:]):
            late = re.match(r"[^\n]*\(set \(reg:DI (\d+) ", two)
            if late and f"[orig:{late[1]}+" in one:
                sys.exit(f"GCC made wrong code of {f.split()[0]}: say it in another way there")


class Game:
    """home      the folder of the game's workspace; made/ lies in it
    package   the crate with `amiga_main`, a `staticlib`
    name      what the program is called in the system's lists; also the name of its image on a hard disk, <name>.adf
    programs  by name: the machine (a500 or aga) and the features of the crate"""

    def __init__(self, home, package, name, programs):
        self.home, self.package, self.name, self.programs = Path(home).resolve(), package, name, programs
        self.target = Path(os.environ.get("CARGO_TARGET_DIR", self.home / "target")).resolve()

    def sources(self):
        """The packages that the program is made from: the path of its folder for those that lie here, a line for all others."""
        told = subprocess.run(["cargo", "metadata", "--locked", "--format-version", "1"], cwd=self.home, check=True, stdout=subprocess.PIPE)
        told = json.loads(told.stdout)
        packages = {p["id"]: p for p in told["packages"]}
        needs = {n["id"]: [d["pkg"] for d in n["deps"] if any(k["kind"] is None for k in d["dep_kinds"])] for n in told["resolve"]["nodes"]}
        todo, seen = [i for i, p in packages.items() if p["name"] == self.package and p["source"] is None], set()
        while todo:
            if (one := todo.pop()) not in seen:
                seen.add(one)
                todo += needs[one]
        here, others = [], []
        for p in (packages[i] for i in seen):
            if p["source"] is None:
                here.append(Path(p["manifest_path"]).parent)
            else:
                others.append(f'{p["name"]} {p["version"]} {p["source"]}')
        return sorted(here), sorted(others)

    def stamp(self):
        """Of everything the assembler is made from. Line ends do not count. Where these crates come from a repository, its commit
        stands for all of them and for this file."""
        here, others = self.sources()
        files = [self.home / "Cargo.toml"]
        for folder in here:
            files += [folder / "Cargo.toml", *sorted((folder / "src").rglob("*.rs"))]
        if not any(o.startswith("amiga-bare ") for o in others):
            files += [HERE / "build.py", HERE / "amiga.json"]
        h = hashlib.sha256(json.dumps([self.name, self.package, self.programs]).encode())
        for f in sorted(files, key=lambda f: os.path.relpath(f, self.home).replace(os.sep, "/")):
            name = os.path.relpath(f, self.home).replace(os.sep, "/")
            h.update(name.encode() + b"\0" + f.read_bytes().replace(b"\r\n", b"\n") + b"\0")
        for line in others:
            h.update(line.encode() + b"\0")
        return h.hexdigest()

    def ir2c(self):
        if "AMIGA_IR2C" not in os.environ:
            run("cargo", "build", "--release", "--locked", "--manifest-path", HERE.parent / "ir2c/Cargo.toml", env=dict(os.environ, CARGO_TARGET_DIR=str(self.target / "ir2c")))
            return self.target / f"ir2c/release/ir2c{EXE}"
        return os.environ["AMIGA_IR2C"]

    def code(self, program):
        machine, features = self.programs[program]
        rust, ir2c = nightly(), self.ir2c()
        work = self.target / "code" / program
        work.mkdir(parents=True, exist_ok=True)
        env = dict(os.environ, RUSTC=str(rust / "bin" / f"rustc{EXE}"), CARGO_TARGET_DIR=str(self.target / "amiga"), AMIGA_NAME=self.name)
        # The way to the sources must not get into the program: it would differ from machine to machine.
        env["RUSTFLAGS"] = f"--remap-path-prefix={self.home}= --remap-path-prefix={HERE}=bare --remap-path-prefix={rust}=rust -Zlocation-detail=line"
        more = ["--features", ",".join(features)] if features else []
        run(rust / "bin" / f"cargo{EXE}", "rustc", "-p", self.package, "--release", "--target", HERE / "amiga.json", "-j",
            os.environ.get("AMIGA_JOBS", "2"), "-Zbuild-std=core,compiler_builtins", "-Zbuild-std-features=compiler-builtins-mem",
            "-Zjson-target-spec", *more, cwd=self.home, env=env)
        llvm = next((rust / "lib/rustlib").glob(f"*/bin/llvm-link{EXE}")).parent
        joined, text, c = work / "all.bc", work / "all.ll", work / "all.c"
        run(llvm / f"llvm-link{EXE}", self.target / f"amiga/amiga/release/lib{self.package.replace('-', '_')}.a", "-o", joined)
        run(llvm / f"opt{EXE}", "-passes=internalize,globaldce,lto<O3>,function(scalarizer<load-store>),globaldce",
            f"-internalize-public-api-list={KEEP}", "-vectorize-loops=false", "-vectorize-slp=false", "-strip-debug", "-S",
            joined, "-o", text)
        run(ir2c, text, "-o", c)
        out = self.home / "made" / f"{program}.s"
        out.parent.mkdir(exist_ok=True)
        steps = work / "steps.txt"
        run(gcc("gcc"), *MACHINES[machine], *FLAGS, f"-fdump-rtl-reload={steps}", "-S", c, "-o", out)
        right(steps)
        lines = [l for l in out.read_text().splitlines() if not l.startswith(("\t.file", "\t.ident", "#", "|"))]
        out.write_text(f"| Made by make.py from sources with this stamp: {self.stamp()}\n" + "\n".join(lines) + "\n", newline="\n")

    def program(self, program):
        """The folder with game.elf, boot.o and launch.o, as `amiga_bare_pack::elf` reads them."""
        machine, _ = self.programs[program]
        work = self.target / "disks" / program
        work.mkdir(parents=True, exist_ok=True)
        for name, file in [("boot", HERE / "start/boot.s"), ("launch", HERE / "start/launch.s"),
                           ("start", HERE / "start/start.s"), ("game", self.home / f"made/{program}.s")]:
            # The boot block and the launcher must do for every processor.
            run(gcc("as"), "-m68000" if name != "game" else MACHINES[machine][0], file, "-o", work / f"{name}.o")
        run(gcc("ld"), "-T", HERE / "start/program.ld", "--emit-relocs", "--gc-sections", "-Map",
            work / "map.txt", work / "start.o", work / "game.o", "-o", work / "game.elf")
        return work

    def check(self, programs):
        stamp = self.stamp()
        for p in programs:
            with (self.home / "made" / f"{p}.s").open() as f:
                if stamp not in f.readline():
                    sys.exit(f"made/{p}.s was not made from these sources: run `python make.py code {p}` and commit it")
        print("made/ belongs to these sources")

    def main(self, what, programs):
        """The commands that every make.py has. False: it is none of them."""
        programs = programs or list(self.programs)
        if what == "code":
            for p in programs:
                self.code(p)
        elif what == "check":
            self.check(programs)
        elif what == "stamp":
            print(self.stamp())
        elif what == "bare":
            print(HERE)
        else:
            return False
        return True
