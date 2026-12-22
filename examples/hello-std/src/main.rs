//! An ordinary Rust program; nothing in it knows of AmigaOS.
use std::collections::HashMap;

fn main() -> std::io::Result<()> {
    println!("Hello from Rust with std on {}!", std::env::consts::OS);
    println!("arguments: {:?}", std::env::args().collect::<Vec<_>>());
    println!("directory: {}", std::env::current_dir()?.display());

    let mut count = HashMap::new();
    for word in "the cat and the dog and the bird".split(' ') {
        *count.entry(word).or_insert(0) += 1;
    }
    let mut count: Vec<_> = count.into_iter().collect();
    count.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    println!("words: {count:?}");
    Ok(())
}
