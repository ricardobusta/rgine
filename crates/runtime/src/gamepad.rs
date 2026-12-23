//! Controller state as every host reports it. The numbering follows the
//! browser's standard gamepad, so one set of bindings serves all platforms.
use crate::ControllerButton;
use std::collections::{BTreeMap, BTreeSet};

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

    fn control(&self, button: u16) -> ControllerButton {
        if self.standard {
            ControllerButton::Standard { button }
        } else {
            ControllerButton::Raw {
                device: self.name.clone(),
                button,
            }
        }
    }
}

/// Remove the dead zone of a stick and flip it, so that up is positive.
pub fn stick(x: f32, y: f32) -> [f32; 2] {
    let length = x.hypot(y);
    if !length.is_finite() || length < DEAD_ZONE {
        return [0.; 2];
    }
    let scale = (length.min(1.) - DEAD_ZONE) / ((1. - DEAD_ZONE) * length);
    [x * scale, -y * scale]
}

struct Known {
    name: String,
    down: BTreeSet<u16>,
    /// Held since the controller appeared. These do nothing until released.
    waiting: BTreeSet<u16>,
    centered: bool,
}

/// What the controllers did since the last sample.
#[derive(Debug, Default, PartialEq)]
pub struct GamepadSample {
    pub held: Vec<ControllerButton>,
    pub pressed: Vec<ControllerButton>,
    pub movement: [f32; 2],
}

/// Finds presses between samples. A button or stick that was already held when
/// a controller appeared, or when input was cleared, waits for its release.
#[derive(Default)]
pub struct GamepadSampler {
    known: BTreeMap<u32, Known>,
}

impl GamepadSampler {
    pub fn clear(&mut self) {
        self.known.clear();
    }

    pub fn sample(&mut self, pads: &[Gamepad]) -> GamepadSample {
        let mut sample = GamepadSample::default();
        let mut known = BTreeMap::new();
        for pad in pads {
            let prior = self
                .known
                .remove(&pad.id)
                .filter(|prior| prior.name == pad.name);
            let down: BTreeSet<_> = pad.down().collect();
            let waiting: BTreeSet<_> = match &prior {
                Some(prior) => prior.waiting.intersection(&down).copied().collect(),
                None => down.clone(),
            };
            for &button in down.difference(&waiting) {
                sample.held.push(pad.control(button));
                if prior
                    .as_ref()
                    .is_some_and(|prior| !prior.down.contains(&button))
                {
                    sample.pressed.push(pad.control(button));
                }
            }
            let axis = |index| pad.axes.get(&index).copied().unwrap_or(0.);
            let vector = stick(axis(0), axis(1));
            let centered = vector == [0.; 2] || prior.is_some_and(|prior| prior.centered);
            if pad.standard
                && centered
                && vector[0].hypot(vector[1]) > sample.movement[0].hypot(sample.movement[1])
            {
                sample.movement = vector;
            }
            known.insert(
                pad.id,
                Known {
                    name: pad.name.clone(),
                    down,
                    waiting,
                    centered,
                },
            );
        }
        self.known = known;
        sample
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(standard: bool, pressed: &[u16], axes: [f32; 2]) -> Gamepad {
        Gamepad {
            id: 1,
            name: "Test".into(),
            standard,
            buttons: (0..16)
                .map(|n| (n, f32::from(pressed.contains(&n))))
                .collect(),
            axes: [(0, axes[0]), (1, axes[1])].into(),
        }
    }

    #[test]
    fn a_new_controller_waits_for_release_and_reports_each_press_once() {
        let button = ControllerButton::Standard { button: 0 };
        let mut sampler = GamepadSampler::default();
        // Held while connecting, so neither the button nor the stick acts.
        let held = pad(true, &[0], [0.5, 0.]);
        assert_eq!(
            sampler.sample(std::slice::from_ref(&held)),
            Default::default()
        );
        assert_eq!(
            sampler.sample(std::slice::from_ref(&held)),
            Default::default()
        );
        assert_eq!(
            sampler.sample(&[pad(true, &[], [0.; 2])]),
            Default::default()
        );
        let sample = sampler.sample(std::slice::from_ref(&held));
        assert_eq!(sample.pressed, std::slice::from_ref(&button));
        assert_eq!(sample.held, std::slice::from_ref(&button));
        assert!(sample.movement[0] > 0. && sample.movement[0] < 0.5);
        let sample = sampler.sample(std::slice::from_ref(&held));
        assert!(sample.pressed.is_empty());
        assert_eq!(sample.held, [button]);
        // A reconnected controller starts over.
        assert_eq!(sampler.sample(&[]), Default::default());
        assert_eq!(sampler.sample(&[held]), Default::default());
    }

    #[test]
    fn a_raw_joystick_names_its_device_and_has_no_default_stick() {
        let mut sampler = GamepadSampler::default();
        sampler.sample(&[pad(false, &[], [0.; 2])]);
        let sample = sampler.sample(&[pad(false, &[2], [1., 1.])]);
        let button = ControllerButton::Raw {
            device: "Test".into(),
            button: 2,
        };
        assert_eq!(sample.pressed, [button]);
        assert_eq!(sample.movement, [0.; 2]);
    }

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
