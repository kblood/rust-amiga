//! `cargo amiga build`, `cargo amiga run`, ...: cargo with everything AmigaOS needs.
//!
//! Finds the tools, adds the AmigaOS modules to a copy of the Rust library sources (the toolchain stays
//! as it is), checks the project's crates, names target, linker and the flags for the machine, and lets
//! cargo do the rest.
mod files;
mod needs;
mod new;
mod prepare;
mod tools;

use needs::{Package, Project};
use serde_json::Value;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use tools::Tools;

const HELP: &str = "cargo amiga: builds Rust programs for AmigaOS on 68k processors.
  cargo amiga setup             installs what is missing: Rust nightly with its sources, GCC for m68k
  cargo amiga doctor            tells what is there, and which crates of this project cannot work
  cargo amiga new NAME          a new project; with --window one that shows a picture
  cargo amiga build --release   the program lies in target/amiga/<machine>/, with its files beside it
  cargo amiga run --release -- a b   runs it in the emulator vamos (programs without a window)
Any other command of cargo works too (check, clippy, tree ...), and so do its options. More options:
  --for MACHINE   can be given several times:
MACHINES
  --out FOLDER    puts program and files there instead of target/amiga/<machine>/
  --no-check      builds although a crate is known not to work
In Cargo.toml, all of it optional:
  [package.metadata.amiga]
  for = [\"bigmig\"]          machines to build for when --for is not given (default: bigmig)
  files = [\"assets\"]        files and folders the program wants beside it (default: `assets`, if there)
  stack = 2097152           bytes of stack (default: 1 MB)
  flags = \"--opt=Os\"        more options for the linker, see `amiga-ld --help`
Environment: AMIGA_GCC = another m68k GCC; AMIGA_TOOLCHAIN = another nightly; AMIGA_HOME = folder for the
tools' files (default ~/.cargo/amiga); AMIGA_VAMOS = vamos, if it is not on the PATH; AMIGA_VAMOS_FLAGS and
AMIGA_LD_FLAGS = more options for it and for the linker; AMIGA_JOBS = how many GCCs run at a time.";

struct Machine {
    names: &'static [&'static str],
    what: &'static str,
    flags: &'static str,
}
/// The first one is the default: what is right for it is right for every 68040 with FPU, only a little slower.
const MACHINES: &[Machine] = &[
    Machine { names: &["bigmig"], what: "MiSTer's BigMig core; runs on every 68040 and 68060 with FPU", flags: "--cpu=68040 --f32=stored" },
    Machine { names: &["68040", "pistorm", "emu68"], what: "68040 with FPU, PiStorm; not for BigMig", flags: "--cpu=68040" },
    Machine { names: &["68060"], what: "68060; not for BigMig", flags: "--cpu=68060" },
    Machine {
        names: &["68020", "a1200", "minimig"],
        what: "68020 or better without FPU: any of them, but slow with floats",
        flags: "--cpu=68020 --fpu=no --atomics=forbid",
    },
    Machine { names: &["vamos"], what: "the emulator vamos (default of `run`)", flags: "--cpu=68040 --f32=stored --sqrt=software" },
];

fn machine(name: &str) -> Result<&'static Machine, String> {
    MACHINES.iter().find(|m| m.names.iter().any(|n| n.eq_ignore_ascii_case(name))).ok_or_else(|| {
        let names: Vec<&str> = MACHINES.iter().flat_map(|m| m.names).copied().collect();
        format!("unknown machine `{name}`; known are {}", names.join(", "))
    })
}

/// The options that are not cargo's, taken out of its arguments.
struct Own {
    machines: Vec<String>,
    check: bool,
    out: Option<PathBuf>,
}
fn own(args: &mut Vec<String>) -> Result<Own, String> {
    let mut own = Own { machines: vec![], check: true, out: None };
    let mut i = 0;
    while i < args.len() && args[i] != "--" {
        if args[i] == "--no-check" {
            own.check = false;
            args.remove(i);
        } else if let Some(m) = args[i].strip_prefix("--for=") {
            own.machines.extend(m.split(',').map(String::from));
            args.remove(i);
        } else if args[i] == "--out" {
            args.remove(i);
            if i == args.len() {
                return Err("--out needs the name of a folder".into());
            }
            own.out = Some(args.remove(i).into());
        } else if args[i] == "--for" {
            args.remove(i);
            if i == args.len() {
                return Err("--for needs the name of a machine".into());
            }
            own.machines.extend(args.remove(i).split(',').map(String::from));
        } else {
            i += 1;
        }
    }
    Ok(own)
}

