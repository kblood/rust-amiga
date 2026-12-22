//! LLVM IR to C.
//!
//! The input is the text form of the IR that rustc makes (after LLVM's optimiser), the output one
//! C file for GCC. Nothing in here knows a particular target: sizes, alignments and byte order
//! come from the module's data layout, and what a system does differently (atomics) can be set
//! by C macros in [`Options::header`].
pub mod emit;
pub mod ir;
pub mod parse;

#[derive(Default, Clone, Debug)]
pub struct Options {
    /// C text placed before everything else, for macros such as `IR2C_LOCK`.
    pub header: String,
    /// Largest alignment the compiler gives to variables on the stack without extra code;
    /// 0 keeps what the IR asks for.
    pub max_stack_align: u32,
}

pub fn translate(ir: &str, opts: &Options) -> Result<String, String> {
    emit::emit(&parse::parse(ir)?, opts)
}
