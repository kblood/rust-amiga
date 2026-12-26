//! A small game that has the Amiga for itself: a picture of two screens' width that scrolls, balls that fly over it, a panel with
//! words, the pointer, a sound and a tune. A click above throws the nearest ball there, the space bar holds everything, M turns the
//! tune off and on.
//!
//! What each crate is for: `amiga_bare` memory, disk, mouse, keys and time; `amiga_bare_screen` the copper lists, the pictures and the
//! blitter; `amiga_bare_sound` the four channels.
#![no_std]

use amiga_bare::{
    Machine, chips,
    input::{self, Press},
    memory::Pool,
    os,
    parts::{ALL, Parts, Trouble},
    time,
    told::{self, Told},
};
use amiga_bare_format::{
    letters::{ABOVE, Face, Letters, ROWS},
    picture,
    sound::{Music, Sound},
};
use amiga_bare_screen::{
    MACHINE, MORE,
    blit::{self, Bitmap, Stamp},
    copper::{self, Colours, Part},
    pointer, text,
};
use example_parts::{BALL, DARK, FLOOR, GAP, GOLD, HIGH, Kind, LAMPS, PALE, PANEL, POINTER, WIDE};

/// How the screen is divided.
struct Layout;
impl copper::Layout for Layout {
    const HIGH: usize = HIGH;
    const GAP: usize = GAP;
    const POINTER: u8 = POINTER;
    const VOICES: [u8; 2] = LAMPS;
}

const SCREEN: usize = amiga_bare_format::WIDE;
const BALLS: usize = 3;

/// For the test in an emulator, see test.orders: 8 whether the game runs, 9 clicks above, 10 whether it is held, 11 first dot that is
/// seen, 12 pictures drawn, 13 bytes of the stack that were never used, 14 the ticks that the slowest picture took.
static TOLD: Told<16> = Told::new();

#[unsafe(no_mangle)]
unsafe extern "C" fn amiga_main(request: *mut os::Request) -> ! {
    told::paint();
    // SAFETY: the very start, and what the boot block gave.
    let mut machine = unsafe { amiga_bare::start(request) };
    let mut game = Game::new(&mut machine).expect("something is missing on the disk");
    TOLD.begin();
    game.run()
}

/// Loads a part. `seen`: into the memory that the custom chips see.
fn load(machine: &mut Machine, parts: &mut Parts<Kind>, kind: Kind, sub: u8, seen: bool) -> Result<&'static [u8], Trouble> {
    let nr = parts.find(kind, 0, sub).ok_or(Trouble::Unknown)?;
    let pool = if seen { &mut machine.chip } else { &mut machine.other };
    let to = pool.take(parts.list().part(nr).size as usize).ok_or(Trouble::NoMemory)?;
    // SAFETY: it is as long as the part, and nobody reads it before the part is there.
    unsafe { parts.begin(&mut machine.disk, nr, to.as_mut_ptr(), false)? };
    while !parts.step(&mut machine.disk, ALL, true)? {}
    Ok(to)
}

/// Places are sixteenths of a dot.
#[derive(Clone, Copy)]
struct Ball {
    x: i32,
    y: i32,
    dx: i32,
    dy: i32,
}

impl Ball {
    fn dots(&self) -> (i16, i16) {
        ((self.x >> 4) as i16, (self.y >> 4) as i16)
    }
    fn tick(&mut self) {
        self.dy += 2;
        self.x += self.dx;
        self.y += self.dy;
        let (right, floor) = (((WIDE - BALL) as i32) << 4, ((FLOOR - BALL) as i32) << 4);
        if self.x < 0 || self.x > right {
            self.dx = -self.dx;
            self.x = self.x.clamp(0, right);
        }
        if self.y > floor {
            self.y = floor;
            self.dy = -self.dy;
        }
    }
}

