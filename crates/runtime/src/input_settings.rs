use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct InputSettings {
    pub bindings: BTreeMap<String, Binding>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Binding {
    pub keyboard: Option<Vec<String>>,
    pub gamepad: Option<Vec<ControllerButton>>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "mapping", rename_all = "lowercase", deny_unknown_fields)]
pub enum ControllerButton {
    Standard { button: u16 },
    Raw { device: String, button: u16 },
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ResolvedBinding {
    pub keyboard: Vec<String>,
    pub gamepad: Vec<ControllerButton>,
}

impl InputSettings {
    pub fn resolve(&self, actions: &[String]) -> Result<BTreeMap<String, ResolvedBinding>> {
        let mut bindings: BTreeMap<_, _> = actions
            .iter()
            .map(|action| (action.clone(), ResolvedBinding::default()))
            .collect();
        for (name, keyboard, button) in [
            ("move.left", ["KeyA", "ArrowLeft"], 14),
            ("move.right", ["KeyD", "ArrowRight"], 15),
            ("move.forward", ["KeyW", "ArrowUp"], 12),
            ("move.back", ["KeyS", "ArrowDown"], 13),
        ] {
            ensure!(
                !bindings.contains_key(name),
                "action {name} is reserved by input settings"
            );
            bindings.insert(
                name.to_owned(),
                ResolvedBinding {
                    keyboard: keyboard.map(str::to_owned).into(),
                    gamepad: vec![ControllerButton::Standard { button }],
                },
            );
        }
        let interact = if bindings.contains_key("inspect") {
            "inspect"
        } else {
            "interact"
        };
        for (name, keyboard, button) in [
            (interact, "KeyE", 2),
            ("start", "Enter", 9),
            ("jump", "Space", 0),
            ("restart", "KeyR", 3),
        ] {
            if let Some(binding) = bindings.get_mut(name) {
                binding.keyboard.push(keyboard.into());
                binding.gamepad.push(ControllerButton::Standard { button });
            }
        }
        for (name, authored) in &self.bindings {
            let Some(binding) = bindings.get_mut(name) else {
                anyhow::bail!("unknown input action {name}");
            };
            if let Some(keys) = &authored.keyboard {
                binding.keyboard.clone_from(keys);
            }
            if let Some(buttons) = &authored.gamepad {
                binding.gamepad.clone_from(buttons);
            }
        }
        let mut keys = BTreeMap::new();
        let mut buttons = BTreeMap::new();
        for (name, binding) in &bindings {
            ensure!(
                binding.keyboard.len() <= 8 && binding.gamepad.len() <= 8,
                "input action {name} accepts up to eight bindings per device type"
            );
            for key in &binding.keyboard {
                ensure!(
                    (1..=48).contains(&key.len())
                        && key.as_bytes()[0].is_ascii_alphabetic()
                        && key.bytes().all(|byte| byte.is_ascii_alphanumeric())
                        && key != "Unidentified",
                    "invalid physical keyboard code {key:?} for {name}"
                );
                if let Some(previous) = keys.insert(key, name) {
                    anyhow::bail!("keyboard code {key} already bound to {previous}");
                }
            }
            for button in &binding.gamepad {
                let valid = match button {
                    ControllerButton::Standard { button } => *button <= 255,
                    ControllerButton::Raw { button, device } => {
                        *button <= 255
                            && (1..=256).contains(&device.chars().count())
                            && !device.chars().any(char::is_control)
                    }
                };
                ensure!(valid, "invalid controller button for {name}");
                if let Some(previous) = buttons.insert(button, name) {
                    anyhow::bail!("controller button already bound to {previous}");
                }
            }
        }
        Ok(bindings)
    }
}