/// The profile these arguments choose, by the name it has in Cargo.toml.
fn profile(args: &[String]) -> String {
    let mut it = args.iter().take_while(|a| *a != "--");
    while let Some(a) = it.next() {
        match a.as_str() {
            "--release" | "-r" => return "release".into(),
            "--profile" => return it.next().cloned().unwrap_or_default(),
            _ => {
                if let Some(p) = a.strip_prefix("--profile=") {
                    return p.into();
                }
            }
        }
    }
    "dev".into()
}

/// The names in a value of Cargo.toml that is one string or a list of them.
fn strings(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a.iter().filter_map(|s| s.as_str().map(String::from)).collect(),
        _ => vec![],
    }
}

fn linker_flags(m: &Machine, package: Option<&Package>) -> String {
    let mut flags = m.flags.to_string();
    if let Some(p) = package {
        if let Some(n) = p.amiga["stack"].as_u64() {
            flags += &format!(" --stack={n}");
        }
        for f in strings(&p.amiga["flags"]) {
            flags += " ";
            flags += &f;
        }
    }
    if let Ok(more) = std::env::var("AMIGA_LD_FLAGS") {
        flags += " ";
        flags += &more;
    }
    flags.trim().into()
}

/// Something else after each change of the linker, which cargo does not look at.
fn stamp(linker: &Path) -> String {
    let time = std::fs::metadata(linker).and_then(|m| Ok((m.len(), m.modified()?)));
    time.ok().and_then(|(n, t)| Some(format!("{n:x}-{:x}", t.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis()))).unwrap_or_default()
}

/// rustc takes the last one that fits, so the innermost folders come last.
fn remap(mut folders: Vec<(PathBuf, String)>) -> Vec<String> {
    folders.sort_by_key(|(folder, _)| folder.components().count());
    folders.iter().map(|(folder, name)| format!("--remap-path-prefix={}={name}", folder.display())).collect()
}
#[test]
fn inner_folders_come_last() {
    let flags = remap([("/home/a/games/x", "x"), ("/home/a", "~"), ("/home/a/.cargo", "cargo")].map(|(f, n)| (f.into(), n.into())).into());
    assert_eq!(flags, ["--remap-path-prefix=/home/a=~", "--remap-path-prefix=/home/a/.cargo=cargo", "--remap-path-prefix=/home/a/games/x=x"]);
}

struct Setting {
    tools: Tools,
    home: PathBuf,
    linker: PathBuf,
    me: PathBuf,
}
impl Setting {
    fn new() -> Result<Setting, String> {
        let tools = tools::find()?;
        let home = prepare::prepare(&tools)?;
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        let linker = me.with_file_name(format!("amiga-ld{}", std::env::consts::EXE_SUFFIX));
        if !linker.exists() {
            return Err(format!("{} is missing", linker.display()));
        }
        Ok(Setting { tools, home, linker, me })
    }
    fn target(&self) -> PathBuf {
        self.home.join("m68k-amigaos.json")
    }

    /// Programs hold the names of source files, for the messages of a panic. With these flags they do not begin with
    /// the folders of the one who built them, which often hold a person's name.
    fn short_names(&self, project: Option<&Project>) -> Vec<String> {
        let home = std::env::home_dir();
        let cargo = std::env::var_os("CARGO_HOME").map(PathBuf::from).or_else(|| Some(home.as_ref()?.join(".cargo")));
        let mut folders = vec![(home, "~".to_string()), (cargo, "cargo".into()), (Some(self.home.clone()), "rust".into())];
        folders.extend(project.into_iter().flat_map(Project::local).map(|(name, folder)| (Some(folder), name)));
        let folders = folders.into_iter().filter_map(|(folder, name)| Some((std::path::absolute(folder?).ok()?, name)));
        remap(folders.filter(|(folder, _)| folder.parent().is_some()).collect())
    }

