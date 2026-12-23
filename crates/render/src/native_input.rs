use anyhow::Result;
use rgine_runtime::{ControllerButton, Gamepad, GamepadSampler, InputSettings};
use std::collections::{BTreeMap, BTreeSet};

pub struct NativeBindings {
    actions: BTreeMap<String, String>,
    buttons: BTreeMap<ControllerButton, String>,
}

fn is_movement(action: &str) -> bool {
    action.starts_with("move.")
}

impl NativeBindings {
    pub fn new(settings: Option<&InputSettings>, actions: &[String]) -> Result<Self> {
        let resolved = settings.cloned().unwrap_or_default().resolve(actions)?;
        let mut keys = BTreeMap::new();
        let mut buttons = BTreeMap::new();
        for (action, binding) in resolved {
            for code in binding.keyboard {
                keys.insert(code, action.clone());
            }
            for button in binding.gamepad {
                buttons.insert(button, action.clone());
            }
        }
        Ok(Self {
            actions: keys,
            buttons,
        })
    }

    pub fn action(&self, code: &str) -> Option<&str> {
        let action = self.actions.get(code)?.as_str();
        (!is_movement(action)).then_some(action)
    }

    /// Movement from held keys and controllers together.
    pub fn movement(&self, held: &BTreeSet<String>, pads: &mut Controllers) -> [f32; 2] {
        let sample = std::mem::take(&mut pads.sample);
        let active: BTreeSet<&str> = held
            .iter()
            .filter_map(|code| self.actions.get(code))
            .chain(
                sample
                    .held
                    .iter()
                    .filter_map(|button| self.buttons.get(button)),
            )
            .map(String::as_str)
            .collect();
        let active = |action| f32::from(active.contains(action));
        let [x, y] = sample.movement;
        [
            (active("move.right") - active("move.left") + x).clamp(-1., 1.),
            (active("move.forward") - active("move.back") + y).clamp(-1., 1.),
        ]
    }

    /// Actions of the controller buttons pressed since the last tick.
    pub fn sample<'a>(
        &'a self,
        pads: &mut Controllers,
        connected: &[Gamepad],
    ) -> impl Iterator<Item = &'a str> + use<'a> {
        pads.sample = pads.sampler.sample(connected);
        let pressed: Vec<_> = pads
            .sample
            .pressed
            .iter()
            .filter_map(|button| self.buttons.get(button))
            .map(String::as_str)
            .filter(|action| !is_movement(action))
            .collect();
        pressed.into_iter()
    }
}

/// Controller state between ticks.
#[derive(Default)]
pub struct Controllers {
    sampler: GamepadSampler,
    sample: rgine_runtime::GamepadSample,
}

impl Controllers {
    /// Held buttons must be released before they act again.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgine_runtime::Binding;

    #[test]
    fn native_keys_use_the_same_project_defaults_and_overrides_as_web() -> Result<()> {
        let mut settings = InputSettings::default();
        settings.bindings.insert(
            "begin".into(),
            Binding {
                keyboard: Some(vec!["KeyB".into()]),
                gamepad: None,
            },
        );
        settings.bindings.insert(
            "move.left".into(),
            Binding {
                keyboard: Some(vec!["KeyJ".into()]),
                gamepad: None,
            },
        );
        let bindings = NativeBindings::new(Some(&settings), &["begin".into(), "jump".into()])?;
        assert_eq!(bindings.action("KeyB"), Some("begin"));
        assert_eq!(bindings.action("Enter"), None);
        assert_eq!(bindings.action("Space"), Some("jump"));
        assert_eq!(bindings.action("KeyJ"), None);
        let mut pads = Controllers::default();
        let mut movement = |keys: &[&str]| {
            let held = keys.iter().map(|key| (*key).to_owned()).collect();
            bindings.movement(&held, &mut pads)
        };
        assert_eq!(movement(&["KeyJ"]), [-1., 0.]);
        assert_eq!(movement(&["KeyA"]), [0., 0.]);
        assert_eq!(movement(&["KeyD", "KeyW"]), [1., 1.]);
        Ok(())
    }

    #[test]
    fn controllers_use_the_same_project_bindings() -> Result<()> {
        let mut settings = InputSettings::default();
        settings.bindings.insert(
            "begin".into(),
            Binding {
                keyboard: None,
                gamepad: Some(vec![ControllerButton::Standard { button: 1 }]),
            },
        );
        let bindings = NativeBindings::new(Some(&settings), &["begin".into(), "jump".into()])?;
        let pad = |down: &[u16], x: f32| Gamepad {
            id: 3,
            name: "Pad".into(),
            standard: true,
            buttons: down.iter().map(|button| (*button, 1.)).collect(),
            axes: [(0, x), (1, 0.)].into(),
        };
        let mut pads = Controllers::default();
        let none = BTreeSet::new();
        assert_eq!(bindings.sample(&mut pads, &[pad(&[], 0.)]).count(), 0);
        let pressed: Vec<_> = bindings
            .sample(&mut pads, &[pad(&[0, 1, 15], 0.)])
            .collect();
        assert_eq!(pressed, ["jump", "begin"]);
        assert_eq!(bindings.movement(&none, &mut pads), [1., 0.]);
        assert_eq!(bindings.sample(&mut pads, &[pad(&[1], -1.)]).count(), 0);
        assert_eq!(bindings.movement(&none, &mut pads), [-1., 0.]);
        // Buttons held while the input was cleared wait for a release.
        pads.clear();
        assert_eq!(bindings.sample(&mut pads, &[pad(&[1], -1.)]).count(), 0);
        assert_eq!(bindings.movement(&none, &mut pads), [0., 0.]);
        Ok(())
    }
}
