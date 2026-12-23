//! Virtual controller values of one tick, by player and for all players.
use crate::{ControlKind, InputSettings, Manifest};
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// One value from -1 to 1, or two with positive values right and up.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum AxisValue {
    Axis(f32),
    Stick([f32; 2]),
}

impl AxisValue {
    fn zero(kind: ControlKind) -> Self {
        match kind {
            ControlKind::Axis2d => Self::Stick([0.; 2]),
            _ => Self::Axis(0.),
        }
    }

    fn length(self) -> f32 {
        match self {
            Self::Axis(value) => value.abs(),
            Self::Stick([x, y]) => x.hypot(y),
        }
    }

    fn valid(self) -> bool {
        let unit = |value: f32| (-1.0..=1.0).contains(&value);
        match self {
            Self::Axis(value) => unit(value),
            Self::Stick(values) => values.into_iter().all(unit),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PlayerStatus {
    /// Nobody has joined in this place.
    #[default]
    Open,
    Connected,
    /// The player's device went away. The place stays reserved.
    Disconnected,
}

/// Input of one player. Values other than the status last for one tick.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PlayerInput {
    /// Recorded when it changes. Input from an open place connects its player.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<PlayerStatus>,
    /// Buttons pressed during this tick, even if already released.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<String>,
    /// Buttons that are down. The engine derives presses and releases.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<String>,
    pub movement: [f32; 2],
    pub look: [f32; 2],
    /// Values of the axes declared in `input.controls`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub axes: BTreeMap<String, AxisValue>,
}

/// The device behind a press, for menus and for joining a match.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActionSource {
    pub action: String,
    /// Such as `keyboard`, `mouse`, `touch` or `gamepad-0`. Empty in a replay
    /// that does not name it.
    #[serde(default)]
    pub device: String,
    /// The player that owns the device, or 0.
    #[serde(default)]
    pub player: u8,
}

/// Borrowed values shared by `Input` and `PlayerInput`.
pub(crate) struct Values<'a> {
    pub actions: &'a [String],
    pub held: &'a [String],
    pub movement: [f32; 2],
    pub look: [f32; 2],
    pub axes: &'a BTreeMap<String, AxisValue>,
}

impl PlayerInput {
    pub(crate) fn values(&self) -> Values<'_> {
        Values {
            actions: &self.actions,
            held: &self.held,
            movement: self.movement,
            look: self.look,
            axes: &self.axes,
        }
    }

    /// What stays the same while a replay step repeats.
    pub(crate) fn held(&self) -> Self {
        Self {
            held: self.held.clone(),
            movement: self.movement,
            axes: self.axes.clone(),
            ..Default::default()
        }
    }
}

impl Values<'_> {
    pub fn validate(&self, manifest: &Manifest) -> Result<()> {
        ensure!(
            self.movement.iter().all(|v| (-1.0..=1.0).contains(v)),
            "movement outside [-1,1]"
        );
        ensure!(
            self.look.iter().all(|v| v.is_finite()),
            "invalid look delta"
        );
        let settings = settings(manifest);
        for action in self.actions.iter().chain(self.held) {
            ensure!(
                manifest.actions.contains(action)
                    || settings.is_some_and(|input| input.is_button(&manifest.actions, action)),
                "undeclared action {action}"
            );
        }
        for (name, value) in self.axes {
            let kind = settings
                .and_then(|input| input.controls.get(name))
                .with_context(|| format!("undeclared axis {name}"))?
                .kind;
            ensure!(
                matches!(
                    (kind, value),
                    (ControlKind::Axis, AxisValue::Axis(_))
                        | (ControlKind::Axis2d, AxisValue::Stick(_))
                ) && value.valid(),
                "invalid value for axis {name}"
            );
        }
        Ok(())
    }

    fn is_idle(&self) -> bool {
        self.actions.is_empty()
            && self.held.is_empty()
            && self.movement == [0.; 2]
            && self.look == [0.; 2]
            && self.axes.values().all(|value| value.length() == 0.)
    }
}

fn settings(manifest: &Manifest) -> Option<&InputSettings> {
    manifest.input.as_ref()
}

/// What a script reads for one player or for all of them.
#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct ControlView {
    pub actions: Vec<String>,
    pub held: BTreeSet<String>,
    pub released: Vec<String>,
    pub movement: [f32; 2],
    pub look: [f32; 2],
    pub axes: BTreeMap<String, AxisValue>,
}

impl ControlView {
    fn add(&mut self, input: &Values) {
        for action in input.actions {
            self.actions.push(action.clone());
            self.held.insert(action.clone());
        }
        self.held.extend(input.held.iter().cloned());
        self.merge_axes(input.movement, input.look, input.axes);
    }

    /// The device pushed furthest wins. Look values are distances, so they add up.
    fn merge_axes(
        &mut self,
        movement: [f32; 2],
        look: [f32; 2],
        axes: &BTreeMap<String, AxisValue>,
    ) {
        if movement[0].hypot(movement[1]) > self.movement[0].hypot(self.movement[1]) {
            self.movement = movement;
        }
        self.look[0] += look[0];
        self.look[1] += look[1];
        for (name, value) in axes {
            let current = self.axes.entry(name.clone()).or_insert(*value);
            if value.length() > current.length() {
                *current = *value;
            }
        }
    }