    /// cargo with all it needs to know. `project` is None for commands outside a project.
    fn cargo(&self, command: &str, args: &[String], m: &Machine, project: Option<&Project>) -> Command {
        let package = project.and_then(|p| p.members.iter().find(|m| p.chosen.contains(&m.id)));
        let flags = linker_flags(m, package);
        let mut c = Command::new(&self.tools.cargo);
        c.arg(command).arg("--target").arg(self.target());
        c.args(["-Zjson-target-spec", "-Zbuild-std=std,panic_abort", "-Zbuild-std-features=compiler-builtins-mem"]);
        // The standard library has the random numbers the crate `getrandom` asks for.
        let mut rust = vec![r#"--cfg=getrandom_backend="custom""#.to_string()];
        rust.extend(self.short_names(project));
        let old = match std::env::var("CARGO_ENCODED_RUSTFLAGS") {
            Ok(f) => Some(f),
            Err(_) => std::env::var("RUSTFLAGS").ok().map(|f| f.split_whitespace().collect::<Vec<_>>().join("\x1f")),
        };
        if let Some(old) = old.filter(|f| !f.is_empty()) {
            c.env("CARGO_ENCODED_RUSTFLAGS", format!("{}\x1f{old}", rust.join("\x1f")));
        } else {
            c.arg("--config").arg(format!("target.m68k-amigaos.rustflags={rust:?}"));
        }
        // cargo does not notice when only the linker's flags change. A `cfg` for the project's own packages
        // tells it, and leaves everything else as it is; programs for several machines stay side by side.
        if let Some(p) = project {
            c.arg("-Zprofile-rustflags");
            let cfg = [
                format!("--cfg=amiga_for={:?}", m.names[0]),
                format!("--cfg=amiga_ld={:?}", format!("{flags} {}", stamp(&self.linker))),
                "--check-cfg=cfg(amiga_for, amiga_ld, values(any()))".into(),
                r#"--check-cfg=cfg(target_os, values("amigaos"))"#.into(),
            ];
            for member in &p.members {
                c.arg("--config").arg(format!("profile.{}.package.{:?}.rustflags={cfg:?}", profile(args), member.name));
            }
        }
        c.args(args);
        c.env("RUSTC", &self.tools.rustc);
        c.env_remove("RUSTUP_TOOLCHAIN");
        c.env("__CARGO_TESTS_ONLY_SRC_ROOT", self.home.join("library"));
        c.env("CARGO_TARGET_M68K_AMIGAOS_LINKER", &self.linker);
        c.env("AMIGA_GCC", &self.tools.gcc).env("AMIGA_LLVM_BIN", &self.tools.llvm).env("AMIGA_LD_FLAGS", flags);
        if std::env::var_os("CARGO_TARGET_M68K_AMIGAOS_RUNNER").is_none() {
            let me = self.me.display().to_string();
            c.arg("--config").arg(format!("target.m68k-amigaos.runner=[{me:?}, \"amiga\", \"vamos\"]"));
        }
        c
    }
}

/// Copies what is new or has changed.
fn lay(from: &Path, to: &Path) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", from.display());
    let m = std::fs::metadata(from).map_err(fail)?;
    if m.is_dir() {
        std::fs::create_dir_all(to).map_err(fail)?;
        for e in std::fs::read_dir(from).map_err(fail)? {
            let e = e.map_err(fail)?;
            lay(&e.path(), &to.join(e.file_name()))?;
        }
        return Ok(());
    }
    let same = std::fs::metadata(to).is_ok_and(|t| t.len() == m.len() && t.modified().ok() >= m.modified().ok());
    if !same {
        std::fs::copy(from, to).map_err(fail)?;
    }
    Ok(())
}

/// Builds for one machine and gathers the programs, each with its files, in one folder.
fn build_for(s: &Setting, args: &[String], m: &Machine, project: &Project, out: Option<&Path>) -> Result<Result<Vec<PathBuf>, i32>, String> {
    let mut c = s.cargo("build", args, m, Some(project));
    c.arg("--message-format=json-render-diagnostics").stdout(Stdio::piped());
    let mut child = c.spawn().map_err(|e| format!("cannot run cargo: {e}"))?;
    let mut found: Vec<(String, PathBuf)> = vec![];
    for line in std::io::BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok) {
        match serde_json::from_str::<Value>(&line) {
            Ok(v) if v["reason"] == "compiler-artifact" => {
                if let Some(e) = v["executable"].as_str() {
                    found.push((v["package_id"].as_str().unwrap_or("").into(), e.into()));
                }
            }
            Ok(v) if v["reason"].is_string() => {}
            _ => println!("{line}"),
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Ok(Err(status.code().unwrap_or(1)));
    }
    let folder = out.map_or_else(|| project.target_dir.join("amiga").join(m.names[0]), Path::to_path_buf);
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut programs = vec![];
    for (id, exe) in found {
        let to = folder.join(exe.file_name().unwrap());
        std::fs::copy(&exe, &to).map_err(|e| format!("{}: {e}", exe.display()))?;
        if let Some(p) = project.members.iter().find(|m| m.id == id) {
            let mut files = strings(&p.amiga["files"]);
            if p.amiga["files"].is_null() && p.folder.join("assets").is_dir() {
                files.push("assets".into());
            }
            for f in files {
                let from = p.folder.join(&f);
                lay(&from, &folder.join(from.file_name().ok_or(format!("`files` names {f}, which is no file or folder"))?))?;
            }
        }
        programs.push(to);
    }
    Ok(Ok(programs))
}