struct Game {
    lists: [copper::List<Layout>; 2],
    /// Which of the two lists and pages is not shown.
    back: usize,
    clean: Bitmap,
    pages: [Bitmap; 2],
    /// Where the balls were drawn on each page.
    drawn: [[(i16, i16); BALLS]; 2],
    panel: Bitmap,
    /// Chip memory for a row of text.
    row: *mut u8,
    letters: Letters<'static>,
    palettes: [&'static [u8]; 2],
    ball: Stamp,
    sound: Sound<'static>,
    balls: [Ball; BALLS],
}

/// Bytes of a row of text: the screen, and what a letter may need behind it.
const ROW: usize = SCREEN / 8 + 4;

impl Game {
    fn new(machine: &mut Machine) -> Result<Game, Trouble> {
        let mut parts = Parts::new(machine, MACHINE)?;
        let letters = Letters(load(machine, &mut parts, Kind::Letters, 0, false)?);
        let palettes = [load(machine, &mut parts, Kind::Palette, 0, false)?, load(machine, &mut parts, Kind::Palette, 1, false)?];
        let arrow = load(machine, &mut parts, Kind::Pointer, 0, false)?;
        let sound = Sound(load(machine, &mut parts, Kind::Sound, 0, true)?);
        let music = Music(load(machine, &mut parts, Kind::Music, 0, true)?);

        let bitmap = |chip: &mut Pool, w, h, planes| Bitmap::new(chip, w, h, planes).ok_or(Trouble::NoMemory);
        let clean = bitmap(&mut machine.chip, WIDE, HIGH, MACHINE.planes())?;
        // The picture is put together out of its parts, whose memory is free again then.
        let (chip, other) = (machine.chip.mark(), machine.other.mark());
        let shared = load(machine, &mut parts, Kind::Ground, 0, !cfg!(feature = "aga"))?;
        let finer = if MORE > 0 { load(machine, &mut parts, Kind::Ground, 1, false)? } else { &[] };
        // SAFETY: nobody shows it yet, and nobody has the two parts afterwards.
        unsafe {
            if MORE > 0 {
                picture::join(shared, finer, WIDE, HIGH, clean.bytes());
            } else {
                clean.bytes().copy_from_slice(shared);
            }
            machine.chip.back(chip);
            machine.other.back(other);
        }

        let dots = chips::address(load(machine, &mut parts, Kind::Ball, 0, true)?.as_ptr());
        let mut finer = [0; MORE];
        for f in &mut finer {
            *f = chips::address(load(machine, &mut parts, Kind::Ball, 1, true)?.as_ptr());
        }
        let chip = &mut machine.chip;
        let mask = chips::address(chip.take(BALL * BALL / 8).ok_or(Trouble::NoMemory)?.as_ptr());
        let ball = Stamp { dots, finer, mask, words: BALL / 16, rows: BALL };
        let pages = [Bitmap::page(chip, WIDE, HIGH).ok_or(Trouble::NoMemory)?, Bitmap::page(chip, WIDE, HIGH).ok_or(Trouble::NoMemory)?];
        let panel = bitmap(chip, SCREEN, PANEL, amiga_bare_format::SHARED)?;
        let row = chip.take(ROW * ROWS).ok_or(Trouble::NoMemory)?.as_mut_ptr();
        let sprites = pointer::start(chip, arrow).ok_or(Trouble::NoMemory)?;
        let mut list = || copper::List::new(chip, &panel, sprites).ok_or(Trouble::NoMemory);
        let lists = [list()?, list()?];

        // SAFETY: from here on only this program draws.
        unsafe { amiga_bare_screen::take() }
        blit::own();
        blit::mask(&ball);
        for page in &pages {
            blit::copy(&clean, page, 0, 0, WIDE / 16, HIGH);
        }
        blit::give();
        amiga_bare_sound::start();
        amiga_bare_sound::music(Some(music));
        let at = |x: usize, y: usize, dx| Ball { x: (x as i32) << 4, y: (y as i32) << 4, dx, dy: 0 };
        Ok(Game {
            lists,
            back: 1,
            clean,
            pages,
            drawn: [[(0, 0); BALLS]; 2],
            panel,
            row,
            letters,
            palettes,
            ball,
            sound,
            balls: [at(40, 60, 18), at(230, 20, -22), at(420, 40, 27)],
        })
    }

    /// A row of text on the panel; `y` is the top of its capitals.
    fn write(&self, x: usize, y: usize, words: &[u8], colour: u8) {
        blit::own();
        let wide = self.letters.width(Face::Big, words).clamp(1, SCREEN - x);
        self.panel.fill(x, y - ABOVE, wide, ROWS, DARK);
        blit::wait();
        // SAFETY: the memory is as large as that, and the blitter does not read it any more.
        unsafe {
            self.row.write_bytes(0, ROW * ROWS);
            text::draw(self.row, ROW, &self.letters, Face::Big, x % 16, SCREEN - x / 16 * 16, words);
        }
        let words = SCREEN / 16 - x / 16;
        blit::strip(&self.panel, chips::address(self.row), ROW, words, ROWS, (x / 16 * 16) as i16, (y - ABOVE) as i16, colour);
        blit::give();
    }

    /// Clicks, in three digits.
    fn count(&self, clicks: u16) {
        let digit = |by: u16| b'0' + (clicks / by % 10) as u8;
        self.write(16, 62, &[b'C', b'L', b'I', b'C', b'K', b'S', b':', b' ', digit(100), digit(10), digit(1)], GOLD);
    }

