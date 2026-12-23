//! Writes a [`Module`] as C.
//!
//! Every IR value becomes one C variable; GCC sorts out the rest. An integer of N bits lives in the
//! next larger C type with its upper bits always zero, so only results that may overflow N bits
//! are masked. That holds for undefined values too: they may be any number, but one of N bits.
use crate::Options;
use crate::ir::*;
use crate::parse::{mask, step};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::rc::Rc;

type Res<T> = Result<T, String>;

macro_rules! w {
    ($s:expr, $($t:tt)*) => { let _ = write!($s, $($t)*); };
}

/// Start of the name of a function that stands for one piece of assembly with fixed registers:
///
/// ```text
/// asm:TEXT|RESULT|ARGUMENTS|CLOBBERS
/// ```
///
/// `#[link_name = "asm:jsr -198(%a6)|d0|d0,d1,a6|d1,a0,a1"]` on an extern function makes every call
/// of it that `jsr`, with the arguments in D0, D1 and A6 and the result in D0. Every argument is one
/// machine word or smaller. Memory and condition codes always count as changed.
pub const REGCALL: &str = "asm:";

struct Sig {
    cname: String,
    ret: String,
    params: Vec<String>,
    varargs: bool,
}

struct Cx<'m> {
    m: &'m Module,
    opts: &'m Options,
    /// C names of aggregate types, and their definitions in order.
    aggs: HashMap<Ty, String>,
    agg_defs: String,
    byvals: BTreeMap<(u64, u32), ()>,
    sigs: HashMap<Rc<str>, Sig>,
    globals: HashMap<Rc<str>, String>,
    aliases: HashMap<Rc<str>, Const>,
    /// Functions of the compiler's run-time library that the module itself does not mention.
    libs: BTreeMap<String, String>,
}

fn cname(prefix: &str, name: &str, taken: &mut HashMap<String, u32>) -> String {
    let mut s = String::from(prefix);
    s.extend(name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }));
    let n = taken.entry(s.clone()).or_insert(0);
    *n += 1;
    if *n > 1 {
        w!(s, "__{n}");
    }
    s
}

/// A local function or variable in a text of several parts needs a name the linker sees.
fn local_label(c: &str) -> String {
    format!(" __asm__(\"ir2c.{c}\")")
}

pub fn emit(m: &Module, opts: &Options) -> Res<(String, u32)> {
    let split = opts.part_size > 0;
    let mut cx = Cx {
        m,
        opts,
        aggs: HashMap::new(),
        agg_defs: String::new(),
        byvals: BTreeMap::new(),
        sigs: HashMap::new(),
        globals: HashMap::new(),
        aliases: m.aliases.iter().map(|a| (a.0.clone(), a.1.clone())).collect(),
        libs: BTreeMap::new(),
    };
    let mut taken = HashMap::new();
    for g in &m.globals {
        cx.globals.insert(g.name.clone(), cname("g_", &g.name, &mut taken));
    }

    let mut protos = String::new();
    for f in &m.functions {
        if f.name.starts_with("llvm.") || f.name.starts_with(REGCALL) {
            continue;
        }
        let c = cname("f_", &f.name, &mut taken);
        // A function we cannot express (f16, f128, vectors) is an error only where it is used.
        let sig = (|| -> Res<Sig> {
            let ret = cx.cty(&f.ret)?;
            let params = f.params.iter().map(|p| cx.param_ty(&p.ty, &p.byval)).collect::<Res<Vec<_>>>()?;
            Ok(Sig { cname: c.clone(), ret, params, varargs: f.varargs })
        })();
        let sig = match sig {
            Ok(s) => s,
            Err(_) if f.blocks.is_empty() => continue,
            Err(e) => return Err(format!("{}: {e}", f.name)),
        };
        if f.linkage == Linkage::Local {
            protos.push_str(if split { "" } else { "static " });
        } else if f.linkage == Linkage::Weak {
            protos.push_str("__attribute__((weak)) ");
        }
        w!(protos, "{} {}({})", sig.ret, sig.cname, param_list(&sig));
        if f.linkage != Linkage::Local {
            w!(protos, " __asm__(\"{}\")", f.name);
        } else if split {
            protos.push_str(&local_label(&sig.cname));
        }
        let mut at = vec![];
        if f.attrs.noreturn {
            at.push("noreturn".to_string());
        }
        if f.attrs.noinline {
            at.push("noinline".into());
        }
        if f.attrs.cold {
            at.push("cold".into());
        }
        if f.attrs.no_builtins && !f.blocks.is_empty() {
            // Otherwise the loop inside memcpy becomes a call of memcpy.
            at.push("optimize(\"no-tree-loop-distribute-patterns\")".into());
        }
        if m.used.contains(&f.name) {
            at.push("used".into());
        }
        if let Some(s) = &f.section {
            at.push(format!("section(\"{s}\")"));
        }
        if !at.is_empty() {
            w!(protos, " __attribute__(({}))", at.join(", "));
        }
        protos.push_str(";\n");
        cx.sigs.insert(f.name.clone(), sig);
    }

    let mut aliases = HashMap::<_, String>::new();
    // LLVM merges equal functions and leaves an alias. The program itself uses the target; the
    // name is for others: the C compiler's own calls and other objects.
    for (i, (name, target, linkage)) in m.aliases.iter().enumerate() {
        let Const::Global(t) = target else { continue };
        let Some(s) = cx.sigs.get(t) else { continue };
        if *linkage == Linkage::Local || !m.functions.iter().any(|f| f.name == *t && !f.blocks.is_empty()) {
            continue;
        }
        let local = m.functions.iter().any(|f| f.name == *t && f.linkage == Linkage::Local);
        let to = match (local, split) {
            (true, true) => format!("ir2c.{}", s.cname),
            (true, false) => s.cname.clone(),
            (false, _) => t.to_string(),
        };
        w!(aliases.entry(t.clone()).or_default(), "{} alias_{i}({}) __asm__(\"{name}\") __attribute__((alias(\"{to}\")));\n", s.ret, param_list(s));
    }

    let (mut gdecl, mut gdef) = (String::new(), String::new());
    for g in &m.globals {
        cx.global(g, &mut gdecl, &mut gdef).map_err(|e| format!("{}: {e}", g.name))?;
    }

    let (mut bodies, mut parts, mut start) = (String::from("#if IR2C_PART == 0\n"), 1, 0);
    for f in m.functions.iter().filter(|f| !f.blocks.is_empty()) {
        if split && bodies.len() - start > opts.part_size {
            w!(bodies, "#endif\n#if IR2C_PART == {parts}\n");
            (parts, start) = (parts + 1, bodies.len());
        }
        let text = Func::new(&mut cx, f).run().map_err(|e| format!("in {}: {e}", f.name))?;
        bodies.push_str(aliases.get(&f.name).map_or("", |a| a));
        bodies.push_str(&text);
    }
    bodies.push_str("#endif\n");

    let mut out = String::from("#ifndef IR2C_PART\n#define IR2C_PART 0\n#endif\n");
    out.push_str(&opts.header);
    out.push('\n');
    out.push_str(include_str!("prelude.h"));
    w!(out, "_Static_assert(sizeof(P) == {}, \"pointer size\");\n", m.layout.ptr);
    out.push_str(&cx.agg_defs);
    for (size, align) in cx.byvals.keys() {
        w!(out, "typedef struct {{ u8 b[{size}]; }} __attribute__((aligned({align}), may_alias)) BV{size}_{align};\n");
    }
    out.push_str("#if IR2C_PART == 0\n");
    for a in &m.module_asm {
        w!(out, "__asm__({});\n", cstr(a.as_bytes()));
    }
    out.push_str("#endif\n");
    out.push_str(&protos);
    for l in cx.libs.values() {
        out.push_str(l);
    }
    out.push_str(&gdecl);
    w!(out, "#if IR2C_PART == 0\n{gdef}#endif\n");
    out.push_str(&bodies);
    Ok((out, parts))
}

fn param_list(s: &Sig) -> String {
    let mut p = s.params.join(", ");
    if s.varargs {
        p.push_str(if p.is_empty() { "" } else { ", ..." });
    } else if p.is_empty() {
        p.push_str("void");
    }
    p
}

fn cstr(b: &[u8]) -> String {
    let mut s = String::from("\"");
    for &c in b {
        match c {
            b'"' | b'\\' => {
                s.push('\\');
                s.push(c as char);
            }
            b'?' => s.push_str("\\?"),
            0x20..=0x7e => s.push(c as char),
            _ => {
                w!(s, "\\{c:03o}");
            }
        }
    }
    s.push('"');
    s
}

/// Whether the C type has room for values that the type itself does not have. The variable of an `undef` must then be set all
/// the same: an `i24` lives in 32 bits, and what is made of it (`zext`, then `or` with a byte above it) counts on the upper
/// eight being 0.
fn roomy(t: &Ty) -> bool {
    match t {
        Ty::Int(n) => *n == 1 || cbits(*n) != *n,
        Ty::Struct(f, _) => f.iter().any(roomy),
        Ty::Array(_, e) => roomy(e),
        _ => false,
    }
}

/// Bits of the C type that holds an integer of `n` bits.
fn cbits(n: u32) -> u32 {
    match n {
        1 => 1,
        2..=8 => 8,
        9..=16 => 16,
        17..=32 => 32,
        33..=64 => 64,
        65..=128 => 128,
        _ => 256,
    }
}

/// The C expression `e` of type `t`, rounded where an f32 result may have more digits than that.
fn single(t: &Ty, e: &str) -> String {
    if *t == Ty::F32 { format!("single({e})") } else { e.into() }
}

fn fsuffix(t: &Ty) -> Res<(&'static str, &'static str)> {
    match t {
        Ty::F32 => Ok(("32", "f")),
        Ty::F64 => Ok(("64", "")),
        _ => Err("only f32 and f64 are supported".into()),
    }
}

fn cfloat(bits: u64, t: &Ty) -> Res<String> {
    let (v, single) = match t {
        Ty::F32 => (f32::from_bits(bits as u32) as f64, true),
        Ty::F64 => (f64::from_bits(bits), false),
        _ => return Err("only f32 and f64 are supported".into()),
    };
    if !v.is_finite() {
        return Ok(if single { format!("bits_f32({bits:#x}u)") } else { format!("bits_f64({bits:#x}ull)") });
    }
    let b = v.to_bits();
    let (e, m) = ((b >> 52 & 2047) as i32, b & ((1 << 52) - 1));
    let sign = if v.is_sign_negative() { "-" } else { "" };
    let suffix = if single { "f" } else { "" };
    let body = if e == 0 && m == 0 {
        "0x0p+0".to_string()
    } else if e == 0 {
        format!("0x0.{m:013x}p-1022")
    } else {
        format!("0x1.{m:013x}p{:+}", e - 1023)
    };
    Ok(format!("({sign}{body}{suffix})"))
}

