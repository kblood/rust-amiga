| The program that a user of the hard disk starts, or its startup-sequence: finds out which machine it is, loads the program for it from
| the current folder and starts it as the boot block would, but without a request of a disk device. One piece that needs no correction of
| addresses. `pack` puts the names in. Comes back with 20 if there is no such program or not enough memory.

    .set OpenLibrary,-552
    .set LoadSeg,-150

    .text
launch:
    movem.l %d2-%d7/%a2-%a6,-(%sp)
    move.l 4.w,%a6
    lea library(%pc),%a1
    moveq #33,%d0
    jsr OpenLibrary(%a6)
    tst.l %d0
    jeq none

    | As in boot.s: only Alice has this bit.
    lea a500(%pc),%a0
    move.w 0xdff004,%d1
    btst #9,%d1
    jeq known
    lea aga(%pc),%a0
known:
    move.l %a0,%d1
    move.l %d0,%a6
    jsr LoadSeg(%a6)
    lsl.l #2,%d0                | a pointer of BCPL: to the first piece, whose first long names the next
    jeq none
    move.l %d0,%a2
    addq.l #4,%a2
    move.l 4.w,%a6
    sub.l %a1,%a1
    jmp (%a2)
none:
    movem.l (%sp)+,%d2-%d7/%a2-%a6
    moveq #20,%d0
    rts
library:
    .asciz "dos.library"
    .balign 4
    .globl names
names:                          | 32 bytes each
a500:  .space 32
aga:   .space 32
