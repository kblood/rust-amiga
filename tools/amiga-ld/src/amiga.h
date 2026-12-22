/* What ir2c's output needs to know about AmigaOS. */
/* Forbid() and Permit(): no other task runs in between. ExecBase stands at address 4. */
#define AMIGA_EXEC(off) __asm__ volatile("move.l 4.w,%%a6; jsr " #off "(%%a6)" \
    ::: "d0", "d1", "a0", "a1", "a6", "cc", "memory")
#define IR2C_LOCK() AMIGA_EXEC(-132)
#define IR2C_UNLOCK() AMIGA_EXEC(-138)
#ifndef AMIGA_NO_CAS
/* One CAS instruction cannot be divided by a task switch or an interrupt. */
#define IR2C_CAS(T, p, o, n) __sync_val_compare_and_swap((volatile T *)(p), (o), (n))
#endif