impl Cx<'_> {
    fn cty(&mut self, t: &Ty) -> Res<String> {
        Ok(match t {
            Ty::Void => "void".into(),
            Ty::Int(n) if *n <= 128 || *n == 256 => format!("u{}", cbits(*n)),
            Ty::Int(n) => return Err(format!("integers of {n} bits are not supported")),
            Ty::Ptr => "P".into(),
            Ty::F32 => "f32".into(),
            Ty::F64 => "f64".into(),
            Ty::Struct(..) | Ty::Array(..) => {
                if let Some(n) = self.aggs.get(t) {
                    return Ok(n.clone());
                }
                let mut def = String::from("typedef struct { ");
                match t {
                    Ty::Struct(f, _) => {
                        for (i, t) in f.iter().enumerate() {
                            w!(def, "{} f{i}; ", self.cty(t)?);
                        }
                    }
                    Ty::Array(n, e) => {
                        w!(def, "{} e[{}]; ", self.cty(e)?, (*n).max(1));
                    }
                    _ => unreachable!(),
                }
                let name = format!("S{}", self.aggs.len());
                w!(def, "}} {name};\n");
                self.agg_defs.push_str(&def);
                self.aggs.insert(t.clone(), name.clone());
                name
            }
            Ty::F16 | Ty::F128 => return Err("f16 and f128 are not supported".into()),
            Ty::Vector(..) => return Err("vectors are not supported (run the scalarizer first)".into()),
            Ty::Opaque | Ty::Meta => return Err("type without a value".into()),
        })
    }

    fn param_ty(&mut self, t: &Ty, byval: &Option<Ty>) -> Res<String> {
        match byval {
            Some(b) => {
                let k = (self.m.layout.size(b), self.m.layout.align(b));
                self.byvals.insert(k, ());
                Ok(format!("BV{}_{}", k.0, k.1))
            }
            None => self.cty(t),
        }
    }

    fn lib(&mut self, name: &str, ret: &str, params: &[&str]) -> String {
        if let Some(s) = self.sigs.get(name) {
            return s.cname.clone();
        }
        let c = format!("lib_{name}");
        let decl = format!("{ret} {c}({}) __asm__(\"{name}\");\n", params.join(", "));
        self.libs.insert(name.into(), decl);
        c
    }

    /// Address of a symbol as `P`.
    fn sym(&mut self, n: &Rc<str>) -> Res<String> {
        if let Some(c) = self.aliases.get(n).cloned() {
            return self.addr(&c);
        }
        if let Some(g) = self.globals.get(n) {
            return Ok(format!("((P)&{g})"));
        }
        if let Some(s) = self.sigs.get(n) {
            return Ok(format!("((P){})", s.cname));
        }
        Err(format!("unknown symbol {n}"))
    }

    fn addr(&mut self, c: &Const) -> Res<String> {
        Ok(match c {
            Const::Global(n) => self.sym(n)?,
            Const::Offset(b, o) => format!("({} + {o})", self.addr(b)?),
            Const::Null | Const::Zero | Const::Undef => "((P)0)".into(),
            Const::IntToPtr(c) => match &**c {
                Const::Int(v) => format!("((P)(UP){v:#x}u)"),
                Const::PtrToInt(p, _) => self.addr(p)?,
                c => format!("((P){})", self.addr(c)?),
            },
            Const::PtrToInt(p, _) => self.addr(p)?,
            Const::Int(v) => format!("((P)(UP){v:#x}u)"),
            _ => return Err(format!("unsupported address {c:?}")),
        })
    }

    fn konst(&mut self, c: &Const, t: &Ty) -> Res<String> {
        Ok(match (t, c) {
            (Ty::Ptr, c) => self.addr(c)?,
            (Ty::Int(n), Const::Int(v)) => int_lit(*v, *n),
            (Ty::Int(n), Const::Undef | Const::Zero | Const::Null) => int_lit(0, *n),
            (Ty::Int(n), Const::Sub(a, b)) => {
                let (Const::PtrToInt(a, _), Const::PtrToInt(b, _)) = (&**a, &**b) else {
                    return Err("unsupported constant difference".into());
                };
                let (a, b) = (self.addr(a)?, self.addr(b)?);
                let e = match cbits(*n).max(8) {
                    c @ ..=32 => format!("((u{c})((UP){a} - (UP){b}))"),
                    c => format!("((u{c})(UP){a} - (u{c})(UP){b})"),
                };
                if roomy(t) { format!("({})", Func::cut(&e, *n)) } else { e }
            }
            (Ty::Int(n), c) => {
                let e = format!("((u{})(UP){})", cbits(*n).max(8), self.addr(c)?);
                if roomy(t) { format!("({})", Func::cut(&e, *n)) } else { e }
            }
            (Ty::F32 | Ty::F64, Const::Float(b)) => cfloat(*b, t)?,
            (Ty::F32 | Ty::F64, _) => cfloat(0, t)?,
            (Ty::Struct(f, _), c) => {
                let f = f.clone();
                let name = self.cty(t)?;
                let mut s = format!("(({name}){{");
                for (i, ft) in f.iter().enumerate() {
                    let v = match c {
                        Const::Agg(v) => self.konst(&v[i].1, ft)?,
                        _ => self.konst(&Const::Undef, ft)?,
                    };
                    w!(s, ".f{i} = {v}, ");
                }
                s.push_str("})");
                s
            }
            (Ty::Array(n, e), c) => {
                let e = e.clone();
                let name = self.cty(t)?;
                let mut s = format!("(({name}){{{{");
                for i in 0..*n as usize {
                    let v = match c {
                        Const::Agg(v) => self.konst(&v[i].1, &e)?,
                        Const::Bytes(b) => b[i].to_string(),
                        _ => self.konst(&Const::Undef, &e)?,
                    };
                    w!(s, "{v}, ");
                }
                s.push_str("}})");
                s
            }
            _ => return Err(format!("unsupported constant {c:?} of type {t:?}")),
        })
    }

    /// Flattens an initial value to bytes and addresses.
    fn flatten(&mut self, t: &Ty, c: &Const, at: usize, bytes: &mut [u8], ptrs: &mut BTreeMap<usize, String>) -> Res<()> {
        let be = self.m.layout.big_endian;
        let mut put = |v: u128, n: usize| {
            for i in 0..n {
                let shift = 8 * if be { n - 1 - i } else { i };
                bytes[at + i] = (v >> shift) as u8;
            }
        };
        match (t, c) {
            (_, Const::Undef | Const::Zero | Const::Null) => {}
            (Ty::Int(n), Const::Int(v)) => {
                let size = self.m.layout.store_size(t) as usize;
                put(mask(*v, *n), size);
            }
            (Ty::F32, Const::Float(b)) => put(*b as u128, 4),
            (Ty::F64, Const::Float(b)) => put(*b as u128, 8),
            (Ty::F16, Const::Float(b)) => put(*b as u128, 2),
            (Ty::Array(..), Const::Bytes(b)) => bytes[at..at + b.len()].copy_from_slice(b),
            (Ty::Array(_, e), Const::Agg(v)) => {
                let size = self.m.layout.size(e) as usize;
                for (i, (t, c)) in v.iter().enumerate() {
                    self.flatten(t, c, at + i * size, bytes, ptrs)?;
                }
            }
            (Ty::Struct(..), Const::Agg(v)) => {
                let off = self.m.layout.offsets(t);
                for ((t, c), o) in v.iter().zip(off) {
                    self.flatten(t, c, at + o as usize, bytes, ptrs)?;
                }
            }
            (Ty::Ptr, Const::IntToPtr(i)) if matches!(**i, Const::Int(_)) => {
                let Const::Int(v) = **i else { unreachable!() };
                put(v, self.m.layout.ptr as usize);
            }
            (Ty::Ptr, _) => {
                let a = self.addr(c)?;
                ptrs.insert(at, a);
            }
            (Ty::Int(n), Const::PtrToInt(p, _)) if *n == self.m.layout.ptr * 8 => {
                let a = self.addr(p)?;
                ptrs.insert(at, a);
            }
            _ => return Err(format!("unsupported initial value {c:?} of type {t:?}")),
        }
        Ok(())
    }

    fn global(&mut self, g: &Global, decl: &mut String, def: &mut String) -> Res<()> {
        let name = self.globals[&g.name].clone();
        let mut size = self.m.layout.size(&g.ty) as usize;
        let sect = g.section.as_ref().map_or(String::new(), |s| format!(", section(\"{s}\")"));
        let split = self.opts.part_size > 0;
        let label = match g.linkage {
            Linkage::Local if split => local_label(&name),
            Linkage::Local => String::new(),
            _ => format!(" __asm__(\"{}\")", g.name),
        };
        let Some(init) = &g.init else {
            w!(decl, "extern u8 {name}[]{label};\n");
            return Ok(());
        };
        let mut bytes = vec![0u8; size];
        let mut ptrs = BTreeMap::new();
        self.flatten(&g.ty, init, 0, &mut bytes, &mut ptrs)?;
        if size == 0 {
            size = 1; // C has no empty objects, and the address must exist
            bytes.push(0);
        }
        // Runs of bytes between the addresses become one array each.
        let ps = self.m.layout.ptr as usize;
        let (mut fields, mut init) = (String::new(), String::new());
        let zero = ptrs.is_empty() && bytes.iter().all(|b| *b == 0);
        let (mut at, mut n) = (0, 0);
        for end in ptrs.keys().copied().chain([size]) {
            if at < end {
                w!(fields, "u8 b{n}[{}]; ", end - at);
                init.push('{');
                for b in &bytes[at..end] {
                    w!(init, "{b},");
                }
                init.push_str("}, ");
                n += 1;
            }
            if let Some(s) = ptrs.get(&end) {
                w!(fields, "P b{n}; ");
                w!(init, "{s}, ");
                n += 1;
                at = end + ps;
            }
        }
        let st = match g.linkage {
            Linkage::Local if split => "",
            Linkage::Local => "static ",
            Linkage::Weak => "__attribute__((weak)) ",
            Linkage::External => "",
        };
        let konst = if g.constant { "const " } else { "" };
        let used = if self.m.used.contains(&g.name) { ", used" } else { "" };
        w!(decl, "struct T{name} {{ {fields}}} __attribute__((packed, may_alias));\n");
        let ext = if split || g.linkage == Linkage::External { "extern " } else { "" };
        w!(decl, "{ext}{st}{konst}struct T{name} {name}{label} __attribute__((aligned({}){sect}{used}));\n", g.align.max(1));
        w!(def, "{st}{konst}struct T{name} {name}");
        if zero && !g.constant {
            def.push_str(" = {};\n");
        } else {
            w!(def, " = {{ {init}}};\n");
        }
        Ok(())
    }
}

fn int_lit(v: u128, n: u32) -> String {
    match cbits(n) {
        64 => format!("{v:#x}ull"),
        128 => format!("mk128({:#x}ull, {:#x}ull)", (v >> 64) as u64, v as u64),
        256 => format!("mk256(mk128(0, 0), {})", int_lit(v, 128)),
        1 => v.to_string(),
        _ if v < 10 => format!("{v}u"),
        _ => format!("{v:#x}u"),
    }
}

/// Whether the 64-bit result of this is known to fit in a u32 and in an i32.
fn fits_32(op: &Op) -> (bool, bool) {
    match op {
        Op::Cast(CastOp::ZExt, Ty::Int(n), _, Ty::Int(64)) => (*n <= 32, *n < 32),
        Op::Cast(CastOp::SExt, Ty::Int(n), _, Ty::Int(64)) => (false, *n <= 32),
        Op::Bin(BinOp::LShr, Ty::Int(64), _, Val::Const(Const::Int(n))) => (*n >= 32, *n > 32),
        Op::Bin(BinOp::AShr, Ty::Int(64), _, Val::Const(Const::Int(n))) => (false, *n >= 32),
        Op::Bin(BinOp::And, Ty::Int(64), _, m @ Val::Const(_)) => {
            let (u, i) = const_fits_32(m);
            (u, u && i)
        }
        _ => (false, false),
    }
}
fn const_fits_32(v: &Val) -> (bool, bool) {
    match v {
        Val::Const(Const::Int(n)) => {
            let n = *n as u64 as i64;
            (u32::try_from(n).is_ok(), i32::try_from(n).is_ok())
        }
        _ => (false, false),
    }
}