fn build(command: &str, mut args: Vec<String>) -> Result<i32, String> {
    let own = own(&mut args)?;
    for m in &own.machines {
        machine(m)?;
    }
    let s = Setting::new()?;
    let (build, run) = (matches!(command, "build" | "b"), matches!(command, "run" | "r"));
    let json = args.iter().any(|a| a.starts_with("--message-format"));
    let mut project = Project::read(&s.tools, &s.target(), &args)?;
    let mut machines = own.machines;
    if machines.is_empty() && !run {
        machines = project.members.iter().filter(|m| project.chosen.contains(&m.id)).flat_map(|m| strings(&m.amiga["for"])).collect();
        machines.dedup();
    }
    if machines.is_empty() {
        machines.push(if run { "vamos" } else { "bigmig" }.into());
    }
    if own.out.is_some() && machines.len() > 1 {
        return Err("--out goes with one machine only".into());
    }
    let compiles = build || run || matches!(command, "check" | "c" | "clippy" | "rustc" | "test" | "t" | "bench");
    if own.check && compiles {
        project.check()?;
    }
    if (build || run) && !json {
        let split = args.iter().position(|a| a == "--").unwrap_or(args.len());
        let for_program = args.split_off(split);
        for name in &machines {
            let m = machine(name)?;
            let programs = match build_for(&s, &args, m, &project, own.out.as_deref())? {
                Ok(p) => p,
                Err(code) => return Ok(code),
            };
            if run {
                let [program] = &programs[..] else { return Err(format!("{} programs were built: choose one with --bin NAME", programs.len())) };
                let mut args = vec![program.display().to_string()];
                args.extend(for_program.into_iter().skip(1));
                return vamos(args);
            }
            for p in programs {
                let size = std::fs::metadata(&p).map_or(0, |m| m.len());
                let shown = std::env::current_dir().ok().and_then(|d| p.strip_prefix(d).ok().map(Path::to_path_buf)).unwrap_or(p);
                eprintln!("     Program {} ({} KB) for {}", shown.display(), size.div_ceil(1024), m.what);
            }
        }
        return Ok(0);
    }
    for name in &machines {
        let status = s.cargo(command, &args, machine(name)?, Some(&project)).status().map_err(|e| format!("cannot run cargo: {e}"))?;
        if !status.success() {
            return Ok(status.code().unwrap_or(1));
        }
    }
    Ok(0)
}

fn doctor(args: Vec<String>) -> Result<i32, String> {
    if !tools::doctor() {
        println!("\n`cargo amiga setup` installs what is missing.");
        return Ok(1);
    }
    let s = Setting::new()?;
    println!("ok       Rust library for AmigaOS: {}", s.home.display());
    let here = args.iter().any(|a| a.starts_with("--manifest-path"));
    if here || std::env::current_dir().is_ok_and(|d| d.ancestors().any(|d| d.join("Cargo.toml").exists())) {
        Project::read(&s.tools, &s.target(), &args)?.check()?;
        println!("ok       no crate of this project is known to fail");
    }
    Ok(0)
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
    c.args(["-a", "t:work:", "-a", "progdir:prog:", "--cwd", "work:"]);
    c.args(std::env::var("AMIGA_VAMOS_FLAGS").unwrap_or_default().split_whitespace());
    c.arg("--").arg(format!("prog:{}", exe.file_name().unwrap().to_string_lossy())).args(&args[1..]);
    c.status().map_err(|e| format!("cannot run vamos (pip install amitools[vamos]): {e}")).map(|s| s.code().unwrap_or(1))
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "amiga") {
        args.remove(0); // cargo passes the name of the command
    }
    let command = if args.is_empty() { "help".into() } else { args.remove(0) };
    let result = match command.as_str() {
        "help" | "-h" | "--help" => {
            let machines: Vec<String> = MACHINES.iter().map(|m| format!("      {:22}{}", m.names.join(", "), m.what)).collect();
            println!("{}", HELP.replace("MACHINES", &machines.join("\n")));
            Ok(0)
        }
        "setup" => tools::setup().map(|()| 0),
        "doctor" => doctor(args),
        "new" => new::new(args).map(|()| 0),
        "std" => Setting::new().map(|s| {
            println!("{}", s.home.display());
            0
        }),
        "vamos" if !args.is_empty() => vamos(args),
        _ => build(&command, args),
    };
    match result {
        Ok(code) => ExitCode::from(code.clamp(0, 255) as u8),
        Err(e) => {
            eprintln!("cargo-amiga: {e}");
            ExitCode::FAILURE
        }
    }
}
