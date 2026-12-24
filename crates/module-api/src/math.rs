//! Functions with the same result on every target. The system libraries behind
//! `f32::sin` and similar methods round differently. Plain arithmetic, `sqrt`,
//! `floor`, `ceil`, `round` and `abs` are exact and need no replacement.

macro_rules! functions {
    ($($name:ident / $single:ident ($($arg:ident),+);)+) => {$(
        pub fn $name($($arg: f64),+) -> f64 {
            libm::$name($($arg),+)
        }

        pub fn $single($($arg: f32),+) -> f32 {
            libm::$single($($arg),+)
        }
    )+};
}

functions! {
    sin / sinf(x);
    cos / cosf(x);
    tan / tanf(x);
    asin / asinf(x);
    acos / acosf(x);
    atan / atanf(x);
    atan2 / atan2f(y, x);
    exp / expf(x);
    log / logf(x);
    pow / powf(x, y);
    hypot / hypotf(x, y);
}
