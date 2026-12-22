| Square root of 2 in single and double precision. Return code 0 = right, 21 = wrong.
| vamos (amitools 0.10.2) gives 2 for FSSQRT and FDSQRT. FSQRT is right there.
    .globl amiga_start
amiga_start:
    fmove.d TWO,%fp0
    fdsqrt.x %fp0
    fmove.d %fp0,-(%sp)
    move.l (%sp)+,%d0
    addq.l #4,%sp
    cmp.l #0x3ff6a09e,%d0
    jne 1f
    fmove.d TWO,%fp0
    fssqrt.x %fp0
    fmove.s %fp0,%d0
    cmp.l #0x3fb504f3,%d0
    jne 1f
    moveq #0,%d0
    rts
1:  moveq #21,%d0
    rts
    .balign 4
TWO: .long 0x40000000,0
