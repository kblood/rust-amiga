| Does the FPU round results to single precision in the register? A 68040 does so for the FSxxx instructions,
| and for the others if FPCR says "single". Every result goes to memory in double precision, where a missing
| rounding is seen. Return code 0 = right, else the sum of
|   1  FSADD    16777216 + 1  must be 16777216, not 16777217
|   2  FSMUL    16777215 * 3  must be 50331644, not 50331645
|   4  FSMOVE   16777217      must be 16777216
|   8  FADD     with FPCR = single, numbers as for FSADD
|  16  FMOVE.S to memory, 16777217 must become 16777216
| BigMig (December 2026) gives 15: only the last one rounds. Its double precision (FDxxx) is right.
    .globl amiga_start
amiga_start:
    moveq #0,%d0
    fmove.l #0,%fpcr

    fmove.l #16777216,%fp0
    fmove.l #1,%fp1
    fsadd.x %fp1,%fp0
    fmove.d %fp0,-(%sp)
    addq.l #4,%sp
    move.l (%sp)+,%d1           | low half; 0x10000000 if not rounded
    jeq 1f
    addq.l #1,%d0

1:  fmove.l #16777215,%fp0
    fmove.l #3,%fp1
    fsmul.x %fp1,%fp0
    fmove.d %fp0,-(%sp)
    addq.l #4,%sp
    move.l (%sp)+,%d1           | 0xe8000000 if not rounded
    cmp.l #0xe0000000,%d1
    jeq 2f
    addq.l #2,%d0

2:  fmove.l #16777217,%fp1
    fsmove.x %fp1,%fp0
    fmove.d %fp0,-(%sp)
    addq.l #4,%sp
    move.l (%sp)+,%d1
    jeq 3f
    addq.l #4,%d0

3:  fmove.l #16777216,%fp0
    fmove.l #1,%fp1
    fmove.l #0x40,%fpcr
    fadd.x %fp1,%fp0
    fmove.l #0,%fpcr
    fmove.d %fp0,-(%sp)
    addq.l #4,%sp
    move.l (%sp)+,%d1
    jeq 4f
    addq.l #8,%d0

4:  fmove.l #16777217,%fp0
    fmove.s %fp0,%d1
    cmp.l #0x4b800000,%d1
    jeq 5f
    moveq #16,%d1
    add.l %d1,%d0
5:  rts
