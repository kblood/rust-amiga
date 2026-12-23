//! Parser for LLVM IR in its text form (`llvm-dis`, `opt -S`).
use crate::ir::*;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
enum Tok<'a> {
    Word(&'a str),
    Global(Rc<str>),
    Local(Rc<str>),
    Label(Rc<str>),
    Str(Vec<u8>),
    CStr(Vec<u8>),
    Meta(&'a str),
    Attr(&'a str),
    Punct(u8),
    Dots,
    Nl,
    Eof,
}

type Res<T> = Result<T, String>;

fn word_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'$' | b'-' | b'+')
}

fn unescape(s: &[u8]) -> Vec<u8> {
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'\\' {
            if s.get(i + 1) == Some(&b'\\') {
                out.push(b'\\');
                i += 2;
                continue;
            }
            if let (Some(Some(a)), Some(Some(b))) = (s.get(i + 1).map(|c| hex(*c)), s.get(i + 2).map(|c| hex(*c))) {
                out.push(a * 16 + b);
                i += 3;
                continue;
            }
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

struct Lexer<'a> {
    s: &'a [u8],
    text: &'a str,
    at: usize,
    line: usize,
}

impl<'a> Lexer<'a> {
    fn quoted(&mut self) -> Vec<u8> {
        // self.at is on the opening quote
        let start = self.at + 1;
        let mut i = start;
        while i < self.s.len() && self.s[i] != b'"' {
            i += 1;
        }
        self.at = i + 1;
        unescape(&self.s[start..i])
    }
    fn word(&mut self) -> &'a str {
        let start = self.at;
        while self.at < self.s.len() && word_byte(self.s[self.at]) {
            self.at += 1;
        }
        &self.text[start..self.at]
    }
    fn name(&mut self) -> Rc<str> {
        if self.s.get(self.at) == Some(&b'"') {
            String::from_utf8_lossy(&self.quoted()).into()
        } else {
            self.word().into()
        }
    }
    fn next(&mut self) -> Tok<'a> {
        loop {
            let Some(&c) = self.s.get(self.at) else { return Tok::Eof };
            match c {
                b' ' | b'\t' | b'\r' => self.at += 1,
                b';' => {
                    while self.at < self.s.len() && self.s[self.at] != b'\n' {
                        self.at += 1;
                    }
                }
                // LLVM explains some numbers: `/* (psub pnorm) */ i32 384`.
                b'/' if self.s.get(self.at + 1) == Some(&b'*') => {
                    self.at = self.text[self.at..].find("*/").map_or(self.s.len(), |n| self.at + n + 2);
                }
                b'\n' => {
                    self.at += 1;
                    self.line += 1;
                    return Tok::Nl;
                }
                b'@' => {
                    self.at += 1;
                    return Tok::Global(self.name());
                }
                b'%' => {
                    self.at += 1;
                    return Tok::Local(self.name());
                }
                b'$' => {
                    self.at += 1;
                    self.name();
                    return Tok::Punct(b'$');
                }
                b'!' => {
                    self.at += 1;
                    if self.s.get(self.at) == Some(&b'"') {
                        self.quoted();
                        return Tok::Meta("");
                    }
                    return Tok::Meta(self.word());
                }
                b'#' => {
                    self.at += 1;
                    return Tok::Attr(self.word());
                }
                b'"' => {
                    let q = self.quoted();
                    if self.s.get(self.at) == Some(&b':') {
                        self.at += 1;
                        return Tok::Label(String::from_utf8_lossy(&q).into());
                    }
                    return Tok::Str(q);
                }
                b'c' if self.s.get(self.at + 1) == Some(&b'"') => {
                    self.at += 1;
                    return Tok::CStr(self.quoted());
                }
                b'.' if self.s[self.at..].starts_with(b"...") => {
                    self.at += 3;
                    return Tok::Dots;
                }
                c if word_byte(c) => {
                    let w = self.word();
                    if self.s.get(self.at) == Some(&b':') {
                        self.at += 1;
                        return Tok::Label(w.into());
                    }
                    return Tok::Word(w);
                }
                c => {
                    self.at += 1;
                    return Tok::Punct(c);
                }
            }
        }
    }
}

struct Parser<'a> {
    lex: Lexer<'a>,
    tok: Tok<'a>,
    peeked: Option<Tok<'a>>,
    named: HashMap<Rc<str>, Ty>,
    groups: HashMap<&'a str, Attrs>,
    layout: Layout,
    locals: HashMap<Rc<str>, u32>,
}

#[derive(Default)]
struct Found {
    byval: Option<Ty>,
    noreturn: bool,
    noundef: bool,
}

pub fn parse(text: &str) -> Res<Module> {
    // Attribute groups stand at the end of the file but are needed by the functions.
    let mut groups = HashMap::new();
    for line in text.lines().filter(|l| l.starts_with("attributes #")) {
        let rest = &line[12..];
        let id = rest.split(' ').next().unwrap();
        let has = |w: &str| rest.split(' ').any(|x| x == w);
        groups.insert(
            id,
            Attrs {
                noreturn: has("noreturn"),
                noinline: has("noinline"),
                cold: has("cold"),
                no_builtins: has("\"no-builtins\""),
            },
        );
    }
    let mut named = HashMap::new();
    // Named types may be used before they are defined; rustc orders them, so one pass is enough
    // as long as the definitions come before the globals, which LLVM's printer guarantees.
    named.insert(Rc::from(""), Ty::Opaque);
    let mut p = Parser {
        lex: Lexer { s: text.as_bytes(), text, at: 0, line: 1 },
        tok: Tok::Nl,
        peeked: None,
        named,
        groups,
        layout: Layout::default(),
        locals: HashMap::new(),
    };
    p.module().map_err(|e| {
        let line = p.lex.line;
        let src = text.lines().nth(line.saturating_sub(1)).unwrap_or("");
        let cut: String = src.chars().take(300).collect();
        format!("line {line}: {e}\n  {cut}")
    })
}

