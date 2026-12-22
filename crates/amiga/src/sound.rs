//! Four tones at a time from the sound chip, through audio.device.
//!
//! ```ignore
//! let mut sound = Sound::open().ok_or("someone else uses the sound")?;
//! sound.tone(0, Some(Tone { hz: 440, volume: 40, wave: Wave::Soft }));
//! ```
//! Voices 0 and 3 come from the left, 1 and 2 from the right. Everything falls silent when
//! `Sound` goes or the program ends.
use crate::rt::os::*;
use crate::rt::own::{amiga_disown, amiga_own};
use alloc::boxed::Box;
use core::ffi::c_void;
use core::ptr::null_mut;

/// The form of a tone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wave {
    Square,
    /// Soft: a triangle.
    Soft,
    /// Rich: a sawtooth.
    Saw,
    /// The higher `hz`, the finer.
    Noise,
}

/// A tone that lasts until the next call for its voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tone {
    pub hz: u16,
    /// 0 to 64.
    pub volume: u8,
    pub wave: Wave,
}

static AUDIO: Base = Base::new();
library! { [AUDIO.get()]
    fn BeginIO(request: *mut IoAudio = "a1") = -30;
}

const CMD_WRITE: u16 = 3;
const ADCMD_PERVOL: u16 = 12;
const ADIOF_PERVOL: u8 = 1 << 4;
const IOF_QUICK: u8 = 1;

/// `struct IOAudio`.
#[repr(C)]
#[derive(Clone, Copy)]
struct IoAudio {
    /// `struct Message`, see [`Message`].
    message: [u16; 10],
    device: *mut c_void,
    /// The channels: one bit for each.
    unit: usize,
    command: u16,
    flags: u8,
    error: i8,
    key: i16,
    data: *const c_void,
    length: u32,
    period: u16,
    volume: u16,
    cycles: u16,
    write_message: [u16; 10],
}
#[cfg(target_pointer_width = "32")]
const _: () = assert!(size_of::<IoAudio>() == 68 && size_of::<Message>() == 20);

/// Waves of 128, 64 ... 8 samples, one after the other: short ones for high tones, as the chip
/// takes at most 28,867 samples a second.
const LONGEST: usize = 128;
const ONE_WAVE: usize = 248;
const NOISE: usize = 4096;
const CHIP: usize = 3 * ONE_WAVE + NOISE;
/// Steps of the chip's clock in a second (PAL; on NTSC tones are a hundredth higher).
const CLOCK: u32 = 3_546_895;
const SHORTEST_PERIOD: u32 = 124;

struct Open {
    port: *mut MsgPort,
    /// One request for each voice, the last one for what is done at once.
    requests: [*mut IoAudio; 5],
    chip: *mut u8,
    device: bool,
    /// What each voice plays: where its wave lies in `chip`.
    playing: [Option<(usize, u32)>; 4],
}
impl Open {
    unsafe fn stop(&mut self, voice: usize) {
        if self.playing[voice].take().is_some() {
            AbortIO(self.requests[voice] as _);
            WaitIO(self.requests[voice] as _);
        }
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            for v in 0..4 {
                self.stop(v);
            }
            if self.device {
                CloseDevice(self.requests[4] as _);
            }
            for r in self.requests {
                if !r.is_null() {
                    DeleteIORequest(r as _);
                }
            }
            if !self.port.is_null() {
                DeleteMsgPort(self.port);
            }
            if !self.chip.is_null() {
                FreeMem(self.chip, CHIP as u32);
            }
        }
    }
}
unsafe extern "C" fn close(open: usize) {
    drop(Box::from_raw(open as *mut Open));
}

/// All four channels of the sound chip.
pub struct Sound {
    open: *mut Open,
    note: *mut c_void,
}

