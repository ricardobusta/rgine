//! Functions whose last bits depend on the math library of the platform.
//!
//! The `portable-math` feature takes them from the `libm` crate, so a script
//! gets the same result on every platform. It needs 64-bit `FLOAT` values.
#![cfg(not(feature = "no_float"))]

use crate::FLOAT;
#[cfg(feature = "no_std")]
use num_traits::Float;

macro_rules! functions {
    ($($name:ident $portable:ident ($($argument:ident)?);)+) => {$(
        #[inline]
        pub fn $name(x: FLOAT $(, $argument: FLOAT)?) -> FLOAT {
            #[cfg(feature = "portable-math")]
            return libm::$portable(x $(, $argument)?);
            #[cfg(not(feature = "portable-math"))]
            return x.$name($($argument)?);
        }
    )+};
}

functions! {
    sin sin();
    cos cos();
    tan tan();
    sinh sinh();
    cosh cosh();
    tanh tanh();
    asin asin();
    acos acos();
    atan atan();
    asinh asinh();
    acosh acosh();
    atanh atanh();
    atan2 atan2(y);
    hypot hypot(y);
    exp exp();
    ln log();
    log10 log10();
    powf pow(y);
}

#[inline]
pub fn log(x: FLOAT, base: FLOAT) -> FLOAT {
    ln(x) / ln(base)
}