fn type_word(w: &str) -> bool {
    matches!(w, "void" | "ptr" | "half" | "float" | "double" | "fp128" | "label" | "metadata" | "token" | "bfloat" | "x86_fp80")
        || (w.starts_with('i') && w.len() > 1 && w[1..].bytes().all(|c| c.is_ascii_digit()))
}

fn value_word(w: &str) -> bool {
    let c = w.as_bytes()[0];
    c.is_ascii_digit()
        || ((c == b'-' || c == b'+') && w.len() > 1)
        || w.starts_with("f0x")
        || matches!(
            w,
            "true" | "false" | "null" | "undef" | "poison" | "zeroinitializer" | "none" | "getelementptr" | "ptrtoint"
                | "ptrtoaddr" | "inttoptr" | "bitcast" | "trunc" | "add" | "sub" | "splat" | "addrspacecast"
        )
}

impl<'a> Parser<'a> {
    fn bump(&mut self) -> Tok<'a> {
        let next = match self.peeked.take() {
            Some(t) => t,
            None => self.lex.next(),
        };
        std::mem::replace(&mut self.tok, next)
    }
    fn peek(&mut self) -> &Tok<'a> {
        if self.peeked.is_none() {
            self.peeked = Some(self.lex.next());
        }
        self.peeked.as_ref().unwrap()
    }
    fn is(&self, c: u8) -> bool {
        self.tok == Tok::Punct(c)
    }
    fn eat(&mut self, c: u8) -> bool {
        let y = self.is(c);
        if y {
            self.bump();
        }
        y
    }
    fn need(&mut self, c: u8) -> Res<()> {
        if self.eat(c) { Ok(()) } else { Err(format!("expected `{}`, found {:?}", c as char, self.tok)) }
    }
    fn is_word(&self, w: &str) -> bool {
        matches!(&self.tok, Tok::Word(x) if *x == w)
    }
    fn eat_word(&mut self, w: &str) -> bool {
        let y = self.is_word(w);
        if y {
            self.bump();
        }
        y
    }
    fn skip_line(&mut self) {
        while !matches!(self.tok, Tok::Nl | Tok::Eof) {
            self.bump();
        }
    }
    fn skip_nl(&mut self) {
        while self.tok == Tok::Nl {
            self.bump();
        }
    }
    /// Skips `( ... )` with nesting.
    fn skip_parens(&mut self) -> Res<()> {
        self.need(b'(')?;
        let mut depth = 1;
        while depth > 0 {
            match self.bump() {
                Tok::Punct(b'(') => depth += 1,
                Tok::Punct(b')') => depth -= 1,
                Tok::Eof => return Err("unbalanced parentheses".into()),
                _ => {}
            }
        }
        Ok(())
    }
    fn number(&mut self) -> Res<u64> {
        match self.bump() {
            Tok::Word(w) => w.parse().map_err(|_| format!("expected a number, found {w}")),
            t => Err(format!("expected a number, found {t:?}")),
        }
    }

    fn ty_start(&self) -> bool {
        match &self.tok {
            Tok::Word(w) => type_word(w),
            Tok::Local(_) => true,
            Tok::Punct(c) => matches!(c, b'{' | b'<' | b'['),
            _ => false,
        }
    }

    fn ty(&mut self) -> Res<Ty> {
        Ok(match self.bump() {
            Tok::Word(w) => match w {
                "void" => Ty::Void,
                "ptr" => {
                    if self.eat_word("addrspace") {
                        self.skip_parens()?;
                    }
                    Ty::Ptr
                }
                "half" => Ty::F16,
                "float" => Ty::F32,
                "double" => Ty::F64,
                "fp128" => Ty::F128,
                "label" | "metadata" | "token" => Ty::Meta,
                _ if type_word(w) && w.starts_with('i') => Ty::Int(w[1..].parse().map_err(|_| "bad integer type")?),
                _ => return Err(format!("unknown type {w}")),
            },
            Tok::Local(n) => self.named.get(&n).cloned().ok_or(format!("unknown type %{n}"))?,
            Tok::Punct(b'{') => self.struct_body(false)?,
            Tok::Punct(b'<') => {
                if self.eat(b'{') {
                    let t = self.struct_body(true)?;
                    self.need(b'>')?;
                    t
                } else {
                    let (n, t) = self.seq()?;
                    self.need(b'>')?;
                    Ty::Vector(n, t)
                }
            }
            Tok::Punct(b'[') => {
                let (n, t) = self.seq()?;
                self.need(b']')?;
                Ty::Array(n, t)
            }
            t => return Err(format!("expected a type, found {t:?}")),
        })
    }
    fn seq(&mut self) -> Res<(u64, Rc<Ty>)> {
        let n = self.number()?;
        if !self.eat_word("x") {
            return Err("expected x".into());
        }
        Ok((n, Rc::new(self.ty()?)))
    }
    fn struct_body(&mut self, packed: bool) -> Res<Ty> {
        let mut f = vec![];
        while !self.eat(b'}') {
            f.push(self.ty()?);
            self.eat(b',');
        }
        Ok(Ty::Struct(Rc::new(f), packed))
    }

    /// Skips parameter, return and function attributes up to a type or a value.
    fn attrs(&mut self) -> Res<Found> {
        let mut found = Found::default();
        loop {
            match &self.tok {
                Tok::Word(w) => {
                    let w = *w;
                    if type_word(w) || value_word(w) || w == "asm" {
                        return Ok(found);
                    }
                    self.bump();
                    match w {
                        "byval" => {
                            self.need(b'(')?;
                            found.byval = Some(self.ty()?);
                            self.need(b')')?;
                        }
                        "noreturn" => found.noreturn = true,
                        "noundef" => found.noundef = true,
                        "align" | "cc" | "alignstack" if !self.is(b'(') => {
                            self.bump();
                        }
                        _ if self.is(b'(') => self.skip_parens()?,
                        _ => {}
                    }
                }
                Tok::Str(_) => {
                    self.bump();
                    if self.eat(b'=') {
                        self.bump();
                    }
                }
                Tok::Attr(g) => {
                    if self.groups.get(g).is_some_and(|a| a.noreturn) {
                        found.noreturn = true;
                    }
                    self.bump();
                }
                _ => return Ok(found),
            }
        }
    }

    fn local(&mut self, n: &Rc<str>) -> u32 {
        let next = self.locals.len() as u32;
        *self.locals.entry(n.clone()).or_insert(next)
    }

    fn val(&mut self, t: &Ty) -> Res<Val> {
        if let Tok::Local(n) = &self.tok {
            let n = n.clone();
            self.bump();
            return Ok(Val::Local(self.local(&n)));
        }
        Ok(Val::Const(self.constant(t)?))
    }
    fn ty_val(&mut self) -> Res<(Ty, Val)> {
        let t = self.ty()?;
        let v = self.val(&t)?;
        Ok((t, v))
    }
    fn ty_const(&mut self) -> Res<(Ty, Const)> {
        let t = self.ty()?;
        self.eat_word("inrange");
        let v = self.constant(&t)?;
        Ok((t, v))
    }

    fn float(&self, w: &str, t: &Ty) -> Res<Const> {
        let bad = || format!("cannot read the number {w}");
        let from64 = |v: f64| match t {
            Ty::F32 => (v as f32).to_bits() as u64,
            _ => v.to_bits(),
        };
        if let Some(h) = w.strip_prefix("f0x") {
            // Raw bits in the width of the type. f128 does not fit and is not translated anyway.
            return Ok(Const::Float(u128::from_str_radix(h, 16).map_err(|_| bad())? as u64));
        }
        if let Some(h) = w.strip_prefix("0x") {
            let h = h.trim_start_matches(['H', 'L', 'K', 'M', 'R']);
            let bits = u128::from_str_radix(h, 16).map_err(|_| bad())? as u64;
            return Ok(Const::Float(if *t == Ty::F32 { from64(f64::from_bits(bits)) } else { bits }));
        }
        let (neg, mag) = match w.as_bytes()[0] {
            b'-' => (true, &w[1..]),
            b'+' => (false, &w[1..]),
            _ => (false, w),
        };
        let v = match mag {
            "inf" => f64::INFINITY,
            "nan" | "qnan" => f64::NAN.abs(),
            _ if mag.starts_with(|c: char| c.is_ascii_digit()) => {
                if *t == Ty::F32 {
                    let v: f32 = mag.parse().map_err(|_| bad())?;
                    return Ok(Const::Float((if neg { -v } else { v }).to_bits() as u64));
                }
                mag.parse::<f64>().map_err(|_| bad())?
            }
            _ => return Err(bad()),
        };
        Ok(Const::Float(from64(if neg { -v } else { v })))
    }

    fn constant(&mut self, t: &Ty) -> Res<Const> {
        let c = match self.bump() {
            Tok::Global(n) => Const::Global(n),
            Tok::CStr(b) => Const::Bytes(b),
            Tok::Punct(b'<') => {
                let packed = self.eat(b'{');
                let end = if packed { b'}' } else { b'>' };
                let c = self.agg(end)?;
                if packed {
                    self.need(b'>')?;
                }
                c
            }
            Tok::Punct(b'{') => self.agg(b'}')?,
            Tok::Punct(b'[') => self.agg(b']')?,
            Tok::Meta(_) => {
                // Inline metadata such as !{...} in a call.
                if self.is(b'{') {
                    let mut depth = 0;
                    loop {
                        match self.bump() {
                            Tok::Punct(b'{') => depth += 1,
                            Tok::Punct(b'}') => depth -= 1,
                            _ => {}
                        }
                        if depth == 0 {
                            break;
                        }
                    }
                } else if self.is(b'(') {
                    self.skip_parens()?;
                }
                Const::Undef
            }
            Tok::Word(w) => match w {
                "true" => Const::Int(1),
                "false" => Const::Int(0),
                "null" | "none" => Const::Null,
                "undef" | "poison" => Const::Undef,
                "zeroinitializer" => Const::Zero,
                "getelementptr" => {
                    while matches!(self.tok, Tok::Word(_)) {
                        self.bump();
                        if self.is(b'(') && matches!(self.peek(), Tok::Word(w) if !type_word(w)) {
                            self.skip_parens()?; // inrange(-8, 16)
                        }
                    }
                    self.need(b'(')?;
                    let ty = self.ty()?;
                    self.need(b',')?;
                    let (_, base) = self.ty_const()?;
                    let mut idx = vec![];
                    while self.eat(b',') {
                        let (t, c) = self.ty_const()?;
                        idx.push(const_int(&t, &c).ok_or("index of a constant getelementptr is not a number")?);
                    }
                    self.need(b')')?;
                    let off = const_gep(&self.layout, &ty, &idx)?;
                    offset(base, off)
                }
                "ptrtoint" | "ptrtoaddr" | "inttoptr" | "bitcast" | "addrspacecast" | "trunc" => {
                    self.need(b'(')?;
                    let (_, c) = self.ty_const()?;
                    if !self.eat_word("to") {
                        return Err("expected `to`".into());
                    }
                    let to = self.ty()?;
                    self.need(b')')?;
                    match (w, &to) {
                        ("inttoptr", _) => match c {
                            Const::PtrToInt(p, _) => *p,
                            c => Const::IntToPtr(Box::new(c)),
                        },
                        ("ptrtoint" | "ptrtoaddr", Ty::Int(n)) => Const::PtrToInt(Box::new(c), *n),
                        ("trunc", Ty::Int(n)) => match c {
                            Const::Int(v) => Const::Int(mask(v, *n)),
                            Const::PtrToInt(p, _) => Const::PtrToInt(p, *n),
                            c => c,
                        },
                        _ => c,
                    }
                }
                "add" | "sub" => {
                    while matches!(self.tok, Tok::Word(_)) {
                        self.bump();
                    }
                    self.need(b'(')?;
                    let (ta, a) = self.ty_const()?;
                    self.need(b',')?;
                    let (tb, b) = self.ty_const()?;
                    self.need(b')')?;
                    if let Some(c) = sum(&ta, &a, &tb, &b, w == "sub") {
                        return Ok(c);
                    }
                    match (w, const_int(&ta, &a), const_int(&tb, &b)) {
                        ("add", _, Some(n)) => offset(a, n),
                        ("add", Some(n), _) => offset(b, n),
                        ("sub", _, Some(n)) => offset(a, -n),
                        ("sub", ..) => Const::Sub(Box::new(a), Box::new(b)),
                        _ => return Err("unsupported constant sum".into()),
                    }
                }
                "splat" => {
                    self.need(b'(')?;
                    let e = self.ty_const()?;
                    self.need(b')')?;
                    let (Ty::Vector(n, _) | Ty::Array(n, _)) = t else { return Err("splat of a scalar".into()) };
                    Const::Agg(vec![e; *n as usize])
                }
                _ => match t {
                    Ty::F16 | Ty::F32 | Ty::F64 | Ty::F128 => self.float(w, t)?,
                    Ty::Int(n) => {
                        if *n > 128 && w.starts_with(['-', 's']) {
                            return Err(format!("the constant {w} of {n} bits is not supported"));
                        }
                        let v = if let Some(h) = w.strip_prefix("u0x").or(w.strip_prefix("s0x")) {
                            u128::from_str_radix(h, 16).map_err(|e| e.to_string())?
                        } else if let Some(m) = w.strip_prefix('-') {
                            m.parse::<u128>().map_err(|e| format!("{w}: {e}"))?.wrapping_neg()
                        } else {
                            w.parse::<u128>().map_err(|e| format!("{w}: {e}"))?
                        };
                        Const::Int(mask(v, *n))
                    }
                    _ => return Err(format!("unknown constant {w}")),
                },
            },
            t => return Err(format!("expected a value, found {t:?}")),
        };
        Ok(c)
    }
    fn agg(&mut self, end: u8) -> Res<Const> {
        let mut v = vec![];
        while !self.eat(end) {
            v.push(self.ty_const()?);
            self.eat(b',');
        }
        Ok(Const::Agg(v))
    }

    fn module(&mut self) -> Res<Module> {
        let mut m = Module::default();
        loop {
            match self.bump() {
                Tok::Eof => return Ok(m),
                Tok::Nl => {}
                Tok::Word("target") => {
                    let is_layout = self.is_word("datalayout");
                    self.bump();
                    self.need(b'=')?;
                    if let (true, Tok::Str(s)) = (is_layout, &self.tok) {
                        m.layout = Layout::parse(&String::from_utf8_lossy(s));
                        self.layout = m.layout.clone();
                    }
                    self.skip_line();
                }
                Tok::Word("module") => {
                    self.bump(); // asm
                    if self.is(b'(') {
                        self.skip_parens()?; // target_features and target_cpu
                    }
                    self.skip_nl();
                    while let Tok::Str(s) = &self.tok {
                        m.module_asm.push(format!("{}\n", String::from_utf8_lossy(s)));
                        self.bump();
                        self.skip_nl();
                    }
                }
                Tok::Word("declare") => {
                    let f = self.function(false)?;
                    m.functions.push(f);
                }
                Tok::Word("define") => {
                    let f = self.function(true)?;
                    m.functions.push(f);
                }
                Tok::Local(n) => {
                    self.need(b'=')?;
                    self.bump(); // type
                    let t = if self.eat_word("opaque") { Ty::Opaque } else { self.ty()? };
                    self.named.insert(n, t);
                }
                Tok::Global(n) => self.global(n, &mut m)?,
                _ => self.skip_line(),
            }
        }
    }

    fn linkage(&mut self) -> Linkage {
        let mut l = Linkage::External;
        while let Tok::Word(w) = self.tok {
            match w {
                "private" | "internal" => l = Linkage::Local,
                "weak" | "weak_odr" | "linkonce" | "linkonce_odr" | "common" | "extern_weak" => l = Linkage::Weak,
                "external" | "available_externally" | "appending" | "dso_local" | "hidden" | "protected" | "default"
                | "dllimport" | "dllexport" | "unnamed_addr" | "local_unnamed_addr" | "externally_initialized" => {}
                "thread_local" | "addrspace" => {
                    if matches!(self.peek(), Tok::Punct(b'(')) {
                        self.bump();
                        let _ = self.skip_parens();
                        continue;
                    }
                }
                _ => break,
            }
            self.bump();
        }
        l
    }

    fn global(&mut self, name: Rc<str>, m: &mut Module) -> Res<()> {
        self.need(b'=')?;
        let external = self.is_word("external") || self.is_word("extern_weak");
        let linkage = self.linkage();
        if self.eat_word("alias") {
            self.ty()?;
            if self.is(b'(') {
                self.skip_parens()?; // the parameters of a function type
            }
            self.need(b',')?;
            let (_, c) = self.ty_const()?;
            m.aliases.push((name, c, linkage));
            self.skip_line();
            return Ok(());
        }
        let constant = match self.bump() {
            Tok::Word("constant") => true,
            Tok::Word("global") => false,
            t => return Err(format!("expected a global, found {t:?}")),
        };
        let ty = self.ty()?;
        let init = if external || matches!(self.tok, Tok::Nl | Tok::Punct(b',')) { None } else { Some(self.constant(&ty)?) };
        let mut g = Global { name, linkage, constant, align: self.layout.align(&ty), ty, init, section: None };
        while self.eat(b',') {
            match self.bump() {
                Tok::Word("align") => g.align = self.number()? as u32,
                Tok::Word("section") => {
                    if let Tok::Str(s) = self.bump() {
                        g.section = Some(String::from_utf8_lossy(&s).into_owned());
                    }
                }
                _ => {
                    while !matches!(self.tok, Tok::Nl | Tok::Eof | Tok::Punct(b',')) {
                        self.bump();
                    }
                }
            }
        }
        self.skip_line();
        if &*g.name == "llvm.used" || &*g.name == "llvm.compiler.used" {
            if let Some(Const::Agg(v)) = g.init {
                m.used.extend(v.into_iter().filter_map(|(_, c)| match c {
                    Const::Global(n) => Some(n),
                    _ => None,
                }));
            }
        } else if !g.name.starts_with("llvm.") {
            m.globals.push(g);
        }
        Ok(())
    }

    fn function(&mut self, body: bool) -> Res<Function> {
        self.locals.clear();
        // Metadata may stand before the linkage of a declaration.
        while matches!(self.tok, Tok::Meta(_)) {
            self.bump();
        }
        let linkage = self.linkage();
        self.attrs()?;
        let ret = self.ty()?;
        let Tok::Global(name) = self.bump() else { return Err("expected a function name".into()) };
        self.need(b'(')?;
        let mut params = vec![];
        let mut varargs = false;
        while !self.eat(b')') {
            if self.tok == Tok::Dots {
                varargs = true;
                self.bump();
                continue;
            }
            let ty = self.ty()?;
            let found = self.attrs()?;
            let id = match &self.tok {
                Tok::Local(n) => {
                    let n = n.clone();
                    self.bump();
                    self.local(&n)
                }
                _ => u32::MAX,
            };
            params.push(Param { ty, byval: found.byval, noundef: found.noundef, id });
            self.eat(b',');
        }
        let mut attrs = Attrs::default();
        let mut section = None;
        while !matches!(self.tok, Tok::Nl | Tok::Eof | Tok::Punct(b'{')) {
            match self.bump() {
                Tok::Attr(g) => {
                    if let Some(a) = self.groups.get(g) {
                        attrs = a.clone();
                    }
                }
                Tok::Word("section") => {
                    if let Tok::Str(s) = self.bump() {
                        section = Some(String::from_utf8_lossy(&s).into_owned());
                    }
                }
                _ => {}
            }
        }
        let mut blocks = vec![];
        if body {
            self.need(b'{')?;
            self.skip_nl();
            // An entry block without a label takes the next number, like any unnamed value.
            let entry = match &self.tok {
                Tok::Label(n) => {
                    let n = n.clone();
                    self.bump();
                    n
                }
                _ => {
                    let next = self.locals.keys().filter_map(|k| k.parse::<u32>().ok()).max().map_or(0, |n| n + 1);
                    Rc::from(next.to_string())
                }
            };
            blocks.push(Block { label: self.local(&entry), insts: vec![] });
            loop {
                self.skip_nl();
                match &self.tok {
                    Tok::Punct(b'}') => {
                        self.bump();
                        break;
                    }
                    Tok::Label(n) => {
                        let n = n.clone();
                        self.bump();
                        let label = self.local(&n);
                        blocks.push(Block { label, insts: vec![] });
                    }
                    Tok::Eof => return Err("file ends inside a function".into()),
                    _ => {
                        let i = self.inst().map_err(|e| format!("in {name}: {e}"))?;
                        if let Some(i) = i {
                            blocks.last_mut().unwrap().insts.push(i);
                        }
                        self.skip_line();
                    }
                }
            }
        }
        Ok(Function { name, linkage, ret, params, varargs, attrs, section, blocks, locals: self.locals.len() as u32 })
    }

    fn label(&mut self) -> Res<u32> {
        if !self.eat_word("label") {
            return Err(format!("expected a label, found {:?}", self.tok));
        }
        match self.bump() {
            Tok::Local(n) => Ok(self.local(&n)),
            t => Err(format!("expected a label, found {t:?}")),
        }
    }

    /// Skips words such as `nuw nsw exact fast samesign`; tells whether one of them was `w`.
    fn flags(&mut self, w: &str) -> bool {
        let mut found = false;
        while let Tok::Word(x) = self.tok {
            if type_word(x) {
                break;
            }
            found |= x == w;
            self.bump();
            if self.is(b'(') {
                let _ = self.skip_parens(); // nofpclass(...), inrange(...)
            }
        }
        found
    }

    fn mem_tail(&mut self, ty: &Ty) -> Res<u32> {
        // [syncscope(..)] [ordering] [, align N] [, !meta ..]
        let mut align = self.layout.align(ty);
        while !matches!(self.tok, Tok::Nl | Tok::Eof) {
            if let Tok::Word("align") = self.bump() {
                align = self.number()? as u32;
            }
        }
        Ok(align)
    }

    fn inst(&mut self) -> Res<Option<Inst>> {
        let mut res = None;
        if let Tok::Local(n) = &self.tok {
            let n = n.clone();
            self.bump();
            self.need(b'=')?;
            res = Some(self.local(&n));
        }
        let Tok::Word(mut w) = self.bump() else {
            self.skip_line(); // debug records
            return Ok(None);
        };
        if matches!(w, "tail" | "musttail" | "notail") {
            let Tok::Word(n) = self.bump() else { return Err("expected call".into()) };
            w = n;
        }
        let bin = |o| Some(o);
        let binop = match w {
            "add" => bin(BinOp::Add),
            "sub" => bin(BinOp::Sub),
            "mul" => bin(BinOp::Mul),
            "udiv" => bin(BinOp::UDiv),
            "sdiv" => bin(BinOp::SDiv),
            "urem" => bin(BinOp::URem),
            "srem" => bin(BinOp::SRem),
            "shl" => bin(BinOp::Shl),
            "lshr" => bin(BinOp::LShr),
            "ashr" => bin(BinOp::AShr),
            "and" => bin(BinOp::And),
            "or" => bin(BinOp::Or),
            "xor" => bin(BinOp::Xor),
            "fadd" => bin(BinOp::FAdd),
            "fsub" => bin(BinOp::FSub),
            "fmul" => bin(BinOp::FMul),
            "fdiv" => bin(BinOp::FDiv),
            "frem" => bin(BinOp::FRem),
            _ => None,
        };
        let cast = match w {
            "trunc" => Some(CastOp::Trunc),
            "zext" => Some(CastOp::ZExt),
            "sext" => Some(CastOp::SExt),
            "fptrunc" => Some(CastOp::FpTrunc),
            "fpext" => Some(CastOp::FpExt),
            "fptoui" => Some(CastOp::FpToUi),
            "fptosi" => Some(CastOp::FpToSi),
            "uitofp" => Some(CastOp::UiToFp),
            "sitofp" => Some(CastOp::SiToFp),
            "ptrtoint" | "ptrtoaddr" => Some(CastOp::PtrToInt),
            "inttoptr" => Some(CastOp::IntToPtr),
            "bitcast" | "addrspacecast" => Some(CastOp::BitCast),
            _ => None,
        };
        let op = if let Some(o) = binop {
            self.flags("");
            let (t, a) = self.ty_val()?;
            self.need(b',')?;
            let b = self.val(&t)?;
            Op::Bin(o, t, a, b)
        } else if let Some(c) = cast {
            self.flags("");
            let (t, v) = self.ty_val()?;
            if !self.eat_word("to") {
                return Err("expected `to`".into());
            }
            Op::Cast(c, t, v, self.ty()?)
        } else {
            match w {
                "fneg" => {
                    self.flags("");
                    let (t, v) = self.ty_val()?;
                    Op::FNeg(t, v)
                }
                "icmp" | "fcmp" => {
                    const PREDS: [&str; 24] = [
                        "eq", "ne", "ugt", "uge", "ult", "ule", "sgt", "sge", "slt", "sle", "oeq", "ogt", "oge", "olt",
                        "ole", "one", "ord", "ueq", "une", "uno", "true", "false", "ule", "uge",
                    ];
                    let mut pred = None;
                    while let Tok::Word(x) = self.tok {
                        if type_word(x) {
                            break;
                        }
                        pred = PREDS.iter().find(|p| **p == x).copied().or(pred);
                        self.bump();
                    }
                    let pred = pred.ok_or("comparison without a condition")?;
                    let (t, a) = self.ty_val()?;
                    self.need(b',')?;
                    let b = self.val(&t)?;
                    if w == "icmp" { Op::ICmp(pred, t, a, b) } else { Op::FCmp(pred, t, a, b) }
                }
                "getelementptr" => {
                    let inbounds = self.flags("inbounds");
                    let ty = self.ty()?;
                    self.need(b',')?;
                    let (_, base) = self.ty_val()?;
                    let mut idx = vec![];
                    while self.eat(b',') {
                        if matches!(self.tok, Tok::Meta(_)) {
                            break;
                        }
                        idx.push(self.ty_val()?);
                    }
                    Op::Gep { base, ty, idx, inbounds }
                }
                "load" => {
                    let atomic = self.eat_word("atomic");
                    let volatile = self.eat_word("volatile");
                    let ty = self.ty()?;
                    self.need(b',')?;
                    let (_, ptr) = self.ty_val()?;
                    let align = self.mem_tail(&ty)?;
                    Op::Load { ty, ptr, align, volatile, atomic }
                }
                "store" => {
                    let atomic = self.eat_word("atomic");
                    let volatile = self.eat_word("volatile");
                    let (ty, val) = self.ty_val()?;
                    self.need(b',')?;
                    let (_, ptr) = self.ty_val()?;
                    let align = self.mem_tail(&ty)?;
                    Op::Store { ty, val, ptr, align, volatile, atomic }
                }
                "alloca" => {
                    self.eat_word("inalloca");
                    let ty = self.ty()?;
                    let mut align = self.layout.align(&ty);
                    let mut count = None;
                    while self.eat(b',') {
                        if self.eat_word("align") {
                            align = self.number()? as u32;
                        } else if self.ty_start() {
                            count = Some(self.ty_val()?);
                        } else {
                            break;
                        }
                    }
                    Op::Alloca { ty, count, align }
                }
                "phi" => {
                    self.flags("");
                    let t = self.ty()?;
                    let mut v = vec![];
                    while self.eat(b'[') {
                        let x = self.val(&t)?;
                        self.need(b',')?;
                        let Tok::Local(n) = self.bump() else { return Err("bad phi".into()) };
                        let l = self.local(&n);
                        self.need(b']')?;
                        v.push((x, l));
                        if !self.eat(b',') {
                            break;
                        }
                    }
                    Op::Phi(t, v)
                }
                "select" => {
                    self.flags("");
                    let (ct, c) = self.ty_val()?;
                    if ct != Ty::Int(1) {
                        return Err("select between vectors is not supported".into());
                    }
                    self.need(b',')?;
                    let (t, a) = self.ty_val()?;
                    self.need(b',')?;
                    let (_, b) = self.ty_val()?;
                    Op::Select(c, t, a, b)
                }
                "freeze" => {
                    let (t, v) = self.ty_val()?;
                    Op::Freeze(t, v)
                }
                "extractvalue" => {
                    let (t, v) = self.ty_val()?;
                    Op::Extract(t, v, self.indices()?)
                }
                "insertvalue" => {
                    let (t, v) = self.ty_val()?;
                    self.need(b',')?;
                    let (et, e) = self.ty_val()?;
                    Op::Insert(t, v, et, e, self.indices()?)
                }
                "call" => self.call()?,
                "br" => {
                    if self.is_word("label") {
                        Op::Br(self.label()?)
                    } else {
                        let (_, c) = self.ty_val()?;
                        self.need(b',')?;
                        let a = self.label()?;
                        self.need(b',')?;
                        Op::CondBr(c, a, self.label()?)
                    }
                }
                "switch" => {
                    let (t, v) = self.ty_val()?;
                    self.need(b',')?;
                    let default = self.label()?;
                    self.need(b'[')?;
                    let mut cases = vec![];
                    self.skip_nl();
                    while !self.eat(b']') {
                        let (_, c) = self.ty_const()?;
                        let Const::Int(n) = c else { return Err("bad switch case".into()) };
                        self.need(b',')?;
                        cases.push((n, self.label()?));
                        self.skip_nl();
                    }
                    Op::Switch(t, v, default, cases)
                }
                "ret" => {
                    if self.eat_word("void") { Op::Ret(None) } else { Op::Ret(Some(self.ty_val()?)) }
                }
                "unreachable" => Op::Unreachable,
                "fence" => Op::Fence,
                "atomicrmw" => {
                    self.eat_word("volatile");
                    let Tok::Word(op) = self.bump() else { return Err("bad atomicrmw".into()) };
                    let (_, ptr) = self.ty_val()?;
                    self.need(b',')?;
                    let (ty, val) = self.ty_val()?;
                    Op::Rmw { op: op.into(), ty, ptr, val }
                }
                "cmpxchg" => {
                    self.eat_word("weak");
                    self.eat_word("volatile");
                    let (_, ptr) = self.ty_val()?;
                    self.need(b',')?;
                    let (ty, cmp) = self.ty_val()?;
                    self.need(b',')?;
                    let (_, new) = self.ty_val()?;
                    Op::CmpXchg { ty, ptr, cmp, new }
                }
                _ => return Err(format!("instruction `{w}` is not supported")),
            }
        };
        Ok(Some(Inst { res, op }))
    }

    fn indices(&mut self) -> Res<Vec<u32>> {
        let mut v = vec![];
        while self.eat(b',') {
            if matches!(self.tok, Tok::Meta(_)) {
                break;
            }
            v.push(self.number()? as u32);
        }
        Ok(v)
    }

    fn call(&mut self) -> Res<Op> {
        self.attrs()?; // fast-math flags, calling convention, return attributes
        let ret = self.ty()?;
        if self.is(b'(') {
            self.skip_parens()?; // the full function type, for varargs
        }
        let callee = match self.bump() {
            Tok::Global(n) => Callee::Global(n),
            Tok::Local(n) => Callee::Ptr(Val::Local(self.local(&n))),
            Tok::Word("asm") => {
                let mut dialect_ok = true;
                while let Tok::Word(w) = self.tok {
                    dialect_ok &= w != "inteldialect";
                    self.bump();
                }
                let (Tok::Str(t), true) = (self.bump(), dialect_ok) else { return Err("unsupported inline asm".into()) };
                self.need(b',')?;
                let Tok::Str(c) = self.bump() else { return Err("bad inline asm".into()) };
                Callee::Asm {
                    text: String::from_utf8_lossy(&t).into_owned(),
                    constraints: String::from_utf8_lossy(&c).into_owned(),
                }
            }
            Tok::Word("null" | "undef" | "poison") => Callee::Ptr(Val::Const(Const::Null)),
            Tok::Word("inttoptr") => {
                self.need(b'(')?;
                let (_, c) = self.ty_const()?;
                self.eat_word("to");
                self.ty()?;
                self.need(b')')?;
                Callee::Ptr(Val::Const(Const::IntToPtr(Box::new(c))))
            }
            t => return Err(format!("cannot call {t:?}")),
        };
        self.need(b'(')?;
        let mut args = vec![];
        while !self.eat(b')') {
            let ty = self.ty()?;
            if ty == Ty::Meta {
                // Everything up to the next comma or the end.
                let mut depth = 0;
                loop {
                    match &self.tok {
                        Tok::Punct(b'(' | b'{') => depth += 1,
                        Tok::Punct(b')') if depth == 0 => break,
                        Tok::Punct(b')' | b'}') => depth -= 1,
                        Tok::Punct(b',') if depth == 0 => break,
                        Tok::Eof => return Err("bad metadata argument".into()),
                        _ => {}
                    }
                    self.bump();
                }
                args.push(Arg { ty, val: Val::None, byval: None });
            } else {
                let found = self.attrs()?;
                let val = self.val(&ty)?;
                args.push(Arg { ty, val, byval: found.byval });
            }
            self.eat(b',');
        }
        let noreturn = self.attrs()?.noreturn;
        Ok(Op::Call { ret, callee, args, noreturn })
    }
}

