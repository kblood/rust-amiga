//! The smallest program, without `std`.
#![no_std]
#![no_main]
extern crate alloc;
use alloc::{vec, vec::Vec};
use amiga::println;

amiga::main!(main);

fn main() {
    println!("Hello from Rust on AmigaOS!");
    for (i, a) in amiga::args().enumerate() {
        println!("argument {i}: {a:?}");
    }
    let mut v: Vec<u32> = vec![5, 3, 9, 1];
    v.push(7);
    v.sort();
    println!("sorted {v:?}, half of the sum is {:.2}", v.iter().sum::<u32>() as f64 / 2.0);
}
