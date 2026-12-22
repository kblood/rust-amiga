/* What ir2c's output needs to know about AmigaOS. */
/* Forbid() and Permit(): no other task runs in between. ExecBase stands at address 4. */
#define AMIGA_EXEC(off) __asm__ volatile("move.l 4.w,%%a6; jsr " #off "(%%a6)" \
    ::: "d0", "d1", "a0", "a1", "a6", "fp0", "fp1", "cc", "memory")
#define IR2C_LOCK() AMIGA_EXEC(-132)
#define IR2C_UNLOCK() AMIGA_EXEC(-138)
#ifndef AMIGA_NO_CAS
/* One CAS instruction cannot be divided by a task switch or an interrupt. */
#define IR2C_CAS(T, p, o, n) __sync_val_compare_and_swap((volatile T *)(p), (o), (n))
#endif

/* int amiga_on_stack(struct StackSwapStruct *, int (*)(void)) calls a function on another stack,
   amiga_leave(int) ends that call from anywhere. */
__asm__(
    ".section .text.amiga_on_stack,\"ax\"\n .balign 4\n"
    " .globl amiga_on_stack, amiga_leave\n"
    "amiga_on_stack:\n"
    " movem.l %d2-%d7/%a2-%a6,-(%sp)\n"
    " fmovem.x %fp2-%fp7,-(%sp)\n"
    " move.l 120(%sp),%a2\n"
    " move.l 124(%sp),%a3\n"
    " move.l %a2,%a0\n"
    " move.l 4.w,%a6\n"
    " jsr -732(%a6)\n" /* StackSwap */
    " move.l %sp,amiga_main_sp\n"
    " move.l %a2,amiga_main_swap\n"
    " jsr (%a3)\n"
    "amiga_left:\n"
    " move.l %d0,%d2\n"
    " move.l amiga_main_swap,%a0\n"
    " move.l 4.w,%a6\n"
    " jsr -732(%a6)\n"
    " move.l %d2,%d0\n"
    " fmovem.x (%sp)+,%fp2-%fp7\n"
    " movem.l (%sp)+,%d2-%d7/%a2-%a6\n"
    " rts\n"
    "amiga_leave:\n"
    " move.l 4(%sp),%d0\n"
    " move.l amiga_main_sp,%sp\n"
    " jra amiga_left\n"
    " .section .bss.amiga_main,\"aw\",@nobits\n .balign 4\n"
    "amiga_main_sp: .skip 4\n"
    "amiga_main_swap: .skip 4\n"
    " .text");

/* void amiga_call_thread(void (*f)(void *), void *data, void **sp) calls f(data) and keeps the stack
   pointer in *sp; amiga_leave_thread(*sp) ends that call from anywhere below. */
__asm__(
    ".section .text.amiga_call_thread,\"ax\"\n .balign 4\n"
    " .globl amiga_call_thread, amiga_leave_thread\n"
    "amiga_call_thread:\n"
    " movem.l %d2-%d7/%a2-%a6,-(%sp)\n"
    " fmovem.x %fp2-%fp7,-(%sp)\n"
    " move.l 120(%sp),%a1\n"
    " move.l 124(%sp),%d0\n"
    " move.l 128(%sp),%a0\n"
    " move.l %sp,(%a0)\n"
    " move.l %d0,-(%sp)\n"
    " jsr (%a1)\n"
    "amiga_thread_left:\n"
    " addq.l #4,%sp\n"
    " fmovem.x (%sp)+,%fp2-%fp7\n"
    " movem.l (%sp)+,%d2-%d7/%a2-%a6\n"
    " rts\n"
    "amiga_leave_thread:\n"
    " move.l 4(%sp),%a0\n"
    " lea -4(%a0),%sp\n"
    " jra amiga_thread_left\n"
    " .text");