pub fn mask(v: u128, bits: u32) -> u128 {
    if bits >= 128 { v } else { v & ((1u128 << bits) - 1) }
}

/// The value of an integer constant, sign-extended.
pub fn const_int(t: &Ty, c: &Const) -> Option<i64> {
    match (t, c) {
        (Ty::Int(n), Const::Int(v)) => {
            let shift = 128 - (*n).min(128);
            Some((((*v << shift) as i128) >> shift) as i64)
        }
        (_, Const::Zero | Const::Null | Const::Undef) => Some(0),
        _ => None,
    }
}

/// Adds up addresses and numbers and counts how often each symbol is left over.
#[derive(Default)]
struct Sum {
    symbols: Vec<(Rc<str>, i64)>,
    number: i64,
}

impl Sum {
    /// `false` when something in `c` is neither a symbol nor a number.
    fn put(&mut self, t: &Ty, c: &Const, sign: i64) -> bool {
        if let Some(n) = const_int(t, c) {
            self.number = self.number.wrapping_add(n.wrapping_mul(sign));
            return true;
        }
        match c {
            Const::PtrToInt(p, 32..) | Const::IntToPtr(p) => self.put(&Ty::Int(32), p, sign),
            Const::Offset(b, o) => {
                self.number = self.number.wrapping_add(o.wrapping_mul(sign));
                self.put(t, b, sign)
            }
            Const::Sub(a, b) => self.put(t, a, sign) && self.put(t, b, -sign),
            Const::Global(n) => {
                match self.symbols.iter_mut().find(|(m, _)| m == n) {
                    Some(s) => s.1 += sign,
                    None => self.symbols.push((n.clone(), sign)),
                }
                true
            }
            _ => false,
        }
    }
}

