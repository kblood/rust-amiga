//! The linker rustc calls for the `m68k-amigaos` target.
//!
//! rustc hands over LLVM bitcode (the target sets `obj-is-bitcode`), so LLVM's faulty m68k code
//! generator never runs. The steps here: join the bitcode, optimise it (both with LLVM's tools
//! from the `llvm-tools` component), translate it to C (`ir2c`), compile that with an m68k GCC,
//! and link the result to a hunk file.
mod ar;
mod elf;
mod link;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicU32, Ordering};

const ENTRY: &str = "amiga_start";

/// Functions GCC or ir2c may call although the bitcode does not mention them. Those the program
/// does not need are removed again at the end.
const LIBCALLS: &str = "memcpy,memmove,memset,memcmp,bcmp,strlen,\
__muldi3,__divdi3,__udivdi3,__moddi3,__umoddi3,__ashldi3,__ashrdi3,__lshrdi3,__cmpdi2,__ucmpdi2,__negdi2,\
__clzsi2,__clzdi2,__ctzsi2,__ctzdi2,__ffsdi2,__ffssi2,__popcountsi2,__popcountdi2,__bswapsi2,__bswapdi2,\
__mulvsi3,__mulvdi3,__addvdi3,__subvdi3,__mulodi4,__mulosi4,\
__fixsfdi,__fixdfdi,__fixunssfdi,__fixunsdfdi,__fixunssfsi,__fixunsdfsi,__floatdisf,__floatdidf,__floatundisf,__floatundidf,\
__udivti3,__divti3,__umodti3,__modti3,__fixsfti,__fixdfti,__fixunssfti,__fixunsdfti,\
__floattisf,__floattidf,__floatuntisf,__floatuntidf,\
floor,floorf,ceil,ceilf,trunc,truncf,rint,rintf,round,roundf,roundeven,roundevenf,fma,fmaf,fmod,fmodf,sqrt,sqrtf,\
sin,sinf,cos,cosf,tan,tanf,asin,asinf,acos,acosf,atan,atanf,atan2,atan2f,sinh,sinhf,cosh,coshf,tanh,tanhf,\
exp,expf,exp2,exp2f,log,logf,log2,log2f,log10,log10f,pow,powf,cbrt,cbrtf,hypot,hypotf,expm1,expm1f,log1p,log1pf";

/// More of them where there is no FPU.
const SOFT_FLOAT: &str = "__addsf3,__subsf3,__mulsf3,__divsf3,__negsf2,__eqsf2,__nesf2,__ltsf2,__lesf2,__gtsf2,__gesf2,__unordsf2,\
__adddf3,__subdf3,__muldf3,__divdf3,__negdf2,__eqdf2,__nedf2,__ltdf2,__ledf2,__gtdf2,__gedf2,__unorddf2,\
__floatsisf,__floatunsisf,__floatsidf,__floatunsidf,__fixsfsi,__fixdfsi,__extendsfdf2,__truncdfsf2";

/// Programs are compiled in parts of this many bytes of C, or in one piece if the IR is smaller.
const PART: usize = 3 << 20;

/// How many parts GCC works on at the same time.
fn jobs() -> u32 {
    let n = std::env::var("AMIGA_JOBS").ok().and_then(|n| n.parse().ok());
    n.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get() as u32).min(4)).max(1)
}

struct Args {
    inputs: Vec<PathBuf>,
    out: PathBuf,
    entry: String,
    cpu: String,
    opt: String,
    gcc_opt: Option<String>,
    gcc_flags: Vec<String>,
    keep: Vec<String>,
    no_cas: bool,
    soft_float: bool,
    soft_sqrt: bool,
    stored_f32: bool,
    stack: u32,
    heap_lists: u32,
    part_size: usize,
    symbols: bool,
    save: bool,
    verbose: bool,
}