impl Sound {
    /// `None` if another program uses the sound or there is none.
    pub fn open() -> Option<Sound> {
        let mut o = Box::new(Open { port: null_mut(), requests: [null_mut(); 5], chip: null_mut(), device: false, playing: [None; 4] });
        unsafe {
            o.port = CreateMsgPort();
            o.chip = AllocMem(CHIP as u32, MEMF_CHIP);
            if o.port.is_null() || o.chip.is_null() {
                return None;
            }
            for i in 0..5 {
                o.requests[i] = CreateIORequest(o.port, size_of::<IoAudio>() as u32) as *mut IoAudio;
                if o.requests[i].is_null() {
                    return None;
                }
            }
            let all = [15u8];
            let main = o.requests[4];
            (*main).data = all.as_ptr() as _;
            (*main).length = 1;
            if OpenDevice(c"audio.device".as_ptr(), 0, main as _, 0) != 0 {
                return None;
            }
            o.device = true;
            AUDIO.set((*main).device);
            for i in 0..4 {
                let r = &mut *o.requests[i];
                (r.device, r.unit, r.key) = ((*main).device, 1 << i, (*main).key);
            }
            fill(core::slice::from_raw_parts_mut(o.chip as *mut i8, CHIP));
        }
        let open = Box::into_raw(o);
        let note = amiga_own(close, open as usize);
        if note.is_null() {
            unsafe { close(open as usize) };
            return None;
        }
        Some(Sound { open, note })
    }

    /// Changes what a voice (0 to 3) plays; `None` silences it.
    pub fn tone(&mut self, voice: u8, tone: Option<Tone>) {
        let v = voice as usize & 3;
        unsafe {
            let o = &mut *self.open;
            let Some(t) = tone.filter(|t| t.hz > 0 && t.volume > 0) else { return o.stop(v) };
            let (start, length, period) = place(t);
            let r = o.requests[v];
            if o.playing[v] == Some((start, length)) {
                // Only higher or louder: without a break.
                let now = o.requests[4];
                ((*now).unit, (*now).command, (*now).flags) = (1 << v, ADCMD_PERVOL, ADIOF_PERVOL | IOF_QUICK);
                ((*now).period, (*now).volume) = (period, t.volume.min(64) as u16);
                BeginIO(now);
                WaitIO(now as _);
                return;
            }
            o.stop(v);
            ((*r).command, (*r).flags, (*r).cycles) = (CMD_WRITE, ADIOF_PERVOL, 0);
            ((*r).data, (*r).length) = (o.chip.add(start) as _, length);
            ((*r).period, (*r).volume) = (period, t.volume.min(64) as u16);
            BeginIO(r);
            o.playing[v] = Some((start, length));
        }
    }
}
impl Drop for Sound {
    fn drop(&mut self) {
        unsafe {
            amiga_disown(self.note);
            close(self.open as usize);
        }
    }
}

/// Where in chip memory the samples for a tone are, how many, and for how long each is played.
fn place(t: Tone) -> (usize, u32, u16) {
    let hz = t.hz as u32;
    let table = match t.wave {
        Wave::Square => 0,
        Wave::Soft => 1,
        Wave::Saw => 2,
        Wave::Noise => return (3 * ONE_WAVE, NOISE as u32, (CLOCK / (hz * 8)).clamp(SHORTEST_PERIOD, 65535) as u16),
    };
    let (mut start, mut n) = (table * ONE_WAVE, LONGEST);
    while n > 8 && CLOCK / (hz * n as u32) < SHORTEST_PERIOD {
        start += n;
        n /= 2;
    }
    (start, n as u32, (CLOCK / (hz * n as u32)).clamp(SHORTEST_PERIOD, 65535) as u16)
}

fn fill(chip: &mut [i8]) {
    let (waves, noise) = chip.split_at_mut(3 * ONE_WAVE);
    for (kind, table) in waves.chunks_exact_mut(ONE_WAVE).enumerate() {
        let (mut start, mut n) = (0, LONGEST);
        while n >= 8 {
            for i in 0..n {
                // From 0 to 255 in one wave.
                let x = (i * 256 / n) as i32;
                table[start + i] = match kind {
                    0 => if x < 128 { 80 } else { -80 },
                    1 => (127 - (x * 2 - 255).abs()).clamp(-127, 127) as i8,
                    _ => (x - 128) as i8,
                };
            }
            start += n;
            n /= 2;
        }
    }
    let mut state = 0x2545_F491u32;
    for s in noise {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        *s = (state >> 24) as i8;
    }
}
