//! A picture that moves, in a window; `screen` as an argument opens a screen of its own. Escape ends it.
use amiga::display::{Display, Event, key};
use std::time::Instant;

const WIDTH: usize = 320;
const HEIGHT: usize = 200;

/// The colour of a place in the picture, 0x00RRGGBB. `time` counts in milliseconds.
fn colour(x: usize, y: usize, time: usize) -> u32 {
    let (x, y, t) = (x as u32, y as u32, time as u32 / 20);
    let ring = (x * x + y * y) / 256 + t;
    (x + t & 255) << 16 | (y & 255) << 8 | ring & 255
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let screen = std::env::args().any(|a| a == "screen");
    let mut display = if screen { Display::screen("NAME", WIDTH, HEIGHT)? } else { Display::window("NAME", WIDTH, HEIGHT)? };
    let mut picture = vec![0u32; WIDTH * HEIGHT];
    let (start, mut pictures) = (Instant::now(), 0);
    'all: loop {
        while let Some(event) = display.event() {
            match event {
                Event::Close | Event::Key { code: key::ESCAPE, down: true, .. } => break 'all,
                _ => {}
            }
        }
        let time = start.elapsed().as_millis() as usize;
        for (i, p) in picture.iter_mut().enumerate() {
            *p = colour(i % WIDTH, i / WIDTH, time);
        }
        display.show(&picture);
        pictures += 1;
    }
    drop(display);
    println!("{:.1} pictures each second", pictures as f32 / start.elapsed().as_secs_f32());
    Ok(())
}