/// Whether nothing sets the C variable of `v`: a phi or insertvalue has an undefined value there, and any bits will do.
fn unset(v: &Val, t: &Ty) -> bool {
    matches!(v, Val::Const(Const::Undef)) && !roomy(t)
}

/// Of each value: whether it may come from a C variable or from memory that nobody has set. Only `freeze` asks.
fn loose(f: &Function) -> Vec<bool> {
    let mut loose = vec![false; f.locals as usize];
    if !f.blocks.iter().flat_map(|b| &b.insts).any(|i| matches!(i.op, Op::Freeze(..))) {
        return loose;
    }
    for p in f.params.iter().filter(|p| p.id != u32::MAX) {
        loose[p.id as usize] = !p.noundef && p.byval.is_none();
    }
    // Loops lead values back to a phi above, so until nothing changes.
    let mut again = true;
    while again {
        again = false;
        for i in f.blocks.iter().flat_map(|b| &b.insts) {
            let Some(r) = i.res.filter(|r| !loose[*r as usize]) else { continue };
            let from = |v: &Val| matches!(v, Val::Local(l) if loose[*l as usize]);
            let now = match &i.op {
                Op::Phi(t, vals) => vals.iter().any(|(v, _)| unset(v, t) || from(v)),
                Op::Insert(t, v, _, e, _) => unset(v, t) || from(v) || from(e),
                Op::Bin(_, _, a, b) | Op::ICmp(_, _, a, b) | Op::FCmp(_, _, a, b) => from(a) || from(b),
                Op::FNeg(_, v) | Op::Cast(_, _, v, _) | Op::Extract(_, v, _) => from(v),
                Op::Gep { base, idx, .. } => from(base) || idx.iter().any(|(_, v)| from(v)),
                Op::Select(c, _, a, b) => from(c) || from(a) || from(b),
                Op::Freeze(..) | Op::Alloca { .. } => false,
                _ => true,
            };
            loose[r as usize] = now;
            again |= now;
        }
    }
    loose
}

struct Func<'a, 'm> {
    cx: &'a mut Cx<'m>,
    f: &'a Function,
    types: Vec<Option<Ty>>,
    /// Of 64-bit values: whether they are known to fit in a u32 and in an i32.
    fits: Vec<(bool, bool)>,
    /// See [`loose`].
    loose: Vec<bool>,
    out: String,
    decls: String,
    /// phi nodes per label: (result, type, [(value, from)])
    phis: HashMap<u32, Vec<(u32, Ty, Vec<(Val, u32)>)>>,
    tmp: u32,
}

impl<'a, 'm> Func<'a, 'm> {
    fn new(cx: &'a mut Cx<'m>, f: &'a Function) -> Self {
        let mut phis: HashMap<u32, Vec<_>> = HashMap::new();
        let mut fits = vec![(false, false); f.locals as usize];
        for b in &f.blocks {
            for i in &b.insts {
                if let Some(r) = i.res {
                    fits[r as usize] = fits_32(&i.op);
                }
                if let (Op::Phi(t, v), Some(r)) = (&i.op, i.res) {
                    phis.entry(b.label).or_default().push((r, t.clone(), v.clone()));
                }
            }
        }
        Func { cx, f, types: vec![None; f.locals as usize], fits, loose: loose(f), out: String::new(), decls: String::new(), phis, tmp: 0 }
    }

    fn run(mut self) -> Res<String> {
        let f = self.f;
        let sig = &self.cx.sigs[&f.name];
        let mut head = String::new();
        if f.linkage == Linkage::Local && self.cx.opts.part_size == 0 {
            head.push_str("static ");
        }
        let (ret, cn, ptypes) = (sig.ret.clone(), sig.cname.clone(), sig.params.clone());
        let mut plist = vec![];
        for (i, p) in f.params.iter().enumerate() {
            if p.id == u32::MAX {
                plist.push(format!("{} unused{i}", ptypes[i]));
            } else if p.byval.is_some() {
                plist.push(format!("{} v{}_b", ptypes[i], p.id));
                w!(self.decls, "  P v{0} = (P)&v{0}_b;\n", p.id);
            } else {
                plist.push(format!("{} v{}", ptypes[i], p.id));
            }
        }
        if f.varargs {
            return Err("functions with variable arguments cannot be defined".into());
        }
        w!(head, "{ret} {cn}({})\n{{\n", if plist.is_empty() { "void".into() } else { plist.join(", ") });
        for (n, b) in f.blocks.iter().enumerate() {
            w!(self.out, "L{}:;\n", b.label);
            for i in &b.insts {
                self.inst(i, b.label, n == 0).map_err(|e| format!("{e}\n  at {i:?}"))?;
            }
        }
        for (id, t) in self.types.iter().enumerate() {
            if let Some(t) = t {
                w!(self.decls, "  {} v{id};\n", self.cx.cty(t)?);
            }
        }
        Ok(format!("{head}{}{}}}\n", self.decls, self.out))
    }

    fn v(&mut self, v: &Val, t: &Ty) -> Res<String> {
        match v {
            Val::Local(n) => Ok(format!("v{n}")),
            Val::Const(c) => self.cx.konst(c, t),
            Val::None => Err("value expected".into()),
        }
    }
    fn p(&mut self, v: &Val) -> Res<String> {
        self.v(v, &Ty::Ptr)
    }
    fn set(&mut self, r: Option<u32>, t: &Ty, e: &str) {
        if let Some(r) = r {
            self.types[r as usize] = Some(t.clone());
            w!(self.out, "  v{r} = {e};\n");
        }
    }
    fn line(&mut self, s: &str) {
        w!(self.out, "  {s}\n");
    }

    /// `e`, an integer of `n` bits, as a signed C value of the same size.
    fn sx(e: &str, n: u32) -> String {
        let c = cbits(n);
        if n == 1 {
            format!("(-(i32){e})")
        } else if c == n {
            format!("(i{c}){e}")
        } else {
            let k = c.max(32);
            format!("((i{k})((u{k}){e} << {0}) >> {0})", k - n)
        }
    }
    /// Cuts the C expression `e` down to `n` bits.
    fn cut(e: &str, n: u32) -> String {
        let c = cbits(n);
        if n == 1 {
            format!("({e}) & 1")
        } else if c == n {
            format!("(u{c})({e})")
        } else {
            let m = (1u128 << n) - 1;
            format!("({e}) & {}", int_lit(m, n.max(32)))
        }
    }

    fn bin(&mut self, o: BinOp, t: &Ty, a: &str, b: &str) -> Res<String> {
        if let Ty::F32 | Ty::F64 = t {
            let c = match o {
                BinOp::FAdd => '+',
                BinOp::FSub => '-',
                BinOp::FMul => '*',
                BinOp::FDiv => '/',
                BinOp::FRem => {
                    let (n, s) = fsuffix(t)?;
                    let ty = format!("f{n}");
                    let f = self.cx.lib(&format!("fmod{s}"), &ty, &[&ty, &ty]);
                    return Ok(format!("{f}({a}, {b})"));
                }
                _ => return Err("integer operation on floats".into()),
            };
            return Ok(single(t, &format!("{a} {c} {b}")));
        }
        let Ty::Int(n) = *t else { return Err(format!("{o:?} on {t:?}")) };
        let c = cbits(n);
        if c == 128 {
            if n != 128 {
                return self.bin_wide(o, n, a, b);
            }
            let f = match o {
                BinOp::Add => "add128",
                BinOp::Sub => "sub128",
                BinOp::Mul => "mul128",
                BinOp::And => "and128",
                BinOp::Or => "or128",
                BinOp::Xor => "xor128",
                BinOp::Shl => "shl128",
                BinOp::LShr => "lshr128",
                BinOp::AShr => "ashr128",
                BinOp::UDiv | BinOp::SDiv | BinOp::URem | BinOp::SRem => {
                    let name = match o {
                        BinOp::UDiv => "__udivti3",
                        BinOp::SDiv => "__divti3",
                        BinOp::URem => "__umodti3",
                        _ => "__modti3",
                    };
                    let f = self.cx.lib(name, "u128", &["u128", "u128"]);
                    return Ok(format!("{f}({a}, {b})"));
                }
                _ => return Err("float operation on integers".into()),
            };
            return Ok(format!("{f}({a}, {b})"));
        }
        if c == 256 {
            // Only what multiplying two 128-bit numbers takes, as printing them does.
            let f = match o {
                BinOp::Add => "add256",
                BinOp::Mul => "mul256",
                BinOp::Or => "or256",
                BinOp::Shl => "shl256",
                BinOp::LShr => "lshr256",
                _ => return Err(format!("{o:?} of 256 bits is not supported")),
            };
            return Ok(format!("{f}({a}, {b})"));
        }
        let k = c.max(32);
        let (ua, ub) = (format!("(u{k}){a}"), format!("(u{k}){b}"));
        Ok(match o {
            BinOp::Add => Self::cut(&format!("{ua} + {ub}"), n),
            BinOp::Sub => Self::cut(&format!("{ua} - {ub}"), n),
            BinOp::Mul if k == 64 => Self::cut(&format!("mul64({a}, {b})"), n),
            BinOp::Mul => Self::cut(&format!("{ua} * {ub}"), n),
            BinOp::Shl => Self::cut(&format!("{ua} << (u32){b}"), n),
            BinOp::LShr => format!("{ua} >> (u32){b}"),
            BinOp::AShr => Self::cut(&format!("{} >> (u32){b}", Self::sx(a, n)), n),
            BinOp::And => format!("{a} & {b}"),
            BinOp::Or => format!("{a} | {b}"),
            BinOp::Xor => format!("{a} ^ {b}"),
            BinOp::UDiv => format!("{ua} / {ub}"),
            BinOp::URem => format!("{ua} % {ub}"),
            BinOp::SDiv => Self::cut(&format!("{} / {}", Self::sx(a, n), Self::sx(b, n)), n),
            BinOp::SRem => Self::cut(&format!("{} % {}", Self::sx(a, n), Self::sx(b, n)), n),
            _ => return Err("float operation on integers".into()),
        })
    }

    /// 65 to 127 bits: computed in 128 bits and masked.
    fn bin_wide(&mut self, o: BinOp, n: u32, a: &str, b: &str) -> Res<String> {
        let w = Ty::Int(128);
        let sign = |x: &str| format!("ashr128(shl128({x}, mk128(0, {0})), mk128(0, {0}))", 128 - n);
        let e = match o {
            BinOp::SDiv | BinOp::SRem => self.bin(o, &w, &sign(a), &sign(b))?,
            BinOp::AShr => self.bin(o, &w, &sign(a), b)?,
            _ => self.bin(o, &w, a, b)?,
        };
        Ok(format!("and128({e}, {})", int_lit((1u128 << n) - 1, 128)))
    }