const HELP: &str = "amiga-ld: linker for Rust on AmigaOS. Called by rustc; give options with -C link-arg=...
  --cpu=68020|68030|68040|68060   processor (default 68040)
  --fpu=yes|no                    whether it has an FPU (default yes; without one floats are slow)
  --opt=O0..O3|Os|Oz              LLVM's optimisation (default O3); Os and Oz make small programs
  --gcc-opt=-O2                   GCC's optimisation (default -O2, and -Os with --opt=Os or Oz)
  --gcc-flag=FLAG                 any other flag for GCC
  --sqrt=fpu|software             software for vamos, whose FSSQRT and FDSQRT are wrong
  --f32=fpu|stored                stored for BigMig, whose FPU rounds f32 results only when it writes them
                                  to memory; a real 68040 needs it not (default fpu)
  --atomics=cas|forbid            how 32-bit atomics are done (default cas)
  --stack=BYTES                   stack the program gives itself (default 1048576)
  --heap-lists=BYTES              the heap keeps freed blocks up to this size for itself, 64 to 32768; larger ones
                                  go back to AmigaOS: less memory held, more calls (default 32768)
  --part-size=BYTES               C text GCC gets at once in a large program (default 3145728)
  --keep=SYMBOL                   keep a function that only assembly refers to
  --symbols                       write symbols into the executable
  --save-temps                    keep the files in between, next to the output
  --verbose
Environment: AMIGA_GCC = the m68k ELF GCC to use; AMIGA_LLVM_BIN = folder with opt and llvm-link;
AMIGA_LD_FLAGS = more of the options above, without making cargo build everything again;
AMIGA_JOBS = how many GCCs run at the same time (default: up to 4).";

fn parse(argv: Vec<String>) -> Result<Args, String> {
    let mut a = Args {
        inputs: vec![],
        out: "a.out".into(),
        entry: ENTRY.into(),
        cpu: "68040".into(),
        opt: "O3".into(),
        gcc_opt: None,
        gcc_flags: vec![],
        keep: vec![],
        no_cas: false,
        soft_float: false,
        soft_sqrt: false,
        stored_f32: false,
        stack: 1 << 20,
        heap_lists: 32768,
        part_size: PART,
        symbols: false,
        save: false,
        verbose: false,
    };
    let mut it = argv.into_iter();
    while let Some(x) = it.next() {
        if let Some(file) = x.strip_prefix('@') {
            // One argument per line, with backslash escapes, as rustc writes it.
            let t = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
            let args = t.lines().map(|l| l.trim_matches('"').replace("\\\\", "\\").replace("\\ ", " ")).collect();
            let b = parse(args)?;
            a.inputs.extend(b.inputs);
            if b.out != Path::new("a.out") {
                a.out = b.out;
            }
            continue;
        }
        let (k, v) = x.split_once('=').map_or((x.as_str(), ""), |(k, v)| (k, v));
        match k {
            "-o" => a.out = it.next().ok_or("-o needs a file")?.into(),
            "-e" | "--entry" => a.entry = if v.is_empty() { it.next().ok_or("-e needs a name")? } else { v.into() },
            "--cpu" => {
                if !["68020", "68030", "68040", "68060"].contains(&v) {
                    return Err(format!("unknown processor {v}"));
                }
                a.cpu = v.into()
            }
            "--opt" => {
                if !["O0", "O1", "O2", "O3", "Os", "Oz"].contains(&v) {
                    return Err(format!("unknown optimisation {v}"));
                }
                a.opt = v.into()
            }
            "--gcc-opt" => a.gcc_opt = Some(v.into()),
            "--gcc-flag" => a.gcc_flags.push(x["--gcc-flag=".len()..].into()),
            "--keep" => a.keep.push(v.into()),
            "--atomics" => a.no_cas = v == "forbid",
            "--fpu" => a.soft_float = v == "no",
            "--sqrt" => a.soft_sqrt = v == "software",
            "--f32" => a.stored_f32 = v == "stored",
            "--stack" => a.stack = v.parse().map_err(|_| "--stack needs a number of bytes")?,
            "--heap-lists" => {
                a.heap_lists =
                    v.parse().ok().filter(|n| (64..=32768).contains(n)).ok_or("--heap-lists needs a number from 64 to 32768")?
            }
            "--part-size" => a.part_size = v.parse().map_err(|_| "--part-size needs a number of bytes")?,
            "--symbols" => a.symbols = true,
            "--save-temps" => a.save = true,
            "--verbose" => a.verbose = true,
            "--help" => return Err(HELP.into()),
            "-L" | "-l" | "-z" | "-m" | "-T" | "-rpath" => {
                it.next();
            }
            _ if x.starts_with('-') => {} // the rest of what rustc passes to GNU ld has no meaning here
            _ => a.inputs.push(x.into()),
        }
    }
    Ok(a)
}

