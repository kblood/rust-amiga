# Faults found, each with a small example

`check.sh` runs them all; the LLVM ones also through this toolchain, where they are right. Checked with rustc nightly 1.103.0 (LLVM 23.1.8), GCC 15.1.0 for m68k ELF and
amitools 0.10.2.

| Example | Where | What goes wrong | What this toolchain does |
|---|---|---|---|
| `llvm-stack-index` | LLVM, issue 236799 | `a[i]` for an array on the stack reads `a[0]` | does not use LLVM's m68k code generator: the bitcode goes through C (`ir2c`) to GCC |
| `llvm-division` | LLVM, issue 253834 | 32-bit divisions close to each other overwrite a value still in use | same |
| `llvm-float` | LLVM | no FPU instructions at all | same |
| `gcc-auto-inc` | GCC 15.1 | `move.b -(a1),(a1,d0.l)` with `d0` meant for the old `a1`: `memmove` to a higher address copies to the wrong place | `-fno-auto-inc-dec` |
| `vamos-sqrt` | vamos | `FSSQRT` and `FDSQRT` give 2 as the square root of 2; `FSQRT` is right | programs for vamos are linked with `--sqrt=software`; those for real machines are not |
| `vamos-add` | vamos | `FDADD` rounds twice, so the last bit is sometimes wrong | nothing; the self-test leaves out the one sum of this size |

Also seen, without a file here:

- GCC turns the loops inside `memcpy` and `memset` into calls of `memcpy` and `memset`: they must be compiled
  with `-fno-tree-loop-distribute-patterns`.
- vamos: `timer.device` answers a request to wait at once; `Rename` onto an existing file gives error 202
  instead of 203.
- cargo does not notice changes in the standard library's sources. `cargo-amiga` therefore writes a checksum
  of them into the target description, which cargo does look at.
