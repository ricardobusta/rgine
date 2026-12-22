use anyhow::Result;
use rgine_runtime::InputSettings;
use std::collections::{BTreeMap, BTreeSet};

pub struct NativeBindings {
    actions: BTreeMap<String, String>,
}

impl NativeBindings {
    pub fn new(settings: Option<&InputSettings>, actions: &[String]) -> Result<Self> {
        let resolved = settings.cloned().unwrap_or_default().resolve(actions)?;
        let mut keys = BTreeMap::new();
        for (action, binding) in resolved {
            for code in binding.keyboard {
                keys.insert(code, action.clone());
            }
        }
        Ok(Self { actions: keys })
    }

    pub fn action(&self, code: &str) -> Option<&str> {
        let action = self.actions.get(code)?.as_str();
        if matches!(
            action,
            "move.left" | "move.right" | "move.forward" | "move.back"
        ) {
            None
        } else {
            Some(action)
        }
    }

    pub fn movement(&self, held: &BTreeSet<String>) -> [f32; 2] {
        let active = |action| {
            held.iter().any(|code| {
                self.actions
                    .get(code)
                    .is_some_and(|mapped| mapped == action)
            })
        };
        [
            f32::from(active("move.right")) - f32::from(active("move.left")),
            f32::from(active("move.forward")) - f32::from(active("move.back")),
        ]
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
        assert_eq!(
            bindings.movement(&BTreeSet::from(["KeyJ".into()])),
            [-1., 0.]
        );
        assert_eq!(
            bindings.movement(&BTreeSet::from(["KeyA".into()])),
            [0., 0.]
        );
        assert_eq!(
            bindings.movement(&BTreeSet::from(["KeyD".into(), "KeyW".into()])),
            [1., 1.]
        );
        Ok(())
    }
}
