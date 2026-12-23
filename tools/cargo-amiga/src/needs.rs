//! What cargo knows about the project, and which of its crates cannot work on an Amiga.
use crate::tools::Tools;
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Command;

const WINDOWS: &str = "opens windows through the PC's system; on the Amiga `amiga::display` does that";
const SOUND: &str = "plays sound through the PC's system";
const GPU: &str = "draws with Vulkan, Direct3D, Metal or OpenGL";
const NET: &str = "needs the network functions of a PC's system; the Amiga's standard library has none";
const KEYS: &str = "is made of C and assembly for other processors, and there is no good source of random numbers for keys";

/// Crates known not to work, and why.
const NO: &[(&str, &str)] = &[
    ("winit", WINDOWS),
    ("minifb", WINDOWS),
    ("softbuffer", WINDOWS),
    ("glutin", WINDOWS),
    ("glfw", WINDOWS),
    ("sdl2", WINDOWS),
    ("sdl3", WINDOWS),
    ("macroquad", WINDOWS),
    ("miniquad", WINDOWS),
    ("eframe", WINDOWS),
    ("arboard", "uses the clipboard of the PC's system"),
    ("wgpu", GPU),
    ("wgpu-core", GPU),
    ("wgpu-hal", GPU),
    ("vulkano", GPU),
    ("ash", GPU),
    ("cpal", SOUND),
    ("gilrs-core", "reads game pads through the PC's system"),
    ("mio", NET),
    ("socket2", NET),
    ("ring", KEYS),
    ("aws-lc-rs", KEYS),
    ("libloading", "loads libraries of the PC's system while the program runs"),
    ("notify", "watches folders through the PC's system"),
    ("wasmtime", "makes machine code for other processors"),
    ("sysinfo", "asks the PC's system for its state"),
];

pub struct Package {
    pub id: String,
    pub name: String,
    pub folder: PathBuf,
    /// `[package.metadata.amiga]`
    pub amiga: Value,
}

