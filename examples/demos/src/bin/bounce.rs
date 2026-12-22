//! A ball that jumps about in a window.
use demos::{options, run};

const SIZE: usize = 64;

/// A shaded ball; 0 is transparent.
fn ball() -> Vec<u32> {
    let r = SIZE as f32 / 2.0;
    let mut p = Vec::with_capacity(SIZE * SIZE);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (u, v) = ((x as f32 + 0.5 - r) / r, (y as f32 + 0.5 - r) / r);
            let d = u * u + v * v;
            p.push(if d >= 1.0 {
                0
            } else {
                let w = (1.0 - d).sqrt();
                let light = (0.2 + 0.8 * (w * 0.7 - u * 0.5 - v * 0.5).max(0.0)).min(1.0);
                // Red and white fields, as is proper on an Amiga.
                let field = ((u / w).atan() * 2.546 + 8.0) as i32 + ((v.asin()) * 2.546 + 8.0) as i32;
                let (r, g) = if field & 1 == 0 { (255.0, 40.0) } else { (255.0, 255.0) };
                ((r * light) as u32) << 16 | ((g * light) as u32) << 8 | (g * light) as u32 | 0x0100_0000
            });
        }
    }
    p
}

/// To and fro between 0 and `room`.
fn swing(n: u32, room: usize) -> usize {
    let n = n as usize % (2 * room).max(1);
    n.min(2 * room - n)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let o = options();
    let (w, h) = (o.width, o.height);
    if w <= SIZE || h <= SIZE {
        return Err("the picture must be larger than the ball, 64 x 64".into());
    }
    let ball = ball();
    let background: Vec<u32> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            if x % 16 == 0 || y % 16 == 0 { 0x00A0_30A0 } else { (0x40 + y * 0x80 / h) as u32 * 0x0001_0101 }
        })
        .collect();
    run("Bouncing ball", o, |picture, n| {
        picture.copy_from_slice(&background);
        let left = swing(n * 2, w - SIZE);
        // The height over the ground is a parabola.
        let t = (n % 64) as i32 - 32;
        let top = (h - SIZE) * (t * t) as usize / 1024;
        for (y, line) in ball.chunks_exact(SIZE).enumerate() {
            let out = &mut picture[(top + y) * w + left..][..SIZE];
            for (o, p) in out.iter_mut().zip(line) {
                if *p != 0 {
                    *o = p & 0x00FF_FFFF;
                }
            }
        }
    })
}
