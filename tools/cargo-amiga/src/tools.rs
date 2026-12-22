//! Finds Rust nightly with its library sources and LLVM tools, and GCC; `setup` installs what is missing.
use std::path::{Path, PathBuf};
use std::process::Command;

/// The nightly these tools were tested with.
pub const TOOLCHAIN: &str = "nightly-2026-12-22";

const GCC_URL: &str = "https://github.com/BartmanAbyss/vscode-amiga-debug/releases/download/1.8.2/amiga-debug-1.8.2.vsix";
const GCC_SHA256: &str = "c1e2b11175a5c5036d47eef095a21a616fbeb9f1a681364519c7910583d7ee3e";
const GCC_NAMES: [&str; 4] = ["m68k-amiga-elf-gcc", "m68k-elf-gcc", "m68k-unknown-elf-gcc", "m68k-linux-gnu-gcc"];
const EXE: &str = std::env::consts::EXE_SUFFIX;

pub struct Tools {
    pub cargo: PathBuf,
    pub rustc: PathBuf,
    /// What `rustc -V` prints.
    pub version: String,
    pub sources: PathBuf,
    pub llvm: PathBuf,
    pub gcc: PathBuf,
}

/// Where these tools keep their files.
pub fn home() -> Result<PathBuf, String> {
    if let Some(h) = std::env::var_os("AMIGA_HOME") {
        return Ok(h.into());
    }
    let cargo = std::env::var_os("CARGO_HOME").map(PathBuf::from);
    Ok(cargo.or_else(|| Some(std::env::home_dir()?.join(".cargo"))).ok_or("set AMIGA_HOME")?.join("amiga"))
}

pub fn output(program: impl AsRef<std::ffi::OsStr>, args: &[&str]) -> Option<String> {
    let o = Command::new(program).args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// cargo and rustc of a nightly: AMIGA_TOOLCHAIN, else the tested one, else the one in use, else any.
fn nightly() -> Option<(PathBuf, PathBuf, String)> {
    let list = output("rustup", &["toolchain", "list"]).unwrap_or_default();
    let names: Vec<&str> = list.lines().filter_map(|l| l.split_whitespace().next()).collect();
    let by_name = |name: &str| {
        let which = |tool| output("rustup", &["which", "--toolchain", name, tool]).map(PathBuf::from);
        let (cargo, rustc) = (which("cargo")?, which("rustc")?);
        let v = output(&rustc, &["-V"])?;
        Some((cargo, rustc, v))
    };
    if let Ok(name) = std::env::var("AMIGA_TOOLCHAIN") {
        return by_name(&name);
    }
    let find = |start: &str| names.iter().copied().find(|n| n.starts_with(start));
    if let Some(name) = find(TOOLCHAIN) {
        return by_name(name);
    }
    let rustc: PathBuf = std::env::var_os("RUSTC").unwrap_or("rustc".into()).into();
    if let Some(v) = output(&rustc, &["-V"]).filter(|v| v.contains("nightly") || v.contains("-dev")) {
        // Not rustup's stand-ins of the same names: those would obey a `rust-toolchain.toml` in a crate they compile.
        let bin = PathBuf::from(output(&rustc, &["--print", "sysroot"])?).join("bin");
        let real = |tool: &str, other: PathBuf| Some(bin.join(format!("{tool}{EXE}"))).filter(|p| p.exists()).unwrap_or(other);
        let cargo = std::env::var_os("CARGO").unwrap_or("cargo".into()).into();
        return Some((real("cargo", cargo), real("rustc", rustc), v));
    }
    by_name(find("nightly")?)
}

fn unpacked_gcc() -> Result<PathBuf, String> {
    Ok(home()?.join("gcc/bin").join(format!("{}{EXE}", GCC_NAMES[0])))
}

fn gcc() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("AMIGA_GCC") {
        return if output(&p, &["--version"]).is_some() { Ok(p.into()) } else { Err(format!("AMIGA_GCC names {}, which does not run", p.display())) };
    }
    let mine = unpacked_gcc()?;
    if mine.exists() {
        return Ok(mine);
    }
    GCC_NAMES.iter().find(|n| output(n, &["--version"]).is_some()).map(PathBuf::from).ok_or("no GCC for m68k".into())
}

