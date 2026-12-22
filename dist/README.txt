Rust programs for classic AmigaOS (3.1 or later; the demos need 3.1)

Copy a program to the Amiga, open a Shell, type its name. Each ends by itself or with Ctrl-C and
gives itself 1 MB of stack. selftest needs about 12 MB of free memory, the others 3 MB.

Name ending in  runs on
  -020          68020 or better, needs no FPU (Minimig core, A1200). Holds no FPU instruction.
  -040fpu       68040 or 68060 with FPU (BigMig, PiStorm, A4000)

selftest   Compares 21 groups of results (numbers, text, sorting, hash maps, atomics ...) with those
           a PC computed, and tests files, folders, time, threads and locks. Prints one line for each
           test; returns 0 only if all 33 are right, else 10. Silent, no window. Writes only to T:
           or the current folder and removes what it wrote. Allow 180 s on a 2.6 MIPS machine.
hello      Smallest program (no std): prints its arguments and a sorted list.
hello-std  An ordinary Rust program: arguments, current folder, a hash map.
bounce     A ball in a window. Options: screen, 640x480 (a size), frames=100, blind, direct.
           bounce frames=5 ends with "checksum 193a735a" if all is right.
cube       Textured cubes, drawn by the processor. Same options; cube frames=5: checksum 36d915f6.
           cube blind frames=20 measures the drawing alone.
events     Prints what comes from keyboard and mouse until its window is closed.

  screen   opens a screen of its own: true colour on a graphics card, else 256 colours
  direct   with screen: writes into the graphics card's memory itself

In the emulator vamos (amitools 0.10.2) selftest-040fpu shows four wrong groups and bounce-040fpu
another checksum: its square root instructions FSSQRT and FDSQRT give wrong results. The same
programs with a computed square root are right there.