    /// Derive presses and releases from what was down in the last tick.
    fn compare(&mut self, before: &BTreeSet<String>) {
        for button in self.held.difference(before) {
            if !self.actions.contains(button) {
                self.actions.push(button.clone());
            }
        }
        self.released = before.difference(&self.held).cloned().collect();
    }

    fn rest(&self) -> Self {
        let zero = |value: &AxisValue| match value {
            AxisValue::Axis(_) => AxisValue::Axis(0.),
            AxisValue::Stick(_) => AxisValue::Stick([0.; 2]),
        };
        Self {
            held: self.held.clone(),
            axes: self
                .axes
                .iter()
                .map(|(name, value)| (name.clone(), zero(value)))
                .collect(),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct PlayerView {
    pub player: u8,
    pub status: PlayerStatus,
    #[serde(flatten)]
    pub view: ControlView,
}

/// Controls of the last committed tick. The next one compares against them.
#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct Controls {
    #[serde(flatten)]
    pub all: ControlView,
    pub sources: Vec<ActionSource>,
    pub players: Vec<PlayerView>,
    /// Devices without a player.
    #[serde(skip)]
    unassigned: ControlView,
}

impl Controls {
    pub fn new(manifest: &Manifest) -> Self {
        let mut controls = Self::default();
        controls.resize(manifest);
        controls
    }

    /// Follow the declarations of a reloaded project.
    pub fn resize(&mut self, manifest: &Manifest) {
        let input = settings(manifest);
        let count = input.map_or(1, |input| input.max_players);
        let alone = count == 1;
        self.players.truncate(count.into());
        for player in self.players.len() as u8 + 1..=count {
            self.players.push(PlayerView {
                player,
                ..Default::default()
            });
        }
        if alone && self.players[0].status == PlayerStatus::Open {
            self.players[0].status = PlayerStatus::Connected;
        }
        let axes: BTreeMap<_, _> = input
            .into_iter()
            .flat_map(|input| &input.controls)
            .filter(|(_, control)| control.kind != ControlKind::Button)
            .map(|(name, control)| (name.clone(), AxisValue::zero(control.kind)))
            .collect();
        for view in self
            .players
            .iter_mut()
            .map(|player| &mut player.view)
            .chain([&mut self.all, &mut self.unassigned])
        {
            view.axes.clone_from(&axes);
        }
    }

    /// The same players and held buttons without a press, for a script call
    /// between two ticks.
    pub fn rest(&self) -> Self {
        Self {
            all: self.all.rest(),
            sources: Vec::new(),
            players: self
                .players
                .iter()
                .map(|player| PlayerView {
                    view: player.view.rest(),
                    ..*player
                })
                .collect(),
            unassigned: self.unassigned.rest(),
        }
    }

    pub fn next(&self, input: &crate::Input) -> Self {
        let mut next = self.rest();
        for view in next
            .players
            .iter_mut()
            .map(|player| &mut player.view)
            .chain([&mut next.all, &mut next.unassigned])
        {
            view.held.clear();
        }
        // With one player every device belongs to that player.
        if let [only] = next.players.as_mut_slice() {
            only.view.add(&input.values());
        } else {
            next.unassigned.add(&input.values());
        }
        for (number, given) in &input.players {
            let player = &mut next.players[usize::from(*number) - 1];
            let values = given.values();
            if !values.is_idle() {
                player.status = PlayerStatus::Connected;
            }
            if let Some(status) = given.status {
                player.status = status;
            }
            player.view.add(&values);
        }
        next.sources.clone_from(&input.sources);
        let views = std::iter::once((0, &mut next.unassigned, &self.unassigned)).chain(
            next.players
                .iter_mut()
                .zip(&self.players)
                .map(|(player, before)| (player.player, &mut player.view, &before.view)),
        );
        for (player, view, before) in views {
            view.compare(&before.held);
            for action in &view.actions {
                let known = next
                    .sources
                    .iter()
                    .any(|source| &source.action == action && source.player == player);
                if !known {
                    next.sources.push(ActionSource {
                        action: action.clone(),
                        device: String::new(),
                        player,
                    });
                }
            }
            let all = &mut next.all;
            for action in &view.actions {
                // A second press of one button in one tick stays visible.
                all.actions.push(action.clone());
            }
            all.held.extend(view.held.iter().cloned());
            all.merge_axes(view.movement, view.look, &view.axes);
        }
        next.all.released = self.all.held.difference(&next.all.held).cloned().collect();
        next
    }
}

pub(crate) fn validate_sources(manifest: &Manifest, input: &crate::Input) -> Result<()> {
    let players = settings(manifest).map_or(1, |input| input.max_players);
    for (player, values) in &input.players {
        ensure!(
            (1..=players).contains(player),
            "input for player {player}, but the project has {players}"
        );
        values
            .values()
            .validate(manifest)
            .with_context(|| format!("player {player}"))?;
    }
    ensure!(input.sources.len() <= 256, "too many input sources");
    for source in &input.sources {
        let buttons = std::slice::from_ref(&source.action);
        Values {
            actions: buttons,
            held: &[],
            movement: [0.; 2],
            look: [0.; 2],
            axes: &BTreeMap::new(),
        }
        .validate(manifest)?;
        ensure!(
            source.player <= players
                && source.device.len() <= 64
                && !source.device.chars().any(char::is_control),
            "invalid source of action {}",
            source.action
        );
    }
    Ok(())
}
