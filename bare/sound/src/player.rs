//! What plays, without the machine: fifty times a second it says what the four channels do. The PC runs it too, to compare.
//!
//! A channel that shall begin anew must be off first, and long enough for the chip to notice. So one tick switches it off and the
//! next one on: nobody waits for the beam.

use amiga_bare_format::sound::{GO_ON, Music, Note, Sound};

/// Ticks in which a piece comes or goes; 64 so that nothing must be divided.
const SLOPE: u16 = 64;
/// Channel of the first and of the second sound at once.
const EFFECTS: [usize; 2] = [3, 2];

/// The sound chip. Bits in place of channels for `on` and `off`.
pub trait Chip {
    fn off(&mut self, channels: u16);
    fn on(&mut self, channels: u16);
    /// Heard from the next beginning on: at once if the channel is off, else when the present samples have ended.
    fn samples(&mut self, channel: usize, samples: &'static [u8]);
    fn period(&mut self, channel: usize, period: u16);
    fn volume(&mut self, channel: usize, volume: u16);
}

/// One voice of the piece. It goes on while a sound has its channel.
#[derive(Clone, Copy)]
struct Voice {
    nr: usize,
    /// The next note and the ticks until then.
    next: Note,
    wait: u16,
    wave: &'static [u8],
    period: u16,
    /// 256 is one step of the chip's volume.
    level: u16,
    full: u16,
    rise: u16,
    ticks: u8,
    fall: u8,
    left: u8,
    /// Begins as soon as the channel was off.
    begin: bool,
    /// Something else than the volume has changed.
    changed: bool,
    /// The volume that the chip has.
    said: u16,
}

const REST: Note = Note { wait: 0, period: 0, wave: 0, volume: 0, attack: 0, fall: 0 };
const SILENT: Voice = Voice {
    nr: 0,
    next: REST,
    wait: 0,
    wave: &[],
    period: 0,
    level: 0,
    full: 0,
    rise: 0,
    ticks: 0,
    fall: 0,
    left: 0,
    begin: false,
    changed: false,
    said: 0,
};

impl Voice {
    fn rewind(&mut self, music: &Music<'static>, voice: usize) {
        self.nr = 0;
        self.next = music.note(voice, 0);
        self.wait = self.next.wait;
    }

    /// Most ticks have no note: they must be quick.
    #[inline(always)]
    fn tick(&mut self, music: &Music<'static>, voice: usize) {
        if self.ticks > 0 {
            self.ticks -= 1;
            self.level = if self.ticks == 0 { self.full } else { self.level + self.rise };
        } else if self.fall > 0 {
            self.left -= 1;
            if self.left == 0 {
                self.left = self.fall;
                self.level = self.level.saturating_sub(256);
            }
        }
        if self.wait == 0 {
            self.notes(music, voice);
        }
        self.wait = self.wait.wrapping_sub(1);
    }

    /// All that begin now; and how long until the next one. Behind the last one that is more than any round.
    #[inline(never)]
    fn notes(&mut self, music: &Music<'static>, voice: usize) {
        while self.wait == 0 {
            if self.next.period == 0 {
                self.wait = u16::MAX;
                return;
            }
            let note = self.next;
            self.play(note, music);
            self.nr += 1;
            self.next = music.note(voice, self.nr);
            self.wait = self.next.wait;
        }
    }

    fn play(&mut self, note: Note, music: &Music<'static>) {
        // Nothing to go on with: that is the end of a round that was never played.
        self.begin |= note.attack != GO_ON || self.wave.is_empty();
        self.changed = true;
        self.wave = music.wave(note.wave);
        self.period = note.period;
        self.full = (note.volume as u16) << 8;
        self.ticks = if note.attack == GO_ON { 0 } else { note.attack };
        self.level = if self.ticks == 0 { self.full } else { 0 };
        self.rise = self.full / self.ticks.max(1) as u16;
        self.fall = note.fall;
        self.left = note.fall;
    }
}

#[derive(Clone, Copy)]
struct Effect {
    sound: Sound<'static>,
    /// Ticks since it was asked for, when it is played for the last time, and when it has ended. 0: there is none.
    at: u16,
    last: u16,
    end: u16,
}

pub struct Player {
    /// What is heard, and what shall be heard once that has gone.
    now: Option<Music<'static>>,
    wanted: Option<Music<'static>>,
    slope: u16,
    at: u16,
    voices: [Voice; 4],
    effects: [Effect; 2],
    /// The channels that are on, as bits.
    on: u16,
    sounds: bool,
    music: bool,
}

fn same(a: &Option<Music<'static>>, b: &Option<Music<'static>>) -> bool {
    a.map(|m| m.0.as_ptr()) == b.map(|m| m.0.as_ptr())
}

impl Player {
    pub const fn new() -> Player {
        Player {
            now: None,
            wanted: None,
            slope: 0,
            at: 0,
            voices: [SILENT; 4],
            effects: [Effect { sound: Sound(&[]), at: 0, last: 0, end: 0 }; 2],
            on: 0,
            sounds: true,
            music: true,
        }
    }

