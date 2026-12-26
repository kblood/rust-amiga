| The first and the smallest things: entry, calls from the system into Rust, and what a 68000 lacks.


    .section .start,"ax"
    .globl _start
_start:                         | A1: request of the disk device, or 0 from launch.s; A6: exec.library
    lea stack_top,%sp
    move.l 276(%a6),%a0         | this task
    move.l #stack,58(%a0)
    move.l #stack_top,62(%a0)
    move.l %a1,-(%sp)
    jsr amiga_main
    jra .

    .section .bss.stack,"aw",@nobits
    .balign 4
    .globl stack
stack:
    .skip 10240
stack_top:

    | A server for the vertical blank. Zero in D0 and the Z flag: the next one is asked too.
    .section .text.stubs,"ax"
    .globl vertical_blank_stub
vertical_blank_stub:
    jsr vertical_blank
    moveq #0,%d0
    rts

    | A handler for input.device: A0 the events, D0 back what others may still see: nothing.
    .globl input_stub
input_stub:
    move.l %a0,-(%sp)
    jsr input_events
    addq.l #4,%sp
    moveq #0,%d0
    rts

    | memcpy(to, from, count), memmove, memset. Word and long moves want even addresses on a 68000.
    .section .text.memory,"ax"
    .globl memcpy, memmove, memset, memcmp, bcmp
memmove:
    move.l 4(%sp),%d0
    move.l 8(%sp),%a0
    cmp.l %a0,%d0
    jls memcpy                  | downwards or in place: forwards is right
    move.l %a0,%d1
    add.l 12(%sp),%d1
    cmp.l %d0,%d1
    jls memcpy                  | they do not meet
    move.l %d0,%a1
    move.l 12(%sp),%d1
    add.l %d1,%a0
    add.l %d1,%a1
    jra 2f
1:  move.b -(%a0),-(%a1)
2:  subq.l #1,%d1
    jcc 1b
    rts

memcpy:
    move.l 4(%sp),%a1
    move.l 8(%sp),%a0
    move.l 12(%sp),%d1
    moveq #16,%d0
    cmp.l %d0,%d1
    jcs 8f
    move.w %a0,%d0
    btst #0,%d0
    jeq 1f
    move.b (%a0)+,(%a1)+
    subq.l #1,%d1
1:  move.w %a1,%d0
    btst #0,%d0
    jne 8f                      | one odd, one even: byte by byte
    move.l %d2,-(%sp)
    move.l %d1,%d2
    lsr.l #5,%d2
    jra 3f
2:  move.l (%a0)+,(%a1)+
    move.l (%a0)+,(%a1)+
    move.l (%a0)+,(%a1)+
    move.l (%a0)+,(%a1)+
    move.l (%a0)+,(%a1)+
    move.l (%a0)+,(%a1)+
    move.l (%a0)+,(%a1)+
    move.l (%a0)+,(%a1)+
3:  subq.l #1,%d2
    jcc 2b
    moveq #31,%d2
    and.l %d2,%d1
    moveq #0,%d2
    move.w %d1,%d2
    lsr.w #2,%d2
    jra 5f
4:  move.l (%a0)+,(%a1)+
5:  dbra %d2,4b
    moveq #3,%d2
    and.l %d2,%d1
    move.l (%sp)+,%d2
    jra 8f
7:  move.b (%a0)+,(%a1)+
8:  subq.l #1,%d1
    jcc 7b
    move.l 4(%sp),%d0
    rts

memset:
    move.l 4(%sp),%a0
    move.b 11(%sp),%d0
    move.l 12(%sp),%d1
    move.l %d2,-(%sp)
    moveq #16,%d2
    cmp.l %d2,%d1
    jcs 8f
    move.w %a0,%d2
    btst #0,%d2
    jeq 1f
    move.b %d0,(%a0)+
    subq.l #1,%d1
1:  move.b %d0,%d2
    lsl.w #8,%d2
    move.b %d0,%d2
    move.w %d2,%d0
    swap %d0
    move.w %d2,%d0
    move.l %d1,%d2
    lsr.l #4,%d2
    jra 3f
2:  move.l %d0,(%a0)+
    move.l %d0,(%a0)+
    move.l %d0,(%a0)+
    move.l %d0,(%a0)+
3:  subq.l #1,%d2
    jcc 2b
    moveq #15,%d2
    and.l %d2,%d1
    jra 8f
7:  move.b %d0,(%a0)+
8:  subq.l #1,%d1
    jcc 7b
    move.l (%sp)+,%d2
    move.l 4(%sp),%d0
    rts

memcmp:
bcmp:
    move.l 4(%sp),%a0
    move.l 8(%sp),%a1
    move.l 12(%sp),%d1
    jra 2f
1:  cmp.b (%a1)+,(%a0)+
    jne 3f
2:  subq.l #1,%d1
    jcc 1b
    moveq #0,%d0
    rts
