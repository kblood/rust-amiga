| -6128999803338047 + -0.49999999999999994 with FDADD. The exact sum lies just short of halfway
| between two doubles. vamos rounds to 80 bits first and then again to 64, and is off by one.
| Return code 0 = right, 21 = wrong.
    .globl amiga_start
amiga_start:
    fmove.d X,%fp0
    fdadd.d H,%fp0
    fmove.d %fp0,-(%sp)
    addq.l #4,%sp
    move.l (%sp)+,%d0
    sub.l #0xeb4c4d3f,%d0
    jeq 1f
    moveq #21,%d0
1:  rts
    .balign 4
X:  .long 0xc335cb48,0xeb4c4d3f
H:  .long 0xbfdfffff,0xffffffff
