//! Everything on the disk is made here, so that the example needs no files:
//!
//!     example-pack <folder of the A500's program> <folder of the A1200's> <disk.adf or image.hdf>
//!
//! The folders are those that `build.Game.program` fills.

use amiga_bare_format::{
    Machine, POINTER_BYTES, SHARED,
    letters::ROWS,
    sound::{CLOCK, Note},
};
use amiga_bare_pack::{Made, Res, adf, elf, hdf, notes, of, planar, samples};
use example_parts::{BALL, DARK, FLOOR, GOLD, HIGH, Kind, LAMPS, PALE, POINTER, WIDE};
use std::{env, f64::consts::TAU, fs, path::Path};

type Rgb = [u8; 3];

/// Colours that go over into each other: the number of the first one, and what they are. The A500 has only these; the A1200 has
/// seven more between any two, see `number`.
struct Ramp(u8, &'static [Rgb]);
const SKY: Ramp = Ramp(
    1,
    &[
        [16, 20, 60],
        [34, 32, 92],
        [66, 44, 116],
        [112, 56, 124],
        [162, 72, 116],
        [208, 96, 98],
        [240, 134, 82],
        [252, 178, 88],
        [255, 214, 122],
    ],
);
const HILLS: Ramp = Ramp(10, &[[92, 62, 116], [74, 54, 108], [58, 48, 98], [44, 42, 86], [32, 36, 72], [22, 28, 56], [14, 20, 42]]);
const GRASS: Ramp = Ramp(20, &[[62, 104, 58], [50, 90, 54], [38, 76, 50], [30, 62, 44], [22, 48, 36], [16, 36, 28], [10, 24, 20]]);
const RED: Ramp = Ramp(27, &[[120, 16, 28], [216, 44, 40], [255, 196, 150]]);

impl Ramp {
    /// `t` from 0 to 1. The five low bits are the colour of the A500, the three above them say how far it is to the next one.
    fn number(&self, t: f64) -> u8 {
        let t = (t.clamp(0.0, 0.9999) * (self.1.len() - 1) as f64 * 8.0) as u8;
        (self.0 + t / 8) | (t % 8) << 5
    }
}

fn ground(x: usize, y: usize) -> u8 {
    let (fx, fy) = (x as f64, y as f64);
    let hill = |high: f64, waves: &[(f64, f64, f64)]| high - waves.iter().map(|(a, w, p)| a * (fx / w + p).sin()).sum::<f64>();
    let front = hill(132.0, &[(4.0, 70.0, 0.4), (2.0, 23.0, 1.0)]);
    if fy > front {
        return GRASS.number((fy - front) / 34.0);
    }
    // A row of houses with two kinds of windows.
    let (house, inside) = (x / 40, x % 40);
    let top = 112 + house * 7 % 5 * 3;
    if house % 4 != 3 && (4..34).contains(&inside) && y > top {
        let window = matches!(inside, 9..=13 | 22..=26) && (top + 6..top + 12).contains(&y);
        return if window { LAMPS[(house + inside / 20) % 2] } else { HILLS.0 + 6 };
    }
    if house % 4 != 3 && y + 10 > top && y <= top && inside.abs_diff(19) < 18 - (top - y) {
        return HILLS.0 + 5;
    }
    for (high, waves, t) in [(108.0, [(12.0, 60.0, 2.0), (4.0, 19.0, 0.0)], 0.55), (92.0, [(16.0, 90.0, 0.0), (7.0, 31.0, 1.0)], 0.1)] {
        let edge = hill(high, &waves);
        if fy > edge {
            return HILLS.number(t + (fy - edge) / 110.0);
        }
    }
    // The sun, and stars where it is dark.
    if (fx - 430.0).hypot(fy - 70.0) < 22.0 {
        return SKY.0 + 8;
    }
    if y < 50 && (x * 7919 + y * 104_729) % 1009 == 0 {
        return SKY.0 + 7;
    }
    SKY.number(fy / 100.0)
}

/// 0: nothing is there.
fn ball(x: usize, y: usize) -> u8 {
    let r = BALL as f64 / 2.0;
    let (dx, dy) = ((x as f64 + 0.5 - r) / r, (y as f64 + 0.5 - r) / r);
    if dx.hypot(dy) >= 1.0 { 0 } else { RED.number(1.05 - (dx + 0.35).hypot(dy + 0.4) * 0.8) }
}

fn palette(machine: Machine, colours: impl Fn(usize) -> Rgb, count: usize) -> Vec<u8> {
    (0..count)
        .flat_map(|i| {
            let [r, g, b] = colours(i);
            match machine {
                Machine::Aga => vec![0, r, g, b],
                Machine::A500 => {
                    let short = |c: u8| (c as u32 * 15 + 127) / 255;
                    vec![short(r) as u8, (short(g) << 4 | short(b)) as u8]
                }
            }
        })
        .collect()
}
const ARROW: [Rgb; 3] = [[16, 14, 24], [255, 236, 180], [255, 255, 255]];

fn of_picture(nr: usize) -> Rgb {
    let (colour, finer) = ((nr % 32) as u8, nr / 32);
    if (POINTER..POINTER + 3).contains(&colour) {
        return ARROW[(colour - POINTER) as usize];
    }
    for Ramp(first, stops) in [SKY, HILLS, GRASS, RED] {
        if let Some(from) = colour.checked_sub(first).and_then(|i| stops.get(i as usize)) {
            let to = stops.get((colour - first) as usize + 1).unwrap_or(from);
            return std::array::from_fn(|i| ((from[i] as usize * (8 - finer) + to[i] as usize * finer) / 8) as u8);
        }
    }
    [0; 3]
}
fn of_panel(nr: usize) -> Rgb {
    match nr as u8 {
        DARK => [26, 28, 52],
        PALE => [224, 222, 236],
        GOLD => [252, 178, 88],
        n if (POINTER..POINTER + 3).contains(&n) => ARROW[(n - POINTER) as usize],
        _ => [0; 3],
    }
}

/// An arrow: X its edge, o its fill. The dot that points is its corner.
fn pointer() -> Vec<u8> {
    let rows = [
        "X",
        "XX",
        "XoX",
        "XooX",
        "XoooX",
        "XooooX",
        "XoooooX",
        "XooooooX",
        "XoooooXXX",
        "XooXooX",
        "XoX XooX",
        "XX  XooX",
        "X    XoX",
        "     XX",
    ];
    let mut out = vec![0; 4];
    for row in rows {
        let bits = |what: char| row.chars().enumerate().filter(|(_, c)| *c == what).fold(0u16, |b, (i, _)| b | 0x8000 >> i);
        out.extend(bits('X').to_be_bytes());
        out.extend(bits('o').to_be_bytes());
    }
    out.resize(POINTER_BYTES, 0);
    out
}

/// Letters from the space to Z, five dots wide and seven high, drawn for this example.
fn letters() -> Vec<u8> {
    const DRAWN: &[(char, [u8; 7])] = &[
        ('!', [4, 4, 4, 4, 4, 0, 4]),
        (',', [0, 0, 0, 0, 12, 4, 8]),
        ('-', [0, 0, 0, 14, 0, 0, 0]),
        ('.', [0, 0, 0, 0, 0, 12, 12]),
        ('0', [14, 17, 19, 21, 25, 17, 14]),
        ('1', [4, 12, 4, 4, 4, 4, 14]),
        ('2', [14, 17, 1, 6, 8, 16, 31]),
        ('3', [30, 1, 1, 14, 1, 1, 30]),
        ('4', [2, 6, 10, 18, 31, 2, 2]),
        ('5', [31, 16, 30, 1, 1, 17, 14]),
        ('6', [6, 8, 16, 30, 17, 17, 14]),
        ('7', [31, 1, 2, 4, 8, 8, 8]),
        ('8', [14, 17, 17, 14, 17, 17, 14]),
        ('9', [14, 17, 17, 15, 1, 2, 12]),
        (':', [0, 12, 12, 0, 12, 12, 0]),
        ('A', [14, 17, 17, 31, 17, 17, 17]),
        ('B', [30, 17, 17, 30, 17, 17, 30]),
        ('C', [14, 17, 16, 16, 16, 17, 14]),
        ('D', [30, 17, 17, 17, 17, 17, 30]),
        ('E', [31, 16, 16, 30, 16, 16, 31]),
        ('F', [31, 16, 16, 30, 16, 16, 16]),
        ('G', [14, 17, 16, 23, 17, 17, 15]),
        ('H', [17, 17, 17, 31, 17, 17, 17]),
        ('I', [14, 4, 4, 4, 4, 4, 14]),
        ('J', [7, 2, 2, 2, 2, 18, 12]),
        ('K', [17, 18, 20, 24, 20, 18, 17]),
        ('L', [16, 16, 16, 16, 16, 16, 31]),
        ('M', [17, 27, 21, 21, 17, 17, 17]),
        ('N', [17, 25, 25, 21, 19, 19, 17]),
        ('O', [14, 17, 17, 17, 17, 17, 14]),
        ('P', [30, 17, 17, 30, 16, 16, 16]),
        ('Q', [14, 17, 17, 17, 21, 18, 13]),
        ('R', [30, 17, 17, 30, 20, 18, 17]),
        ('S', [15, 16, 16, 14, 1, 1, 30]),
        ('T', [31, 4, 4, 4, 4, 4, 4]),
        ('U', [17, 17, 17, 17, 17, 17, 14]),
        ('V', [17, 17, 17, 17, 17, 10, 4]),
        ('W', [17, 17, 17, 21, 21, 27, 17]),
        ('X', [17, 17, 10, 4, 10, 17, 17]),
        ('Y', [17, 17, 10, 4, 4, 4, 4]),
        ('Z', [31, 1, 2, 4, 8, 16, 31]),
    ];
    let mut face = vec![5; (b' '..=b'Z').len()];
    face[0] = 3;
    for c in b' '..=b'Z' {
        let mut rows = [0; ROWS];
        if let Some((_, drawn)) = DRAWN.iter().find(|(d, _)| *d == c as char) {
            for (to, row) in rows[2..].iter_mut().zip(drawn) {
                *to = row << 3;
            }
        }
        face.extend(rows);
    }
    // The same letters in both sizes.
    [vec![b' ', (b' '..=b'Z').len() as u8, 0, 0], face.clone(), face].concat()
}

/// A tone that falls and dies away.
fn sound() -> Vec<u8> {
    let rate = 8000.0;
    let mut turn = 0.0;
    let heard = (0..2400).map(|i| {
        let t = i as f64 / 2400.0;
        turn += (520.0 - 340.0 * t) / rate;
        ((turn * TAU).sin() * 110.0 * (1.0 - t).powi(2)) as i8 as u8
    });
    samples::part(samples::period(rate), 56, 0, [0, 0].into_iter().chain(heard).collect())
}

/// Eight bars for two voices.
fn music() -> Vec<u8> {
    let wave = |parts: [f64; 3]| -> Vec<i8> {
        (0..32)
            .map(|i| (parts.iter().enumerate().map(|(n, a)| a * (TAU * (n + 1) as f64 * i as f64 / 32.0).sin()).sum::<f64>() * 100.0) as i8)
            .collect()
    };
    // Half tones from A at 110 Hz.
    let period = |tone: i32| (CLOCK as f64 / 32.0 / (110.0 * 2f64.powf(tone as f64 / 12.0))).round() as u16;
    let voice = |tones: &[i32], long: u16, wave: u8, volume: u8, fall: u8| -> Vec<Note> {
        let note =
            |(i, tone): (usize, &i32)| Note { wait: if i == 0 { 0 } else { long }, period: period(*tone), wave, volume, attack: 1, fall };
        tones.iter().enumerate().map(note).collect()
    };
    let bass = [0, 7, -4, 3, 3, 10, -2, 5, 0, 7, -4, 3, -2, 5, 0, 0];
    let tune = [
        24, 27, 31, 27, 24, 27, 32, 31, 27, 31, 34, 31, 26, 29, 34, 29, //
        24, 27, 31, 36, 32, 31, 27, 24, 26, 29, 31, 29, 24, 19, 24, 24,
    ];
    notes::part(24 * 16, &[wave([0.7, 0.2, 0.1]), wave([0.5, 0.0, 0.3])], &[voice(&bass, 24, 0, 40, 2), voice(&tune, 12, 1, 26, 1)])
}

fn parts() -> Vec<Made<Kind>> {
    let make = |kind: Kind, sub, only, bytes| Made { kind, id: 0, sub, name: format!("{kind:?}"), bytes, only };
    // On the disk the rows are those of the A500.
    let both = |kind, w: usize, h, number: fn(usize, usize) -> u8| {
        [
            make(kind, 0, None, planar(w, h, SHARED, Machine::A500.row(w), |x, y| number(x, y) & 31)),
            make(kind, 1, Some(Machine::Aga), planar(w, h, Machine::Aga.finer(), Machine::A500.row(w), |x, y| number(x, y) >> 5)),
        ]
    };
    let mut parts = vec![];
    parts.extend(both(Kind::Ground, WIDE, HIGH, ground));
    parts.extend(both(Kind::Ball, BALL, BALL, ball));
    for m in [Machine::A500, Machine::Aga] {
        parts.push(make(Kind::Palette, 0, Some(m), palette(m, of_picture, m.colours())));
        parts.push(make(Kind::Palette, 1, Some(m), palette(m, of_panel, 32)));
    }
    for (kind, bytes) in [(Kind::Pointer, pointer()), (Kind::Letters, letters()), (Kind::Sound, sound()), (Kind::Music, music())] {
        parts.push(make(kind, 0, None, bytes));
    }
    parts
}

fn main() -> Res<()> {
    const { assert!(FLOOR < HIGH) }
    let [a500, aga, out] = env::args().skip(1).collect::<Vec<_>>().try_into().map_err(|_| "example-pack <a500> <aga> <disk.adf or image.hdf>")?;
    let parts = parts();
    let side = |machine, folder: &str| -> Res<adf::Side<Kind>> {
        let program = elf::program(&fs::read(Path::new(folder).join("game.elf"))?)?;
        Ok(adf::Side { machine, program, parts: of(&parts, machine) })
    };
    let first = |file| -> Res<Vec<u8>> { Ok(elf::section(&fs::read(Path::new(&a500).join(file))?, ".text")?.1) };
    let sides = vec![side(Machine::A500, &a500)?, side(Machine::Aga, &aga)?];
    let made = if out.ends_with(".hdf") {
        // Every part lies on the only disk.
        let lies: Vec<_> = sides.iter().map(|s| vec![vec![0]; s.parts.len()]).collect();
        hdf::game("example", &first("launch.o")?, sides, &lies, 1)?
    } else {
        adf::disk(&first("boot.o")?, &sides)?
    };
    fs::write(out, made)?;
    Ok(())
}