/// One line for each thing needed: what it is, and what was found or what is wrong.
type Report = Vec<(&'static str, Result<String, String>)>;

fn look() -> (Option<Tools>, Report) {
    let mut report: Report = vec![];
    let (cargo, rustc, version) = match nightly() {
        Some((c, r, v)) => {
            report.push(("Rust nightly", Ok(v.clone())));
            (c, r, v)
        }
        None => {
            report.push(("Rust nightly", Err("none is installed".into())));
            Default::default()
        }
    };
    let root = output(&rustc, &["--print", "sysroot"]).map(PathBuf::from).unwrap_or_default();
    let host = output(&rustc, &["-vV"]).and_then(|v| v.lines().find_map(|l| l.strip_prefix("host: ").map(String::from))).unwrap_or_default();
    let part = |p: PathBuf, file: &str| if p.join(file).exists() { Ok(p.display().to_string()) } else { Err("missing in this nightly".to_string()) };
    let sources = root.join("lib/rustlib/src/rust/library");
    let llvm = root.join("lib/rustlib").join(host).join("bin");
    report.push(("Rust's library sources (rust-src)", part(sources.clone(), "std/src/lib.rs")));
    report.push(("LLVM's tools (llvm-tools)", part(llvm.clone(), &format!("opt{EXE}"))));
    let gcc = gcc();
    report.push(("GCC for m68k", gcc.as_ref().map(|p| p.display().to_string()).map_err(String::clone)));
    let good = report.iter().all(|r| r.1.is_ok());
    let tools = good.then(|| Tools { cargo, rustc, version, sources, llvm, gcc: gcc.unwrap() });
    (tools, report)
}

pub fn find() -> Result<Tools, String> {
    let (tools, report) = look();
    tools.ok_or_else(|| {
        let missing: Vec<String> = report.iter().filter_map(|(n, r)| Some(format!("  {n}: {}", r.as_ref().err()?))).collect();
        format!("something is missing:\n{}\n`cargo amiga setup` installs it.", missing.join("\n"))
    })
}

/// Prints the state of the tools; true if all are there.
pub fn doctor() -> bool {
    let (tools, report) = look();
    for (name, r) in &report {
        match r {
            Ok(t) => println!("ok       {name}: {t}"),
            Err(t) => println!("MISSING  {name}: {t}"),
        }
    }
    let vamos = std::env::var_os("AMIGA_VAMOS").unwrap_or("vamos".into());
    match output(&vamos, &["--help"]) {
        Some(_) => println!("ok       vamos, to try programs without an Amiga (not necessary)"),
        None => println!("-        vamos, to try programs without an Amiga (not necessary): pip install \"amitools[vamos]\""),
    }
    if let Some(t) = &tools {
        if !t.version.contains(tested()) {
            println!("note     tested with {TOOLCHAIN}; another nightly works as long as `cargo amiga std` finds no fault");
        }
    }
    tools.is_some()
}

/// The date `rustc -V` shows for [`TOOLCHAIN`]: that of the day before.
fn tested() -> &'static str {
    "2026-12-21"
}

fn step(program: &Path, args: &[&str]) -> Result<(), String> {
    println!("> {} {}", program.display(), args.join(" "));
    let s = Command::new(program).args(args).status().map_err(|e| format!("cannot run {}: {e}", program.display()))?;
    if s.success() { Ok(()) } else { Err(format!("{} failed ({s})", program.display())) }
}

fn sha256(file: &str) -> Option<String> {
    let o = if cfg!(windows) {
        output("certutil", &["-hashfile", file, "SHA256"])
    } else {
        output("sha256sum", &[file]).or_else(|| output("shasum", &["-a", "256", file]))
    }?;
    o.split_whitespace().map(|w| w.trim_start_matches('\\').to_lowercase()).find(|w| w.len() == 64 && w.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Downloads the GCC of vscode-amiga-debug, takes out the part for this system, throws the rest away.
fn get_gcc() -> Result<(), String> {
    let system = match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        "linux" if cfg!(target_arch = "x86_64") => "linux",
        _ => return Err("there is no ready GCC for this system: install an m68k-elf GCC 15 and name it in AMIGA_GCC".into()),
    };
    let text = |p: &Path| p.display().to_string().replace('\\', "/");
    let (home, e) = (home()?, |e: std::io::Error| format!("unpacking GCC: {e}"));
    let new = home.join("gcc.new");
    if new.exists() {
        std::fs::remove_dir_all(&new).map_err(e)?;
    }
    std::fs::create_dir_all(&new).map_err(e)?;
    let archive = new.join("amiga-debug.zip");
    println!("GCC for m68k is free software under the GPL 3; it comes ready built with vscode-amiga-debug (200 MB to download, 150 MB kept).");
    step(Path::new("curl"), &["-L", "--fail", "--progress-bar", "-o", &text(&archive), GCC_URL])?;
    match sha256(&text(&archive)) {
        Some(sum) if sum == GCC_SHA256 => {}
        Some(sum) => return Err(format!("{} has the checksum {sum}, not the expected one; nothing was unpacked", archive.display())),
        None => return Err("cannot compute the SHA-256 checksum of the download; nothing was unpacked".into()),
    }
    let part = format!("extension/bin/{system}/opt");
    if cfg!(target_os = "linux") {
        step(Path::new("unzip"), &["-q", &text(&archive), &format!("{part}/*"), "-d", &text(&new)])?;
    } else {
        // Windows and macOS bring a tar that reads zip files; an MSYS tar on the PATH does not.
        let tar = std::env::var_os("SystemRoot").map(|r| Path::new(&r).join("System32/tar.exe")).filter(|p| p.exists());
        step(&tar.unwrap_or("tar".into()), &["-xf", &text(&archive), "-C", &text(&new), &part])?;
    }
    let bin = new.join(&part);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for folder in ["bin", "libexec/gcc/m68k-amiga-elf/15.1.0", "m68k-amiga-elf/bin"] {
            for f in std::fs::read_dir(bin.join(folder)).map_err(e)?.flatten().filter(|f| f.path().is_file()) {
                std::fs::set_permissions(f.path(), std::fs::Permissions::from_mode(0o755)).map_err(e)?;
            }
        }
    }
    std::fs::rename(&bin, home.join("gcc")).map_err(e)?;
    std::fs::remove_dir_all(&new).map_err(e)
}

pub fn setup() -> Result<(), String> {
    let (tools, report) = look();
    let fits = tools.is_none_or(|t| crate::prepare::prepare(&t).is_ok());
    if !fits || report[..3].iter().any(|r| r.1.is_err()) {
        let args = ["toolchain", "install", TOOLCHAIN, "--no-self-update", "--profile", "minimal", "-c", "rust-src", "-c", "llvm-tools"];
        step(Path::new("rustup"), &args).map_err(|e| format!("{e}\nrustup comes from https://rustup.rs"))?;
    }
    if report[3].1.is_err() {
        get_gcc()?;
    }
    println!();
    if doctor() { Ok(()) } else { Err("not everything could be installed, see above".into()) }
}
