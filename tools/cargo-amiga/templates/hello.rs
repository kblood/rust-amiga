use std::collections::BTreeMap;
use std::time::Instant;

fn main() {
    let start = Instant::now();
    let text = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    let text = if text.is_empty() { "Hello from Rust on the Amiga".into() } else { text };
    println!("{text}");

    let mut letters = BTreeMap::new();
    for c in text.to_lowercase().chars().filter(|c| c.is_alphabetic()) {
        *letters.entry(c).or_insert(0) += 1;
    }
    for (letter, n) in letters {
        println!("{letter} {}", "*".repeat(n));
    }
    println!("{} microseconds", start.elapsed().as_micros());
}