    fn icmp(&mut self, pred: &str, t: &Ty, a: &str, b: &str) -> Res<String> {
        let n = match t {
            Ty::Ptr => {
                let s = pred.starts_with('s') && pred.len() == 3;
                let c = if s { "IP" } else { "UP" };
                return Ok(format!("({c}){a} {} ({c}){b}", cmp_op(pred)));
            }
            Ty::Int(n) => *n,
            _ => return Err(format!("comparison of {t:?}")),
        };
        if cbits(n) == 128 {
            let up = |x: &str| format!("shl128({x}, mk128(0, {}))", 128 - n);
            let (a, b) = if pred.starts_with('s') && n < 128 { (up(a), up(b)) } else { (a.into(), b.into()) };
            return Ok(match pred {
                "eq" => format!("eq128({a}, {b})"),
                "ne" => format!("!eq128({a}, {b})"),
                "ult" => format!("ult128({a}, {b})"),
                "ugt" => format!("ult128({b}, {a})"),
                "uge" => format!("!ult128({a}, {b})"),
                "ule" => format!("!ult128({b}, {a})"),
                "slt" => format!("slt128({a}, {b})"),
                "sgt" => format!("slt128({b}, {a})"),
                "sge" => format!("!slt128({a}, {b})"),
                _ => format!("!slt128({b}, {a})"),
            });
        }
        if pred.starts_with('s') {
            Ok(format!("{} {} {}", Self::sx(a, n), cmp_op(pred), Self::sx(b, n)))
        } else {
            Ok(format!("{a} {} {b}", cmp_op(pred)))
        }
    }

    /// The low `n` bits of a 256-bit number.
    fn cast_low(&mut self, v: &str, n: u32) -> Res<String> {
        match n {
            128 => Ok(format!("{v}.lo")),
            _ => self.cast(CastOp::Trunc, &Ty::Int(128), &format!("{v}.lo"), &Ty::Int(n)),
        }
    }

    fn cast(&mut self, o: CastOp, from: &Ty, v: &str, to: &Ty) -> Res<String> {
        let ct = self.cx.cty(to)?;
        Ok(match (o, from, to) {
            (CastOp::Trunc, Ty::Int(256), Ty::Int(b)) => self.cast_low(v, *b)?,
            (CastOp::ZExt, Ty::Int(a), Ty::Int(256)) => {
                let low = if cbits(*a) == 128 { v.into() } else { format!("mk128(0, {v})") };
                format!("mk256(mk128(0, 0), {low})")
            }
            (CastOp::SExt, Ty::Int(_), Ty::Int(256)) => return Err("signed 256-bit numbers are not supported".into()),
            (CastOp::Trunc, Ty::Int(a), Ty::Int(b)) => {
                if cbits(*a) == 128 {
                    if cbits(*b) == 128 {
                        format!("and128({v}, {})", int_lit((1u128 << b) - 1, 128))
                    } else {
                        Self::cut(&format!("{v}.lo"), *b)
                    }
                } else {
                    Self::cut(v, *b)
                }
            }
            (CastOp::ZExt, Ty::Int(a), Ty::Int(b)) => {
                if cbits(*b) == 128 {
                    if cbits(*a) == 128 { v.into() } else { format!("mk128(0, {v})") }
                } else {
                    format!("({ct}){v}")
                }
            }
            (CastOp::SExt, Ty::Int(a), Ty::Int(b)) => {
                if cbits(*b) == 128 {
                    let e = if cbits(*a) == 128 {
                        format!("ashr128(shl128({v}, mk128(0, {0})), mk128(0, {0}))", 128 - a)
                    } else {
                        let s = Self::sx(v, *a);
                        format!("mk128((u64)((i64){s} >> 63), (u64)(i64){s})")
                    };
                    if *b == 128 { e } else { format!("and128({e}, {})", int_lit((1u128 << b) - 1, 128)) }
                } else {
                    let k = cbits(*b).max(32);
                    Self::cut(&format!("(u{k})(i{k}){}", Self::sx(v, *a)), *b)
                }
            }
            (CastOp::FpTrunc | CastOp::FpExt, _, _) => single(to, &format!("({ct}){v}")),
            (CastOp::FpToUi | CastOp::FpToSi, _, Ty::Int(n)) => {
                let signed = o == CastOp::FpToSi;
                match cbits(*n) {
                    128 => {
                        let (_, s) = fsuffix(from)?;
                        let k = if s == "f" { "s" } else { "d" };
                        let name = format!("__fix{}{k}fti", if signed { "" } else { "uns" });
                        let ft = self.cx.cty(from)?;
                        let f = self.cx.lib(&name, "u128", &[&ft]);
                        if *n == 128 { format!("{f}({v})") } else { format!("and128({f}({v}), {})", int_lit((1u128 << n) - 1, 128)) }
                    }
                    64 if signed => Self::cut(&format!("(u64)(i64){v}"), *n),
                    // A number too large for the type gives any value, but one of the type.
                    64 => Self::cut(&format!("(u64){v}"), *n),
                    32 if !signed => Self::cut(&format!("(u32){v}"), *n),
                    _ => Self::cut(&format!("(u32)(i32){v}"), *n),
                }
            }
            (CastOp::UiToFp | CastOp::SiToFp, Ty::Int(n), _) => {
                if cbits(*n) == 128 {
                    let (_, s) = fsuffix(to)?;
                    let k = if s == "f" { "s" } else { "d" };
                    let signed = o == CastOp::SiToFp;
                    let f = self.cx.lib(&format!("__float{}ti{k}f", if signed { "" } else { "un" }), &ct, &["u128"]);
                    format!("{f}({v})")
                } else if o == CastOp::SiToFp {
                    single(to, &format!("({ct}){}", Self::sx(v, *n)))
                } else if cbits(*n) < 32 {
                    format!("({ct})(i32){v}")
                } else {
                    single(to, &format!("({ct}){v}"))
                }
            }
            (CastOp::PtrToInt, _, Ty::Int(n)) => {
                if cbits(*n) == 128 { format!("mk128(0, (UP){v})") } else { Self::cut(&format!("(UP){v}"), *n) }
            }
            (CastOp::IntToPtr, Ty::Int(n), _) => {
                if cbits(*n) == 128 { format!("(P)(UP){v}.lo") } else { format!("(P)(UP){v}") }
            }
            (CastOp::BitCast, a, b) if a == b => v.into(),
            (CastOp::BitCast, Ty::Int(32), Ty::F32) => format!("bits_f32({v})"),
            (CastOp::BitCast, Ty::Int(64), Ty::F64) => format!("bits_f64({v})"),
            (CastOp::BitCast, Ty::F32, Ty::Int(32)) => format!("f32_bits({v})"),
            (CastOp::BitCast, Ty::F64, Ty::Int(64)) => format!("f64_bits({v})"),
            _ => return Err(format!("unsupported conversion {o:?} from {from:?} to {to:?}")),
        })
    }

    /// Loads (`dst` is a C lvalue) or stores a value of any type.
    fn mem(&mut self, load: bool, t: &Ty, val: &str, ptr: &str, off: u64, align: u32, vol: bool) -> Res<()> {
        let at = |o: u64| if o == 0 { ptr.to_string() } else { format!("({ptr} + {o})") };
        let align_at = |o: u64| {
            let a = align.clamp(1, 8);
            if o == 0 { a } else { a.min(1 << o.trailing_zeros().min(3)) }
        };
        let q = if vol { "volatile " } else { "" };
        let be = self.cx.m.layout.big_endian;
        let scalar = |c: &str, o: u64| format!("*({q}{c}_a{}*){}", align_at(o), at(o));
        match t {
            Ty::Int(n) => {
                let size = self.cx.m.layout.store_size(t);
                match (cbits(*n), size) {
                    (1, _) if load => self.line(&format!("{val} = {} & 1;", scalar("u8", off))),
                    (1, _) => self.line(&format!("{} = {val};", scalar("u8", off))),
                    (128, 16) => {
                        let (h, l) = if be { (off, off + 8) } else { (off + 8, off) };
                        for (part, o) in [("hi", h), ("lo", l)] {
                            let m = scalar("u64", o);
                            self.line(&if load { format!("{val}.{part} = {m};") } else { format!("{m} = {val}.{part};") });
                        }
                    }
                    (c, s) if c as u64 == s * 8 => {
                        let m = scalar(&format!("u{c}"), off);
                        self.line(&if load { format!("{val} = {m};") } else { format!("{m} = {val};") });
                    }
                    (c, s) => {
                        // An odd number of bytes, one at a time.
                        let mut parts = vec![];
                        for i in 0..s {
                            let shift = 8 * if be { s - 1 - i } else { i };
                            let m = scalar("u8", off + i);
                            if c == 128 {
                                let (half, sh) = if shift >= 64 { ("hi", shift - 64) } else { ("lo", shift) };
                                if load {
                                    if i == 0 {
                                        self.line(&format!("{val} = mk128(0, 0);"));
                                    }
                                    self.line(&format!("{val}.{half} |= (u64){m} << {sh};"));
                                } else {
                                    self.line(&format!("{m} = (u8)({val}.{half} >> {sh});"));
                                }
                            } else if load {
                                parts.push(format!("(u{c}){m} << {shift}"));
                            } else {
                                self.line(&format!("{m} = (u8)({val} >> {shift});"));
                            }
                        }
                        if !parts.is_empty() {
                            self.line(&format!("{val} = {};", parts.join(" | ")));
                        }
                    }
                }
                // Memory that nobody wrote may hold bits above the highest one.
                if load && *n != 1 && *n % 8 != 0 {
                    let e = if cbits(*n) == 128 {
                        format!("and128({val}, {})", int_lit((1u128 << n) - 1, 128))
                    } else {
                        Self::cut(val, *n)
                    };
                    self.line(&format!("{val} = {e};"));
                }
            }
            Ty::Ptr | Ty::F32 | Ty::F64 => {
                let c = self.cx.cty(t)?;
                let m = scalar(&c, off);
                self.line(&if load { format!("{val} = {m};") } else { format!("{m} = {val};") });
            }
            Ty::Struct(f, _) => {
                let offs = self.cx.m.layout.offsets(t);
                for (i, (t, o)) in f.iter().zip(offs).enumerate() {
                    self.mem(load, t, &format!("{val}.f{i}"), ptr, off + o, align, vol)?;
                }
            }
            Ty::Array(n, e) => {
                let size = self.cx.m.layout.size(e);
                for i in 0..*n {
                    self.mem(load, e, &format!("{val}.e[{i}]"), ptr, off + i * size, align, vol)?;
                }
            }
            _ => return Err(format!("cannot load or store {t:?}")),
        }
        Ok(())
    }

    fn gep(&mut self, base: &Val, ty: &Ty, idx: &[(Ty, Val)], inbounds: bool) -> Res<String> {
        let b = self.p(base)?;
        let l = self.cx.m.layout.clone();
        let mut t = ty.clone();
        let mut off = 0i64;
        let mut terms = String::new();
        for (n, (it, i)) in idx.iter().enumerate() {
            let k = match i {
                Val::Const(c) => Some(crate::parse::const_int(it, c).ok_or("index is not a number")?),
                _ => None,
            };
            let (scale, next) = if n == 0 {
                (l.size(&t) as i64, t.clone())
            } else if let Ty::Struct(..) = t {
                let (o, next) = step(&l, &t, Some(k.ok_or("variable index into a struct")?))?;
                off += o;
                t = next;
                continue;
            } else {
                let (_, e) = step(&l, &t, None)?;
                (l.size(&e) as i64, e)
            };
            match k {
                Some(k) => off += k * scale,
                None => {
                    let Ty::Int(bits) = it else { return Err("bad index".into()) };
                    let e = self.v(i, it)?;
                    let e = if cbits(*bits) == 128 { format!("(IP){e}.lo") } else { format!("(IP){}", Self::sx(&e, *bits)) };
                    if scale == 1 {
                        w!(terms, " + {e}");
                    } else if scale != 0 {
                        w!(terms, " + {e} * {scale}");
                    }
                }
            }
            t = next;
        }
        if off != 0 {
            w!(terms, " {} {}", if off < 0 { '-' } else { '+' }, off.unsigned_abs());
        }
        Ok(if terms.is_empty() {
            b
        } else if inbounds {
            format!("{b}{terms}")
        } else {
            // May leave the object and come back, which C pointers must not.
            format!("(P)((UP){b}{terms})")
        })
    }

