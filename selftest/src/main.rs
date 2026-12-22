//! Checks the whole way from Rust source to a running program.
//!
//! Every group computes many values. A hash of them must be the same on the host, where
//! `selftest --write FILE` has made `expected.txt`, and on the Amiga. `selftest --dump GROUP`
//! prints the single values, so that two dumps can be compared.
//!
//! Ends by itself: 0 if everything is right, 10 if not.
mod compare;
mod system;

use std::hash::{BuildHasherDefault, DefaultHasher};
use std::time::Instant;

pub type FixedMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<DefaultHasher>>;

/// Collects the values of a group.
pub struct Values {
    hash: u64,
    count: u32,
    dump: bool,
}
impl Values {
    pub fn bits(&mut self, x: u64) {
        // FNV-1a over the bytes
        for b in x.to_le_bytes() {
            self.hash = (self.hash ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
        self.count += 1;
        if self.dump {
            println!("{}: {x:016x}", self.count);
        }
    }
    pub fn text(&mut self, s: &str) {
        for b in s.bytes() {
            self.hash = (self.hash ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
        self.count += 1;
        if self.dump {
            println!("{}: {s}", self.count);
        }
    }
    /// Which NaN comes out is up to the processor.
    pub fn f64(&mut self, x: f64) {
        self.bits(if x.is_nan() { 0x7ff8 << 48 } else { x.to_bits() });
    }
    pub fn f32(&mut self, x: f32) {
        self.bits(if x.is_nan() { 0x7fc0_0000 } else { x.to_bits() as u64 });
    }
}

/// Always the same random numbers.
pub struct Random(pub u64);
impl Random {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Often a value at a border, with few or many bits.
    pub fn mixed(&mut self) -> u64 {
        let x = self.next();
        match x % 8 {
            0 => (x >> 8) % 5,
            1 => 0u64.wrapping_sub((x >> 8) % 5),
            2 => 1 << ((x >> 8) % 64),
            3 => (1u64 << ((x >> 8) % 64)).wrapping_sub(1),
            _ => self.next() >> ((x >> 8) % 64),
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let expected = include_str!("../expected.txt");
    let mut written = String::new();
    let (mut good, mut bad) = (0, 0);
    let dump = args.first().is_some_and(|a| a == "--dump").then(|| args[1].as_str());
    let write = args.first().is_some_and(|a| a == "--write");
    let start = Instant::now();

    for (name, f) in compare::GROUPS {
        if dump.is_some_and(|d| d != *name) {
            continue;
        }
        let mut v = Values { hash: 0xcbf2_9ce4_8422_2325, count: 0, dump: dump.is_some() };
        let t = Instant::now();
        f(&mut v);
        let line = format!("{name} {} {:016x}", v.count, v.hash);
        written += &line;
        written.push('\n');
        if write || dump.is_some() {
            continue;
        }
        let ms = t.elapsed().as_millis();
        if expected.lines().any(|l| l == line) {
            good += 1;
            println!("ok     {name}: {} values, {ms} ms", v.count);
        } else {
            bad += 1;
            println!("WRONG  {name}: {} values, {ms} ms, hash {:016x}", v.count, v.hash);
        }
    }
    if write {
        std::fs::write(&args[1], written).unwrap();
        return;
    }
    if dump.is_some() {
        return;
    }
    for (name, f) in system::CHECKS {
        let t = Instant::now();
        let result = f();
        let ms = t.elapsed().as_millis();
        match result {
            Ok(()) => {
                good += 1;
                println!("ok     {name}, {ms} ms");
            }
            Err(e) => {
                bad += 1;
                println!("WRONG  {name}: {e}");
            }
        }
    }
    println!("{good} right, {bad} wrong, {:.1} s", start.elapsed().as_secs_f32());
    if bad > 0 {
        std::process::exit(10);
    }
}
