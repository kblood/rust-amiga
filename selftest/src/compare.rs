//! Computations with the same result on every machine.
use crate::{FixedMap, Random, Values};
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, VecDeque};
use std::hint::black_box;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::*;

type Group = (&'static str, fn(&mut Values));
pub const GROUPS: &[Group] = &[
    ("int8", int8),
    ("int16", int16),
    ("int32", int32),
    ("int64", int64),
    ("int128", int128),
    ("index", index),
    ("float32", float32),
    ("float64", float64),
    ("convert", convert),
    ("float-functions", float_functions),
    ("matrix", matrix),
    ("float-kept", float_kept),
    ("float-text", float_text),
    ("text", text),
    ("memory", memory),
    ("calls", calls),
    ("dynamic", dynamic),
    ("sort", sort),
    ("maps", maps),
    ("atomics", atomics),
    ("structs", structs),
    ("sha", sha),
];

macro_rules! int_group {
    ($name:ident, $u:ty, $i:ty, $n:expr, |$x:ident| $as_bits:expr) => {
        fn $name(v: &mut Values) {
            let mut r = Random(stringify!($name).len() as u64);
            let mut out = |$x: $u| $as_bits(v);
            for _ in 0..$n {
                let hi = (r.mixed() as u128) << 64 >> (r.next() % 65);
                let (a, b) = ((hi | r.mixed() as u128) as $u, r.mixed() as $u);
                let (a, b) = (black_box(a), black_box(b));
                let (sa, sb) = (a as $i, b as $i);
                let s = r.next() as u32;
                out(a.wrapping_add(b));
                out(a.wrapping_sub(b));
                out(a.wrapping_mul(b));
                out(a.checked_div(b).unwrap_or(7));
                out(a.checked_rem(b).unwrap_or(7));
                out(sa.checked_div(sb).unwrap_or(7) as $u);
                out(sa.checked_rem(sb).unwrap_or(7) as $u);
                out(sa.wrapping_rem_euclid(if sb == 0 { 1 } else { sb }) as $u);
                out(a / 10);
                out(a % 10);
                out((sa / 7) as $u);
                out((sa % 7) as $u);
                out(a.wrapping_shl(s));
                out(a.wrapping_shr(s));
                out(sa.wrapping_shr(s) as $u);
                out(a.rotate_left(s % <$u>::BITS));
                out(a & b | !a ^ b);
                out(a.leading_zeros() as $u);
                out(a.trailing_zeros() as $u);
                out(a.count_ones() as $u);
                out(a.swap_bytes());
                out(a.reverse_bits());
                out(a.saturating_add(b));
                out(sa.saturating_sub(sb) as $u);
                out(sa.saturating_mul(sb) as $u);
                out(a.checked_mul(b).is_some() as $u);
                out(sa.checked_mul(sb).is_some() as $u);
                out(sa.overflowing_add(sb).1 as $u);
                out(a.overflowing_sub(b).1 as $u);
                out((a < b) as $u | ((sa < sb) as $u) << 1 | ((a == b) as $u) << 2 | ((sa >= sb) as $u) << 3);
                out(a.min(b));
                out(sa.max(sb) as $u);
                out(a.abs_diff(b));
                out(sa.wrapping_abs() as $u);
                out(sa.signum() as $u);
                out(a.isqrt());
            }
        }
    };
}
int_group!(int8, u8, i8, 400, |x| |v: &mut Values| v.bits(x as u64));
int_group!(int16, u16, i16, 400, |x| |v: &mut Values| v.bits(x as u64));
int_group!(int32, u32, i32, 1000, |x| |v: &mut Values| v.bits(x as u64));
int_group!(int64, u64, i64, 1000, |x| |v: &mut Values| v.bits(x));
int_group!(int128, u128, i128, 150, |x| |v: &mut Values| {
    v.bits(x as u64);
    v.bits((x >> 64) as u64)
});

/// Arrays on the stack read and written at an index known only at run time (LLVM issue 236799).
fn index(v: &mut Values) {
    let mut r = Random(1);
    let mut a = [0u32; 16];
    let mut b = [[0u8; 5]; 7];
    let mut c = [(0u16, 0u64); 9];
    for _ in 0..500 {
        let i = black_box(r.next() as u32 as usize);
        a[i % 16] = a[(i >> 8) % 16].wrapping_add(i as u32);
        b[i % 7][i % 5] = b[(i >> 4) % 7][(i >> 9) % 5].wrapping_add(i as u8);
        c[i % 9].0 ^= i as u16;
        c[(i >> 3) % 9].1 = c[(i >> 5) % 9].1.wrapping_mul(3) + i as u64 % 1000;
        v.bits(a[(i >> 12) % 16] as u64);
        v.bits(b[(i >> 6) % 7][(i >> 2) % 5] as u64);
        v.bits(c[(i >> 7) % 9].1 ^ c[(i >> 2) % 9].0 as u64);
    }
}

fn odd_f64(r: &mut Random) -> f64 {
    const ODD: [f64; 12] = [
        0.0,
        -0.0,
        1.0,
        -1.5,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        f64::MAX,
        f64::MIN_POSITIVE,
        0.1,
        4503599627370496.5,
        -3.0,
    ];
    let x = r.next();
    match x % 5 {
        0 => ODD[(x >> 8) as u32 as usize % 12],
        1 => (x >> 40) as f64 / 256.0,
        // No denormal numbers: Emu68 has open questions there.
        _ => (r.next() as i64 as f64) * 2f64.powi((x >> 8) as i32 % 40),
    }
}

macro_rules! float_group {
    ($name:ident, $f:ident, $seed:expr) => {
        fn $name(v: &mut Values) {
            let mut r = Random($seed);
            for _ in 0..1000 {
                let (a, b) = (black_box(odd_f64(&mut r) as $f), black_box(odd_f64(&mut r) as $f));
                v.$f(a + b);
                v.$f(a - b);
                v.$f(a * b);
                let q = a / b;
                v.$f(if q.is_subnormal() { 0.0 } else { q });
                v.$f(-a);
                v.$f(a.abs());
                v.$f(a.sqrt());
                // Of 0.0 and -0.0 either may come out.
                v.$f(a.min(b) + 0.0);
                v.$f(a.max(b) + 0.0);
                v.$f(a.copysign(b));
                v.$f(a.floor());
                v.$f(a.ceil());
                v.$f(a.trunc());
                // From 2^52 on vamos rounds a sum twice where a 68040 does it once.
                v.$f(if a.abs() < 4e15 { a.round() } else { 0.0 });
                v.$f(a.round_ties_even());
                v.$f(a.fract());
                v.$f(a.clamp(-10.0, 10.0));
                v.bits(
                    (a < b) as u64
                        | ((a <= b) as u64) << 1
                        | ((a == b) as u64) << 2
                        | ((a != b) as u64) << 3
                        | ((a > b) as u64) << 4
                        | ((a >= b) as u64) << 5
                        | (a.is_nan() as u64) << 6
                        | (a.is_sign_negative() as u64) << 7
                        | (a.is_infinite() as u64) << 8
                        | (a.total_cmp(&b) as u8 as u64) << 9,
                );
            }
        }
    };
}
float_group!(float32, f32, 32);
float_group!(float64, f64, 64);

fn convert(v: &mut Values) {
    let mut r = Random(5);
    for _ in 0..800 {
        let i = black_box(r.mixed());
        v.f32(i as f32);
        v.f32(i as i64 as f32);
        v.f32(i as u32 as f32);
        v.f32(i as i32 as f32);
        v.f32(i as i16 as f32);
        v.f64(i as f64);
        v.f64(i as i64 as f64);
        v.f64(i as u32 as f64);
        v.f64(i as i32 as f64);
        v.f64(i as u8 as f64);
        let x = black_box(odd_f64(&mut r));
        v.f32(x as f32);
        v.f64(x as f32 as f64);
        v.bits(x as i8 as u64);
        v.bits(x as u8 as u64);
        v.bits(x as i16 as u64);
        v.bits(x as u16 as u64);
        v.bits(x as i32 as u64);
        v.bits(x as u32 as u64);
        v.bits(x as i64 as u64);
        v.bits(x as u64);
        v.bits(x as i128 as u64);
        v.bits(x as f32 as i32 as u64);
        v.bits(x as f32 as u32 as u64);
        v.bits(x as f32 as i64 as u64);
        v.bits(x.to_bits());
    }
}

/// The same library on both sides gives the same bits. What `std` uses may differ in the last
/// place from system to system, so that is only compared roughly.
fn float_functions(v: &mut Values) {
    let mut r = Random(6);
    let near = |a: f64, b: f64, e: f64| a == b || a.is_nan() && b.is_nan() || (a - b).abs() <= e * b.abs().max(1e-3);
    for _ in 0..200 {
        let x = black_box((r.next() >> 40) as f64 / 1048576.0 - 8.0);
        let y = black_box((r.next() >> 44) as f64 / 131072.0 + 0.001);
        let pairs = [
            (libm::sin(x), x.sin()),
            (libm::cos(x), x.cos()),
            (libm::tan(x), x.tan()),
            (libm::atan2(x, y), x.atan2(y)),
            (libm::exp(x), x.exp()),
            (libm::log(y), y.ln()),
            (libm::pow(y, x / 4.0), y.powf(x / 4.0)),
            (libm::hypot(x, y), x.hypot(y)),
            (libm::fmod(x, y), x % y),
            (libm::fma(x, y, 1.0), x.mul_add(y, 1.0)),
            (libm::exp2(x), x.exp2()),
            (libm::log2(y), y.log2()),
            (libm::cbrt(x), x.cbrt()),
            (libm::rint(x * 4.0), (x * 4.0).round_ties_even()),
        ];
        for (a, b) in pairs {
            v.f64(a);
            v.bits(near(a, b, 1e-13) as u64);
        }
        let (x, y) = (x as f32, y as f32);
        let pairs = [
            (libm::sinf(x), x.sin()),
            (libm::cosf(x), x.cos()),
            (libm::expf(x), x.exp()),
            (libm::logf(y), y.ln()),
            (libm::powf(y, x / 4.0), y.powf(x / 4.0)),
            (libm::fmodf(x, y), x % y),
            (libm::tanf(x), x.tan()),
            (libm::exp2f(x), x.exp2()),
            (libm::log2f(y), y.log2()),
            (libm::cbrtf(x), x.cbrt()),
            (libm::rintf(x * 4.0), (x * 4.0).round_ties_even()),
            (libm::roundf(x * 4.0), (x * 4.0).round()),
        ];
        for (a, b) in pairs {
            v.f32(a);
            v.bits(near(a as f64, b as f64, 1e-6) as u64);
        }
    }
}

#[inline(never)]
pub fn transform(m: &[[f32; 4]; 4], p: &[f32; 4]) -> [f32; 4] {
    let mut out = [0.0; 4];
    for i in 0..4 {
        out[i] = m[i][0] * p[0] + m[i][1] * p[1] + m[i][2] * p[2] + m[i][3] * p[3];
    }
    out
}

/// What a 3D program does most.
fn matrix(v: &mut Values) {
    let mut m = [[0.0f32; 4]; 4];
    for (i, row) in m.iter_mut().enumerate() {
        for (j, x) in row.iter_mut().enumerate() {
            *x = if i == j { 0.9 } else { (i * 4 + j) as f32 / 100.0 };
        }
    }
    let mut p = [1.0, 2.0, 3.0, 1.0];
    for i in 0..5000 {
        p = transform(black_box(&m), &p);
        let scale = 1.0 / (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        for x in &mut p[..3] {
            *x *= scale;
        }
        p[3] = 1.0;
        if i % 100 == 0 {
            for x in p {
                v.f32(x);
            }
        }
    }
}

macro_rules! kept {
    ($name:ident, $t:ty) => {
        /// More numbers alive across a call than the FPU has registers that survive one, and all
        /// of them only stored afterwards.
        #[inline(never)]
        fn $name(out: &mut [$t; 10], more: &mut [Vec<u8>; 2], x: &[$t; 9]) {
            let k = x[8] * x[8];
            let y = [x[0] * k, x[1] * k, x[2] * k, x[3] * k, x[4] * k, x[5] * k, x[6] * k, x[7] * k];
            more[0].fill(1);
            out[8] = k;
            more[1].fill(2);
            out[..8].copy_from_slice(&y);
            out[9] = more[0][0] as $t + more[1][0] as $t;
        }
    };
}
kept!(keep32, f32);
kept!(keep64, f64);

/// Floating-point numbers kept over a call (GCC saves and reads them wrongly without a flag).
fn float_kept(v: &mut Values) {
    let mut r = Random(16);
    let mut more = [vec![0; 40], vec![0; 40]];
    for _ in 0..50 {
        let x: [f64; 9] = std::array::from_fn(|_| (r.next() >> 40) as f64 / 1000.0);
        let (mut a, mut b) = ([0.0; 10], [0.0; 10]);
        keep32(&mut a, &mut more, black_box(&x.map(|x| x as f32)));
        keep64(&mut b, &mut more, black_box(&x));
        a.into_iter().for_each(|x| v.f32(x));
        b.into_iter().for_each(|x| v.f64(x));
    }
}

fn float_text(v: &mut Values) {
    let mut r = Random(7);
    for _ in 0..100 {
        let x = odd_f64(&mut r);
        let y = x as f32;
        let texts = [
            format!("{x}"),
            format!("{x:?}"),
            format!("{x:.3}"),
            format!("{x:e}"),
            format!("{x:12.1}|{x:<12.0}|{x:+}"),
            format!("{y}"),
            format!("{y:?}"),
            format!("{y:.2}"),
        ];
        for t in &texts {
            v.text(t);
        }
        v.f64(texts[0].parse().unwrap());
        v.f64(texts[3].parse().unwrap());
        v.f32(texts[5].parse().unwrap());
    }
    for t in ["3.14159265358979", "1e23", "2.2250738585072014e-308", "123456789012345678901234567890", "0.1e-5", "x", ""] {
        match t.parse::<f64>() {
            Ok(x) => v.f64(x),
            Err(e) => v.text(&e.to_string()),
        }
    }
}

fn text(v: &mut Values) {
    let mut r = Random(8);
    for _ in 0..200 {
        let x = r.mixed();
        v.text(&format!("{x} {} {:x} {:#b} {:08X} {:>10} {:<10} {:^10}", x as i64, x, x as u8, x as u32, x as i32, x as i16, x as u8));
        v.bits(x.to_string().parse().unwrap());
        v.text(&format!("{}", (x as u128) << 60));
    }
    let s = "Grüße, größter Übeltäter! 日本語 and plain words, words, words";
    v.text(&s.to_uppercase());
    v.text(&s.to_lowercase());
    v.text(&s.replace("words", "Wörter"));
    v.text(&s.chars().rev().collect::<String>());
    for w in s.split_whitespace() {
        v.text(w.trim_matches(|c: char| !c.is_alphanumeric()));
        v.bits(w.len() as u64 | (w.chars().count() as u64) << 32);
    }
    v.bits(s.find("plain").unwrap() as u64);
    v.bits(s.rfind("words").unwrap() as u64);
    v.text(&format!("{:?} {:#?}", Some(("a\n\"", 'ß', [1u8, 2])), BTreeMap::from([(1, "x")])));
    v.text(&String::from_utf8_lossy(&[72, 105, 0xff, 0xc3, 0xa9]));
    v.text(&format!("{:?}", "x1y22z".split(|c: char| c.is_ascii_digit()).collect::<Vec<_>>()));
    v.text(&format!("{:?} {:?}", "300".parse::<u8>(), "-7".parse::<i8>()));
}

/// Copies of all lengths and offsets, also overlapping, and comparisons.
fn memory(v: &mut Values) {
    let mut a: Vec<u8> = (0..300u32).map(|i| (i * 7 + i / 5) as u8).collect();
    let mut b = vec![0u8; 300];
    for n in black_box(0..70usize) {
        for (from, to) in [(0, 0), (1, 0), (0, 1), (3, 2), (2, 7), (5, 5)] {
            b.fill(n as u8);
            b[to..to + n].copy_from_slice(&a[from..from + n]);
            v.bits(b.iter().fold(0u64, |h, x| h.wrapping_mul(31).wrapping_add(*x as u64)));
            v.bits((b[to..to + n] == a[from..from + n]) as u64);
            v.bits(a[from..from + n + 1].cmp(&b[to..to + n + 1]) as u8 as u64);
        }
    }
    let mut r = Random(9);
    for _ in 0..200 {
        let x = r.next() as u32 as usize;
        let (from, to, n) = (x % 150, (x >> 8) % 150, (x >> 16) % 150);
        a.copy_within(from..from + n, to);
        v.bits(a.iter().fold(0u64, |h, x| h.wrapping_mul(31).wrapping_add(*x as u64)));
    }
    let mut d: VecDeque<u32> = (0..50).collect();
    for i in 0..200 {
        d.rotate_left(i % 7);
        let x = d.pop_front().unwrap();
        d.push_back(x * 3 + i as u32);
    }
    d.iter().for_each(|x| v.bits(*x as u64));
}

#[inline(never)]
fn many(a: u8, b: i16, c: u32, d: u64, e: f32, f: f64, g: bool, h: char, i: &str, j: u128, k: [u8; 3], l: (u16, u32), m: i64, n: i8, o: Option<u8>, p: f32) -> (u64, f64, [u8; 3]) {
    let x = a as u64 + b as u64 + c as u64 + d + g as u64 + h as u64 + i.len() as u64 + j as u64 + (j >> 64) as u64;
    (x ^ l.0 as u64 ^ l.1 as u64 ^ m as u64 ^ n as u64 ^ o.unwrap_or(9) as u64, e as f64 * f + p as f64, [k[2], k[0], k[1]])
}

fn calls(v: &mut Values) {
    let mut r = Random(10);
    let mut fs: Vec<Box<dyn FnMut(u64) -> u64>> = vec![];
    for i in 0..20 {
        let x = black_box(r.next());
        let mut sum = 0;
        fs.push(match i % 3 {
            0 => Box::new(move |y| x ^ y),
            1 => Box::new(move |y| {
                sum += y;
                sum.wrapping_mul(x)
            }),
            _ => Box::new(u64::swap_bytes),
        });
        let o = if x & 1 == 0 { None } else { Some(x as u8) };
        let q = many(x as u8, x as i16, x as u32, x, i as f32, 0.25, x & 2 != 0, 'ß', "text", (x as u128) << 50, [1, 2, x as u8], (x as u16, x as u32), x as i64, x as i8, o, 1.5);
        v.bits(q.0);
        v.f64(q.1);
        q.2.iter().for_each(|x| v.bits(*x as u64));
    }
    for i in 0..5 {
        for f in &mut fs {
            v.bits(f(i));
        }
    }
    fn ackermann(m: u32, n: u32) -> u32 {
        match (m, n) {
            (0, n) => n + 1,
            (m, 0) => ackermann(m - 1, 1),
            (m, n) => ackermann(m - 1, ackermann(m, n - 1)),
        }
    }
    v.bits(ackermann(black_box(2), black_box(200)) as u64);
}

trait Shape {
    fn area(&self) -> f64;
    fn name(&self) -> String {
        "shape".into()
    }
}
struct Square(f64);
struct Circle {
    r: f32,
    drops: Rc<std::cell::Cell<u32>>,
}
impl Shape for Square {
    fn area(&self) -> f64 {
        self.0 * self.0
    }
    fn name(&self) -> String {
        format!("square {}", self.0)
    }
}
impl Shape for Circle {
    fn area(&self) -> f64 {
        (self.r * self.r) as f64 * std::f64::consts::PI
    }
}
impl Drop for Circle {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

fn dynamic(v: &mut Values) {
    let drops = Rc::new(std::cell::Cell::new(0));
    let shapes: Vec<Box<dyn Shape>> = (0..10)
        .map(|i| match i % 2 {
            0 => Box::new(Square(i as f64 / 3.0)) as Box<dyn Shape>,
            _ => Box::new(Circle { r: i as f32, drops: drops.clone() }),
        })
        .collect();
    for s in &shapes {
        v.f64(s.area());
        v.text(&s.name());
    }
    drop(shapes);
    v.bits(drops.get() as u64);
    v.bits(Rc::strong_count(&drops) as u64);
    let any: Vec<Box<dyn std::any::Any>> = vec![Box::new(5u32), Box::new("five")];
    v.bits(any.iter().filter_map(|a| a.downcast_ref::<u32>()).sum::<u32>() as u64);
    let words: Vec<Arc<str>> = "a b c".split(' ').map(Arc::from).collect();
    v.text(&words.iter().cycle().take(10).map(|w| &**w).collect::<Vec<_>>().concat());
}

fn sort(v: &mut Values) {
    let mut r = Random(11);
    for n in [0, 1, 2, 5, 20, 21, 100, 3000] {
        let mut a: Vec<u32> = (0..n).map(|_| r.next() as u32 % 1000).collect();
        let mut b: Vec<(u16, f64)> = (0..n).map(|i| (i as u16, (r.next() % 100) as f64 / 8.0)).collect();
        let mut c: Vec<String> = a.iter().map(|x| format!("{x:03}")).collect();
        a.sort_unstable();
        b.sort_by(|x, y| y.1.total_cmp(&x.1));
        c.sort();
        a.iter().for_each(|x| v.bits(*x as u64));
        b.iter().for_each(|x| v.bits(x.0 as u64));
        c.iter().for_each(|x| v.text(x));
        v.bits(a.binary_search(&500).map_or(1, |_| 2));
        a.dedup();
        v.bits(a.len() as u64);
    }
    let mut h: BinaryHeap<u64> = (0..200).map(|_| r.next()).collect();
    while let Some(x) = h.pop() {
        v.bits(x);
    }
}

fn maps(v: &mut Values) {
    let mut r = Random(12);
    let mut m: FixedMap<u32, u64> = FixedMap::default();
    let mut t: BTreeMap<String, u32> = BTreeMap::new();
    let mut s: BTreeSet<(i16, u8)> = BTreeSet::new();
    for i in 0..4000u32 {
        let k = r.next() as u32 % 700;
        match i % 5 {
            0 => drop(m.remove(&k)),
            _ => *m.entry(k).or_default() += i as u64,
        }
        if i % 4 == 0 {
            *t.entry(format!("key {}", k % 90)).or_insert(0) += k;
            s.insert((k as i16 - 300, i as u8));
        }
        if i % 9 == 0 {
            t.remove(&format!("key {}", k % 70));
            s.pop_first();
        }
    }
    v.bits(m.len() as u64);
    // The order of a map with this hasher is the same on machines with 32-bit words, not on all.
    let mut all: Vec<_> = m.into_iter().collect();
    all.sort_unstable();
    all.iter().for_each(|x| v.bits(x.1 << 10 ^ x.0 as u64));
    t.iter().for_each(|(k, x)| v.text(&format!("{k}={x}")));
    t.range("key 3".to_string()..).take(5).for_each(|x| v.text(x.0));
    s.iter().for_each(|x| v.bits(x.0 as u64 ^ (x.1 as u64) << 20));
}

fn atomics(v: &mut Values) {
    macro_rules! each {
        ($($t:ident $n:ty),*) => {$({
            let a = $t::new(black_box(100));
            let mut r = Random(13);
            for _ in 0..50 {
                let x = r.next() as $n;
                v.bits(a.fetch_add(x, Ordering::SeqCst) as u64);
                v.bits(a.fetch_sub(x / 3, Ordering::AcqRel) as u64);
                v.bits(a.fetch_xor(x, Ordering::Relaxed) as u64);
                v.bits(a.fetch_and(x | 0x55, Ordering::SeqCst) as u64);
                v.bits(a.fetch_or(x & 0x33, Ordering::SeqCst) as u64);
                v.bits(a.fetch_max(x, Ordering::SeqCst) as u64);
                v.bits(a.fetch_min(x, Ordering::SeqCst) as u64);
                v.bits(a.swap(x ^ 5, Ordering::SeqCst) as u64);
                v.bits(a.compare_exchange(x ^ 5, 77, Ordering::SeqCst, Ordering::Relaxed).is_ok() as u64);
                v.bits(a.compare_exchange(x, 78, Ordering::SeqCst, Ordering::Relaxed).unwrap_or_else(|x| x) as u64);
                a.store(x, Ordering::Release);
                v.bits(a.load(Ordering::Acquire) as u64);
            }
        })*};
    }
    each!(AtomicU8 u8, AtomicI8 i8, AtomicU16 u16, AtomicI16 i16, AtomicU32 u32, AtomicI32 i32, AtomicU64 u64, AtomicI64 i64);
    let b = AtomicBool::new(false);
    v.bits(b.swap(true, Ordering::SeqCst) as u64 | (b.fetch_not(Ordering::SeqCst) as u64) << 1);
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
struct Mixed {
    a: u8,
    b: u64,
    c: u16,
    d: f64,
    e: [u16; 3],
    f: bool,
    g: Option<std::num::NonZeroU32>,
}
#[derive(Clone, Debug)]
enum Kind {
    Empty,
    One(u8),
    Two { x: i64, y: String },
    Boxed(Box<Kind>),
}

fn structs(v: &mut Values) {
    #[inline(never)]
    fn change(mut m: Mixed, n: u64) -> Mixed {
        m.a = m.a.wrapping_add(n as u8);
        m.b ^= n << 32 | n;
        m.c = m.c.rotate_left(3) ^ n as u16;
        m.d += n as f64 / 2.0;
        m.e.rotate_left(1);
        m.e[0] ^= n as u16;
        m.f = !m.f;
        m.g = std::num::NonZeroU32::new(n as u32 % 3);
        m
    }
    #[inline(never)]
    fn next(k: Kind, n: u64) -> Kind {
        match k {
            Kind::Empty => Kind::One(n as u8),
            Kind::One(x) => Kind::Two { x: -(x as i64) - n as i64, y: format!("<{x}>") },
            Kind::Two { x, y } if y.len() < 20 => Kind::Two { x: x * 3, y: y + "-" },
            k @ Kind::Two { .. } => Kind::Boxed(Box::new(k)),
            Kind::Boxed(b) => match *b {
                Kind::Two { x, .. } if x % 2 == 0 => Kind::Empty,
                k => Kind::Boxed(Box::new(next(k, n))),
            },
        }
    }
    let mut m = Mixed::default();
    let mut k = Kind::Empty;
    for i in 0..60 {
        m = change(m, black_box(i * 0x1234_5677));
        k = next(k, i);
        v.text(&format!("{m:?}"));
        v.text(&format!("{k:?}"));
        v.bits((m == Mixed::default()) as u64);
    }
}

/// SHA-256, written out: shifts, additions and big-endian words.
fn sha(v: &mut Values) {
    let mut k = [0u32; 64];
    let (mut n, mut found) = (2u32, 0);
    while found < 64 {
        if (2..n).take_while(|d| d * d <= n).all(|d| n % d != 0) {
            // First 32 bits of the fraction of the cube root, in integers.
            let want = (n as u128) << 96;
            let mut root = 0u128;
            for bit in (0..36).rev() {
                let t = root | 1 << bit;
                if t * t * t <= want {
                    root = t;
                }
            }
            k[found] = root as u32;
            found += 1;
        }
        n += 1;
    }
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut data = b"abc".to_vec();
    let bits = data.len() as u64 * 8;
    data.push(0x80);
    data.resize(56, 0);
    data.extend(bits.to_be_bytes());
    let mut w = [0u32; 64];
    for (w, d) in w.iter_mut().zip(data.chunks(4)) {
        *w = u32::from_be_bytes(d.try_into().unwrap());
    }
    for i in 16..64 {
        let a = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let b = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16].wrapping_add(a).wrapping_add(w[i - 7]).wrapping_add(b);
    }
    let mut s = h;
    for i in 0..64 {
        let a = s[4].rotate_right(6) ^ s[4].rotate_right(11) ^ s[4].rotate_right(25);
        let ch = s[4] & s[5] ^ !s[4] & s[6];
        let t = s[7].wrapping_add(a).wrapping_add(ch).wrapping_add(k[i]).wrapping_add(w[i]);
        let b = s[0].rotate_right(2) ^ s[0].rotate_right(13) ^ s[0].rotate_right(22);
        let maj = s[0] & s[1] ^ s[0] & s[2] ^ s[1] & s[2];
        s.rotate_right(1);
        s[4] = s[4].wrapping_add(t);
        s[0] = t.wrapping_add(b).wrapping_add(maj);
    }
    let mut out = String::new();
    for (h, s) in h.iter_mut().zip(s) {
        *h = h.wrapping_add(s);
        out += &format!("{h:08x}");
    }
    assert_eq!(out, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    v.text(&out);
}
