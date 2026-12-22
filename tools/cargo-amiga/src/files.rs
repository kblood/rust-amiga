//! The files `cargo amiga` adds to the Rust library sources. Checked by a test to be complete.
pub const TARGET: &str = include_str!("../../../targets/m68k-amigaos.json");
pub const PATCHES: &str = include_str!("../../../std/patches.txt");
/// Place in the `library` folder, and text.
pub const FILES: &[(&str, &str)] = &[
    ("std/src/sys/alloc/amigaos.rs", include_str!("../../../std/files/std/src/sys/alloc/amigaos.rs")),
    ("std/src/sys/args/amigaos.rs", include_str!("../../../std/files/std/src/sys/args/amigaos.rs")),
    ("std/src/sys/env/amigaos.rs", include_str!("../../../std/files/std/src/sys/env/amigaos.rs")),
    ("std/src/sys/fs/amigaos.rs", include_str!("../../../std/files/std/src/sys/fs/amigaos.rs")),
    ("std/src/sys/io/error/amigaos.rs", include_str!("../../../std/files/std/src/sys/io/error/amigaos.rs")),
    ("std/src/sys/pal/amigaos/mod.rs", include_str!("../../../std/files/std/src/sys/pal/amigaos/mod.rs")),
    ("std/src/sys/pal/amigaos/rt/clock.rs", include_str!("../../../crates/amiga/src/rt/clock.rs")),
    ("std/src/sys/pal/amigaos/rt/console.rs", include_str!("../../../crates/amiga/src/rt/console.rs")),
    ("std/src/sys/pal/amigaos/rt/heap.rs", include_str!("../../../crates/amiga/src/rt/heap.rs")),
    ("std/src/sys/pal/amigaos/rt/mem.rs", include_str!("../../../crates/amiga/src/rt/mem.rs")),
    ("std/src/sys/pal/amigaos/rt/mod.rs", include_str!("../../../crates/amiga/src/rt/mod.rs")),
    ("std/src/sys/pal/amigaos/rt/os.rs", include_str!("../../../crates/amiga/src/rt/os.rs")),
    ("std/src/sys/pal/amigaos/rt/own.rs", include_str!("../../../crates/amiga/src/rt/own.rs")),
    ("std/src/sys/pal/amigaos/rt/start.rs", include_str!("../../../crates/amiga/src/rt/start.rs")),
    ("std/src/sys/pal/amigaos/rt/task.rs", include_str!("../../../crates/amiga/src/rt/task.rs")),
    ("std/src/sys/path/amigaos.rs", include_str!("../../../std/files/std/src/sys/path/amigaos.rs")),
    ("std/src/sys/paths/amigaos.rs", include_str!("../../../std/files/std/src/sys/paths/amigaos.rs")),
    ("std/src/sys/random/amigaos.rs", include_str!("../../../std/files/std/src/sys/random/amigaos.rs")),
    ("std/src/sys/stdio/amigaos.rs", include_str!("../../../std/files/std/src/sys/stdio/amigaos.rs")),
    ("std/src/sys/sync/futex/amigaos.rs", include_str!("../../../std/files/std/src/sys/sync/futex/amigaos.rs")),
    ("std/src/sys/thread/amigaos.rs", include_str!("../../../std/files/std/src/sys/thread/amigaos.rs")),
    ("std/src/sys/thread_local/key/amigaos.rs", include_str!("../../../std/files/std/src/sys/thread_local/key/amigaos.rs")),
    ("std/src/sys/time/amigaos.rs", include_str!("../../../std/files/std/src/sys/time/amigaos.rs")),
];

#[test]
fn complete() {
    fn walk(dir: &std::path::Path, found: &mut usize) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() { walk(&p, found) } else { *found += 1 }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = 0;
    walk(&root.join("std/files"), &mut found);
    walk(&root.join("crates/amiga/src/rt"), &mut found);
    assert_eq!(found, FILES.len());
}