pub struct Project {
    pub target_dir: PathBuf,
    pub members: Vec<Package>,
    /// Those `cargo build` would build with these arguments.
    pub chosen: Vec<String>,
    data: Value,
    /// Asks cargo which crates these packages really take, see `used`.
    tree: Command,
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

/// The arguments of `args` that also mean something to `cargo metadata`, and the packages named with -p.
fn relevant(args: &[String]) -> (Vec<String>, Vec<String>) {
    let (mut out, mut packages) = (vec![], vec![]);
    let mut it = args.iter().take_while(|a| *a != "--");
    while let Some(a) = it.next() {
        let (k, v) = a.split_once('=').map_or((a.as_str(), None), |(k, v)| (k, Some(v.to_string())));
        match k {
            "--manifest-path" | "--features" | "-F" | "--config" | "-Z" => {
                out.push(k.into());
                out.extend(v.or_else(|| it.next().cloned()));
            }
            "-p" | "--package" => packages.extend(v.or_else(|| it.next().cloned())),
            "--all-features" | "--no-default-features" | "--locked" | "--offline" | "--frozen" => out.push(a.clone()),
            _ if a.starts_with("-Z") => out.push(a.clone()),
            _ => {}
        }
    }
    (out, packages)
}

impl Project {
    pub fn read(tools: &Tools, target: &Path, args: &[String]) -> Result<Project, String> {
        let (more, packages) = relevant(args);
        let mut c = Command::new(&tools.cargo);
        c.args(["metadata", "--format-version", "1", "-Zjson-target-spec", "--filter-platform"]).arg(target).args(&more);
        c.env("RUSTC", &tools.rustc).stderr(std::process::Stdio::inherit());
        let o = c.output().map_err(|e| format!("cannot run cargo: {e}"))?;
        if !o.status.success() {
            return Err("cargo cannot read the project, see above".into());
        }
        let data: Value = serde_json::from_slice(&o.stdout).map_err(|e| format!("cargo metadata: {e}"))?;
        let list = |v: &Value| v.as_array().map(|a| a.iter().map(text).collect::<Vec<_>>()).unwrap_or_default();
        let ids = list(&data["workspace_members"]);
        let members: Vec<Package> = data["packages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| ids.contains(&text(&p["id"])))
            .map(|p| Package {
                id: text(&p["id"]),
                name: text(&p["name"]),
                folder: Path::new(&text(&p["manifest_path"])).parent().unwrap_or(Path::new("")).into(),
                amiga: p["metadata"]["amiga"].clone(),
            })
            .collect();
        let named = |m: &&Package| packages.iter().any(|p| p.split('@').next() == Some(&m.name) || *p == m.id);
        let all = args.iter().any(|a| a == "--workspace" || a == "--all");
        let mut tree = Command::new(&tools.cargo);
        tree.args(["tree", "--prefix=none", "--edges=normal,no-proc-macro", "-Zjson-target-spec", "--target"]).arg(target).args(more);
        tree.args(all.then_some("--workspace")).args(packages.iter().flat_map(|p| ["-p", p]));
        tree.env("RUSTC", &tools.rustc);
        let chosen = if all {
            ids
        } else if !packages.is_empty() {
            members.iter().filter(named).map(|m| m.id.clone()).collect()
        } else if let Some(root) = data["resolve"]["root"].as_str() {
            vec![root.into()]
        } else {
            list(&data["workspace_default_members"])
        };
        Ok(Project { target_dir: text(&data["target_directory"]).into(), members, chosen, data, tree })
    }

    /// Name and folder of the packages that lie in a folder of their own and not in cargo's store.
    pub fn local(&self) -> Vec<(String, PathBuf)> {
        let packages = self.data["packages"].as_array().into_iter().flatten().filter(|p| p["source"].is_null());
        packages.filter_map(|p| Some((text(&p["name"]), Path::new(p["manifest_path"].as_str()?).parent()?.into()))).collect()
    }

    /// Name and version of each crate that gets into the program. `cargo metadata` knows them only for all packages of a
    /// workspace together, with the features any of them switches on.
    fn used(&mut self) -> Option<HashSet<String>> {
        let o = self.tree.output().ok().filter(|o| o.status.success())?;
        let name = |l: &str| l.split_once(" v").map(|(n, v)| format!("{n} {}", v.split(' ').next().unwrap_or(v)));
        Some(String::from_utf8_lossy(&o.stdout).lines().filter_map(name).collect())
    }

    /// Explains which crates cannot work and who wants them.
    pub fn check(&mut self) -> Result<(), String> {
        if self.faults(None).is_ok() {
            return Ok(());
        }
        let used = self.used();
        self.faults(used.as_ref())
    }

    fn faults(&self, used: Option<&HashSet<String>>) -> Result<(), String> {
        let packages: HashMap<&str, &Value> =
            self.data["packages"].as_array().into_iter().flatten().map(|p| (p["id"].as_str().unwrap_or(""), p)).collect();
        let nodes: HashMap<&str, &Value> =
            self.data["resolve"]["nodes"].as_array().into_iter().flatten().map(|n| (n["id"].as_str().unwrap_or(""), n)).collect();
        let mut from: HashMap<&str, &str> = HashMap::new();
        let mut todo: VecDeque<&str> = self.chosen.iter().map(String::as_str).collect();
        let (mut faults, mut bevy) = (vec![], false);
        while let Some(id) = todo.pop_front() {
            let p = packages.get(id).copied().unwrap_or(&Value::Null);
            let name = p["name"].as_str().unwrap_or("");
            bevy |= name == "bevy" || name == "bevy_internal";
            let known = NO.iter().find(|n| n.0 == name).map(|n| n.1);
            let old = p["version"].as_str().is_some_and(|v| v.starts_with("0.1.") || v.starts_with("0.2."));
            let known = known.or((name == "getrandom" && old).then_some("does not know the Amiga; version 0.3 and later get their numbers from its standard library"));
            let why = known.or_else(|| wraps_c(p).then_some("wraps a library written in C, which would have to exist for the Amiga"));
            if let Some(why) = why {
                let mut way = vec![name];
                let mut at = id;
                while let Some(up) = from.get(at) {
                    at = up;
                    way.push(packages.get(at).and_then(|p| p["name"].as_str()).unwrap_or("?"));
                }
                way.reverse();
                faults.push(format!("  {name} {}: {why}\n      {}", p["version"].as_str().unwrap_or(""), way.join(" > ")));
                continue; // What it needs itself does not matter any more.
            }
            for d in nodes.get(id).and_then(|n| n["deps"].as_array()).into_iter().flatten() {
                // Neither build scripts nor tests run on the Amiga; macros are asked by their kind.
                let normal = d["dep_kinds"].as_array().is_some_and(|k| k.iter().any(|k| k["kind"].is_null()));
                let to = d["pkg"].as_str().unwrap_or("");
                let is_macro = packages.get(to).is_some_and(|p| p["targets"].as_array().into_iter().flatten().any(|t| t["kind"][0] == "proc-macro"));
                let version = |p: &&Value| format!("{} {}", p["name"].as_str().unwrap_or(""), p["version"].as_str().unwrap_or(""));
                let used = used.is_none_or(|u| packages.get(to).map(version).is_some_and(|v| u.contains(&v)));
                if normal && used && !is_macro && !from.contains_key(to) && !self.chosen.iter().any(|c| c == to) {
                    from.insert(to, id);
                    todo.push_back(to);
                }
            }
        }
        if faults.is_empty() {
            return Ok(());
        }
        faults.dedup();
        let mut e = format!("these crates cannot work on the Amiga:\n{}\n", faults.join("\n"));
        if bevy {
            e += "Bevy works without its own window, renderer, sound and game pads. In Cargo.toml:\n  \
                  bevy = { version = \"0.20\", default-features = false, features = [\"std\", \"bevy_color\", \"bevy_state\", \"keyboard\", \"mouse\"] }\n";
        }
        e += "Take them out, or make them a dependency for other systems only:\n  \
              [target.'cfg(not(target_os = \"amigaos\"))'.dependencies]\n\
              `--no-check` builds in spite of this.";
        Err(e)
    }
}

/// A crate that links a C library or compiles one in its build script.
fn wraps_c(p: &Value) -> bool {
    let builds_c = || {
        let tools = ["cc", "cmake", "bindgen", "pkg-config", "vcpkg"];
        p["dependencies"].as_array().into_iter().flatten().any(|d| d["kind"] == "build" && tools.contains(&d["name"].as_str().unwrap_or("")))
    };
    p["links"].is_string() && (p["name"].as_str().is_some_and(|n| n.ends_with("-sys")) || builds_c())
}