    /// Makes the value of `e` one that stays. A C variable nobody has set may read differently each time.
    fn settle(&mut self, t: &Ty, e: &str) {
        match t {
            Ty::Struct(f, _) => f.iter().enumerate().for_each(|(i, t)| self.settle(t, &format!("{e}.f{i}"))),
            Ty::Array(n, t) => (0..*n).for_each(|i| self.settle(t, &format!("{e}.e[{i}]"))),
            Ty::Int(256) => ["hi", "lo"].iter().for_each(|h| self.settle(&Ty::Int(128), &format!("{e}.{h}"))),
            Ty::Int(65..) => ["hi", "lo"].iter().for_each(|h| self.settle(&Ty::Int(64), &format!("{e}.{h}"))),
            _ => self.line(&format!("__asm__(\"\" : \"+g\"({e}));")),
        }
    }

    /// Leaves block `from` for `to`: sets the phi nodes there, all at once, and jumps.
    fn edge(&mut self, from: u32, to: u32) -> Res<String> {
        let mut s = String::new();
        if let Some(list) = self.phis.get(&to).cloned() {
            let ids: Vec<u32> = list.iter().map(|p| p.0).collect();
            let mut late = String::new();
            for (r, t, vals) in &list {
                let Some((v, _)) = vals.iter().find(|x| x.1 == from) else { return Err("phi misses a block".into()) };
                self.types[*r as usize] = Some(t.clone());
                if unset(v, t) || matches!(v, Val::Local(l) if l == r) {
                    continue;
                }
                let e = self.v(v, t)?;
                if matches!(v, Val::Local(l) if ids.contains(l)) {
                    self.tmp += 1;
                    let ct = self.cx.cty(t)?;
                    w!(s, "{ct} t{} = {e}; ", self.tmp);
                    w!(late, "v{r} = t{}; ", self.tmp);
                } else {
                    w!(late, "v{r} = {e}; ");
                }
            }
            s.push_str(&late);
        }
        w!(s, "goto L{to};");
        Ok(format!("{{ {s} }}"))
    }

    fn inst(&mut self, i: &Inst, block: u32, entry: bool) -> Res<()> {
        let r = i.res;
        match &i.op {
            Op::Phi(t, _) => {
                if let Some(r) = r {
                    self.types[r as usize] = Some(t.clone());
                }
            }
            Op::Bin(o, t, a, b) => {
                let fit = |v: &Val| match v {
                    Val::Local(n) => self.fits[*n as usize],
                    v => const_fits_32(v),
                };
                let ((ua, ia), (ub, ib)) = (fit(a), fit(b));
                let (a, b) = (self.v(a, t)?, self.v(b, t)?);
                let e = match (o, t) {
                    (BinOp::Mul, Ty::Int(64)) if ua && ub => format!("umul32((u32){a}, (u32){b})"),
                    (BinOp::Mul, Ty::Int(64)) if ia && ib => format!("smul32((u32){a}, (u32){b})"),
                    _ => self.bin(*o, t, &a, &b)?,
                };
                self.set(r, t, &e);
            }
            Op::FNeg(t, a) => {
                let a = self.v(a, t)?;
                self.set(r, t, &format!("-{a}"));
            }
            Op::ICmp(p, t, a, b) => {
                let (a, b) = (self.v(a, t)?, self.v(b, t)?);
                let e = self.icmp(p, t, &a, &b)?;
                self.set(r, &Ty::Int(1), &e);
            }
            Op::FCmp(p, t, a, b) => {
                let (a, b) = (self.v(a, t)?, self.v(b, t)?);
                let e = match *p {
                    "oeq" => format!("{a} == {b}"),
                    "une" => format!("{a} != {b}"),
                    "ogt" => format!("__builtin_isgreater({a}, {b})"),
                    "oge" => format!("__builtin_isgreaterequal({a}, {b})"),
                    "olt" => format!("__builtin_isless({a}, {b})"),
                    "ole" => format!("__builtin_islessequal({a}, {b})"),
                    "one" => format!("__builtin_islessgreater({a}, {b})"),
                    "ord" => format!("!__builtin_isunordered({a}, {b})"),
                    "uno" => format!("__builtin_isunordered({a}, {b})"),
                    "ueq" => format!("!__builtin_islessgreater({a}, {b})"),
                    "ugt" => format!("!__builtin_islessequal({a}, {b})"),
                    "uge" => format!("!__builtin_isless({a}, {b})"),
                    "ult" => format!("!__builtin_isgreaterequal({a}, {b})"),
                    "ule" => format!("!__builtin_isgreater({a}, {b})"),
                    "true" => "1".into(),
                    _ => "0".into(),
                };
                self.set(r, &Ty::Int(1), &e);
            }
            Op::Cast(o, from, v, to) => {
                let v = self.v(v, from)?;
                let e = self.cast(*o, from, &v, to)?;
                self.set(r, to, &e);
            }
            Op::Gep { base, ty, idx, inbounds } => {
                let e = self.gep(base, ty, idx, *inbounds)?;
                self.set(r, &Ty::Ptr, &e);
            }
            Op::Load { ty, ptr, align, volatile, atomic } => {
                let Some(r) = r else { return Ok(()) };
                self.types[r as usize] = Some(ty.clone());
                let p = self.p(ptr)?;
                if *atomic {
                    if *ty == Ty::Int(64) {
                        self.line(&format!("v{r} = aload64({p});"));
                    } else {
                        self.mem(true, ty, &format!("v{r}"), &p, 0, *align, true)?;
                        self.line("BARRIER();");
                    }
                } else {
                    self.mem(true, ty, &format!("v{r}"), &p, 0, *align, *volatile)?;
                }
            }
            Op::Store { ty, val, ptr, align, volatile, atomic } => {
                if matches!(val, Val::Const(Const::Undef)) && !*volatile {
                    return Ok(());
                }
                let p = self.p(ptr)?;
                let mut v = self.v(val, ty)?;
                if matches!(ty, Ty::Struct(..) | Ty::Array(..) | Ty::Int(65..)) && matches!(val, Val::Const(_)) {
                    self.tmp += 1;
                    let ct = self.cx.cty(ty)?;
                    let t = format!("t{}", self.tmp);
                    self.line(&format!("{ct} {t} = {v};"));
                    v = t;
                }
                if *atomic {
                    if *ty == Ty::Int(64) {
                        self.line(&format!("astore64({p}, {v});"));
                    } else {
                        self.line("BARRIER();");
                        self.mem(false, ty, &v, &p, 0, *align, true)?;
                        self.line("BARRIER();");
                    }
                } else {
                    self.mem(false, ty, &v, &p, 0, *align, *volatile)?;
                }
            }
            Op::Alloca { ty, count, align } => {
                let Some(r) = r else { return Ok(()) };
                let size = self.cx.m.layout.size(ty);
                let mut align = (*align).max(1);
                if self.cx.opts.max_stack_align > 0 {
                    align = align.min(self.cx.opts.max_stack_align);
                }
                let fixed = match count {
                    None => Some(1),
                    Some((t, Val::Const(c))) => crate::parse::const_int(t, c),
                    _ => None,
                };
                let e = match fixed {
                    Some(n) if entry => {
                        let n = (n as u64 * size).max(1);
                        w!(self.decls, "  u8 v{r}_m[{n}] __attribute__((aligned({align})));\n");
                        format!("v{r}_m")
                    }
                    _ => {
                        let (t, c) = count.as_ref().ok_or("alloca outside the first block")?;
                        let c = self.v(c, t)?;
                        format!("__builtin_alloca_with_align({c} * {size}, {})", align * 8)
                    }
                };
                self.set(Some(r), &Ty::Ptr, &e);
            }
            Op::Select(c, t, a, b) => {
                let c = self.v(c, &Ty::Int(1))?;
                let (a, b) = (self.v(a, t)?, self.v(b, t)?);
                self.set(r, t, &format!("{c} ? {a} : {b}"));
            }
            Op::Freeze(t, v) => {
                let e = self.v(v, t)?;
                self.set(r, t, &e);
                if let (Some(r), Val::Local(l)) = (r, v)
                    && self.loose[*l as usize]
                {
                    self.settle(t, &format!("v{r}"));
                }
            }
            Op::Extract(t, v, idx) => {
                let mut e = self.v(v, t)?;
                let mut t = t.clone();
                for i in idx {
                    t = path(&mut e, &t, *i)?;
                }
                self.set(r, &t, &e);
            }
            Op::Insert(t, v, et, ev, idx) => {
                let Some(r) = r else { return Ok(()) };
                let v0 = if unset(v, t) { None } else { Some(self.v(v, t)?) };
                self.types[r as usize] = Some(t.clone());
                if let Some(v0) = v0 {
                    self.line(&format!("v{r} = {v0};"));
                }
                let ev = self.v(ev, et)?;
                let mut e = format!("v{r}");
                let mut t = t.clone();
                for i in idx {
                    t = path(&mut e, &t, *i)?;
                }
                self.line(&format!("{e} = {ev};"));
            }
            Op::Call { ret, callee, args, noreturn } => self.call(r, ret, callee, args, *noreturn)?,
            Op::Br(l) => {
                let e = self.edge(block, *l)?;
                self.line(&e);
            }
            Op::CondBr(c, a, b) => {
                let c = self.v(c, &Ty::Int(1))?;
                let (a, b) = (self.edge(block, *a)?, self.edge(block, *b)?);
                self.line(&format!("if ({c}) {a} else {b}"));
            }
            Op::Switch(t, v, default, cases) => {
                let Ty::Int(n) = *t else { return Err("switch on something that is no integer".into()) };
                let v = self.v(v, t)?;
                if cbits(n) == 128 {
                    for (k, l) in cases {
                        let e = self.edge(block, *l)?;
                        self.line(&format!("if (eq128({v}, {})) {e}", int_lit(*k, 128)));
                    }
                    let e = self.edge(block, *default)?;
                    self.line(&e);
                } else {
                    let wide = if n > 32 { "u64" } else { "u32" };
                    self.line(&format!("switch (({wide}){v}) {{"));
                    for (k, l) in cases {
                        let e = self.edge(block, *l)?;
                        self.line(&format!("case {}: {e}", int_lit(*k, n.max(32))));
                    }
                    let e = self.edge(block, *default)?;
                    self.line(&format!("default: {e}\n  }}"));
                }
            }
            Op::Ret(None) => self.line("return;"),
            Op::Ret(Some((t, v))) => {
                let e = self.v(v, t)?;
                self.line(&format!("return {e};"));
            }
            Op::Unreachable => self.line("__builtin_unreachable();"),
            Op::Fence => self.line("BARRIER();"),
            Op::Rmw { op, ty, ptr, val } => {
                let p = self.p(ptr)?;
                let v = self.v(val, ty)?;
                let ptr_ty = *ty == Ty::Ptr;
                let n = match ty {
                    Ty::Int(n @ (8 | 16 | 32 | 64)) => *n,
                    Ty::Ptr => self.cx.m.layout.ptr * 8,
                    _ => return Err(format!("atomicrmw on {ty:?}")),
                };
                let v = if ptr_ty { format!("(UP){v}") } else { v };
                let (so, sv) = (Self::sx("old_", n), Self::sx(&v, n));
                let new = match op.as_str() {
                    "xchg" => v.clone(),
                    "add" => format!("old_ + {v}"),
                    "sub" => format!("old_ - {v}"),
                    "and" => format!("old_ & {v}"),
                    "or" => format!("old_ | {v}"),
                    "xor" => format!("old_ ^ {v}"),
                    "nand" => format!("~(old_ & {v})"),
                    "umax" => format!("old_ > {v} ? old_ : {v}"),
                    "umin" => format!("old_ < {v} ? old_ : {v}"),
                    "max" => format!("{so} > {sv} ? old_ : {v}"),
                    "min" => format!("{so} < {sv} ? old_ : {v}"),
                    _ => return Err(format!("atomicrmw {op} is not supported")),
                };
                let m = if n == 64 { "LRMW" } else { "RMW" };
                let e = format!("{m}(u{n}, {p}, {new})");
                if r.is_some() {
                    self.set(r, ty, &if ptr_ty { format!("(P)(UP){e}") } else { e });
                } else {
                    self.line(&format!("(void){e};"));
                }
            }
            Op::CmpXchg { ty, ptr, cmp, new } => {
                let p = self.p(ptr)?;
                let (mut c, mut nv) = (self.v(cmp, ty)?, self.v(new, ty)?);
                let n = match ty {
                    Ty::Int(n @ (8 | 16 | 32 | 64)) => *n,
                    Ty::Ptr => self.cx.m.layout.ptr * 8,
                    _ => return Err(format!("cmpxchg on {ty:?}")),
                };
                if *ty == Ty::Ptr {
                    c = format!("(UP){c}");
                    nv = format!("(UP){nv}");
                }
                let m = if n == 64 { "LCAS" } else { "CAS" };
                let rt = Ty::Struct(Rc::new(vec![ty.clone(), Ty::Int(1)]), false);
                let e = format!("{m}(u{n}, {p}, {c}, {nv})");
                let Some(r) = r else {
                    self.line(&format!("(void){e};"));
                    return Ok(());
                };
                self.types[r as usize] = Some(rt);
                let back = if *ty == Ty::Ptr { "(P)(UP)" } else { "" };
                self.line(&format!("{{ u{n} o = {e}; v{r}.f0 = {back}o; v{r}.f1 = o == (u{n}){c}; }}"));
            }
        }
        Ok(())
    }