/// `a + b` or `a - b` where symbols may cancel out: `19 - ((0 - p) + (p + 19))`
/// is a plain number. At most one symbol may be left on either side.
fn sum(ta: &Ty, a: &Const, tb: &Ty, b: &Const, minus: bool) -> Option<Const> {
    let Ty::Int(bits @ ..=64) = ta else { return None };
    let mut s = Sum::default();
    if !s.put(ta, a, 1) || !s.put(tb, b, if minus { -1 } else { 1 }) {
        return None;
    }
    s.symbols.retain(|(_, n)| *n != 0);
    let side = |sign: i64| -> Option<Option<Const>> {
        let mut left = s.symbols.iter().filter(|(_, n)| n.signum() == sign);
        match (left.next(), left.next()) {
            (None, _) => Some(None),
            (Some((name, n)), None) if n.abs() == 1 => Some(Some(Const::Global(name.clone()))),
            _ => None,
        }
    };
    let int = |p: Const| Const::PtrToInt(Box::new(p), *bits);
    match (side(1)?, side(-1)?) {
        (None, None) => Some(Const::Int(mask(s.number as i128 as u128, *bits))),
        (Some(p), None) => Some(int(offset(p, s.number))),
        (p, Some(m)) => {
            let p = offset(p.unwrap_or(Const::Null), s.number);
            Some(Const::Sub(Box::new(int(p)), Box::new(int(m))))
        }
    }
}

