unsigned two(unsigned a, unsigned b, unsigned c);
/* what two() must compute, by GCC */
__attribute__((noinline)) unsigned right(unsigned a, unsigned b, unsigned c) { return ((a / b) << 8 ^ c / b) ^ (unsigned)((int)c / (int)a) << 16; }
int amiga_start(void) { return two(1000, 7, 1234567) == right(1000, 7, 1234567) ? 0 : 21; }
