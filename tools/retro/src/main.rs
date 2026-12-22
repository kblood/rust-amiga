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

/// Takes the other machine's crate out of the game's Cargo.lock, and puts that file back as it was at the end.
struct Kept(PathBuf, Option<Vec<u8>>);
impl Kept {
    fn lock(game: &Path) -> Option<Kept> {
        let out = Command::new(std::env::var_os("CARGO").unwrap_or("cargo".into()))
            .args(["locate-project", "--workspace", "--message-format=plain", "--manifest-path"])
            .arg(game.join("Cargo.toml"))
            .output()
            .ok()?;
        let lock = Path::new(String::from_utf8_lossy(&out.stdout).trim()).with_file_name("Cargo.lock");
        let old = std::fs::read(&lock).ok();
        // Otherwise cargo stays with the crate that is in there.
        if let Some(text) = old.as_ref().and_then(|b| std::str::from_utf8(b).ok()) {
            let text = text.replace("\r\n", "\n");
            let blocks: Vec<&str> = text.split("\n\n").filter(|b| !b.contains("\nname = \"retro-machine\"\n")).collect();
            std::fs::write(&lock, blocks.join("\n\n")).ok()?;
        }
        Some(Kept(lock, old))
    }
}
impl Drop for Kept {
    fn drop(&mut self) {
        let _ = match &self.1 {
            Some(old) if std::fs::read(&self.0).is_ok_and(|new| new == *old) => Ok(()),
            Some(old) => std::fs::write(&self.0, old),
            None => std::fs::remove_file(&self.0),
        };
    }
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
    // The test runs in the emulator vamos, which wants flags of its own.
    if !test {
        c.arg("--for").arg(machine.unwrap_or("bigmig".into()));
    }
    let machine_crate = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/retro-amiga");
    c.arg("--config").arg(format!("patch.crates-io.retro-machine.path={:?}", machine_crate.display().to_string().replace('\\', "/")));
    c.arg("--out").arg(result);
    if test {
        c.args(["--", "--frames", "30", "--check"]);
    }
    local(&mut c);
    let _lock = Kept::lock(game);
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
