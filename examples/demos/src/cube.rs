//! A small renderer: triangles with a texture in right perspective, light, and a depth buffer.
//!
//! Uses only operations whose results IEEE 754 fixes, so that every machine draws the same.

type V3 = [f32; 3];

const TEXTURE: usize = 64;
/// Pixels between two exact places in the texture; in between it goes straight.
const SPAN: usize = 16;

pub struct Scene {
    width: usize,
    height: usize,
    texture: Vec<u32>,
    /// One over the distance, in 1/65536.
    depth: Vec<u32>,
}

/// Sine of an angle where 1 is a full turn, good to about 1/1000.
fn sine(turns: f32) -> f32 {
    let t = turns - turns.floor();
    let x = if t > 0.5 { t - 1.0 } else { t };
    let y = 8.0 * x - 16.0 * x * x.abs();
    y * 0.775 + 0.225 * y * y.abs()
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn turn(m: &[V3; 3], v: V3) -> V3 {
    m.map(|row| dot(row, v))
}
/// First around the y axis, then around the x axis.
fn rotation(a: f32, b: f32) -> [V3; 3] {
    let (sa, ca, sb, cb) = (sine(a), sine(a + 0.25), sine(b), sine(b + 0.25));
    [[ca, 0.0, sa], [sb * sa, cb, -sb * ca], [-cb * sa, sb, cb * ca]]
}

/// A corner on the screen: place, one over the distance, and texture place times that.
#[derive(Clone, Copy)]
struct Corner {
    x: f32,
    y: f32,
    w: f32,
    u: f32,
    v: f32,
}

/// How a value changes over the triangle: at the origin of the screen, per pixel, per line.
#[derive(Clone, Copy)]
struct Plane {
    at: f32,
    dx: f32,
    dy: f32,
}
impl Plane {
    fn get(self, x: f32, y: f32) -> f32 {
        self.at + self.dx * x + self.dy * y
    }
}

impl Scene {
    pub fn new(width: usize, height: usize) -> Self {
        let texture = (0..TEXTURE * TEXTURE)
            .map(|i| {
                let (x, y) = (i % TEXTURE, i / TEXTURE);
                let edge = x.min(y).min(TEXTURE - 1 - x).min(TEXTURE - 1 - y) < 3;
                let grain = (x * 7 ^ y * 13) & 15;
                let (r, g, b) = if edge {
                    (90, 60, 30)
                } else if (x / 8 + y / 8) & 1 == 0 {
                    (225, 150 + grain, 60)
                } else {
                    (60, 110 + grain, 190 + 2 * grain)
                };
                (r << 16 | g << 8 | b) as u32
            })
            .collect();
        Scene { width, height, texture, depth: vec![0; width * height] }
    }

    pub fn draw(&mut self, picture: &mut [u32], n: u32) {
        for (y, line) in picture.chunks_exact_mut(self.width).enumerate() {
            let blue = (48 + 96 * y / self.height) as u32;
            line.fill(blue / 3 << 16 | blue / 2 << 8 | blue);
        }
        self.depth.fill(0);
        let t = n as f32 / 256.0;
        self.cube(picture, &rotation(t, t * 0.75), [0.0, 0.0, 4.5], 1.0);
        // Two small ones circle around it, so that the depth buffer has something to do.
        for k in [0.0, 0.5] {
            let (s, c) = (sine(t + k), sine(t + k + 0.25));
            self.cube(picture, &rotation(-t * 2.0, t + k), [s * 2.0, s * 0.5, 4.5 + c * 2.0], 0.45);
        }
    }

    fn cube(&mut self, picture: &mut [u32], m: &[V3; 3], centre: V3, size: f32) {
        // Towards the light: up, left and to the viewer.
        const LIGHT: V3 = [-0.48, -0.6, -0.64];
        let scale = self.height as f32 * 1.2;
        for face in 0..6 {
            let axis = face / 2;
            let side = if face & 1 == 0 { 1.0 } else { -1.0 };
            let point = |u: f32, v: f32| {
                let mut p = [0.0; 3];
                p[axis] = side;
                p[(axis + 1) % 3] = u * side;
                p[(axis + 2) % 3] = v;
                p
            };
            let normal = turn(m, point(0.0, 0.0));
            let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(u, v)| {
                let p = turn(m, point(u, v));
                let p = [p[0] * size + centre[0], p[1] * size + centre[1], p[2] * size + centre[2]];
                (p, u, v)
            });
            if dot(normal, corners[0].0) >= 0.0 {
                continue; // seen from behind
            }
            let light = (256.0 * (0.3 + 0.7 * dot(normal, LIGHT).max(0.0))) as u32;
            let c = corners.map(|(p, u, v)| {
                let w = 1.0 / p[2];
                let place = |t: f32| (t + 1.0) * 0.5 * (TEXTURE as f32 - 0.01);
                Corner {
                    x: self.width as f32 * 0.5 + p[0] * w * scale,
                    y: self.height as f32 * 0.5 + p[1] * w * scale,
                    w,
                    u: place(u) * w,
                    v: place(v) * w,
                }
            });
            self.triangle(picture, [c[0], c[1], c[2]], light);
            self.triangle(picture, [c[0], c[2], c[3]], light);
        }
    }

    fn triangle(&mut self, picture: &mut [u32], mut c: [Corner; 3], light: u32) {
        c.sort_by(|a, b| a.y.total_cmp(&b.y));
        let [a, b, d] = c;
        let area = (b.x - a.x) * (d.y - a.y) - (d.x - a.x) * (b.y - a.y);
        if area.abs() < 0.01 {
            return;
        }
        let plane = |f: fn(&Corner) -> f32| {
            let (p, q) = (f(&b) - f(&a), f(&d) - f(&a));
            let dx = (p * (d.y - a.y) - q * (b.y - a.y)) / area;
            let dy = (q * (b.x - a.x) - p * (d.x - a.x)) / area;
            Plane { at: f(&a) - dx * a.x - dy * a.y, dx, dy }
        };
        let (pw, pu, pv) = (plane(|c| c.w), plane(|c| c.u), plane(|c| c.v));
        let long = (d.x - a.x) / (d.y - a.y);
        let upper = if b.y > a.y { (b.x - a.x) / (b.y - a.y) } else { 0.0 };
        let lower = if d.y > b.y { (d.x - b.x) / (d.y - b.y) } else { 0.0 };
        // The pixels whose middle lies inside.
        let first = |t: f32, end: usize| (t + 0.5).max(0.0).min(end as f32) as usize;
        for y in first(a.y, self.height)..first(d.y, self.height) {
            let fy = y as f32 + 0.5;
            let one = a.x + long * (fy - a.y);
            let two = if fy < b.y { a.x + upper * (fy - a.y) } else { b.x + lower * (fy - b.y) };
            let (from, to) = (first(one.min(two), self.width), first(one.max(two), self.width));
            if from >= to {
                continue;
            }
            let line = y * self.width;
            let out = &mut picture[line + from..line + to];
            let depth = &mut self.depth[line + from..line + to];
            let place = |x: usize| {
                let fx = x as f32 + 0.5;
                let w = pw.get(fx, fy);
                let z = 65536.0 / w;
                (((pu.get(fx, fy) * z) as i32), ((pv.get(fx, fy) * z) as i32), (w * 65536.0 * 256.0) as i32)
            };
            let mut at = place(from);
            for (part, (out, depth)) in out.chunks_mut(SPAN).zip(depth.chunks_mut(SPAN)).enumerate() {
                let next = place(from + part * SPAN + out.len());
                let n = out.len() as i32;
                let step = ((next.0 - at.0) / n, (next.1 - at.1) / n, (next.2 - at.2) / n);
                let (mut u, mut v, mut w) = at;
                for (o, d) in out.iter_mut().zip(depth) {
                    if w as u32 > *d {
                        *d = w as u32;
                        let i = (v >> 16) as usize % TEXTURE * TEXTURE + (u >> 16) as usize % TEXTURE;
                        let t = self.texture[i];
                        let rb = (t & 0x00FF_00FF) * light >> 8 & 0x00FF_00FF;
                        let g = (t & 0x0000_FF00) * light >> 8 & 0x0000_FF00;
                        *o = rb | g;
                    }
                    (u, v, w) = (u + step.0, v + step.1, w + step.2);
                }
                at = next;
            }
        }
    }
}
