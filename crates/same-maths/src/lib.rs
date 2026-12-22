//! Sine, powers and logarithms differ in the last bit from one C library to the next, and so do the results of a
//! program that uses them. On the PC this crate puts the `libm` crate in the place of the C library's functions: the code
//! that programs for the Amiga have from Rust's compiler_builtins. Write `use same_maths as _;`, or nothing is linked.
#![no_std]

macro_rules! functions {
    ($t:ty: $($name:ident($($a:ident),*))*) => {$(
        #[unsafe(no_mangle)]
        extern "C" fn $name($($a: $t),*) -> $t { libm::$name($($a),*) }
    )*};
}

functions! { f32:
    sinf(x) cosf(x) tanf(x) asinf(x) acosf(x) atanf(x) atan2f(y, x) sinhf(x) coshf(x) tanhf(x)
    expf(x) exp2f(x) expm1f(x) logf(x) log2f(x) log10f(x) log1pf(x) powf(x, y) cbrtf(x) hypotf(x, y)
}
functions! { f64:
    sin(x) cos(x) tan(x) asin(x) acos(x) atan(x) atan2(y, x) sinh(x) cosh(x) tanh(x)
    exp(x) exp2(x) expm1(x) log(x) log2(x) log10(x) log1p(x) pow(x, y) cbrt(x) hypot(x, y)
}
