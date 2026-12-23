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
city.oca belongs to the programs beside it: older ones cannot read it, nor these an older file.

selftest   Compares 22 groups of results (numbers, text, sorting, hash maps, atomics ...) with those
           a PC computed, and tests files, folders, time, threads and locks. Prints one line for each
           test; returns 0 only if all 35 are right, else 10. Silent, no window. Writes only to
           the current folder and removes what it wrote. Allow 180 s on a 2.6 MIPS machine.
hello      Smallest program (no std): prints its arguments and a sorted list.
hello-std  An ordinary Rust program: arguments, current folder, a hash map.
bounce     A ball in a window. Options: screen, 640x480 (a size), frames=100, blind, direct.
           bounce frames=5 ends with "checksum 193a735a" if all is right.
cube       Textured cubes, drawn by the processor. Same options; cube frames=5: checksum 36d915f6.
           cube blind frames=20 measures the drawing alone.
city       A flight through a city (city.oca must lie beside it; whole numbers only: city-bigmig
           and city-040fpu compute the same). city: in a window; city screen: on a screen of its own; Escape ends it.
           Options: low (fewer details), pictures=100, 160x120 (a size).
           city test: 12 pictures of 320x240, shows none, one line with a checksum for each;
           ends with "16 bits d71ee8d3" and "checksum 8091d373". city test low: d6caf515, cea9fd87.
town       Both together with Bevy's entities: cars and people move through the drawn city, the camera
           flies along a street and round a junction. Needs city.oca and lanes.json beside it. Options
           as for city, and cars=N (32). town test ends with "checksum aa7620a9" and
           "32 cars, checksum 5e759919"; town test low: 40948c93, the same cars. Its column "step ms" is ten steps of the game (one second),
           "ms" the drawing.
traffic    The traffic rules of the same game, 24 cars in a small town, no window. Ends with
           "step 100: driven 1943.52 m, checksum 781be979"; step 1 ed6c27e4, step 10 74307a2b.
           Without an FPU it computes about 10 s before the first line. Options: cars=N steps=N.
skiff      A real Bevy game, the example of bevy-retro: a hover sled, crystals and hunters. Enter starts,
           arrow keys, WASD or the mouse steer, Space boosts, Escape ends it; a joystick works too. Needs 32 MB.
           skiff --frames 40 --check: no screen, ends with "last_picture=ca6cd820".
           skiff --bench 200: plays by itself for 200 pictures and says how fast they were.
my-game    The first game from bevy-retro's docs/START.md: a cube that turns, a line of text. Escape ends it.
           Needs 32 MB. my-game --frames 30 --check: no screen, ends with "last_picture=85933da1".
bevy-ecs   The entity system of the game engine Bevy, no window. Checksum f51cdf9491b612f5.
bevy-balls Balls that bounce, made with Bevy (app, time, states, events, transforms), in a window.
           bevy-balls frames=50 shows nothing and ends with
           "18 bounces, checksum fa6cc041".
speed      How fast the machine clears, copies and divides, each done in several ways; one line for each.
           speed check: does every way once and ends with "all right" (0), or 10 if one is wrong.
events     Prints what comes from keyboard and mouse until its window is closed.

  screen   opens a screen of its own: true colour on a graphics card, else 256 colours
  direct   with screen: writes into the graphics card's memory itself

In the emulator vamos (amitools 0.10.2) selftest-040fpu shows four wrong groups, bounce-040fpu
another checksum and traffic-040fpu no cars: its square root instructions FSSQRT and FDSQRT give wrong results. The same
programs with a computed square root are right there. skiff-bigmig draws nothing but its sky and text
in vamos for the same reason (last_picture=9bd04999).