    fn call(&mut self, r: Option<u32>, ret: &Ty, callee: &Callee, args: &[Arg], noreturn: bool) -> Res<()> {
        let e = match callee {
            Callee::Asm { text, constraints } => return self.asm(r, ret, text, constraints, args),
            Callee::Global(n) if n.starts_with("llvm.") => return self.intrinsic(r, ret, n, args),
            Callee::Global(n) if n.starts_with(REGCALL) => {
                self.regcall(r, ret, &n[REGCALL.len()..], args)?;
                if noreturn {
                    self.line("__builtin_unreachable();");
                }
                return Ok(());
            }
            _ => {
                let mut vals = vec![];
                let mut tys = vec![];
                for a in args {
                    let ct = self.cx.param_ty(&a.ty, &a.byval)?;
                    let v = self.v(&a.val, &a.ty)?;
                    vals.push(if a.byval.is_some() { format!("*({ct}*){v}") } else { v });
                    tys.push(ct);
                }
                let rt = self.cx.cty(ret)?;
                let list = vals.join(", ");
                let direct = match callee {
                    Callee::Global(n) => self
                        .cx
                        .sigs
                        .get(n)
                        .filter(|s| s.ret == rt && (s.params == tys || (s.varargs && tys.starts_with(&s.params))))
                        .map(|s| s.cname.clone()),
                    _ => None,
                };
                match direct {
                    Some(n) => format!("{n}({list})"),
                    None => {
                        let p = match callee {
                            Callee::Global(n) => self.cx.sym(n)?,
                            Callee::Ptr(v) => self.p(v)?,
                            _ => unreachable!(),
                        };
                        let tl = if tys.is_empty() { "void".into() } else { tys.join(", ") };
                        format!("(({rt} (*)({tl})){p})({list})")
                    }
                }
            }
        };
        if *ret == Ty::Void || r.is_none() {
            self.line(&format!("{e};"));
        } else {
            self.set(r, ret, &e);
        }
        if noreturn {
            self.line("__builtin_unreachable();");
        }
        Ok(())
    }

    fn regcall(&mut self, r: Option<u32>, ret: &Ty, spec: &str, args: &[Arg]) -> Res<()> {
        let f: Vec<&str> = spec.split('|').collect();
        let [text, result, regs, clob] = f[..] else { return Err(format!("bad register call `{spec}`")) };
        let split = |s: &'_ str| -> Vec<String> { s.split(',').filter(|r| !r.is_empty()).map(String::from).collect() };
        let (regs, mut clob) = (split(regs), split(clob));
        if regs.len() != args.len() {
            return Err(format!("`{spec}` names {} registers for {} arguments", regs.len(), args.len()));
        }
        let mut s = String::from("{ ");
        let (mut outs, mut ins) = (vec![], vec![]);
        for (reg, a) in regs.iter().zip(args) {
            let v = self.v(&a.val, &a.ty)?;
            w!(s, "register UP r_{reg} __asm__(\"{reg}\") = (UP){v}; ");
            if clob.contains(reg) || reg == result {
                outs.push(format!("\"+r\"(r_{reg})"));
                clob.retain(|c| c != reg);
            } else {
                ins.push(format!("\"r\"(r_{reg})"));
            }
        }
        let wants = *ret != Ty::Void;
        if !result.is_empty() && !regs.iter().any(|r| r == result) {
            w!(s, "register UP r_{result} __asm__(\"{result}\"); ");
            outs.push(format!("\"=r\"(r_{result})"));
        }
        clob.retain(|c| c != result);
        let clob: Vec<String> = clob.iter().map(|c| format!("\"{c}\"")).chain(["\"cc\", \"memory\"".into()]).collect();
        w!(
            s,
            "__asm__ volatile({} : {} : {} : {}); ",
            cstr(text.replace('%', "%%").as_bytes()),
            outs.join(", "),
            ins.join(", "),
            clob.join(", ")
        );
        if let (Some(r), true) = (r, wants) {
            self.types[r as usize] = Some(ret.clone());
            let e = match ret {
                Ty::Ptr => format!("(P)r_{result}"),
                Ty::Int(n) if *n <= 32 => Self::cut(&format!("r_{result}"), *n),
                _ => return Err("result of a register call must fit into a register".into()),
            };
            w!(s, "v{r} = {e}; ");
        }
        s.push('}');
        self.line(&s);
        Ok(())
    }

    fn asm(&mut self, r: Option<u32>, ret: &Ty, text: &str, cons: &str, args: &[Arg]) -> Res<()> {
        let mut t = String::new();
        let mut it = text.chars().peekable();
        while let Some(c) = it.next() {
            match c {
                '%' => t.push_str("%%"),
                '$' => match it.peek().copied() {
                    Some('$') => {
                        it.next();
                        t.push('$');
                    }
                    Some('{') => {
                        it.next();
                        let body: String = it.by_ref().take_while(|c| *c != '}').collect();
                        let (n, m) = body.split_once(':').unwrap_or((&body, ""));
                        w!(t, "%{m}{n}");
                    }
                    _ => t.push('%'),
                },
                c => t.push(c),
            }
        }
        let (mut outs, mut ins, mut clob) = (vec![], vec![], vec![]);
        let mut pre = String::new();
        let mut post = String::new();
        let mut arg = args.iter();
        let fields: Vec<Ty> = match ret {
            Ty::Void => vec![],
            Ty::Struct(f, _) => f.to_vec(),
            t => vec![t.clone()],
        };
        let mut nout = 0;
        for (k, c) in cons.split(',').filter(|c| !c.is_empty()).enumerate() {
            if let Some(x) = c.strip_prefix("~{") {
                let x = x.trim_end_matches('}');
                clob.push(match x {
                    "memory" => "\"memory\"".to_string(),
                    "cc" | "ccr" | "flags" | "dirflag" | "fpsr" => "\"cc\"".into(),
                    x => format!("\"{x}\""),
                });
                continue;
            }
            let out = c.starts_with('=');
            let mut body = c.trim_start_matches('=');
            let early = body.starts_with('&');
            body = body.trim_start_matches('&');
            if body.starts_with('*') {
                return Err("indirect operands of inline asm are not supported".into());
            }
            let ty = if out {
                fields.get(nout).cloned().ok_or("asm output without a value")?
            } else {
                arg.next().ok_or("asm input without a value")?.ty.clone()
            };
            let ct = self.cx.cty(&ty)?;
            let float = matches!(ty, Ty::F32 | Ty::F64);
            let reg = body.strip_prefix('{').map(|b| b.trim_end_matches('}').to_string());
            let bind = reg.as_ref().map_or(String::new(), |r| format!(" __asm__(\"{r}\")"));
            let kind = if reg.is_some() { if float { "f" } else { "r" } } else { body };
            let class = if reg.is_some() { "register " } else { "" };
            let e = if early { "&" } else { "" };
            if out {
                w!(pre, "{class}{ct} a{k}{bind}; ");
                outs.push(format!("\"={e}{kind}\"(a{k})"));
                if let Some(r) = r {
                    if matches!(ret, Ty::Struct(..)) {
                        w!(post, "v{r}.f{nout} = a{k}; ");
                    } else {
                        w!(post, "v{r} = a{k}; ");
                    }
                }
                nout += 1;
            } else {
                let a = &args[ins.len()];
                let v = self.v(&a.val, &a.ty)?;
                w!(pre, "{class}{ct} a{k}{bind} = {v}; ");
                ins.push(format!("\"{kind}\"(a{k})"));
            }
        }
        clob.dedup();
        if let (Some(r), false) = (r, *ret == Ty::Void) {
            self.types[r as usize] = Some(ret.clone());
        }
        let s = format!(
            "{{ {pre}__asm__ volatile({} : {} : {} : {}); {post}}}",
            cstr(t.as_bytes()),
            outs.join(", "),
            ins.join(", "),
            clob.join(", ")
        );
        self.line(&s);
        Ok(())
    }

