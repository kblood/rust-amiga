//! From what a voice shall do in each tick to a short row of notes, and a piece of music as bytes, see [`amiga_bare_format::sound`].

use amiga_bare_format::sound::{GO_ON, Note};

/// What a voice does in one tick.
#[derive(Clone, Copy, PartialEq)]
pub struct Tick {
    pub wave: u8,
    pub period: u16,
    pub volume: f64,
    /// The wave begins anew here and rises for so many ticks to the volume of the last of them.
    pub begin: Option<u8>,
}

/// Always the note that stays right for the longest time.
pub fn row(ticks: &[Tick]) -> Vec<Note> {
    let mut notes: Vec<Note> = vec![];
    let (mut at, mut last) = (0, 0);
    while at < ticks.len() {
        let t = ticks[at];
        let wait = (at - last) as u16;
        last = at;
        let same = |i: usize| ticks.get(i).is_some_and(|n| n.wave == t.wave && n.period == t.period && n.begin.is_none());
        // Where the volume begins to be held or to fall: behind the rise.
        let rise = t.begin.unwrap_or(0) as usize;
        let top = at + rise;
        let volume = ticks[top].volume.round();
        let good = |i: usize, fall: usize| {
            let level = volume - if fall == 0 { 0.0 } else { ((i - top) / fall) as f64 };
            level >= 0.0 && (level - ticks[i].volume).abs() <= 0.8
        };
        let (end, fall) = (0..=255)
            .map(|fall| ((top + 1..).find(|i| !same(*i) || !good(*i, fall)).unwrap_or(ticks.len()), fall))
            .max_by_key(|(end, fall)| (*end, std::cmp::Reverse(*fall)))
            .unwrap_or((at + 1, 0));
        let attack = t.begin.unwrap_or(GO_ON);
        notes.push(Note { wait, period: t.period, wave: t.wave, volume: volume as u8, attack, fall: fall as u8 });
        at = end;
    }
    notes
}

/// A piece: ticks of a whole round, its waves, and the notes of each voice, four at most.
pub fn part(round: usize, waves: &[Vec<i8>], voices: &[Vec<Note>]) -> Vec<u8> {
    let mut out = vec![0; 16 + waves.len() * 4];
    let put = |out: &mut Vec<u8>, at: usize, n: usize| {
        out[at..at + 2].copy_from_slice(&u16::try_from(n).expect("a piece must stay below 64 KB").to_be_bytes());
    };
    put(&mut out, 0, round);
    (out[2], out[3]) = (waves.len() as u8, voices.len() as u8);
    put(&mut out, 4, 16);
    for (i, notes) in voices.iter().enumerate() {
        let here = out.len();
        put(&mut out, 6 + i * 2, here);
        for n in notes {
            out.extend(n.wait.to_be_bytes());
            out.extend(n.period.to_be_bytes());
            out.extend([n.wave, n.volume, n.attack, n.fall]);
        }
        out.extend([0; 8]);
    }
    for (i, wave) in waves.iter().enumerate() {
        let here = out.len();
        put(&mut out, 16 + i * 4, here);
        put(&mut out, 18 + i * 4, wave.len() / 2);
        out.extend(wave.iter().map(|s| *s as u8));
    }
    out
}
