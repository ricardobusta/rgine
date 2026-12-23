//! The virtual controller a game declares, and its default physical inputs.
use crate::CookTarget;
use anyhow::{Context, Result, bail, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Players that one device can host.
pub const MAX_PLAYERS: u8 = 8;
const MAX_BINDINGS: usize = 8;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct InputSettings {
    /// Players that share this device, from 1 to 8.
    pub max_players: u8,
    pub join: Join,
    /// What the controls menu lets a player change.
    pub remap: RemapStyle,
    /// Another remapping style for single targets.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub remap_targets: BTreeMap<CookTarget, RemapStyle>,
    /// Devices whose positions can be swapped in the fixed-layout style.
    pub layouts: BTreeSet<Layout>,
    /// Controls whose default inputs a player cannot remove or reuse.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub menu: BTreeSet<String>,
    /// Named controls besides the project's actions, which are buttons.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub controls: BTreeMap<String, Control>,
    /// Defaults of the first player. Others share its controller defaults.
    pub bindings: BTreeMap<String, Binding>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub players: BTreeMap<u8, PlayerBindings>,
}

impl Default for InputSettings {
    fn default() -> Self {
        Self {
            max_players: 1,
            join: Join::default(),
            remap: RemapStyle::default(),
            remap_targets: BTreeMap::new(),
            layouts: [Layout::StandardGamepad, Layout::Keyboard].into(),
            menu: BTreeSet::new(),
            controls: BTreeMap::new(),
            bindings: BTreeMap::new(),
            players: BTreeMap::new(),
        }
    }
}

/// How devices find their players.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Join {
    /// The keyboard serves the players that have keys. Each controller goes
    /// to the first player without one.
    #[default]
    Automatic,
    /// A device joins as the next player when one of its buttons is pressed.
    Press,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RemapStyle {
    /// Any control on any input. Controls can stay unassigned.
    #[default]
    Free,
    /// Controls trade places on a supported device. All stay assigned.
    FixedLayout,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum Layout {
    StandardGamepad,
    /// The keys and mouse buttons that the project binds by default.
    Keyboard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub kind: ControlKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ControlKind {
    Button,
    /// One value from -1 to 1, bound as `NAME.axis`, `NAME.negative` and
    /// `NAME.positive`.
    Axis,
    /// Two values, bound as `NAME.stick`, `NAME.left`, `NAME.right`,
    /// `NAME.up` and `NAME.down`. Positive values point right and up.
    Axis2d,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PlayerBindings {
    pub bindings: BTreeMap<String, Binding>,
}

/// Inputs for one control. An omitted list keeps the engine's default and an
/// empty one removes it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Binding {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyboard: Option<Vec<String>>,
    /// Browser button numbers. 0 is the left button, 1 the middle and 2 the right.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mouse: Option<Vec<u8>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gamepad: Option<Vec<ControllerInput>>,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum ControllerMapping {
    Standard,
    Raw,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Negative,
    Positive,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Stick {
    Left,
    Right,
}

/// One button, axis, half of an axis, or stick. Raw joysticks name their
/// device and have no sticks.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ControllerInput {
    pub mapping: ControllerMapping,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stick: Option<Stick>,
}

impl ControllerInput {
    fn empty(device: Option<String>) -> Self {
        Self {
            mapping: match device {
                Some(_) => ControllerMapping::Raw,
                None => ControllerMapping::Standard,
            },
            device,
            button: None,
            axis: None,
            direction: None,
            stick: None,
        }
    }

    pub fn button(device: Option<String>, button: u16) -> Self {
        Self {
            button: Some(button),
            ..Self::empty(device)
        }
    }

    pub fn axis(device: Option<String>, axis: u16, direction: Option<Direction>) -> Self {
        Self {
            axis: Some(axis),
            direction,
            ..Self::empty(device)
        }
    }

    pub fn stick(stick: Stick) -> Self {
        Self {
            stick: Some(stick),
            ..Self::empty(None)
        }
    }

    fn valid(&self) -> bool {
        let raw = self.mapping == ControllerMapping::Raw;
        let named = self.device.as_ref().is_some_and(|device| {
            (1..=256).contains(&device.chars().count()) && !device.chars().any(char::is_control)
        });
        let device = if raw { named } else { self.device.is_none() };
        let number = |value: Option<u16>, limit| value.is_none_or(|value| value <= limit);
        device
            && [
                self.button.is_some(),
                self.axis.is_some(),
                self.stick.is_some(),
            ]
            .into_iter()
            .filter(|given| *given)
            .count()
                == 1
            && number(self.button, 255)
            && number(self.axis, if raw { 255 } else { 3 })
            && (self.direction.is_none() || self.axis.is_some())
            && !(raw && self.stick.is_some())
    }

    /// The axes of a standard controller that this input reads.
    fn axes(&self) -> Vec<(u16, Option<Direction>)> {
        match (self.stick, self.axis) {
            (Some(Stick::Left), _) => vec![(0, None), (1, None)],
            (Some(Stick::Right), _) => vec![(2, None), (3, None)],
            (None, Some(axis)) => vec![(axis, self.direction)],
            (None, None) => Vec::new(),
        }
    }

    /// Whether one movement of the device would act on both inputs.
    pub(crate) fn overlaps(&self, other: &Self) -> bool {
        if self.device != other.device {
            return false;
        }
        if self.button.is_some() {
            return self.button == other.button;
        }
        self.axes().iter().any(|(axis, direction)| {
            other.axes().iter().any(|(other_axis, other_direction)| {
                axis == other_axis
                    && (direction.is_none()
                        || other_direction.is_none()
                        || direction == other_direction)
            })
        })
    }
}

/// What a binding target accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelKind {
    Button,
    /// One direction of an axis or stick, from a key, a button or half an axis.
    Direction,
    Axis,
    Stick,
}

/// One target that physical inputs can be bound to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Channel {
    pub id: String,
    pub kind: ChannelKind,
    pub control: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ResolvedBinding {
    pub keyboard: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mouse: Vec<u8>,
    pub gamepad: Vec<ControllerInput>,
}

pub type Bindings = BTreeMap<String, ResolvedBinding>;

pub(crate) fn valid_key(key: &str) -> bool {
    (1..=48).contains(&key.len())
        && key.as_bytes()[0].is_ascii_alphabetic()
        && key.bytes().all(|byte| byte.is_ascii_alphanumeric())
        && key != "Unidentified"
}

impl InputSettings {
    pub fn style(&self, target: Option<CookTarget>) -> RemapStyle {
        target
            .and_then(|target| self.remap_targets.get(&target))
            .copied()
            .unwrap_or(self.remap)
    }

    /// Every button a script can read, the actions first.
    pub fn is_button(&self, actions: &[String], name: &str) -> bool {
        actions.iter().any(|action| action == name)
            || self
                .controls
                .get(name)
                .is_some_and(|control| control.kind == ControlKind::Button)
    }

    pub fn channels(&self, actions: &[String]) -> Vec<Channel> {
        let mut channels = Vec::new();
        let mut add = |control: &str, suffix: &str, kind| {
            channels.push(Channel {
                id: format!("{control}{suffix}"),
                kind,
                control: control.to_owned(),
            });
        };
        for (control, directions) in [
            ("move", [".left", ".right", ".forward", ".back"]),
            ("look", [".left", ".right", ".up", ".down"]),
        ] {
            for direction in directions {
                add(control, direction, ChannelKind::Direction);
            }
            add(control, ".stick", ChannelKind::Stick);
        }
        for action in actions {
            add(action, "", ChannelKind::Button);
        }
        for (name, control) in &self.controls {
            match control.kind {
                ControlKind::Button => add(name, "", ChannelKind::Button),
                ControlKind::Axis => {
                    add(name, ".negative", ChannelKind::Direction);
                    add(name, ".positive", ChannelKind::Direction);
                    add(name, ".axis", ChannelKind::Axis);
                }
                ControlKind::Axis2d => {
                    for direction in [".left", ".right", ".up", ".down"] {
                        add(name, direction, ChannelKind::Direction);
                    }
                    add(name, ".stick", ChannelKind::Stick);
                }
            }
        }
        channels
    }

    /// Defaults of the first player.
    pub fn resolve(&self, actions: &[String]) -> Result<Bindings> {
        Ok(self.resolve_players(actions)?.swap_remove(0))
    }

    /// Validated defaults of every player.
    pub fn resolve_players(&self, actions: &[String]) -> Result<Vec<Bindings>> {
        ensure!(
            (1..=MAX_PLAYERS).contains(&self.max_players),
            "input.max_players must be from 1 to {MAX_PLAYERS}"
        );
        for name in self.controls.keys() {
            ensure!(
                crate::project::valid_id(name) && !name.contains('.'),
                "invalid control name {name:?}"
            );
            ensure!(
                !actions.contains(name) && name != "move" && name != "look",
                "control {name} is already an action or an engine control"
            );
        }
        let channels = self.channels(actions);
        let mut first = Bindings::new();
        for channel in &channels {
            ensure!(
                first
                    .insert(channel.id.clone(), ResolvedBinding::default())
                    .is_none(),
                "action {} is reserved by input settings",
                channel.id
            );
        }
        add_defaults(&mut first);
        for name in &self.menu {
            ensure!(
                channels.iter().any(|channel| &channel.control == name),
                "input.menu names an unknown control {name}"
            );
        }
        apply(&mut first, &self.bindings)?;
        let mut players = vec![first];
        for (player, authored) in &self.players {
            ensure!(
                (1..=self.max_players).contains(player),
                "input.players.{player} exceeds max_players"
            );
            ensure!(
                *player > 1 || authored.bindings.is_empty(),
                "use input.bindings for player 1"
            );
        }
        for player in 2..=self.max_players {
            let mut bindings = players[0].clone();
            for binding in bindings.values_mut() {
                binding.keyboard.clear();
                binding.mouse.clear();
            }
            if let Some(authored) = self.players.get(&player) {
                apply(&mut bindings, &authored.bindings)
                    .with_context(|| format!("input.players.{player}"))?;
            }
            players.push(bindings);
        }
        validate(&channels, &players)?;
        let fixed = std::iter::once(&self.remap)
            .chain(self.remap_targets.values())
            .any(|style| *style == RemapStyle::FixedLayout);
        if fixed {
            self.validate_layouts(&channels, &players)?;
        }
        Ok(players)
    }

    fn validate_layouts(&self, channels: &[Channel], players: &[Bindings]) -> Result<()> {
        ensure!(
            !self.layouts.is_empty(),
            "the fixed-layout style needs a supported device in input.layouts"
        );
        for (player, bindings) in (1..).zip(players) {
            for name in self.controls.keys() {
                let mut parts = channels.iter().filter(|channel| &channel.control == name);
                let gamepad = parts
                    .clone()
                    .any(|part| !bindings[&part.id].gamepad.is_empty());
                let keys = parts.any(|part| !bindings[&part.id].keyboard.is_empty());
                for (layout, assigned) in
                    [(Layout::StandardGamepad, gamepad), (Layout::Keyboard, keys)]
                {
                    // Only the first player has to use the keyboard.
                    ensure!(
                        assigned
                            || !self.layouts.contains(&layout)
                            || (layout == Layout::Keyboard && player > 1),
                        "control {name} of player {player} has no default on the {} layout",
                        match layout {
                            Layout::StandardGamepad => "standard-gamepad",
                            Layout::Keyboard => "keyboard",
                        }
                    );
                }
            }
            ensure!(
                bindings
                    .values()
                    .flat_map(|binding| &binding.gamepad)
                    .all(|input| input.mapping == ControllerMapping::Standard),
                "raw joystick bindings need the free remapping style"
            );
        }
        Ok(())
    }
}

fn add_defaults(bindings: &mut Bindings) {
    for (name, keyboard, button) in [
        ("move.left", ["KeyA", "ArrowLeft"], 14),
        ("move.right", ["KeyD", "ArrowRight"], 15),
        ("move.forward", ["KeyW", "ArrowUp"], 12),
        ("move.back", ["KeyS", "ArrowDown"], 13),
    ] {
        let binding = bindings.get_mut(name).expect("engine control");
        binding.keyboard = keyboard.map(str::to_owned).into();
        binding.gamepad = vec![ControllerInput::button(None, button)];
    }
    for (name, stick) in [("move.stick", Stick::Left), ("look.stick", Stick::Right)] {
        let binding = bindings.get_mut(name).expect("engine control");
        binding.gamepad = vec![ControllerInput::stick(stick)];
    }
    let inspect = bindings.contains_key("inspect");
    let use_key = if inspect { "inspect" } else { "interact" };
    for (name, keyboard, button) in [
        (use_key, "KeyE", 2),
        ("start", "Enter", 9),
        ("jump", "Space", 0),
        ("restart", "KeyR", 3),
    ] {
        if let Some(binding) = bindings.get_mut(name) {
            binding.keyboard.push(keyboard.into());
            binding.gamepad.push(ControllerInput::button(None, button));
        }
    }
    for (name, button) in [("interact", 0), ("inspect", 2)] {
        if let Some(binding) = bindings.get_mut(name) {
            binding.mouse.push(button);
        }
    }
}

fn apply(bindings: &mut Bindings, authored: &BTreeMap<String, Binding>) -> Result<()> {
    for (name, authored) in authored {
        let Some(binding) = bindings.get_mut(name) else {
            bail!("unknown input action {name}");
        };
        if let Some(keys) = &authored.keyboard {
            binding.keyboard.clone_from(keys);
        }
        if let Some(buttons) = &authored.mouse {
            binding.mouse.clone_from(buttons);
        }
        if let Some(inputs) = &authored.gamepad {
            binding.gamepad.clone_from(inputs);
        }
    }
    Ok(())
}

/// Check every list and reject an input with two owners. The players share one
/// keyboard and mouse. Each has its own controller.
pub(crate) fn validate(channels: &[Channel], players: &[Bindings]) -> Result<()> {
    let mut keys = BTreeMap::new();
    let mut mouse = BTreeMap::new();
    for (player, bindings) in (1..).zip(players) {
        let owner = |name: &str, other: u8| match other == player {
            true => name.to_owned(),
            false => format!("{name} of player {other}"),
        };
        let mut inputs: Vec<(&ControllerInput, &str)> = Vec::new();
        for channel in channels {
            let name = channel.id.as_str();
            let binding = &bindings[name];
            ensure!(
                binding.keyboard.len() + binding.mouse.len() <= MAX_BINDINGS
                    && binding.gamepad.len() <= MAX_BINDINGS,
                "input action {name} accepts up to eight bindings per device type"
            );
            let digital = matches!(channel.kind, ChannelKind::Button | ChannelKind::Direction);
            ensure!(
                digital || (binding.keyboard.is_empty() && binding.mouse.is_empty()),
                "{name} accepts a controller axis. Bind keys to its directions"
            );
            for key in &binding.keyboard {
                ensure!(
                    valid_key(key),
                    "invalid physical keyboard code {key:?} for {name}"
                );
                if let Some((previous, other)) = keys.insert(key, (name, player)) {
                    bail!(
                        "keyboard code {key} already bound to {}",
                        owner(previous, other)
                    );
                }
            }
            for button in &binding.mouse {
                ensure!(*button < 8, "invalid mouse button for {name}");
                if let Some((previous, other)) = mouse.insert(button, (name, player)) {
                    bail!(
                        "mouse button {button} already bound to {}",
                        owner(previous, other)
                    );
                }
            }
            for input in &binding.gamepad {
                ensure!(input.valid(), "invalid controller button for {name}");
                let accepted = match channel.kind {
                    ChannelKind::Button | ChannelKind::Direction => {
                        input.button.is_some() || input.direction.is_some()
                    }
                    ChannelKind::Axis => input.axis.is_some() && input.direction.is_none(),
                    ChannelKind::Stick => input.stick.is_some(),
                };
                ensure!(
                    accepted,
                    "{name} does not accept this kind of controller input"
                );
                if let Some((_, previous)) = inputs.iter().find(|(other, _)| input.overlaps(other))
                {
                    bail!("controller input already bound to {previous}");
                }
                inputs.push((input, name));
            }
        }
    }
    Ok(())
}
