/* Return code 0 = right, 21 = wrong. */
unsigned pick(unsigned i);
void fill(unsigned *a) { a[0] = 10; a[1] = 11; a[2] = 12; a[3] = 13; }
int amiga_start(void) { return pick(0) == 10 && pick(2) == 12 && pick(3) == 13 ? 0 : 21; }
