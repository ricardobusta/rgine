//! Functions with the same result on every platform. The standard library uses
//! the math library of the system, whose last bits differ, and a replay would
//! drift apart. Game state must come from these.

pub fn sin_cos(angle: f32) -> (f32, f32) {
    (libm::sinf(angle), libm::cosf(angle))
}

pub fn hypot(x: f32, y: f32) -> f32 {
    libm::hypotf(x, y)
}
