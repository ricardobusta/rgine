//! Controller state as every host reports it. The numbering follows the
//! browser's standard gamepad, so one set of bindings serves all platforms.
use std::collections::BTreeMap;

/// Buttons of a standard controller. Any other controller is a raw joystick.
pub const STANDARD_BUTTONS: u16 = 17;
const PRESSED: f32 = 0.5;
const DEAD_ZONE: f32 = 0.18;

/// One connected controller. Axes 0 and 1 are the left stick and 2 and 3 the
/// right one. Positive values point right and down.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gamepad {
    /// Stays the same while the controller is connected.
    pub id: u32,
    pub name: String,
    pub standard: bool,
    pub buttons: BTreeMap<u16, f32>,
    pub axes: BTreeMap<u16, f32>,
}

impl Gamepad {
    pub fn down(&self) -> impl Iterator<Item = u16> {
        self.buttons
            .iter()
            .filter(|(_, value)| **value >= PRESSED)
            .map(|(button, _)| *button)
    }
}

/// Remove the dead zone of a stick and flip it, so that up is positive.
pub fn stick(x: f32, y: f32) -> [f32; 2] {
    let length = crate::math::hypot(x, y);
    if !length.is_finite() || length < DEAD_ZONE {
        return [0.; 2];
    }
    let scale = (length.min(1.) - DEAD_ZONE) / ((1. - DEAD_ZONE) * length);
    [x * scale, -y * scale]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stick_uses_its_full_range_outside_the_dead_zone() {
        assert_eq!(stick(0.1, 0.1), [0.; 2]);
        assert_eq!(stick(1., 0.), [1., 0.]);
        assert_eq!(stick(0., 1.), [0., -1.]);
        assert_eq!(stick(f32::NAN, 0.), [0.; 2]);
        let [x, y] = stick(1., -1.);
        assert!((x.hypot(y) - 1.).abs() < 1e-6 && x > 0. && y > 0.);
    }
}