fn offset(base: Const, off: i64) -> Const {
    match base {
        b if off == 0 => b,
        Const::Offset(b, o) => offset(*b, o + off),
        Const::PtrToInt(p, n) => Const::PtrToInt(Box::new(offset(*p, off)), n),
        Const::Null | Const::Zero => Const::IntToPtr(Box::new(Const::Int(off as u32 as u128))),
        b => Const::Offset(Box::new(b), off),
    }
}

pub fn const_gep(l: &Layout, ty: &Ty, idx: &[i64]) -> Res<i64> {
    let mut t = ty.clone();
    let mut off = 0i64;
    for (n, i) in idx.iter().enumerate() {
        if n == 0 {
            off += i * l.size(&t) as i64;
            continue;
        }
        let (o, next) = step(l, &t, Some(*i))?;
        off += o;
        t = next;
    }
    Ok(off)
}

/// One step into an aggregate: the constant offset and the type found there.
/// For an array the offset is `index * size`; pass `None` to get only the type.
pub fn step(l: &Layout, t: &Ty, i: Option<i64>) -> Res<(i64, Ty)> {
    match (t, i) {
        (Ty::Struct(f, _), Some(i)) => {
            Ok((l.offsets(t)[i as usize] as i64, f[i as usize].clone()))
        }
        (Ty::Array(_, e) | Ty::Vector(_, e), i) => Ok((i.unwrap_or(0) * l.size(e) as i64, (**e).clone())),
        _ => Err("getelementptr into a type that has no parts".into()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn comments_inside_a_line() {
        let ir = "target datalayout = \"E-p:32:16\"\ndeclare i1 @llvm.is.fpclass.f32(float, i32)\n\
                  define i1 @f(float %0) {\n  %2 = call i1 @llvm.is.fpclass.f32(float %0, /* (psub pnorm) */ i32 384)\n  ret i1 %2\n}\n";
        let c = crate::translate(ir, &crate::Options::default()).unwrap();
        assert!(c.contains("fpclass32(") && c.contains("384") || c.contains("0x180"), "{c}");
    }

    #[test]
    fn addresses_that_cancel_out() {
        let of = |ty: &str, value: &str| {
            let ir = format!(
                "target datalayout = \"E-p:32:16\"\n@a = external global [19 x i8]\n@b = external global [19 x i8]\n\
                 define {ty} @f() {{\n  ret {ty} {value}\n}}\n"
            );
            let c = crate::translate(&ir, &crate::Options::default()).unwrap();
            c.lines().rev().find_map(|l| l.trim().strip_prefix("return ").map(String::from)).unwrap_or(c)
        };
        let end = "i32 ptrtoint (ptr getelementptr inbounds nuw (i8, ptr @a, i32 19) to i32)";
        let minus_a = "i32 sub (i32 0, i32 ptrtoint (ptr @a to i32))";
        let zero = of("i32", "0");
        assert_eq!(of("i32", &format!("sub (i32 19, i32 add ({minus_a}, {end}))")), zero);
        assert_eq!(of("i32", &format!("add ({end}, {minus_a})")), of("i32", "19"));
        assert_eq!(of("i64", "sub (i64 ptrtoint (ptr @b to i64), i64 ptrtoint (ptr @b to i64))"), of("i64", "0"));
        let both = of("i32", &format!("add (i32 ptrtoint (ptr @b to i32), {minus_a})"));
        assert!(both.contains("b") && both.contains("a") && both.contains(" - "), "{both}");
        let wide = of("i64", "sub (i64 ptrtoint (ptr @a to i64), i64 ptrtoint (ptr @b to i64))");
        assert_eq!(wide.matches("u64").count(), 2, "{wide}");
    }
}
