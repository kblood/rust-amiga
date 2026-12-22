/* GCC 15.1 for m68k with FPU, -m68040 -O2. V is in FP0 and is needed after the first call of
   `clear`. FP0 does not survive a call, so GCC saves it, all twelve bytes:
       fmove.x %fp0,96(%sp)
   Afterwards the f32 is only stored, and GCC copies it straight from the saved value:
       move.l 104(%sp),(%a2)
   Those are the last four bytes of an extended number, not an f32. An f64 goes wrong the same
   way. With -fno-caller-saves GCC keeps such values in registers that survive a call, or
   stores them in their own size. */
extern void clear(void *, int, int);
extern float root(float);
struct car { float f[8]; int more[20]; };
void set(struct car *c, float a, float b, float d, float e, float g, float h, float i)
{
  float v = root(a);
  a *= v; b *= v; d *= v; e *= v; g *= v; h *= v; i *= v;
  c->f[1] = a;
  clear(c->more, 0, 40);
  c->f[0] = v;
  clear(c->more + 10, 0, 40);
  c->f[2] = b; c->f[3] = d; c->f[4] = e; c->f[5] = g; c->f[6] = h; c->f[7] = i;
}
