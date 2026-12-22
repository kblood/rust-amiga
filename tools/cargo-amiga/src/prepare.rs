//! The library sources with the AmigaOS modules, and the target description.
use crate::files;
use crate::tools::Tools;
use std::path::{Path, PathBuf};

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    fn list(from: &Path, to: &Path, files: &mut Vec<(PathBuf, PathBuf)>) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            let target = to.join(e.file_name());
            if e.file_type()?.is_dir() {
                list(&e.path(), &target, files)?;
            } else {
                files.push((e.path(), target));
            }
        }
        Ok(())
    }
    let mut files = vec![];
    list(from, to, &mut files)?;
    // Thousands of small files: most of the time goes into waiting for the disk.
    std::thread::scope(|s| {
        let parts: Vec<_> = files.chunks(files.len() / 12 + 1).collect();
        let all: Vec<_> = parts
            .into_iter()
            .map(|part| s.spawn(move || part.iter().try_for_each(|(from, to)| std::fs::copy(from, to).map(drop))))
            .collect();
        all.into_iter().try_for_each(|t| t.join().unwrap())
    })
}

/// Writes only what differs, so that cargo does not build `std` each time.
fn write(path: &Path, text: &str) -> Result<(), String> {
    if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(());
    }
    let dir = path.parent().unwrap();
    std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(path, text))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// File, text to find, replacement.
fn edits(patches: &str) -> Vec<(&str, &str, &str)> {
    patches
        .split("\n@@ ")
        .skip(1)
        .map(|block| {
            let (file, rest) = block.split_once('\n').expect("a file name");
            let (old, new) = rest.split_once("\n====\n").expect("====");
            (file.trim(), old, new.trim_end_matches('\n'))
        })
        .collect()
}

/// The library's own Cargo.lock as exact versions in one of its packages, for a system that does not exist: nothing of it
/// is compiled. Cargo does not look into that file if `resolver.lockfile-path` names another one, and would take
/// the newest crates instead, which may not fit.
fn pins(lock: &str) -> String {
    let lock = lock.replace("\r\n", "\n");
    let value = |p: &str, key: &str| p.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(" = \"")?.strip_suffix('"').map(String::from));
    let mut out = String::from("\n[target.'cfg(any())'.dependencies]\n");
    let mut last = String::new();
    for p in lock.split("[[package]]\n").filter(|p| p.contains("\nsource = \"registry+")) {
        let (Some(name), Some(version)) = (value(p, "name"), value(p, "version")) else { continue };
        let version = version.split('+').next().unwrap_or(&version);
        // A second version of the same crate needs a name of its own.
        let key = if name == last { format!("{name}-{}", version.replace('.', "-")) } else { name.clone() };
        out += &format!("{key} = {{ package = {name:?}, version = \"={version}\", default-features = false }}\n");
        last = name;
    }
    out
}

/// Folder with `library/` and the target description.
pub fn prepare(tools: &Tools) -> Result<PathBuf, String> {
    let (version, sources) = (&tools.version, &tools.sources);
    let home = crate::tools::home()?;
    let name: String = version.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' { c } else { '-' }).collect();
    // One folder for each version of these tools too: two of them would undo each other's changes.
    let patches = files::PATCHES.replace("\r\n", "\n");
    let read = |name: &str| std::fs::read_to_string(sources.join(name)).map_err(|e| format!("{}: {e}", sources.join(name).display()));
    let pins = pins(&read("Cargo.lock")?);
    let mut sum = 0xcbf29ce484222325u64;
    for b in files::FILES.iter().flat_map(|(_, text)| text.bytes()).filter(|b| *b != b'\r').chain(patches.bytes()).chain(pins.bytes()) {
        sum = (sum ^ b as u64).wrapping_mul(0x100000001b3);
    }
    let home = home.join(format!("{}-{:08x}", name.trim_matches('-'), sum >> 32));
    let library = home.join("library");
    if !home.join("copied").exists() {
        eprintln!("cargo-amiga: copying the Rust library sources to {}", home.display());
        copy_tree(&sources, &library).map_err(|e| format!("{}: {e}", library.display()))?;
        write(&home.join("copied"), "")?;
    }
    for (place, text) in files::FILES {
        // The runtime files are also part of the `amiga` crate, which exports its macros.
        write(&library.join(place), &text.replace("\r\n", "\n").replace("#[macro_export]\n", ""))?;
    }
    write(&library.join("sysroot/Cargo.toml"), &(read("sysroot/Cargo.toml")?.replace("\r\n", "\n") + &pins))?;
    let edits = edits(&patches);
    let mut done: Vec<&str> = vec![];
    for (name, ..) in &edits {
        if done.contains(name) {
            continue;
        }
        done.push(name);
        let mut text = read(name)?.replace("\r\n", "\n");
        for (_, old, new) in edits.iter().filter(|e| e.0 == *name) {
            match text.matches(old).count() {
                1 => text = text.replacen(old, new, 1),
                n => {
                    return Err(format!(
                        "{version} does not fit this version of cargo-amiga; it was made for {}.\n\
                         `cargo amiga setup` installs that one beside yours.\n\
                         ({name} has this {n} times instead of once:\n{old})",
                        crate::tools::TOOLCHAIN
                    ));
                }
            }
        }
        write(&library.join(name), &text)?;
    }
    // cargo does not look for changes in the library, but it does in the target description. A
    // checksum there makes it build `std` anew after an update of these tools.
    let sum = format!("{{\n  \"metadata\": {{ \"description\": \"AmigaOS on 68k, library files {sum:016x}\" }},");
    write(&home.join("m68k-amigaos.json"), &files::TARGET.replacen('{', &sum, 1))?;
    Ok(home)
}


#[test]
fn each_crate_of_the_library_keeps_its_version() {
    let p = |name: &str, version: &str| format!("[[package]]\nname = {name:?}\nversion = {version:?}\nsource = \"registry+x\"\n\n");
    let lock = format!("version = 4\n\n[[package]]\nname = \"std\"\nversion = \"0.0.0\"\n\n{}{}{}", p("a", "1.0.4"), p("b", "0.1.0+x-2"), p("b", "0.2.0"));
    let all: Vec<_> = pins(&lock).lines().skip(2).map(String::from).collect();
    let pin = |key: &str, name: &str, v: &str| format!("{key} = {{ package = \"{name}\", version = \"={v}\", default-features = false }}");
    assert_eq!(all, [pin("a", "a", "1.0.4"), pin("b", "b", "0.1.0"), pin("b-0-2-0", "b", "0.2.0")]);
}
