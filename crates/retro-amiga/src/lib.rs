//! The Amiga as a machine for `bevy-retro`: what `PLATFORM.md` there asks for.
//!
//! The picture goes to a screen of the program's own, on a graphics card if there is one. A joystick or
//! CD32 pad in the second port, where they usually are, is pad 0.
use amiga::display::{self, Display, joypad, key, pad};
use amiga::sound::{self, Sound};
use retro_platform::{Button, Event, Key, Machine, Opened, PadButton, Picture, Tone, VOICES, Wanted, Wave};
use std::path::PathBuf;

pub fn machine() -> Box<dyn Machine> {
    Box::new(Amiga::default())
}

/// Bits of `joypad` and what they are for a game.
const PAD: [(u32, PadButton); 11] = [
    (pad::UP, PadButton::Up),
    (pad::DOWN, PadButton::Down),
    (pad::LEFT, PadButton::Left),
    (pad::RIGHT, PadButton::Right),
    (pad::RED, PadButton::South),
    (pad::BLUE, PadButton::East),
    (pad::GREEN, PadButton::West),
    (pad::YELLOW, PadButton::North),
    (pad::REVERSE, PadButton::LeftTrigger),
    (pad::FORWARD, PadButton::RightTrigger),
    (pad::PLAY, PadButton::Start),
];

#[derive(Default)]
pub struct Amiga {
    display: Option<Display>,
    /// Opened with the first tone.
    sound: Option<Sound>,
    no_sound: bool,
    palette: Vec<u8>,
    pad: u32,
}

impl Amiga {
    pub fn doubled_rows(&mut self, rows: core::ops::Range<usize>) {
        if let Some(display) = &mut self.display {
            display.indexed_doubled_rows(rows);
        }
    }

    pub fn paired_rows(&mut self, rows: core::ops::Range<usize>) {
        if let Some(display) = &mut self.display {
            display.indexed_paired_rows(rows);
        }
    }

    pub fn measure_show(&mut self, picture: &Picture, clock: fn() -> u32) -> Option<display::IndexedTiming> {
        self.present(picture, Some(clock))
    }

    fn present(&mut self, picture: &Picture, clock: Option<fn() -> u32>) -> Option<display::IndexedTiming> {
        let display = self.display.as_mut()?;
        if picture.new_palette || self.palette.is_empty() {
            self.palette.clear();
            self.palette.extend_from_slice(picture.palette.as_flattened());
        }
        if picture.wait {
            display.wait_frame();
        }
        if let Some(clock) = clock {
            display.measure_indexed(picture.pixels, &self.palette, clock)
        } else {
            display.show_indexed(picture.pixels, &self.palette);
            None
        }
    }
}

impl Machine for Amiga {
    fn open(&mut self, wanted: &Wanted) -> Result<Opened, String> {
        let (width, height) = (wanted.width.max(320), wanted.height.max(200));
        self.no_sound = wanted.blind;
        let mut name = "no screen".to_string();
        if !wanted.blind {
            let mut d = Display::screen_indexed(&wanted.title, width as usize, height as usize).map_err(|e| e.to_string())?;
            d.hide_pointer(true);
            d.mouse_steps(true);
            let kind = if d.on_card() { "graphics card" } else { "Amiga graphics" };
            name = format!("{kind}, {width}x{height}, {} bits", d.depth());
            // However the program ends, `amiga` closes the screen and stops the sound.
            self.display = Some(d);
        }
        Ok(Opened { width, height, card: None, aspect: 4.0 / 3.0, name })
    }