    /// Two at once; a third one takes the place of the one that is nearer to its end.
    pub fn play(&mut self, sound: Sound<'static>) {
        if !self.sounds {
            return;
        }
        // The chip fetches 3,546,895 / 50 periods in a tick; with a sixteenth of both the sum stays small.
        let once = sound.samples().len() as u32 * sound.period() as u32 / 16;
        let ticks = |times: u32| (once * times / (70_938 / 16)) as u16;
        let again = sound.again() as u32;
        let left = |e: &Effect| e.end - e.at;
        let nr =
            if self.effects[0].end == 0 || (self.effects[1].end != 0 && left(&self.effects[0]) <= left(&self.effects[1])) { 0 } else { 1 };
        // One tick for off, and one more until what was begun is really heard.
        let last = if again == 0 { 2 } else { ticks(again) + 3 };
        self.effects[nr] = Effect { sound, at: 0, last, end: ticks(again + 1) + 3 };
    }

    pub fn music(&mut self, piece: Option<Music<'static>>) {
        self.wanted = piece;
    }

    pub fn allow(&mut self, sounds: bool, music: bool) {
        self.sounds = sounds;
        self.music = music;
        if !sounds {
            for e in &mut self.effects {
                e.at = e.end;
            }
        }
    }

    /// Nothing that was given to it is needed any more.
    pub fn quiet(&self) -> bool {
        self.now.is_none() && self.wanted.is_none() && self.effects.iter().all(|e| e.end == 0)
    }

    pub fn stop(&mut self, chip: &mut impl Chip) {
        chip.off(15);
        (0..4).for_each(|c| chip.volume(c, 0));
        *self = Player { sounds: self.sounds, music: self.music, ..Player::new() };
    }

    pub fn tick(&mut self, chip: &mut impl Chip) {
        let (mut off, mut on) = (0, 0);
        self.piece(&mut off);
        let mut taken = 0;
        for (e, channel) in self.effects.iter_mut().zip(EFFECTS) {
            let bit = 1 << channel;
            if e.end == 0 {
                continue;
            }
            if e.at >= e.end || e.at == 0 {
                off |= bit;
                self.voices[channel].begin = true;
                if e.at != 0 {
                    // The voice of the piece gets it back in the next tick.
                    e.end = 0;
                }
            } else if e.at == 1 {
                chip.samples(channel, e.sound.samples());
                chip.period(channel, e.sound.period());
                chip.volume(channel, e.sound.volume() as u16);
                on |= bit;
            } else if e.at == e.last {
                // Heard after the last sample: the silent word at the beginning, again and again.
                chip.samples(channel, &e.sound.samples()[..2]);
            }
            e.at += 1;
            taken |= bit;
        }
        if self.now.is_some() {
            for (channel, v) in self.voices.iter_mut().enumerate() {
                let bit = 1 << channel;
                if taken & bit != 0 || v.wave.is_empty() {
                    continue;
                }
                if v.begin && self.on & bit != 0 {
                    off |= bit;
                    continue;
                }
                if v.changed || v.begin {
                    chip.samples(channel, v.wave);
                    chip.period(channel, v.period);
                    v.changed = false;
                    // A sound may have set its own.
                    v.said = u16::MAX;
                }
                let volume = if self.music { (v.level >> 8) * self.slope / SLOPE } else { 0 };
                if volume != v.said {
                    v.said = volume;
                    chip.volume(channel, volume);
                }
                if v.begin {
                    v.begin = false;
                    on |= bit;
                }
            }
        }
        if off != 0 {
            chip.off(off);
        }
        if on != 0 {
            chip.on(on);
        }
        self.on = self.on & !off | on;
    }

    /// The piece comes, goes, and moves on by a tick.
    fn piece(&mut self, off: &mut u16) {
        if same(&self.now, &self.wanted) {
            self.slope = (self.slope + 1).min(SLOPE);
        } else {
            self.slope = self.slope.saturating_sub(1);
            if self.slope == 0 {
                *off |= self.on;
                for (e, channel) in self.effects.iter().zip(EFFECTS) {
                    if e.end != 0 {
                        *off &= !(1 << channel);
                    }
                }
                self.now = self.wanted;
                self.voices = [SILENT; 4];
                self.at = 0;
            }
        }
        let Some(music) = self.now else { return };
        let voices = self.voices.iter_mut().take(music.voices()).enumerate();
        if self.at == 0 {
            self.at = music.round();
            for (nr, v) in voices {
                v.rewind(&music, nr);
                v.tick(&music, nr);
            }
        } else {
            voices.for_each(|(nr, v)| v.tick(&music, nr));
        }
        self.at -= 1;
    }
}

impl Default for Player {
    fn default() -> Self {
        Player::new()
    }
}
