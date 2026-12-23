//! The part of LLVM IR that rustc's output uses, as plain data.
use std::rc::Rc;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Ty {
    Void,
    Int(u32),
    Ptr,
    F16,
    F32,
    F64,
    F128,
    Struct(Rc<Vec<Ty>>, bool),
    Array(u64, Rc<Ty>),
    Vector(u64, Rc<Ty>),
    Opaque,
    Meta,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Const {
    Int(u128),
    /// Raw bits in the width of the type.
    Float(u64),
    Null,
    Undef,
    Zero,
    Global(Rc<str>),
    Agg(Vec<(Ty, Const)>),
    Bytes(Vec<u8>),
    /// A pointer or integer made of `base + offset`.
    Offset(Box<Const>, i64),
    PtrToInt(Box<Const>, u32),
    IntToPtr(Box<Const>),
    /// Difference of two addresses, `a - b`.
    Sub(Box<Const>, Box<Const>),
}

#[derive(Clone, Debug)]
pub enum Val {
    Local(u32),
    Const(Const),
    /// Metadata arguments and other things without a run-time value.
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add, Sub, Mul, UDiv, SDiv, URem, SRem, Shl, LShr, AShr, And, Or, Xor,
    FAdd, FSub, FMul, FDiv, FRem,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastOp { Trunc, ZExt, SExt, FpTrunc, FpExt, FpToUi, FpToSi, UiToFp, SiToFp, PtrToInt, IntToPtr, BitCast }

#[derive(Clone, Debug)]
pub struct Arg {
    pub ty: Ty,
    pub val: Val,
    pub byval: Option<Ty>,
}

#[derive(Clone, Debug)]
pub enum Callee {
    Global(Rc<str>),
    Ptr(Val),
    Asm { text: String, constraints: String },
}

#[derive(Clone, Debug)]
pub enum Op {
    Bin(BinOp, Ty, Val, Val),
    FNeg(Ty, Val),
    ICmp(&'static str, Ty, Val, Val),
    FCmp(&'static str, Ty, Val, Val),
    Cast(CastOp, Ty, Val, Ty),
    Gep { base: Val, ty: Ty, idx: Vec<(Ty, Val)>, inbounds: bool },
    Load { ty: Ty, ptr: Val, align: u32, volatile: bool, atomic: bool },
    Store { ty: Ty, val: Val, ptr: Val, align: u32, volatile: bool, atomic: bool },
    Alloca { ty: Ty, count: Option<(Ty, Val)>, align: u32 },
    Phi(Ty, Vec<(Val, u32)>),
    Select(Val, Ty, Val, Val),
    Freeze(Ty, Val),
    Extract(Ty, Val, Vec<u32>),
    Insert(Ty, Val, Ty, Val, Vec<u32>),
    Call { ret: Ty, callee: Callee, args: Vec<Arg>, noreturn: bool },
    Br(u32),
    CondBr(Val, u32, u32),
    Switch(Ty, Val, u32, Vec<(u128, u32)>),
    Ret(Option<(Ty, Val)>),
    Unreachable,
    Rmw { op: String, ty: Ty, ptr: Val, val: Val },
    CmpXchg { ty: Ty, ptr: Val, cmp: Val, new: Val },
    Fence,
}

#[derive(Clone, Debug)]
pub struct Inst {
    pub res: Option<u32>,
    pub op: Op,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub label: u32,
    pub insts: Vec<Inst>,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub ty: Ty,
    pub byval: Option<Ty>,
    /// The caller never passes an undefined value.
    pub noundef: bool,
    pub id: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Attrs {
    pub noreturn: bool,
    pub noinline: bool,
    pub cold: bool,
    pub no_builtins: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Linkage { External, Local, Weak }

#[derive(Clone, Debug)]
pub struct Function {
    pub name: Rc<str>,
    pub linkage: Linkage,
    pub ret: Ty,
    pub params: Vec<Param>,
    pub varargs: bool,
    pub attrs: Attrs,
    pub section: Option<String>,
    /// Empty for a declaration.
    pub blocks: Vec<Block>,
    /// Number of local ids (values and labels) used.
    pub locals: u32,
}

#[derive(Clone, Debug)]
pub struct Global {
    pub name: Rc<str>,
    pub linkage: Linkage,
    pub constant: bool,
    pub ty: Ty,
    pub init: Option<Const>,
    pub align: u32,
    pub section: Option<String>,
}

#[derive(Default, Debug)]
pub struct Module {
    pub layout: Layout,
    pub functions: Vec<Function>,
    pub globals: Vec<Global>,
    pub aliases: Vec<(Rc<str>, Const, Linkage)>,
    pub module_asm: Vec<String>,
    /// Names that must be kept although nothing refers to them.
    pub used: Vec<Rc<str>>,
}

/// Sizes and alignments, in bytes, from the module's data layout string.
#[derive(Clone, Debug)]
pub struct Layout {
    pub big_endian: bool,
    pub ptr: u32,
    pub ptr_align: u32,
    int_align: Vec<(u32, u32)>,
    f32_align: u32,
    f64_align: u32,
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            big_endian: false,
            ptr: 8,
            ptr_align: 8,
            int_align: vec![(1, 1), (8, 1), (16, 2), (32, 4), (64, 4)],
            f32_align: 4,
            f64_align: 8,
        }
    }
}

impl Layout {
    pub fn parse(s: &str) -> Layout {
        let mut l = Layout::default();
        for part in s.split('-') {
            let f: Vec<&str> = part.split(':').collect();
            let num = |i: usize| f.get(i).and_then(|x| x.parse::<u32>().ok());
            match f[0] {
                "E" => l.big_endian = true,
                "e" => l.big_endian = false,
                "p" | "p0" => {
                    if let (Some(s), Some(a)) = (num(1), num(2)) {
                        l.ptr = s / 8;
                        l.ptr_align = a / 8;
                    }
                }
                x if x.starts_with('i') => {
                    if let (Ok(bits), Some(a)) = (x[1..].parse::<u32>(), num(1)) {
                        l.int_align.retain(|e| e.0 != bits);
                        l.int_align.push((bits, (a / 8).max(1)));
                        l.int_align.sort();
                    }
                }
                "f32" => l.f32_align = num(1).unwrap_or(32) / 8,
                "f64" => l.f64_align = num(1).unwrap_or(64) / 8,
                _ => {}
            }
        }
        l
    }

    pub fn align(&self, t: &Ty) -> u32 {
        match t {
            Ty::Int(n) => self
                .int_align
                .iter()
                .find(|e| e.0 >= *n)
                .or(self.int_align.last())
                .map_or(1, |e| e.1),
            Ty::Ptr => self.ptr_align,
            Ty::F16 => 2,
            Ty::F32 => self.f32_align,
            Ty::F64 => self.f64_align,
            Ty::F128 => 16,
            Ty::Struct(_, true) => 1,
            Ty::Struct(f, false) => f.iter().map(|t| self.align(t)).max().unwrap_or(1),
            Ty::Array(_, t) => self.align(t),
            Ty::Vector(..) => (self.size(t) as u32).next_power_of_two(),
            _ => 1,
        }
    }

    /// Bytes a store of this type writes.
    pub fn store_size(&self, t: &Ty) -> u64 {
        match t {
            Ty::Int(n) => (*n as u64).div_ceil(8),
            _ => self.size(t),
        }
    }

    /// Distance between two of them in an array.
    pub fn size(&self, t: &Ty) -> u64 {
        match t {
            Ty::Int(_) => self.store_size(t).next_multiple_of(self.align(t) as u64),
            Ty::Ptr => self.ptr as u64,
            Ty::F16 => 2,
            Ty::F32 => 4,
            Ty::F64 => 8,
            Ty::F128 => 16,
            Ty::Struct(f, _) => {
                let end = self.offsets(t).last().map_or(0, |o| o + self.size(f.last().unwrap()));
                end.next_multiple_of(self.align(t) as u64)
            }
            Ty::Array(n, t) => n * self.size(t),
            Ty::Vector(n, t) => match **t {
                Ty::Int(b) => (n * b as u64).div_ceil(8),
                _ => n * self.size(t),
            },
            Ty::Void | Ty::Opaque | Ty::Meta => 0,
        }
    }

    pub fn offsets(&self, t: &Ty) -> Vec<u64> {
        let Ty::Struct(f, packed) = t else { return vec![] };
        let mut at = 0u64;
        f.iter()
            .map(|t| {
                if !packed {
                    at = at.next_multiple_of(self.align(t) as u64);
                }
                let here = at;
                at += self.size(t);
                here
            })
            .collect()
    }
}
