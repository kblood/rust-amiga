/* GCC 15.1 for m68k, -O2. The loop at L26 copies bytes backwards. Its one instruction becomes
       move.b -(%a1),(%a1,%d0.l)
   with d0 worked out for the OLD a1. The processor changes a1 before it uses it for the target,
   so every byte lands one place too low. With -fno-auto-inc-dec the code is right.
   Cut down from memmove of Rust's compiler_builtins, as ir2c writes it. While cutting, some
   variables lost their value: read the code GCC makes from this file, do not run it. The
   self-test's memory part runs the complete function. */
typedef unsigned char u8; typedef unsigned u32; typedef _Bool u1; typedef u8 *P; typedef unsigned long UP;
P f_memmove(P v0, P v1, u32 v2)
{
  u32 v12;
  u1 v13, v25, v45, v54;
  P v16, v17, v24, v49, v50, v51, v52;
  u8 v53;
  v13 = v2 > v12;
  v16 = (P)((UP)v0 + (long)v2);
  v17 = (P)((UP)v1 + (long)v2);
  v25 = (UP)v24 < (UP)v16;
  if (v25) { v49 = v16; v51 = v17; goto L26; } else { goto L27; }
L27:;
  if (v45) { goto L47; } else { goto L48; }
L26:;
  v50 = (P)((UP)v49 - 1);
  v52 = (P)((UP)v51 - 1);
  v53 = *v52;
  *v50 = v53;
  v54 = (UP)v24 < (UP)v50;
  if (v54) { v49 = v50; v51 = v52; goto L26; } else { goto L27; }
L47:;
L48:;
}
