Rust programs for classic AmigaOS (3.1 or later; the demos need 3.1)

Copy a program to the Amiga, open a Shell, type its name. Each ends by itself or with Ctrl-C and
gives itself 1 MB of stack. selftest needs 6 MB of free memory, the bevy, traffic, city and town
programs 8 MB, the others 2 to 3 MB.

Name ending in  runs on
  -020          68020 or better, needs no FPU (Minimig core, A1200). Holds no FPU instruction.
  -040fpu       68040 or 68060 with FPU (PiStorm, A4000). Not for BigMig: see the next line.
  -bigmig       the same for MiSTer's BigMig core, whose FPU rounds 32-bit numbers only when it
                writes them to memory. These programs write and read back each 32-bit result.
                The -040fpu ones go wrong there (traffic places no cars), except city and
                hello, which have no such numbers.

selftest   Compares 22 groups of results (numbers, text, sorting, hash maps, atomics ...) with those
           a PC computed, and tests files, folders, time, threads and locks. Prints one line for each
           test; returns 0 only if all 34 are right, else 10. Silent, no window. Writes only to
           the current folder and removes what it wrote. Allow 180 s on a 2.6 MIPS machine.
hello      Smallest program (no std): prints its arguments and a sorted list.
hello-std  An ordinary Rust program: arguments, current folder, a hash map.
bounce     A ball in a window. Options: screen, 640x480 (a size), frames=100, blind, direct.
           bounce frames=5 ends with "checksum 193a735a" if all is right.
cube       Textured cubes, drawn by the processor. Same options; cube frames=5: checksum 36d915f6.
           cube blind frames=20 measures the drawing alone.
city       A flight through a city (city.oca must lie beside it; whole numbers only, so there is no
           -bigmig version). city: in a window; city screen: on a screen of its own; Escape ends it.
           Options: low (fewer details), pictures=100, 160x120 (a size).
           city test: 12 pictures of 320x240, shows none, one line with a checksum for each;
           ends with "16 bits 685faeec" and "checksum 5a5435d2". city test low: 36e87922.
town       Both together with Bevy's entities: cars and people move through the drawn city, the camera
           flies along a street and round a junction. Needs city.oca and lanes.json beside it. Options
           as for city, and cars=N (32). town test ends with "checksum a32e8d0b" and
           "32 cars, checksum 5e759919"; its column "step ms" is ten steps of the game (one second),
           "ms" the drawing.
traffic    The traffic rules of the same game, 24 cars in a small town, no window. Ends with
           "step 100: driven 1943.52 m, checksum 781be979"; step 1 ed6c27e4, step 10 74307a2b.
           Without an FPU it computes about 10 s before the first line. Options: cars=N steps=N.
bevy-ecs   The entity system of the game engine Bevy, no window. Checksum f51cdf9491b612f5.
bevy-balls Balls that bounce, made with Bevy (app, time, states, events, transforms), in a window.
           bevy-balls frames=50 shows nothing and ends with
           "18 bounces, checksum fa6cc041".
events     Prints what comes from keyboard and mouse until its window is closed.

  screen   opens a screen of its own: true colour on a graphics card, else 256 colours
  direct   with screen: writes into the graphics card's memory itself

In the emulator vamos (amitools 0.10.2) selftest-040fpu shows four wrong groups and bounce-040fpu
another checksum: its square root instructions FSSQRT and FDSQRT give wrong results. The same
programs with a computed square root are right there.
