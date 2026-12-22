//! What the demos share: options, and the loop that shows pictures and counts them.
//!
//! On other systems than AmigaOS nothing is shown; the checksum of the pictures tells whether both
//! compute the same.
pub mod cube;

pub struct Options {
    pub width: usize,
    pub height: usize,
    pub screen: bool,
    /// Ends by itself after so many pictures.
    pub frames: Option<u32>,
    /// Draws without showing, to measure the drawing alone.
    pub blind: bool,
    /// Writes into the graphics card's memory itself. Only with `screen`.
    pub direct: bool,
}

const HELP: &str = "options: [screen] [WIDTHxHEIGHT] [frames=N] [blind] [direct]
  screen    a screen of its own instead of a window
  frames=N  ends after N pictures and prints a checksum of them
  blind     computes the pictures without showing them
  direct    with screen: writes straight into the memory of the graphics card
Escape or the close gadget ends the program.";

pub fn options() -> Options {
    let mut o = Options { width: 320, height: 200, screen: false, frames: None, blind: false, direct: false };
    for a in std::env::args().skip(1) {
        let size = || {
            let (w, h) = a.split_once('x')?;
            Some((w.parse().ok()?, h.parse().ok()?)).filter(|(w, h)| (16..=1920).contains(w) && (16..=1080).contains(h))
        };
        if a == "screen" {
            o.screen = true;
        } else if a == "blind" {
            o.blind = true;
        } else if a == "direct" {
            o.direct = true;
        } else if let Some(n) = a.strip_prefix("frames=").and_then(|n| n.parse().ok()) {
            o.frames = Some(n);
        } else if let Some((w, h)) = size() {
            (o.width, o.height) = (w, h);
        } else {
            println!("{HELP}");
            std::process::exit(if a == "help" || a == "?" { 0 } else { 5 });
        }
    }
    if o.blind && o.frames.is_none() {
        o.frames = Some(100);
    }
    o
}

/// FNV-1a over the pixels.
fn checksum(sum: u32, picture: &[u32]) -> u32 {
    picture.iter().fold(sum, |s, p| (s ^ p).wrapping_mul(0x0100_0193))
}

#[cfg(target_os = "amigaos")]
mod out {
    use amiga::display::{Display, Event, PixelFormat, key};
    pub struct Out(Option<Display>, bool);
    /// Copies the picture into the card's memory in the card's own format, if that is a known one.
    fn direct(d: &mut Display, picture: &[u32]) -> bool {
        let (width, mut done) = (d.width(), true);
        let locked = d.direct(|memory, row, format| {
            for (out, line) in memory.chunks_mut(row).zip(picture.chunks_exact(width)) {
                match format {
                    PixelFormat::Argb32 => out.chunks_exact_mut(4).zip(line).for_each(|(o, p)| o.copy_from_slice(&p.to_be_bytes())),
                    PixelFormat::Bgra32 => out.chunks_exact_mut(4).zip(line).for_each(|(o, p)| o.copy_from_slice(&p.to_le_bytes())),
                    PixelFormat::Rgb16 | PixelFormat::Rgb16Swapped => out.chunks_exact_mut(2).zip(line).for_each(|(o, p)| {
                        let c = (p >> 8 & 0xF800 | p >> 5 & 0x07E0 | p >> 3 & 0x001F) as u16;
                        o.copy_from_slice(&if format == PixelFormat::Rgb16 { c.to_be_bytes() } else { c.to_le_bytes() })
                    }),
                    _ => done = false,
                }
            }
        });
        locked && done
    }
    impl Out {
        pub fn new(title: &str, o: &super::Options) -> Result<Out, Box<dyn std::error::Error>> {
            if o.blind {
                return Ok(Out(None, false));
            }
            let mut d = if o.screen { Display::screen(title, o.width, o.height)? } else { Display::window(title, o.width, o.height)? };
            if o.screen {
                d.hide_pointer(true);
            }
            println!("{} x {} pixels, {} bits each", d.width(), d.height(), d.depth());
            Ok(Out(Some(d), o.direct))
        }
        pub fn show(&mut self, picture: &[u32]) {
            let Some(d) = &mut self.0 else { return };
            if !(self.1 && direct(d, picture)) {
                d.show(picture)
            }
        }
        pub fn ended(&mut self) -> bool {
            let Some(d) = &mut self.0 else { return false };
            while let Some(e) = d.event() {
                if matches!(e, Event::Close | Event::Key { code: key::ESCAPE, down: true, .. }) {
                    return true;
                }
            }
            false
        }
    }
}
#[cfg(not(target_os = "amigaos"))]
mod out {
    pub struct Out;
    impl Out {
        pub fn new(_: &str, _: &super::Options) -> Result<Out, Box<dyn std::error::Error>> {
            Ok(Out)
        }
        pub fn show(&mut self, _: &[u32]) {}
        pub fn ended(&mut self) -> bool {
            false
        }
    }
}

/// Calls `draw(picture, number)` for one picture after the other until the user ends it.
pub fn run(title: &str, o: Options, mut draw: impl FnMut(&mut [u32], u32)) -> Result<(), Box<dyn std::error::Error>> {
    let mut picture = vec![0u32; o.width * o.height];
    let mut out = out::Out::new(title, &o)?;
    let last = o.frames.unwrap_or(if cfg!(target_os = "amigaos") { u32::MAX } else { 100 });
    let (mut n, mut sum) = (0, 0x811C_9DC5);
    let start = std::time::Instant::now();
    while n < last && !out.ended() {
        draw(&mut picture, n);
        if o.frames.is_some() && (n < 4 || n + 1 == last) {
            sum = checksum(sum, &picture);
        }
        out.show(&picture);
        n += 1;
    }
    let t = start.elapsed().as_secs_f32();
    drop(out);
    println!("{n} pictures in {t:.2} s, {:.1} each second", n as f32 / t.max(0.001));
    if o.frames.is_some() {
        println!("checksum {sum:08x}");
    }
    Ok(())
}
