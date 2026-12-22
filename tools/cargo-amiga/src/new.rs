//! `cargo amiga new`: a project that builds at once.
use std::path::Path;

const HELLO: &str = include_str!("../templates/hello.rs");
const WINDOW: &str = include_str!("../templates/window.rs");

/// The crate `amiga`: from the folder these tools were built in, if it is still there.
fn amiga() -> String {
    let near = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/amiga");
    match std::fs::canonicalize(near) {
        Ok(p) => format!("path = {:?}", p.display().to_string().trim_start_matches(r"\\?\").replace('\\', "/")),
        Err(_) => "git = \"https://github.com/kblood/rust-amiga\"".into(),
    }
}

pub fn new(args: Vec<String>) -> Result<(), String> {
    let window = args.iter().any(|a| a == "--window");
    if let Some(a) = args.iter().find(|a| a.starts_with('-') && *a != "--window") {
        return Err(format!("`new` knows --window, not {a}"));
    }
    let names: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
    let [folder] = names[..] else { return Err("cargo amiga new NAME [--window]".into()) };
    let folder = Path::new(folder);
    let name = folder.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') || name.starts_with(|c: char| c.is_ascii_digit()) {
        return Err(format!("`{name}` is no name for a program: letters, digits, - and _, a letter first"));
    }
    if folder.exists() {
        return Err(format!("{} is there already", folder.display()));
    }
    let needs = if window { format!("amiga = {{ {}, default-features = false }}\n", amiga()) } else { String::new() };
    let cargo = format!(
        "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
         [package.metadata.amiga]\n\
         for = [\"bigmig\"]      # or 68040 (PiStorm), 68060, 68020 (no FPU); several make several programs\n\
         # files = [\"data\"]   # what should lie beside the program; without this the folder `assets`, if there is one\n\n\
         [dependencies]\n{needs}"
    );
    let write = |file: &str, text: &str| {
        let p = folder.join(file);
        std::fs::create_dir_all(p.parent().unwrap()).and_then(|()| std::fs::write(&p, text)).map_err(|e| format!("{}: {e}", p.display()))
    };
    write("Cargo.toml", &cargo)?;
    write(".gitignore", "target/\n")?;
    write("src/main.rs", &if window { WINDOW } else { HELLO }.replace("NAME", &name))?;
    println!("{} is ready. In that folder:\n  cargo amiga build --release\nThe program is then target/amiga/bigmig/{name}", folder.display());
    Ok(())
}