3:  moveq #0,%d0
    move.b -(%a0),%d0
    moveq #0,%d1
    move.b -(%a1),%d1
    sub.l %d1,%d0
    rts

    | letter(rows, to, step, shift): lays 12 rows of 8 dots into longs that are `step` bytes from each other, `shift` dots to the
    | right, over what is there. The step is a multiple of 2, the shift less than 16.
    .section .text.letter,"ax"
    .globl letter
letter:
    move.l 4(%sp),%a0
    move.l 8(%sp),%a1
    movem.l %d2-%d3,-(%sp)
    move.l 20(%sp),%d3
    moveq #24,%d1
    sub.l 24(%sp),%d1
    moveq #11,%d2
1:  moveq #0,%d0
    move.b (%a0)+,%d0
    jeq 2f
    lsl.l %d1,%d0
    or.l %d0,(%a1)
2:  add.l %d3,%a1
    dbra %d2,1b
    movem.l (%sp)+,%d2-%d3
    rts

    | mirror(to, from, bytes, rows): each row turned round, its bytes and their bits. The bytes of a row are even.
    .section .text.mirror,"ax"
    .globl mirror
mirror:
    move.l 4(%sp),%a1
    move.l 8(%sp),%a0
    movem.l %d2-%d4/%a2,-(%sp)
    move.l 28(%sp),%d2
    move.l 32(%sp),%d3
    lea turned(%pc),%a2
    moveq #0,%d0
    jra 3f
1:  add.l %d2,%a1               | from the end of the row
    move.w %d2,%d4
    lsr.w #1,%d4
    subq.w #1,%d4
2:  move.b (%a0)+,%d0
    move.b (%a2,%d0.w),-(%a1)
    move.b (%a0)+,%d0
    move.b (%a2,%d0.w),-(%a1)
    dbra %d4,2b
    add.l %d2,%a1
3:  subq.l #1,%d3
    jcc 1b
    movem.l (%sp)+,%d2-%d4/%a2
    rts
turned:
    .set byte,0
    .rept 256
    .byte (byte&1)*128+(byte&2)*32+(byte&4)*8+(byte&8)*2+(byte&16)/2+(byte&32)/8+(byte&64)/32+(byte&128)/128
    .set byte,byte+1
    .endr

    | A 68000 multiplies 16 by 16 bits and divides 32 by 16. GCC asks for the rest under these names; on a 68020 it
    | needs none of them, and the linker leaves them out.
    .section .text.muls,"ax"
    .globl __mulsi3
__mulsi3:
    move.w 4(%sp),%d0
    mulu.w 10(%sp),%d0
    move.w 6(%sp),%d1
    mulu.w 8(%sp),%d1
    add.w %d1,%d0
    swap %d0
    clr.w %d0
    move.w 6(%sp),%d1
    mulu.w 10(%sp),%d1
    add.l %d1,%d0
    rts

    .section .text.divs,"ax"
    .globl __udivsi3, __umodsi3, __divsi3, __modsi3
divide:                         | D0 by D1: D0 the quotient, D1 the rest
    move.l %d2,%a0
    move.l %d3,%a1
    cmp.l #0xffff,%d1
    jhi 1f
    move.w %d1,%d2              | the divisor is a word: two divisions of the processor
    move.l %d0,%d1
    clr.w %d1
    swap %d1
    divu.w %d2,%d1
    move.w %d1,%d3
    move.w %d0,%d1
    divu.w %d2,%d1
    move.w %d3,%d0
    swap %d0
    move.w %d1,%d0
    clr.w %d1
    swap %d1
    jra 4f
1:  move.l %d0,%d2              | else the quotient is a word: 16 rounds by hand
    clr.w %d0
    swap %d0
    swap %d2
    clr.w %d2
    moveq #15,%d3
2:  add.l %d2,%d2
    addx.l %d0,%d0
    cmp.l %d1,%d0
    jcs 3f
    sub.l %d1,%d0
    addq.w #1,%d2
3:  dbra %d3,2b
    move.l %d0,%d1
    move.l %d2,%d0
4:  move.l %a0,%d2
    move.l %a1,%d3
    rts

__udivsi3:
    move.l 4(%sp),%d0
    move.l 8(%sp),%d1
    jra divide
__umodsi3:
    move.l 4(%sp),%d0
    move.l 8(%sp),%d1
    jbsr divide
    move.l %d1,%d0
    rts
__divsi3:
    jbsr divide_signed
    move.b 8(%sp),%d1
    eor.b %d1,4(%sp)
    jpl 1f
    neg.l %d0
1:  rts
__modsi3:
    jbsr divide_signed
    move.l %d1,%d0
    tst.b 4(%sp)
    jpl 1f
    neg.l %d0
1:  rts
divide_signed:
    move.l 12(%sp),%d1
    jpl 1f
    neg.l %d1
1:  move.l 8(%sp),%d0
    jpl divide
    neg.l %d0
    jra divide

    | The number of zeros above the first one: the processor has no order for it.
    .section .text.clz,"ax"
    .globl __clzsi2
__clzsi2:
    moveq #32,%d0
    move.l 4(%sp),%d1
    jra 2f
1:  subq.l #1,%d0
    lsr.l #1,%d1
2:  jne 1b
    rts
