| The boot block: finds out which machine it is, loads the program for it, gives it memory, corrects its addresses and starts it.
| `pack` puts the numbers at the end, and the check sum.
| Kickstart calls it with the request of the disk device in A1 and exec.library in A6. Only calls of version 33.

    .set AllocMem,-198
    .set AllocAbs,-204
    .set FreeMem,-210
    .set DoIO,-456
    .set CacheClearU,-636

    .text
    .ascii "DOS\0"
    .long 0                     | check sum
    .long 880
boot:
    lea info(%pc),%a5
    move.l %a1,%a4              | the request
    moveq #1,%d7                | colour of the fault that stopped us

    | VPOSR tells which Agnus it is. Bit 9 is only in that of Alice ($22, $23, with NTSC $32, $33), so this is an A1200 or A4000,
    | also if Kickstart was told to play an older machine: the program sets the chips itself.
    move.w 0xdff004,%d0
    btst #9,%d0
    jeq known
    lea aga-info(%a5),%a5
known:

    | The whole program into chip memory: an old disk device reads to no other.
    move.l load-info(%a5),%d0
    moveq #2,%d1
    jsr AllocMem(%a6)
    tst.l %d0
    jeq fault
    move.l %d0,%a3
    move.l %a4,%a1
    move.w #2,28(%a1)           | CMD_READ
    move.l load-info(%a5),36(%a1)
    move.l %a3,40(%a1)
    move.l from-info(%a5),44(%a1)
    jsr DoIO(%a6)
    moveq #2,%d7
    tst.l %d0
    jne fault

    | Its place: the 512 KB at $C00000 that the promised A500 has, else the fastest there is.
    move.l image-info(%a5),%d2
    add.l bss-info(%a5),%d2
    move.l 322(%a6),%a0         | exec's list of memory
next_kind:
    tst.l (%a0)
    jeq any_memory
    move.l 20(%a0),%d0
    swap %d0
    sub.w #0xc0,%d0
    cmp.w #0x18,%d0
    jcc no_kind
    move.l 16(%a0),%d0
next_piece:
    jeq no_kind
    move.l %d0,%a1
    cmp.l 4(%a1),%d2
    jls piece
    move.l (%a1),%d0
    jra next_piece
no_kind:
    move.l (%a0),%a0
    jra next_kind
piece:
    move.l %d2,%d0
    jsr AllocAbs(%a6)
    tst.l %d0
    jne have_memory
any_memory:
    move.l %d2,%d0
    moveq #0,%d1                | exec tries the fastest first
    jsr AllocMem(%a6)
    moveq #3,%d7
    tst.l %d0
    jeq fault
have_memory:
    move.l %d0,%a2

    | Copy, clear, correct.
    move.l %a3,%a0
    move.l %a2,%a1
    move.l image-info(%a5),%d0
    lsr.l #2,%d0
copy:
    move.l (%a0)+,(%a1)+
    subq.l #1,%d0
    jne copy
    move.l bss-info(%a5),%d0
    lsr.l #2,%d0
    jeq cleared
clear:
    clr.l (%a1)+
    subq.l #1,%d0
    jne clear
cleared:
    move.l %a2,%a1
    move.l %a2,%d1
correct:
    moveq #0,%d0
    move.w (%a0)+,%d0           | how far to the next address; 0 ends the list
    jeq corrected
    add.l %d0,%a1
    add.l %d1,(%a1)
    jra correct
corrected:
    move.l %a3,%a1
    move.l load-info(%a5),%d0
    jsr FreeMem(%a6)
    cmp.w #37,20(%a6)           | a processor with a cache has at least this Kickstart
    jcs started
    jsr CacheClearU(%a6)
started:
    move.l %a4,%a1
    jmp (%a2)

fault:                          | 1 red: no memory to load, 2 green: disk, 3 blue: no memory to run
    lea 0xdff000,%a0
    move.w #0x7fff,0x9a(%a0)
    move.w #0x7fff,0x96(%a0)
    lsl.w #2,%d7
    move.w colours-4(%pc,%d7.w),0x180(%a0)
    jra .
colours:
    .word 0xf00,0, 0x0f0,0, 0x00f,0

    .org 992
info:                           | for the A500
from:  .long 0                  | where the program lies on the disk, in bytes
load:  .long 0                  | bytes to read: image, list of addresses, up to a whole sector
image: .long 0                  | bytes of the image, a multiple of 4
bss:   .long 0                  | bytes to clear behind it, a multiple of 4
aga:   .long 0,0,0,0            | the same for the A1200