    fn intrinsic(&mut self, r: Option<u32>, ret: &Ty, name: &str, args: &[Arg]) -> Res<()> {
        let base = &name[5..];
        let is = |p: &str| base == p || (base.starts_with(p) && base.as_bytes().get(p.len()) == Some(&b'.'));
        const NOTHING: [&str; 14] = [
            "lifetime.start", "lifetime.end", "assume", "experimental.noalias.scope.decl", "donothing", "dbg.value",
            "dbg.declare", "dbg.label", "dbg.assign", "invariant.end", "prefetch", "sideeffect", "var.annotation",
            "fake.use",
        ];
        if NOTHING.iter().any(|n| is(n)) {
            return Ok(());
        }
        if is("trap") || is("debugtrap") || is("ubsantrap") {
            self.line("__builtin_trap();");
            return Ok(());
        }
        let mut a = vec![];
        for x in args {
            a.push(match x.val {
                Val::None => String::new(),
                _ => self.v(&x.val, &x.ty)?,
            });
        }
        for (n, c) in [("memcpy", "memcpy"), ("memmove", "memmove"), ("memset", "memset")] {
            if is(n) {
                let len = if args[2].ty == Ty::Int(128) { return Err("bad length".into()) } else { &a[2] };
                self.line(&format!("__builtin_{c}({}, {}, (UP){len});", a[0], a[1]));
                return Ok(());
            }
        }
        // The width most of them work in.
        let t0 = args.first().map_or(Ty::Void, |a| a.ty.clone());
        let n = if let Ty::Int(n) = t0 { n } else { 0 };
        let c = cbits(n.max(1));
        let std = n == c && n >= 8;
        let set = |s: &mut Self, e: &str| {
            s.set(r, ret, e);
            Ok(())
        };

        if is("umax") || is("umin") || is("smax") || is("smin") {
            let p = match &base[..4] {
                "umax" => "ugt",
                "umin" => "ult",
                "smax" => "sgt",
                _ => "slt",
            };
            let e = self.icmp(p, &t0, &a[0], &a[1])?;
            return set(self, &format!("{e} ? {} : {}", a[0], a[1]));
        }
        if is("abs") {
            let neg = self.icmp("slt", &t0, &a[0], &int_lit(0, n))?;
            let m = self.bin(BinOp::Sub, &t0, &int_lit(0, n), &a[0])?;
            return set(self, &format!("{neg} ? ({m}) : {}", a[0]));
        }
        if is("ucmp") || is("scmp") {
            let k = &base[..1];
            let gt = self.icmp(if k == "u" { "ugt" } else { "sgt" }, &t0, &a[0], &a[1])?;
            let lt = self.icmp(if k == "u" { "ult" } else { "slt" }, &t0, &a[0], &a[1])?;
            let Ty::Int(rn) = *ret else { return Err("bad result".into()) };
            let e = format!("((u32)({gt}) - (u32)({lt}))");
            let e = if rn > 32 { self.cast(CastOp::SExt, &Ty::Int(32), &e, ret)? } else { Self::cut(&e, rn) };
            return set(self, &e);
        }
        if is("ctlz") || is("cttz") || is("ctpop") || is("bswap") || is("bitreverse") {
            let k = c.max(32);
            let x = &a[0];
            let e = if c == 128 && n != 128 {
                return Err(format!("{name} is not supported"));
            } else if is("ctlz") {
                format!("ctlz{k}({x}) - {}", k - n)
            } else if is("cttz") {
                // A bit just above the value ends the search.
                if n == k { format!("cttz{k}({x})") } else { format!("cttz{k}((u{k}){x} | (u{k})1 << {n})") }
            } else if is("ctpop") {
                format!("ctpop{k}({x})")
            } else if is("bswap") {
                match n {
                    128 => format!("bswap128({x})"),
                    16 | 32 | 64 => format!("__builtin_bswap{n}({x})"),
                    _ => format!("__builtin_bswap{k}({x}) >> {}", k - n),
                }
            } else if n == k {
                format!("rev{k}({x})")
            } else {
                format!("rev{k}({x}) >> {}", k - n)
            };
            let e = if n == 128 && is("ctlz") { format!("ctlz128({x})") } else { e };
            return set(self, &e);
        }
        if is("fshl") || is("fshr") {
            if !std || c == 128 {
                return self.funnel_wide(r, ret, is("fshl"), n, &a);
            }
            let k = c.max(32);
            let (x, y, s) = (&a[0], &a[1], &a[2]);
            // Constant amounts give the plain form that GCC knows as a rotation.
            let s = match &args[2].val {
                Val::Const(Const::Int(v)) => format!("{}", *v as u32 % n),
                _ => format!("((u32){s} & {})", n - 1),
            };
            let m = n - 1;
            let l = is("fshl");
            let e = if x == y {
                if l {
                    format!("(u{k}){x} << {s} | (u{k}){x} >> (-{s} & {m})")
                } else {
                    format!("(u{k}){x} >> {s} | (u{k}){x} << (-{s} & {m})")
                }
            } else if l {
                format!("{s} ? (u{k}){x} << {s} | (u{k}){y} >> ({n} - {s}) : (u{k}){x}")
            } else {
                format!("{s} ? (u{k}){x} << ({n} - {s}) | (u{k}){y} >> {s} : (u{k}){y}")
            };
            return set(self, &Self::cut(&e, n));
        }
        for (o, bop) in [("add", BinOp::Add), ("sub", BinOp::Sub), ("mul", BinOp::Mul)] {
            for sg in ["u", "s"] {
                if is(&format!("{sg}{o}.with.overflow")) {
                    let Some(r) = r else { return Ok(()) };
                    self.types[r as usize] = Some(ret.clone());
                    if n == 128 {
                        if bop == BinOp::Mul {
                            self.line(&format!("v{r}.f1 = {sg}mulo128({}, {}, &v{r}.f0);", a[0], a[1]));
                            return Ok(());
                        }
                        let e = self.bin(bop, &t0, &a[0], &a[1])?;
                        let ov = match (sg, o) {
                            ("u", "add") => format!("ult128(v{r}.f0, {})", a[0]),
                            ("u", _) => format!("ult128({}, {})", a[0], a[1]),
                            (_, "add") => format!("(~({0}.hi ^ {1}.hi) & ({0}.hi ^ v{r}.f0.hi)) >> 63", a[0], a[1]),
                            _ => format!("(({0}.hi ^ {1}.hi) & ({0}.hi ^ v{r}.f0.hi)) >> 63", a[0], a[1]),
                        };
                        self.line(&format!("v{r}.f0 = {e}; v{r}.f1 = {ov};"));
                    } else if o == "mul" && (n == 32 || n == 64) {
                        self.line(&format!("v{r}.f1 = {sg}mulo{n}({}, {}, &v{r}.f0);", a[0], a[1]));
                    } else if std {
                        let k = if sg == "s" { "i" } else { "u" };
                        self.line(&format!(
                            "v{r}.f1 = __builtin_{o}_overflow(({k}{n}){}, ({k}{n}){}, ({k}{n}*)&v{r}.f0);",
                            a[0], a[1]
                        ));
                    } else if n < 32 {
                        // Exact in 64 bits, then compared with the cut-down result.
                        let (x, y) = if sg == "s" {
                            (format!("(i64){}", Self::sx(&a[0], n)), format!("(i64){}", Self::sx(&a[1], n)))
                        } else {
                            (format!("(i64){}", a[0]), format!("(i64){}", a[1]))
                        };
                        let x = match bop {
                            BinOp::Add => format!("{x} + {y}"),
                            BinOp::Sub => format!("{x} - {y}"),
                            _ => format!("(i64)smul32((u32)({x}), (u32)({y}))"),
                        };
                        let cut = Self::cut("(u32)x", n);
                        let back = if sg == "s" { Self::sx(&format!("v{r}.f0"), n) } else { format!("v{r}.f0") };
                        self.line(&format!("{{ i64 x = {x}; v{r}.f0 = {cut}; v{r}.f1 = x != (i64){back}; }}"));
                    } else {
                        return Err(format!("{name} is not supported"));
                    }
                    return Ok(());
                }
                if o != "mul" && is(&format!("{sg}{o}.sat")) {
                    if c == 128 && n != 128 || (sg == "s" && !std) {
                        return Err(format!("{name} is not supported"));
                    }
                    let sum = self.bin(bop, &t0, &a[0], &a[1])?;
                    let max = int_lit(mask(u128::MAX, n), n);
                    if sg == "u" {
                        let e = if o == "add" {
                            let inv = self.bin(BinOp::Sub, &t0, &max, &a[1])?;
                            let over = self.icmp("ugt", &t0, &a[0], &format!("({inv})"))?;
                            format!("{over} ? {max} : ({sum})")
                        } else {
                            let ok = self.icmp("ugt", &t0, &a[0], &a[1])?;
                            format!("{ok} ? ({sum}) : {}", int_lit(0, n))
                        };
                        return set(self, &e);
                    }
                    if n == 128 {
                        let inv = if o == "add" { "~" } else { "" };
                        let (x, y) = (&a[0], &a[1]);
                        let over = format!("(({inv}({x}.hi ^ {y}.hi)) & ({x}.hi ^ x.hi)) >> 63");
                        let limit = format!("(i64){x}.hi < 0 ? mk128(1ULL << 63, 0) : mk128(~0ULL >> 1, ~0ULL)");
                        self.line(&format!("{{ u128 x = {sum}; if ({over}) x = {limit};"));
                        self.set(r, ret, "x");
                        self.line("}");
                        return Ok(());
                    }
                    self.line(&format!(
                        "{{ i{n} x; if (__builtin_{o}_overflow((i{n}){0}, (i{n}){1}, &x)) \
                         x = (i{n}){0} < 0 ? (i{n})((u{n})1 << {2}) : (i{n})~((u{n})1 << {2});",
                        a[0], a[1], n - 1
                    ));
                    self.set(r, ret, &format!("(u{n})x"));
                    self.line("}");
                    return Ok(());
                }
            }
        }
        if is("fptosi.sat") || is("fptoui.sat") {
            let Ty::Int(rn) = *ret else { return Err("bad result".into()) };
            let signed = is("fptosi.sat");
            let x = &a[0];
            let p2 = |e: u32| -> Res<String> {
                match t0 {
                    Ty::F32 => cfloat((((e + 127) as u64) << 23) & 0xffff_ffff, &Ty::F32),
                    _ => cfloat(((e + 1023) as u64) << 52, &Ty::F64),
                }
            };
            let conv = self.cast(if signed { CastOp::FpToSi } else { CastOp::FpToUi }, &t0, x, ret)?;
            // 2^128 does not fit into f32: infinity is then the first value that is too large.
            let top = if rn == 128 && !signed && t0 == Ty::F32 { cfloat(0x7f80_0000, &Ty::F32)? } else { p2(rn - signed as u32)? };
            let (lo, min, max) = if signed {
                (format!("-{top}"), int_lit(1 << (rn - 1), rn), int_lit((1 << (rn - 1)) - 1, rn))
            } else {
                ("0".into(), int_lit(0, rn), int_lit(mask(u128::MAX, rn), rn))
            };
            let zero = int_lit(0, rn);
            let e = if signed {
                format!("{x} != {x} ? {zero} : {x} <= {lo} ? {min} : {x} >= {top} ? {max} : ({conv})")
            } else {
                format!("!({x} > 0) ? {zero} : {x} >= {top} ? {max} : ({conv})")
            };
            return set(self, &e);
        }
        if is("is.fpclass") {
            let (w, _) = fsuffix(&t0)?;
            return set(self, &format!("fpclass{w}(f{w}_bits({}), {})", a[0], a[1]));
        }
        if matches!(t0, Ty::F32 | Ty::F64) {
            let (w, s) = fsuffix(&t0)?;
            let ft = format!("f{w}");
            if is("fabs") {
                return set(self, &format!("__builtin_fabs{s}({})", a[0]));
            }
            if is("sqrt") {
                return set(self, &single(&t0, &format!("__builtin_sqrt{s}({})", a[0])));
            }
            if is("copysign") {
                return set(self, &format!("copysign{w}({}, {})", a[0], a[1]));
            }
            for (i, f) in [
                ("minnum", "fminnum"), ("maxnum", "fmaxnum"), ("minimumnum", "fminnum"), ("maximumnum", "fmaxnum"),
                ("minimum", "fminimum"), ("maximum", "fmaximum"),
            ] {
                if is(i) {
                    return set(self, &format!("{f}{w}({}, {})", a[0], a[1]));
                }
            }
            if is("fmuladd") {
                let product = single(&t0, &format!("{} * {}", a[0], a[1]));
                return set(self, &single(&t0, &format!("{product} + {}", a[2])));
            }
            if is("powi") {
                return set(self, &format!("powi{w}({}, (i32){})", a[0], a[1]));
            }
            if is("canonicalize") || is("arithmetic.fence") {
                return set(self, &a[0]);
            }
            const LIBM: [(&str, &str, usize); 24] = [
                ("floor", "floor", 1), ("ceil", "ceil", 1), ("trunc", "trunc", 1), ("rint", "rint", 1),
                ("nearbyint", "rint", 1), ("round", "round", 1), ("roundeven", "roundeven", 1), ("fma", "fma", 3),
                ("sin", "sin", 1), ("cos", "cos", 1), ("tan", "tan", 1), ("asin", "asin", 1), ("acos", "acos", 1),
                ("atan", "atan", 1), ("atan2", "atan2", 2), ("sinh", "sinh", 1), ("cosh", "cosh", 1),
                ("tanh", "tanh", 1), ("exp", "exp", 1), ("exp2", "exp2", 1), ("log", "log", 1), ("log2", "log2", 1),
                ("log10", "log10", 1), ("pow", "pow", 2),
            ];
            for (i, f, k) in LIBM {
                if is(i) {
                    let name = format!("{f}{s}");
                    let f = self.cx.lib(&name, &ft, &vec![&*ft; k]);
                    if let "floorf" | "ceilf" | "truncf" = &*name {
                        return set(self, &format!("WHOLE({name}, {f}, {})", a[0]));
                    }
                    return set(self, &format!("{f}({})", a[..k].join(", ")));
                }
            }
        }
        if is("expect") || is("expect.with.probability") || is("ssa.copy") || is("launder.invariant.group") || is("strip.invariant.group") {
            return set(self, &a[0]);
        }
        if is("is.constant") {
            return set(self, "0");
        }
        if is("objectsize") {
            let Ty::Int(rn) = *ret else { return Err("bad result".into()) };
            let v = if a[1] == "1" { 0 } else { mask(u128::MAX, rn) };
            return set(self, &int_lit(v, rn));
        }
        if is("invariant.start") {
            return set(self, "(P)0");
        }
        if is("ptrmask") {
            return set(self, &format!("(P)((UP){} & {})", a[0], a[1]));
        }
        if is("threadlocal.address") {
            return set(self, &a[0]);
        }
        if is("returnaddress") {
            return set(self, "(P)__builtin_return_address(0)");
        }
        if is("frameaddress") {
            return set(self, "(P)__builtin_frame_address(0)");
        }
        if is("stacksave") {
            return set(self, "(P)0");
        }
        if is("stackrestore") {
            return Ok(());
        }
        Err(format!("the intrinsic {name} is not supported"))
    }

