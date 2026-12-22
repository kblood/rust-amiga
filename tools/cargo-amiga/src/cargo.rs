//! `cargo amiga build`, `cargo amiga run`, ...: cargo with everything AmigaOS needs.
//!
//! Adds the AmigaOS modules to a copy of the Rust library sources (the toolchain stays as it is),
//! names target and linker, and passes the rest on.
mod files;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const HELP: &str = "cargo amiga: cargo for AmigaOS on 68k processors.
  cargo +nightly amiga build --release      any command of cargo that compiles, with its options
  cargo +nightly amiga run --release -- a b  runs the program in the emulator vamos
  cargo +nightly amiga std                   only prepares the library sources and tells where
Environment: AMIGA_GCC = the m68k ELF GCC to use; AMIGA_VAMOS = vamos, if it is not on the PATH;
AMIGA_VAMOS_FLAGS = more options for it; AMIGA_LD_FLAGS = options for the linker, see `amiga-ld --help`.";

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_tree(&e.path(), &target)?;
        } else {
            std::fs::copy(e.path(), &target)?;
        }
    }
    Ok(())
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

fn rustc(args: &[&str]) -> Result<String, String> {
    let rustc = std::env::var_os("RUSTC").unwrap_or("rustc".into());
    let o = Command::new(rustc).args(args).output().map_err(|e| format!("cannot run rustc: {e}"))?;
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// Folder with `library/` and the target description.
fn prepare() -> Result<PathBuf, String> {
    let version = rustc(&["-V"])?;
    if !version.contains("nightly") {
        return Err(format!("this is {version}, but a nightly Rust is needed: cargo +nightly amiga ..."));
    }
    let sources = Path::new(&rustc(&["--print", "sysroot"])?).join("lib/rustlib/src/rust/library");
    if !sources.join("std/src/lib.rs").exists() {
        return Err("the library sources are missing: rustup component add rust-src llvm-tools".into());
    }
    let home = match std::env::var_os("AMIGA_HOME") {
        Some(h) => PathBuf::from(h),
        None => {
            let cargo = std::env::var_os("CARGO_HOME").map(PathBuf::from);
            cargo.or_else(|| Some(std::env::home_dir()?.join(".cargo"))).ok_or("set AMIGA_HOME")?.join("amiga")
        }
    };
    let name: String = version.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' { c } else { '-' }).collect();
    let home = home.join(name.trim_matches('-'));
    let library = home.join("library");
    if !home.join("copied").exists() {
        eprintln!("cargo-amiga: copying the Rust library sources to {}", home.display());
        copy_tree(&sources, &library).map_err(|e| format!("{}: {e}", library.display()))?;
        write(&home.join("copied"), "")?;
    }
    for (place, text) in files::FILES {
        write(&library.join(place), &text.replace("\r\n", "\n"))?;
    }
    let patches = files::PATCHES.replace("\r\n", "\n");
    let edits = edits(&patches);
    let mut done: Vec<&str> = vec![];
    for (name, ..) in &edits {
        if done.contains(name) {
            continue;
        }
        done.push(name);
        let source = sources.join(name);
        let text = std::fs::read_to_string(&source).map_err(|e| format!("{}: {e}", source.display()))?;
        let mut text = text.replace("\r\n", "\n");
        for (_, old, new) in edits.iter().filter(|e| e.0 == *name) {
            match text.matches(old).count() {
                1 => text = text.replacen(old, new, 1),
                n => return Err(format!("{name} has this {n} times instead of once. {version} is too old or too new:\n{old}")),
            }
        }
        write(&library.join(name), &text)?;
    }
    write(&home.join("m68k-amigaos.json"), files::TARGET)?;
    Ok(home)
}

fn build(mut args: Vec<String>) -> Result<i32, String> {
    let home = prepare()?;
    if args[0] == "std" {
        println!("{}", home.display());
        return Ok(0);
    }
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let linker = me.with_file_name(format!("amiga-ld{}", std::env::consts::EXE_SUFFIX));
    if !linker.exists() {
        return Err(format!("{} is missing", linker.display()));
    }
    let cargo = std::env::var_os("CARGO").unwrap_or("cargo".into());
    let command = args.remove(0);
    let mut c = Command::new(cargo);
    c.arg(command);
    c.arg("--target").arg(home.join("m68k-amigaos.json"));
    c.args(["-Zjson-target-spec", "-Zbuild-std=std,panic_abort", "-Zbuild-std-features=compiler-builtins-mem"]);
    c.args(args);
    c.env("__CARGO_TESTS_ONLY_SRC_ROOT", &home);
    c.env("CARGO_TARGET_M68K_AMIGAOS_LINKER", linker);
    if std::env::var_os("CARGO_TARGET_M68K_AMIGAOS_RUNNER").is_none() {
        // As cargo wants it: one string, split at blanks unless given as a list.
        c.env("CARGO_TARGET_M68K_AMIGAOS_RUNNER", format!("{} amiga vamos", me.display()));
    }
    c.status().map_err(|e| format!("cannot run cargo: {e}")).map(|s| s.code().unwrap_or(1))
}

/// Runs a program in vamos: its folder is `prog:`, the current folder `work:` and also `T:`.
fn vamos(args: Vec<String>) -> Result<i32, String> {
    let exe = std::fs::canonicalize(&args[0]).map_err(|e| format!("{}: {e}", args[0]))?;
    let plain = |p: &Path| p.display().to_string().trim_start_matches(r"\\?\").replace('\\', "/");
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let mut c = Command::new(std::env::var_os("AMIGA_VAMOS").unwrap_or("vamos".into()));
    c.args(["-C", "68040", "-m", "65536", "-H", "disable"]);
    c.arg("-V").arg(format!("prog:{}", plain(exe.parent().unwrap())));
    c.arg("-V").arg(format!("work:{}", plain(&here)));
    c.args(["-a", "t:work:", "--cwd", "work:"]);
    c.args(std::env::var("AMIGA_VAMOS_FLAGS").unwrap_or_default().split_whitespace());
    c.arg("--").arg(format!("prog:{}", exe.file_name().unwrap().to_string_lossy())).args(&args[1..]);
    c.status().map_err(|e| format!("cannot run vamos (pip install amitools[vamos]): {e}")).map(|s| s.code().unwrap_or(1))
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "amiga") {
        args.remove(0); // cargo passes the name of the command
    }
    let result = match args.first().map(String::as_str) {
        None | Some("help" | "-h" | "--help") => {
            println!("{HELP}");
            Ok(0)
        }
        Some("vamos") if args.len() > 1 => vamos(args.split_off(1)),
        _ => build(args),
    };
    match result {
        Ok(code) => ExitCode::from(code.clamp(0, 255) as u8),
        Err(e) => {
            eprintln!("cargo-amiga: {e}");
            ExitCode::FAILURE
        }
    }
}