fn run(c: &mut Command, verbose: bool) -> Result<(), String> {
    if verbose {
        eprintln!("amiga-ld: {c:?}");
    }
    let name = c.get_program().to_string_lossy().into_owned();
    let o = c.output().map_err(|e| format!("cannot run {name}: {e}"))?;
    let err = String::from_utf8_lossy(&o.stderr);
    if !o.status.success() {
        return Err(format!("{name} failed ({}):\n{err}", o.status));
    }
    if verbose && !err.trim().is_empty() {
        eprintln!("{err}");
    }
    Ok(())
}

fn llvm_bin() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("AMIGA_LLVM_BIN") {
        return Ok(p.into());
    }
    let rustc = std::env::var_os("RUSTC").unwrap_or("rustc".into());
    let ask = |args: &[&str]| -> Result<String, String> {
        let o = Command::new(&rustc).args(args).output().map_err(|e| format!("cannot run rustc: {e}"))?;
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let sysroot = ask(&["--print", "sysroot"])?;
    let version = ask(&["-vV"])?;
    let host = version.lines().find_map(|l| l.strip_prefix("host: ")).ok_or("rustc does not tell its host")?;
    let p = Path::new(sysroot.trim()).join("lib/rustlib").join(host).join("bin");
    if !p.join(format!("opt{}", std::env::consts::EXE_SUFFIX)).exists() {
        return Err("LLVM's tools are missing: rustup component add llvm-tools".into());
    }
    Ok(p)
}

fn gcc() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("AMIGA_GCC") {
        return Ok(p.into());
    }
    for n in ["m68k-amiga-elf-gcc", "m68k-elf-gcc", "m68k-linux-gnu-gcc", "m68k-unknown-elf-gcc"] {
        if Command::new(n).arg("--version").output().is_ok() {
            return Ok(n.into());
        }
    }
    Err("no m68k GCC found: put m68k-amiga-elf-gcc on the PATH or set AMIGA_GCC".into())
}

fn is_bitcode(d: &[u8]) -> bool {
    d.starts_with(b"BC\xc0\xde") || d.starts_with(&[0xde, 0xc0, 0x17, 0x0b])
}

/// What the target's description says under this name.
fn target(name: &str) -> &'static str {
    let all = include_str!("../../../targets/m68k-amigaos.json");
    all.split_once(&format!("\"{name}\": \"")).and_then(|(_, v)| v.split_once('"')).expect(name).0
}

