# Faults found, each with a small example

`check.sh` runs them all; the LLVM ones also through this toolchain, where they are right. Checked with rustc nightly 1.103.0 (LLVM 23.1.8), GCC 15.1.0 for m68k ELF and
amitools 0.10.2.

| Example | Where | What goes wrong | What this toolchain does |
|---|---|---|---|
| `llvm-stack-index` | LLVM, issue 236799 | `a[i]` for an array on the stack reads `a[0]` | does not use LLVM's m68k code generator: the bitcode goes through C (`ir2c`) to GCC |
| `llvm-division` | LLVM, issue 253834 | 32-bit divisions close to each other overwrite a value still in use | same |
| `llvm-float` | LLVM | no FPU instructions at all | same |
| `gcc-auto-inc` | GCC 15.1 | `move.b -(a1),(a1,d0.l)` with `d0` meant for the old `a1`: `memmove` to a higher address copies to the wrong place | `-fno-auto-inc-dec` |
| `gcc-saved-float` | GCC 15.1, with FPU | an `f32` or `f64` in FP0 or FP1 is saved around a call with `fmove.x fp0,(slot)` (twelve bytes); if it is only stored afterwards, `move.l (slot+8),...` takes the last bytes of the extended number instead of converting it | `-fno-caller-saves` |
| `gcc-long-product` | GCC 15.1 (its older register allocator, reload) | a 32 x 32 -> 64 bit product that goes into two address registers: the lower half is not stored, so it counts as 0. Seen in large functions only; the sample game drew everything 2 % too large | `ir2c` writes these products with the instruction itself (`IR2C_UMUL32` in `amiga.h`); `-mlra`, GCC's newer allocator, does not show it either but is still an experiment on the 68k |
| `vamos-sqrt` | vamos | `FSSQRT` and `FDSQRT` give 2 as the square root of 2; `FSQRT` is right | programs for vamos are linked with `--sqrt=software`; those for real machines are not |
| `vamos-add` | vamos | `FDADD` rounds twice, so the last bit is sometimes wrong | nothing; the self-test leaves out the one sum of this size |
| `bigmig-single` | BigMig (MiSTer), December 2026 | FSADD, FSMUL, FSMOVE ... and FPCR = single do not round in the register, only `FMOVE.S` to memory does; double precision is right. Found with a fuller test on the machine itself; a real 68040 rounds. Not only the last digit suffers: GCC tests `x != x` as `fmove.s fp0,d0` / `fcmp.s d0,fp0`, and unrounded `x` is not equal to its own copy, so `min`, `max` and `is_nan` see a NaN | `--f32=stored` writes every `f32` result to memory and reads it back; not the default, but needed on BigMig |

Also seen, without a file here:

- GCC turns the loops inside `memcpy` and `memset` into calls of `memcpy` and `memset`: they must be compiled
  with `-fno-tree-loop-distribute-patterns`.
- vamos ignores FPCR = single for FADD (`bigmig-single` returns 8 there).
- In BigMig's Picasso96 `BestCModeIDTagList` finds no mode, whatever the wish. `amiga::display` walks
  `NextDisplayInfo` instead.
- vamos: `timer.device` answers a request to wait at once; `Rename` onto an existing file gives error 202
  instead of 203.
- cargo does not notice changes in the standard library's sources. `cargo-amiga` therefore writes a checksum
  of them into the target description, which cargo does look at.