    /// The balls on the page that is not shown, and that page on the screen.
    fn picture(&mut self, camera: usize, colours: Colours) {
        // The last one may still wait for its vertical blank.
        amiga_bare_screen::shown();
        let page = &self.pages[self.back];
        blit::own();
        for (x, y) in self.drawn[self.back] {
            let (first, y) = (x as usize / 16, y as usize);
            blit::copy(&self.clean, page, first, y, (BALL / 16 + 1).min(WIDE / 16 - first), BALL.min(HIGH - y));
        }
        for (ball, drawn) in self.balls.iter().zip(&mut self.drawn[self.back]) {
            *drawn = ball.dots();
            // Above the picture nothing is shown, and nothing has to be put back.
            blit::draw(page, &self.ball, drawn.0, drawn.1);
            drawn.1 = drawn.1.max(0);
        }
        blit::give();
        let list = &mut self.lists[self.back];
        list.upper(page, camera);
        list.colours(Part::Upper, colours);
        amiga_bare_screen::next(list.address());
        self.back ^= 1;
    }

    fn run(&mut self) -> ! {
        blit::own();
        self.panel.fill(0, 0, SCREEN, PANEL, DARK);
        self.panel.fill(0, 0, SCREEN, 2, GOLD);
        blit::give();
        self.write(16, 14, if MORE > 0 { b"RUST ON AN A1200, 256 COLOURS" } else { b"RUST ON AN A500, 32 COLOURS" }, GOLD);
        self.write(16, 30, b"CLICK ABOVE: THROW A BALL", PALE);
        self.write(16, 42, b"SPACE: STOP AND GO ON    M: MUSIC", PALE);
        self.count(0);
        for list in &mut self.lists {
            list.colours(Part::Lower, Colours::new(self.palettes[1], 0, [0; 2]).with_pointer());
        }
        // The first picture is black and becomes light.
        let (mut held, mut music, mut clicks, mut camera, mut step, mut age) = (false, true, 0, 0usize, 1isize, 0u32);
        self.lists[0].upper(&self.pages[0], 0);
        self.lists[0].colours(Part::Upper, Colours::new(self.palettes[0], 64, [0; 2]));
        amiga_bare_screen::begin(self.lists[0].address());
        let mut last = time::ticks();
        loop {
            while let Some(press) = input::press() {
                match press {
                    Press::Left(x, y) if (y as usize) < HIGH => {
                        let to =
                            ((camera + x as usize).saturating_sub(BALL / 2).min(WIDE - BALL) as i32, (y as i32 - BALL as i32 / 2).max(0));
                        if let Some(ball) = self.balls.iter_mut().min_by_key(|b| ((b.x >> 4) - to.0).abs()) {
                            (ball.x, ball.y, ball.dy) = (to.0 << 4, to.1.min((FLOOR - BALL) as i32) << 4, -24);
                        }
                        amiga_bare_sound::play(self.sound);
                        clicks += 1;
                        self.count(clicks);
                        TOLD.set(9, clicks);
                    }
                    Press::Key(0x40) => {
                        held = !held;
                        TOLD.set(10, held as u16);
                    }
                    Press::Key(0x37) => {
                        music = !music;
                        amiga_bare_sound::allow(true, music);
                    }
                    _ => {}
                }
            }
            // As much as has happened since the last picture, however long that took.
            let now = time::ticks();
            let passed = now - last;
            last = now;
            if !held {
                for _ in 0..passed.min(10) {
                    self.balls.iter_mut().for_each(Ball::tick);
                    if camera as isize + step < 0 || camera + SCREEN > WIDE - 1 && step > 0 {
                        step = -step;
                    }
                    camera = camera.wrapping_add_signed(step);
                }
                age += passed;
            }
            let lamp = |shift: u32| if (age >> shift) % 5 == 0 { 0x40_3848 } else { 0xff_d060 };
            let fade = 64u32.saturating_sub(age) as u8;
            let lamps = if fade > 0 { [0; 2] } else { [lamp(5), lamp(6)] };
            self.picture(camera, Colours::new(self.palettes[0], fade, lamps).with_pointer());
            TOLD.set(11, camera as u16);
            TOLD.add(12, 1);
            TOLD.set(13, told::unused() as u16);
            if TOLD.get(8) == 1 {
                TOLD.set(14, TOLD.get(14).max(passed as u16));
            }
            TOLD.set(8, 1);
        }
    }
}

/// Red and blue by turns, the binary digits of the line in the source: nothing else is sure to work.
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    let line = info.location().map_or(0, |l| l.line());
    loop {
        for bit in (0..12).rev() {
            for _ in 0..60000 {
                chips::set(chips::COLOR00, if line >> bit & 1 != 0 { 0xf00 } else { 0x00f });
            }
        }
    }
}