fn real_main() -> Result<(), String> {
    let more = std::env::var("AMIGA_LD_FLAGS").unwrap_or_default();
    let a = parse(std::env::args().skip(1).chain(more.split_whitespace().map(String::from)).collect())?;
    let tmp = PathBuf::from(format!("{}.link", a.out.display()));
    std::fs::create_dir_all(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let file = |n: &str| tmp.join(n);
    let write = |p: &Path, d: &[u8]| std::fs::write(p, d).map_err(|e| format!("{}: {e}", p.display()));

    // Sort the inputs: bitcode to translate, ELF objects to link, ELF archive members on demand.
    let (mut bitcode, mut objects, mut spare) = (vec![], vec![], vec![]);
    for i in &a.inputs {
        let d = std::fs::read(i).map_err(|e| format!("{}: {e}", i.display()))?;
        let name = i.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if d.starts_with(b"!<arch>") {
            for (m, d) in ar::members(&d).map_err(|e| format!("{name}: {e}"))? {
                if is_bitcode(d) {
                    let p = file(&format!("{:04}.bc", bitcode.len()));
                    write(&p, d)?;
                    bitcode.push(p);
                } else if elf::is_elf(d) {
                    spare.push(elf::read(&format!("{name}({m})"), d)?);
                }
            }
        } else if is_bitcode(&d) {
            bitcode.push(i.clone());
        } else if elf::is_elf(&d) {
            objects.push(elf::read(&name, &d)?);
        } else {
            return Err(format!("{}: neither bitcode, ELF object nor archive", i.display()));
        }
    }

    if !bitcode.is_empty() {
        let bin = llvm_bin()?;
        // As a constant that `opt` sees, for then an allocation whose size is known needs no test when the program runs.
        let settings = file("settings.ll");
        let text = format!(
            "target datalayout = \"{}\"\ntarget triple = \"{}\"\n@amiga_heap_lists = constant i32 {}, align 4\n",
            target("data-layout"),
            target("llvm-target"),
            a.heap_lists
        );
        write(&settings, text.as_bytes())?;
        bitcode.push(settings);
        let list: String = bitcode.iter().map(|p| format!("\"{}\"\n", p.display().to_string().replace('\\', "/"))).collect();
        write(&file("inputs.txt"), list.as_bytes())?;
        run(
            Command::new(bin.join("llvm-link")).arg(format!("@{}", file("inputs.txt").display())).arg("-o").arg(file("all.bc")),
            a.verbose,
        )?;
        let mut keep = format!("{},{LIBCALLS}", a.entry);
        if a.soft_float {
            keep = format!("{keep},{SOFT_FLOAT}");
        }
        for k in &a.keep {
            keep = format!("{keep},{k}");
        }
        // `lto` has no Os and Oz of its own: there the functions themselves say that they shall be small.
        let plain = format!("internalize,globaldce,lto<{}>", a.opt);
        let (first, lto) = match &*a.opt {
            "Os" => (&["-force-attribute=optsize"][..], "forceattrs,internalize,globaldce,lto<O2>"),
            "Oz" => (&["-force-attribute=optsize", "-force-attribute=minsize"][..], "forceattrs,internalize,globaldce,lto<O2>"),
            _ => (&[][..], plain.as_str()),
        };
        run(
            Command::new(bin.join("opt"))
                .arg(format!("-passes={lto},function(scalarizer<load-store>),globaldce"))
                .args(first)
                .arg(format!("-internalize-public-api-list={keep}"))
                .args(["-vectorize-loops=false", "-vectorize-slp=false", "-strip-debug", "-S"])
                .arg(file("all.bc"))
                .arg("-o")
                .arg(file("all.ll")),
            a.verbose,
        )?;
        let ir = std::fs::read_to_string(file("all.ll")).map_err(|e| e.to_string())?;
        let mut header = String::from(if a.no_cas { "#define AMIGA_NO_CAS\n" } else { "" });
        if a.stored_f32 && !a.soft_float {
            header.push_str("#define IR2C_F32_STORED\n");
        }
        if a.soft_sqrt {
            header.push_str(
                "float soft_sqrtf(float) __asm__(\"sqrtf\"); double soft_sqrt(double) __asm__(\"sqrt\");\n\
                 #define __builtin_sqrtf soft_sqrtf\n#define __builtin_sqrt soft_sqrt\n",
            );
        }
        header.push_str(include_str!("amiga.h"));
        header.push_str(&format!(
            "#if IR2C_PART == 0\n__asm__(\".section .rodata.amiga_stack_size,\\\"a\\\"; .balign 4; .globl amiga_stack_size; amiga_stack_size: .long {}; .text\");\n#endif\n",
            a.stack
        ));
        // Small programs stay in one piece, for GCC then sees all of it at once.
        let part_size = if ir.len() > a.part_size { a.part_size } else { 0 };
        let (c, parts) = ir2c::translate_parts(&ir, &ir2c::Options { header, max_stack_align: 0, part_size })?;
        write(&file("all.c"), c.as_bytes())?;
        drop((ir, c));
        let gcc = gcc()?;
        let gcc_opt = a.gcc_opt.as_deref().unwrap_or(if matches!(&*a.opt, "Os" | "Oz") { "-Os" } else { "-O2" });
        let part = |n: u32| file(&format!("part{n}.o"));
        let compile = |n: u32| {
            let mut gcc = Command::new(&gcc);
            gcc.arg(format!("-DIR2C_PART={n}"))
                .arg(format!("-m{}", a.cpu))
                .args([if a.soft_float { "-msoft-float" } else { "-mhard-float" }, gcc_opt])
                // The meaning of the IR, not of C: signed overflow wraps, any pointer may be null
                // or point to any type, loops may run for ever.
                .args(["-ffreestanding", "-fwrapv", "-fno-strict-aliasing", "-fno-delete-null-pointer-checks"])
                .args(["-fno-math-errno", "-ffp-contract=off", "-fno-finite-loops", "-fno-stack-protector"])
                // Else GCC would turn the loop inside memcpy into a call of memcpy.
                .arg("-fno-tree-loop-distribute-patterns")
                // This pass makes `move.b -(%a2),(-1,%a2,%a5.l)` and means the old A2 on the right.
                .arg("-fno-auto-inc-dec")
                // Saving an FP register around a call writes twelve bytes; what is only stored later is then
                // read from the wrong four of them (faults/gcc-saved-float.c).
                .arg("-fno-caller-saves")
                .args(["-fomit-frame-pointer", "-ffunction-sections", "-fdata-sections", "-fno-common", "-w"])
                .args(&a.gcc_flags)
                .arg("-c")
                .arg(file("all.c"))
                .arg("-o")
                .arg(part(n));
            run(&mut gcc, a.verbose)
        };
        let next = AtomicU32::new(0);
        let work = || -> Result<(), String> {
            loop {
                let n = next.fetch_add(1, Ordering::Relaxed);
                if n >= parts {
                    return Ok(());
                }
                compile(n)?;
            }
        };
        std::thread::scope(|s| {
            let all: Vec<_> = (0..parts.min(jobs())).map(|_| s.spawn(work)).collect();
            all.into_iter().try_for_each(|t| t.join().unwrap())
        })?;
        for n in 0..parts {
            let d = std::fs::read(part(n)).map_err(|e| e.to_string())?;
            objects.push(elf::read("the program", &d)?);
            if !a.save {
                let _ = std::fs::remove_file(part(n));
            }
        }
    }

    let out = link::link(objects, spare, &a.entry, a.symbols)?;
    write(&a.out, &out.file)?;
    if a.verbose {
        eprintln!("amiga-ld: code {}, data {}, bss {}, chip data {}, chip bss {}", out.sizes[0], out.sizes[1], out.sizes[2], out.sizes[3], out.sizes[4]);
    }
    if a.save {
        write(&file("map.txt"), out.map.as_bytes())?;
    } else {
        // Only files this run has made.
        for p in bitcode.iter().filter(|p| p.starts_with(&tmp)) {
            let _ = std::fs::remove_file(p);
        }
        for n in ["inputs.txt", "all.bc", "all.ll", "all.c"] {
            let _ = std::fs::remove_file(file(n));
        }
        let _ = std::fs::remove_dir(&tmp);
    }
    Ok(())
}

/// Rust's names in place of the mangled ones.
fn readable(text: &str) -> String {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$' || c == '.';
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(word) {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let (name, after) = rest.split_at(rest.find(|c| !word(c)).unwrap_or(rest.len()));
        let at = name.find("_RN").or(name.find("_RI")).or(name.find("_ZN")).unwrap_or(0);
        match rustc_demangle::try_demangle(&name[at..]) {
            Ok(d) => out += &format!("{d:#}"),
            Err(_) => out.push_str(name),
        }
        rest = after;
    }
    out + rest
}

fn main() -> ExitCode {
    match real_main() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("amiga-ld: {}", readable(&e));
            ExitCode::FAILURE
        }
    }
}