    fn events(&mut self, out: &mut Vec<Event>) {
        let Some(d) = &mut self.display else { return };
        while let Some(e) = d.event() {
            out.push(match e {
                display::Event::Close => Event::Quit,
                display::Event::Key { code, down, repeat: false, .. } => match key_of(code) {
                    Some(key) => Event::Key { key, down },
                    None => continue,
                },
                display::Event::Button { button, down, .. } => {
                    Event::Button { button: [Button::Left, Button::Right, Button::Middle][button as usize % 3], down }
                }
                display::Event::MouseStep { x, y } if (x, y) != (0, 0) => Event::Move { x: x as i32, y: y as i32 },
                _ => continue,
            });
        }
        let now = joypad(1);
        for (bit, button) in PAD {
            if (now ^ self.pad) & bit != 0 {
                out.push(Event::Pad { pad: 0, button, down: now & bit != 0 });
            }
        }
        self.pad = now;
    }

    fn show(&mut self, picture: &Picture) {
        self.present(picture, None);
    }

    fn tone(&mut self, voice: u8, tone: Option<Tone>) {
        if voice >= VOICES || self.no_sound || (tone.is_none() && self.sound.is_none()) {
            return;
        }
        if self.sound.is_none() {
            self.sound = Sound::open();
            self.no_sound = self.sound.is_none();
        }
        if let Some(s) = &mut self.sound {
            s.tone(
                voice,
                tone.map(|t| sound::Tone {
                    hz: t.hz,
                    volume: t.volume,
                    wave: match t.wave {
                        Wave::Square => sound::Wave::Square,
                        Wave::Soft => sound::Wave::Soft,
                        Wave::Saw => sound::Wave::Saw,
                        Wave::Noise => sound::Wave::Noise,
                    },
                }),
            );
        }
    }

    fn assets(&self) -> PathBuf {
        // Beside the program, wherever it was started from.
        PathBuf::from("PROGDIR:assets")
    }

    fn close(&mut self) {
        self.sound = None;
        self.display = None;
    }
}

/// The key at this place of a US keyboard.
fn key_of(code: u8) -> Option<Key> {
    use Key::*;
    const LETTERS: [(u8, &[Key]); 7] = [
        (0x00, &[Backquote, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0, Minus, Equal, Backslash]),
        (0x10, &[KeyQ, KeyW, KeyE, KeyR, KeyT, KeyY, KeyU, KeyI, KeyO, KeyP, BracketLeft, BracketRight]),
        (0x20, &[KeyA, KeyS, KeyD, KeyF, KeyG, KeyH, KeyJ, KeyK, KeyL, Semicolon, Quote]),
        (0x31, &[KeyZ, KeyX, KeyC, KeyV, KeyB, KeyN, KeyM, Comma, Period, Slash]),
        (0x50, &[F1, F2, F3, F4, F5, F6, F7, F8, F9, F10]),
        (0x4C, &[ArrowUp, ArrowDown, ArrowRight, ArrowLeft]),
        (0x60, &[ShiftLeft, ShiftRight, CapsLock, ControlLeft, AltLeft, AltRight, SuperLeft, SuperRight]),
    ];
    if let Some(k) = LETTERS.iter().find_map(|(first, keys)| keys.get(code.checked_sub(*first)? as usize)) {
        return Some(*k);
    }
    Some(match code {
        key::SPACE => Space,
        key::BACKSPACE => Backspace,
        key::TAB => Tab,
        key::ENTER => NumpadEnter,
        key::RETURN => Enter,
        key::ESCAPE => Escape,
        key::DELETE => Delete,
        0x0F => Numpad0,
        0x1D => Numpad1,
        0x1E => Numpad2,
        0x1F => Numpad3,
        0x2D => Numpad4,
        0x2E => Numpad5,
        0x2F => Numpad6,
        0x3D => Numpad7,
        0x3E => Numpad8,
        0x3F => Numpad9,
        0x3C => NumpadDecimal,
        0x4A => NumpadSubtract,
        0x5C => NumpadDivide,
        0x5D => NumpadMultiply,
        0x5E => NumpadAdd,
        // Keys that only newer keyboards have.
        0x47 => Insert,
        0x48 => PageUp,
        0x49 => PageDown,
        0x4B => F11,
        0x6F => F12,
        0x70 => Home,
        0x71 => End,
        key::HELP => Insert,
        _ => return None,
    })
}
