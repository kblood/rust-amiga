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
    /// Size in bytes at which the functions are divided into parts, which the C compiler can work
    /// on at the same time; 0 for no division. See [`translate_parts`].
    pub part_size: usize,
}

pub fn translate(ir: &str, opts: &Options) -> Result<String, String> {
    Ok(emit::emit(&parse::parse(ir)?, opts)?.0)
}

/// The C text and the number of its parts. Each part is compiled from the same text, with the
/// macro `IR2C_PART` set to 0, 1, ...; text of the header that defines something belongs in
/// `#if IR2C_PART == 0`. How the text is divided depends on nothing but the text.
pub fn translate_parts(ir: &str, opts: &Options) -> Result<(String, u32), String> {
    emit::emit(&parse::parse(ir)?, opts)
}