    fn funnel_wide(&mut self, r: Option<u32>, ret: &Ty, left: bool, n: u32, a: &[String]) -> Res<()> {
        let w = Ty::Int(n);
        if n > 64 && n != 128 {
            return Err(format!("funnel shift of {n} bits is not supported"));
        }
        let amount = self.bin(BinOp::URem, &w, &a[2], &int_lit(n as u128, n))?;
        let ct = self.cx.cty(&w)?;
        self.tmp += 1;
        let s = format!("t{}", self.tmp);
        let rest = self.bin(BinOp::Sub, &w, &int_lit(n as u128, n), &s)?;
        let rest = format!("({rest})");
        let (hi, lo) = if left { (&s, &rest) } else { (&rest, &s) };
        let x = self.bin(BinOp::Shl, &w, &a[0], hi)?;
        let y = self.bin(BinOp::LShr, &w, &a[1], lo)?;
        let or = self.bin(BinOp::Or, &w, &format!("({x})"), &format!("({y})"))?;
        let zero = self.icmp("eq", &w, &s, &int_lit(0, n))?;
        self.line(&format!("{{ {ct} {s} = {amount};"));
        self.set(r, ret, &format!("{zero} ? {} : ({or})", if left { &a[0] } else { &a[1] }));
        self.line("}");
        Ok(())
    }
}

fn cmp_op(pred: &str) -> &'static str {
    match pred {
        "eq" => "==",
        "ne" => "!=",
        "ugt" | "sgt" => ">",
        "uge" | "sge" => ">=",
        "ult" | "slt" => "<",
        _ => "<=",
    }
}

/// One step into an aggregate value: extends the C expression and gives the type.
fn path(e: &mut String, t: &Ty, i: u32) -> Res<Ty> {
    match t {
        Ty::Struct(f, _) => {
            w!(e, ".f{i}");
            Ok(f[i as usize].clone())
        }
        Ty::Array(_, el) => {
            w!(e, ".e[{i}]");
            Ok((**el).clone())
        }
        _ => Err("index into a value that has no parts".into()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn undefined_bits_stay_inside_their_type() {
        let of = |ty: &str| {
            let ir = format!(
                "target datalayout = \"E-p:32:16\"\ndefine {ty} @f(i1 %0, {ty} %1) {{\n  br i1 %0, label %3, label %4\n\n3:\n  br label %4\n\n\
                 4:\n  %5 = phi {ty} [ undef, %2 ], [ %1, %3 ]\n  ret {ty} %5\n}}\n"
            );
            crate::translate(&ir, &crate::Options::default()).unwrap().matches("v5 = ").count()
        };
        // Set on both ways, and where any bits will do only on one.
        assert_eq!(["i1", "i24", "i48", "i56", "{ i32, i24 }"].map(of), [2; 5]);
        assert_eq!(["i8", "i16", "i32", "i64", "ptr", "{ i32, i8 }"].map(of), [1; 6]);
        assert_eq!(["i7", "i17", "i100", "[2 x i24]", "{ i32, { i8, i1 } }"].map(of), [2; 5]);
    }

    /// Everywhere else a value can come from something undefined.
    #[test]
    fn values_stay_inside_their_type() {
        let of = |ty: &str, op: &str| {
            let ir = format!(
                "target datalayout = \"E-p:32:16\"\n@g = global i32 0\n\ndefine {ty} @f(ptr %0, float %1, {ty} %2) {{\n  %4 = {op}\n  ret {ty} %4\n}}\n"
            );
            let c = crate::translate(&ir, &crate::Options::default()).unwrap();
            c.lines().filter_map(|l| l.trim().strip_prefix("v4 = ")).last().unwrap_or(&c).to_string()
        };
        for (ty, max) in [("i7", "0x7fu"), ("i17", "0x1ffffu"), ("i24", "0xffffffu"), ("i48", "0xffffffffffffull")] {
            assert!(of(ty, &format!("fptoui float %1 to {ty}")).ends_with(&format!("& {max};")));
            assert!(of(ty, &format!("fptosi float %1 to {ty}")).ends_with(&format!("& {max};")));
            assert!(of(ty, &format!("select i1 true, {ty} ptrtoint (ptr @g to {ty}), {ty} %2")).contains(&format!("& {max})")));
            assert!(of(ty, &format!("select i1 true, {ty} poison, {ty} %2")).contains("? 0"));
            assert!(of(ty, &format!("freeze {ty} undef")).starts_with('0'));
        }
        assert!(of("i1", "select i1 true, i1 ptrtoint (ptr @g to i1), i1 %2").contains("& 1)"));
        // Whole bytes fill an i24; an i17 leaves room in the third.
        assert!(of("i17", "load i17, ptr %0, align 4").ends_with("& 0x1ffffu;"));
        assert!(of("i7", "load i7, ptr %0, align 1").ends_with("& 0x7fu;"));
        assert!(of("i100", "load i100, ptr %0, align 4").starts_with("and128(v4, "));
        assert!(!of("i24", "load i24, ptr %0, align 4").contains('&'));
        assert!(!of("i32", "load i32, ptr %0, align 4").contains('&') && !of("i32", "fptoui float %1 to i32").contains('&'));
    }

    #[test]
    fn frozen_values_stay_the_same() {
        let of = |ty: &str| {
            let ir = format!("define {ty} @f({ty} %0) {{\n  %2 = freeze {ty} %0\n  ret {ty} %2\n}}\n");
            crate::translate(&ir, &crate::Options::default()).unwrap().matches("\"+g\"(v2").count()
        };
        assert_eq!(["i1", "i24", "i64", "ptr", "i128", "{ i32, i56 }", "[3 x i8]"].map(of), [1, 1, 1, 1, 2, 2, 3]);

        // Only where something undefined can get there; the way round the loop counts as well.
        let of = |start: &str, step: &str| {
            let ir = format!(
                "define i32 @f(i32 noundef %0, i32 %1, ptr %2) {{\n  br label %4\n\n4:\n  %5 = phi i32 [ {start}, %3 ], [ %8, %4 ]\n  \
                 %6 = freeze i32 %5\n  %7 = {step}\n  %8 = add i32 %7, 1\n  %9 = icmp eq i32 %6, 7\n  br i1 %9, label %10, label %4\n\n\
                 10:\n  ret i32 %6\n}}\n"
            );
            crate::translate(&ir, &crate::Options::default()).unwrap().contains("\"+g\"")
        };
        assert!(!of("%0", "sub i32 %6, %0") && !of("3", "xor i32 %5, %0"));
        assert!(of("undef", "sub i32 %6, %0") && of("%1", "sub i32 %6, %0") && of("%0", "sub i32 %6, %1"));
        assert!(of("%0", "load i32, ptr %2, align 4") && of("3", "select i1 true, i32 %1, i32 %0"));
    }

    /// Only for f32.
    #[test]
    fn whole_numbers_of_f32() {
        let of = |ty: &str, name: &str, short: &str| {
            let ir = format!(
                "define {ty} @f({ty} %0) {{\n  %2 = call {ty} @llvm.{name}.{short}({ty} %0)\n  ret {ty} %2\n}}\n\ndeclare {ty} @llvm.{name}.{short}({ty})\n"
            );
            crate::translate(&ir, &crate::Options::default()).unwrap()
        };
        for name in ["floor", "ceil", "trunc"] {
            assert!(of("float", name, "f32").contains(&format!("v2 = WHOLE({name}f, ")));
            assert!(!of("double", name, "f64").contains(" = WHOLE("));
        }
        assert!(!of("float", "rint", "f32").contains(" = WHOLE(") && !of("float", "round", "f32").contains(" = WHOLE("));
    }

    #[test]
    fn products_of_64_bits() {
        let of = |body: &str| {
            let ir = format!("target datalayout = \"E-p:32:16\"\ndefine i64 @f(i32 %0, i32 %1, i64 %2) {{\n{body}  ret i64 %9\n}}\n");
            let c = crate::translate(&ir, &crate::Options::default()).unwrap();
            c.lines().find_map(|l| l.trim().strip_prefix("v9 = ").map(String::from)).unwrap_or(c)
        };
        let two = |a: &str, b: &str| of(&format!("  %4 = {a}\n  %5 = {b}\n  %9 = mul i64 %4, %5\n"));
        let (s, z) = ("sext i32 %0 to i64", "zext i32 %1 to i64");
        assert!(two(s, "sext i32 %1 to i64").contains("smul32((u32)v4, (u32)v5)"));
        assert!(two("zext i32 %0 to i64", z).contains("umul32((u32)v4, (u32)v5)"));
        // -1 * 4294967295 fits neither way.
        assert!(two(s, z).contains("mul64(v4, v5)"));
        assert!(two(s, "zext i16 7 to i64").contains("smul32("));
        assert!(two(s, "lshr i64 %2, 33").contains("smul32(") && two(z, "lshr i64 %2, 32").contains("umul32("));
        assert!(two(z, "lshr i64 %2, 31").contains("mul64("));
        assert!(two(z, "and i64 %2, 4294967295").contains("umul32(") && two(s, "and i64 %2, 4294967295").contains("mul64("));
        assert!(of("  %4 = sext i32 %0 to i64\n  %9 = mul i64 %4, -5\n").contains("smul32("));
        assert!(of("  %9 = mul i64 %2, 4294967295\n").contains("mul64("));
    }
}
