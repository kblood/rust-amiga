//! What `retro build amiga` and `retro test amiga` of `bevy-retro` call:
//!
//!     retro-amiga-build <folder of the game> <folder for the result> [--cpu NAME] [--test]
//!
//! Where the tools lie can stand in the file `local.env` of this repository, one NAME=value in a line: see `cargo amiga
//! help` for the names. `cargo amiga` does the work; NAME is one of its machines (`cargo amiga help` lists them), BigMig unless told otherwise.
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

/// Builds `cargo-amiga` where cargo likes to have it, and says where that is. CARGO_AMIGA names one that is ready.
fn tool() -> Result<PathBuf, String> {
    if let Some(ready) = std::env::var_os("CARGO_AMIGA") {
        return Ok(ready.into());
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../cargo-amiga/Cargo.toml");
    let out = Command::new(std::env::var_os("CARGO").unwrap_or("cargo".into()))
        .args(["build", "--release", "--message-format=json-render-diagnostics", "--manifest-path"])
        .arg(manifest)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("cannot run cargo: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let programs = text.split("\"executable\":\"").skip(1).filter_map(|t| t.split('"').next()).map(|t| PathBuf::from(t.replace("\\\\", "\\")));
    programs.into_iter().find(|p| p.file_stem().is_some_and(|n| n == "cargo-amiga")).ok_or("cargo-amiga could not be built".into())
}

fn list(folder: &Path) -> std::io::Result<()> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(folder)?.map(|e| e.map(|e| e.path())).collect::<Result<_, _>>()?;
    all.sort();
    for p in all {
        if p.is_dir() {
            list(&p)?;
        } else {
            println!("{}", p.display());
        }
    }
    Ok(())
}

fn local(c: &mut Command) {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local.env")).unwrap_or_default();
    for (name, value) in text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('=')) {
        if std::env::var_os(name.trim()).is_none() {
            c.env(name.trim(), value.trim());
        }
    }
}

/// A lock file of our own, made from the one of the game's workspace. That one belongs to the PC's build, and other
/// machines may be building the same game right now. The other machine's crate is left out: it has the name and version
/// of ours, so cargo would stay with it.
fn lock(game: &Path) -> Result<PathBuf, String> {
    let out = Command::new(std::env::var_os("CARGO").unwrap_or("cargo".into()))
        .args(["locate-project", "--workspace", "--message-format=plain", "--manifest-path"])
        .arg(game.join("Cargo.toml"))
        .output()
        .map_err(|e| format!("cannot run cargo: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().into());
    }
    let root = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or(root.with_file_name("target"), PathBuf::from);
    let ours = std::path::absolute(target.join("retro-amiga/Cargo.lock")).map_err(|e| e.to_string())?;
    let err = |e: std::io::Error| format!("{}: {e}", ours.display());
    std::fs::create_dir_all(ours.with_file_name("")).map_err(err)?;
    if let Ok(text) = std::fs::read_to_string(root.with_file_name("Cargo.lock")) {
        std::fs::write(&ours, without_machine(&text)).map_err(err)?;
    }
    Ok(ours)
}

fn without_machine(lock: &str) -> String {
    let lock = lock.replace("\r\n", "\n");
    let keep = |part: &&str| !part.starts_with("name = \"retro-machine\"\n");
    lock.split("[[package]]\n").filter(keep).collect::<Vec<_>>().join("[[package]]\n")
}

fn run() -> Result<i32, String> {
    let (mut folders, mut machine, mut test) = (vec![], None, false);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--test" => test = true,
            "--cpu" => machine = Some(args.next().ok_or("--cpu needs a name")?),
            _ if a.starts_with("--") => return Err(format!("unknown option {a}")),
            _ => folders.push(PathBuf::from(a)),
        }
    }
    let [game, result] = &folders[..] else { return Err("give the folder of the game and one for the result".into()) };
    let mut c = Command::new(tool()?);
    c.args(["amiga", if test { "run" } else { "build" }, "--release", "--manifest-path"]).arg(game.join("Cargo.toml"));
    // The test runs in the emulator vamos, which wants flags of its own: that program stays out of `result`.
    if !test {
        c.arg("--for").arg(machine.unwrap_or("bigmig".into())).arg("--out").arg(result);
    }
    let machine_crate = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/retro-amiga");
    c.arg("--config").arg(format!("patch.crates-io.retro-machine.path={:?}", machine_crate.display().to_string().replace('\\', "/")));
    c.arg("--config").arg(format!("resolver.lockfile-path={:?}", lock(game)?.display().to_string().replace('\\', "/")));
    if test {
        c.args(["--", "--frames", "30", "--check"]);
    }
    local(&mut c);
    let status = c.status().map_err(|e| format!("cannot run cargo-amiga: {e}"))?;
    if status.success() && !test {
        list(result).map_err(|e| format!("{}: {e}", result.display()))?;
    }
    Ok(status.code().unwrap_or(1))
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code.clamp(0, 255) as u8),
        Err(e) => {
            eprintln!("retro-amiga-build: {e}");
            ExitCode::FAILURE
        }
    }
}

#[test]
fn the_machine_leaves_the_lock_file() {
    let lock = "version = 4\r\n\r\n[[package]]\r\nname = \"a\"\r\n\r\n[[package]]\r\nname = \"retro-machine\"\r\n\r\n[[package]]\r\nname = \"z\"\r\n";
    assert_eq!(without_machine(lock), "version = 4\n\n[[package]]\nname = \"a\"\n\n[[package]]\nname = \"z\"\n");
}
