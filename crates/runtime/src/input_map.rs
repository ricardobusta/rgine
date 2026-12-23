//! Turns device state into virtual controller values, for every host. It owns
//! the players' devices, their mappings and the edits of the controls menu.
use crate::{
    ActionSource, AxisValue, Bindings, Channel, ChannelKind, ControlKind, ControllerInput,
    ControllerMapping, CookTarget, Direction, Gamepad, Input, InputSettings, Join, Layout,
    Manifest, PlayerInput, PlayerStatus, RemapStyle, ResolvedBinding, Stick,
    gamepad::stick,
    input_settings::{valid_key, validate},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Degrees per tick at full deflection of a look control.
const LOOK_SPEED: f32 = 2.5;
const PRESSED: f32 = 0.5;
/// How far an axis moves before the controls menu takes it.
const CAPTURED: f32 = 0.6;
/// Version of the saved preferences. Version 1 held the first player only.
pub const PREFERENCES: u32 = 2;

/// The two groups of devices with separate mappings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceClass {
    /// Keys and mouse buttons.
    Keyboard,
    Gamepad,
}

/// A step in a controls menu, from a controller or from the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MenuStep {
    Up,
    Down,
    Left,
    Right,
    Accept,
    Back,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Code(String),
    Mouse(u8),
}

#[derive(Clone, Debug)]
enum Physical {
    Key(Key),
    Pad(ControllerInput),
}

struct Pad {
    state: Gamepad,
    /// Buttons held since the pad appeared or input was cleared. They do
    /// nothing until released.
    waiting: BTreeSet<u16>,
    /// Sticks and axes seen at rest since then.
    centered: BTreeSet<u16>,
    /// Button controls that this pad holds down.
    on: BTreeSet<String>,
    player: Option<u8>,
    used: bool,
    fresh: bool,
}

#[derive(Default)]
struct Slot {
    status: PlayerStatus,
    /// Name of the controller that the player lost.
    lost: Option<String>,
    last: Option<DeviceClass>,
}

struct Capture {
    player: u8,
    channel: String,
    class: DeviceClass,
}

#[derive(Default)]
struct Touch {
    actions: Vec<String>,
    movement: [f32; 2],
    look: [f32; 2],
}

pub struct InputMapper {
    style: RemapStyle,
    join: Join,
    layouts: BTreeSet<Layout>,
    menu: BTreeSet<String>,
    /// Projects without an input table take typed characters as actions.
    typed: bool,
    settings: InputSettings,
    actions: Vec<String>,
    channels: Vec<Channel>,
    defaults: Vec<Bindings>,
    bindings: Vec<Bindings>,
    /// Keys that are down. Repeats of an ignored press move, but press nothing.
    keys: BTreeMap<Key, bool>,
    pads: BTreeMap<u32, Pad>,
    /// Which player uses each set of keys.
    seats: Vec<Option<u8>>,
    slots: Vec<Slot>,
    pressed: Vec<ActionSource>,
    touch: Touch,
    menu_open: bool,
    steps: Vec<MenuStep>,
    capture: Option<Capture>,
    changed: bool,
    message: String,
}

/// Values of one player while a tick is put together.
#[derive(Default)]
struct Sum {
    held: BTreeSet<String>,
    directions: BTreeMap<String, f32>,
    axes: BTreeMap<String, f32>,
    sticks: BTreeMap<String, [f32; 2]>,
}

impl InputMapper {
    pub fn new(manifest: &Manifest, target: Option<CookTarget>) -> Result<Self> {
        let settings = manifest.input.clone().unwrap_or_default();
        let defaults = settings.resolve_players(&manifest.actions)?;
        let count = defaults.len();
        let mut mapper = Self {
            style: settings.style(target),
            join: if count == 1 {
                Join::Automatic
            } else {
                settings.join
            },
            layouts: settings.layouts.clone(),
            menu: settings.menu.clone(),
            typed: manifest.input.is_none(),
            channels: settings.channels(&manifest.actions),
            actions: manifest.actions.clone(),
            settings,
            bindings: defaults.clone(),
            defaults,
            keys: BTreeMap::new(),
            pads: BTreeMap::new(),
            seats: vec![None; count],
            slots: (0..count).map(|_| Slot::default()).collect(),
            pressed: Vec::new(),
            touch: Touch::default(),
            menu_open: false,
            steps: Vec::new(),
            capture: None,
            changed: false,
            message: String::new(),
        };
        if mapper.join == Join::Automatic {
            for player in 1..=count as u8 {
                if player == 1 || mapper.has_keys(player) {
                    mapper.seats[usize::from(player) - 1] = Some(player);
                    mapper.slot(player).status = PlayerStatus::Connected;
                }
            }
        }
        Ok(mapper)
    }

    /// Whether the project declares controls that a player can change.
    pub fn configurable(&self) -> bool {
        !self.typed
    }

    pub fn players(&self) -> u8 {
        self.slots.len() as u8
    }

    fn has_keys(&self, player: u8) -> bool {
        self.bindings[usize::from(player) - 1]
            .values()
            .any(|binding| !binding.keyboard.is_empty() || !binding.mouse.is_empty())
    }

    fn slot(&mut self, player: u8) -> &mut Slot {
        &mut self.slots[usize::from(player) - 1]
    }

    // Devices.

    /// A key went down or up. `code` is the physical key and `text` the
    /// character or named key it types. Returns whether a control uses it.
    pub fn key(&mut self, code: &str, text: &str, down: bool, repeat: bool) -> bool {
        self.change(Key::Code(code.to_owned()), Some(text), down, repeat)
    }

    /// Mouse buttons use the browser's numbers.
    pub fn mouse(&mut self, button: u8, down: bool) -> bool {
        self.change(Key::Mouse(button), None, down, false)
    }

    fn change(&mut self, key: Key, text: Option<&str>, down: bool, repeat: bool) -> bool {
        if !down {
            return self.keys.remove(&key).is_some();
        }
        if self.menu_open {
            return self.menu_key(key, repeat);
        }
        let bound: Vec<(usize, Channel)> = (0..self.seats.len())
            .filter_map(|seat| Some((seat, self.owner(seat, &key)?.clone())))
            .collect();
        let known = self.keys.contains_key(&key);
        if !known {
            self.keys.insert(key.clone(), !repeat);
        }
        if known || repeat {
            return !bound.is_empty();
        }
        for (seat, channel) in &bound {
            if self.seats[*seat].is_none() {
                self.seats[*seat] = self.join_next(None);
            }
            let player = self.seats[*seat];
            self.active(player, DeviceClass::Keyboard);
            if channel.kind == ChannelKind::Button {
                let device = match (&key, seat) {
                    (Key::Mouse(_), _) => "mouse".to_owned(),
                    (_, 0) => "keyboard".to_owned(),
                    (_, seat) => format!("keyboard-{}", seat + 1),
                };
                self.press(&channel.control, device, player);
            }
        }
        let pressed = bound
            .iter()
            .any(|(_, channel)| channel.kind == ChannelKind::Button);
        if !pressed && self.typed {
            let action = [
                text,
                matches!(&key, Key::Code(code) if code == "KeyR").then_some("retry"),
            ]
            .into_iter()
            .flatten()
            .find(|text| self.actions.iter().any(|action| action == text))
            .map(str::to_owned);
            if let Some(action) = action {
                self.press(&action, "keyboard".into(), Some(1));
                return true;
            }
        }
        !bound.is_empty()
    }

    fn menu_key(&mut self, key: Key, repeat: bool) -> bool {
        let code = match &key {
            Key::Code(code) => code.as_str(),
            Key::Mouse(_) => "",
        };
        if self.capture.is_some() {
            if code == "Escape" {
                self.cancel_capture();
            } else if !repeat && self.capturing(DeviceClass::Keyboard) {
                self.captured(Physical::Key(key));
            } else {
                return false;
            }
            return true;
        }
        let step = match code {
            "ArrowUp" => MenuStep::Up,
            "ArrowDown" => MenuStep::Down,
            "ArrowLeft" => MenuStep::Left,
            "ArrowRight" => MenuStep::Right,
            "Enter" | "Space" if !repeat => MenuStep::Accept,
            "Escape" if !repeat => MenuStep::Back,
            _ => return false,
        };
        self.steps.push(step);
        true
    }

    fn owner(&self, seat: usize, key: &Key) -> Option<&Channel> {
        self.channels.iter().find(|channel| {
            let binding = &self.bindings[seat][&channel.id];
            match key {
                Key::Code(code) => binding.keyboard.contains(code),
                Key::Mouse(button) => binding.mouse.contains(button),
            }
        })
    }

    /// Take the state of every connected controller.
    pub fn gamepads(&mut self, connected: Vec<Gamepad>) {
        let gone: Vec<u32> = self
            .pads
            .iter()
            .filter(|(id, pad)| {
                !connected.iter().any(|now| {
                    now.id == **id
                        && now.name == pad.state.name
                        && now.standard == pad.state.standard
                })
            })
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            self.disconnect(id);
        }
        for state in connected {
            // The fixed-layout style supports the listed controllers only.
            let supported = state.standard && self.layouts.contains(&Layout::StandardGamepad);
            let named = (1..=256).contains(&state.name.chars().count());
            if (self.style == RemapStyle::FixedLayout && !supported) || !(state.standard || named) {
                continue;
            }
            self.gamepad(state);
        }
    }

    fn disconnect(&mut self, id: u32) {
        let Some(pad) = self.pads.remove(&id) else {
            return;
        };
        let Some(player) = pad.player else { return };
        let others = self.pads.values().any(|other| other.player == Some(player))
            || self.seats.contains(&Some(player));
        // A player who never touched the controller does not miss it.
        if pad.used || !others {
            let slot = self.slot(player);
            slot.status = PlayerStatus::Disconnected;
            slot.lost = Some(pad.state.name);
            slot.last = None;
        }
    }

    fn gamepad(&mut self, state: Gamepad) {
        let id = state.id;
        if !self.pads.contains_key(&id) {
            let player = self.assign_new(&state.name);
            self.pads.insert(
                id,
                Pad {
                    state: Gamepad::default(),
                    waiting: BTreeSet::new(),
                    centered: BTreeSet::new(),
                    on: BTreeSet::new(),
                    player,
                    used: false,
                    fresh: true,
                },
            );
        }
        let pad = self.pads.get_mut(&id).expect("inserted controller");
        let before: BTreeSet<u16> = pad.state.down().collect();
        pad.state = state;
        let down: BTreeSet<u16> = pad.state.down().collect();
        pad.waiting = if std::mem::take(&mut pad.fresh) {
            pad.centered.clear();
            down.clone()
        } else {
            pad.waiting.intersection(&down).copied().collect()
        };
        for axis in pad.state.axes.keys() {
            let group = pad.group(*axis);
            if pad.at_rest(*axis) {
                pad.centered.insert(group);
            }
        }
        let moved = pad.moved();
        let new: Vec<u16> = down
            .difference(&before)
            .filter(|button| !pad.waiting.contains(button))
            .copied()
            .collect();
        if self.menu_open {
            if self.capturing(DeviceClass::Gamepad) {
                if let Some(input) = self.capture_input(id, &new) {
                    self.captured(Physical::Pad(input));
                }
            } else if self.capture.is_some() {
                // Without a keyboard this is the way back.
                if new.contains(&1) {
                    self.cancel_capture();
                }
            } else if self.pads[&id].state.standard {
                self.steps
                    .extend(new.iter().filter_map(|button| match button {
                        12 => Some(MenuStep::Up),
                        13 => Some(MenuStep::Down),
                        14 => Some(MenuStep::Left),
                        15 => Some(MenuStep::Right),
                        0 => Some(MenuStep::Accept),
                        1 => Some(MenuStep::Back),
                        _ => None,
                    }));
            }
            return;
        }
        if !new.is_empty() && self.pads[&id].player.is_none() {
            let name = self.pads[&id].state.name.clone();
            let player = self.join_next(Some(&name));
            self.pads.get_mut(&id).expect("known controller").player = player;
        }
        let pad = &self.pads[&id];
        let player = pad.player;
        if !new.is_empty() || moved {
            self.active(player, DeviceClass::Gamepad);
            self.pads.get_mut(&id).expect("known controller").used = true;
        }
        let pad = &self.pads[&id];
        let bindings = &self.bindings[usize::from(player.unwrap_or(1)) - 1];
        let on: BTreeSet<String> = self
            .channels
            .iter()
            .filter(|channel| channel.kind == ChannelKind::Button)
            .filter(|channel| {
                let inputs = &bindings[&channel.id].gamepad;
                inputs.iter().any(|input| pad.value(input) >= PRESSED)
            })
            .map(|channel| channel.id.clone())
            .collect();
        let presses: Vec<String> = on.difference(&pad.on).cloned().collect();
        self.pads.get_mut(&id).expect("known controller").on = on;
        for action in presses {
            self.press(&action, format!("gamepad-{id}"), player);
        }
    }

    /// The place of a controller that just appeared, if it gets one at once.
    fn assign_new(&mut self, name: &str) -> Option<u8> {
        let find = |slots: &[Slot], test: &dyn Fn(usize, &Slot) -> bool| {
            slots
                .iter()
                .enumerate()
                .find(|(index, slot)| test(*index, slot))
                .map(|(index, _)| index as u8 + 1)
        };
        let returned = find(&self.slots, &|_, slot| {
            slot.status == PlayerStatus::Disconnected && slot.lost.as_deref() == Some(name)
        });
        let player = returned.or_else(|| {
            if self.join == Join::Press {
                return None;
            }
            if self.slots.len() == 1 {
                return Some(1);
            }
            let taken = |index: usize| {
                let player = Some(index as u8 + 1);
                self.pads.values().any(|pad| pad.player == player)
            };
            find(&self.slots, &|index, slot| {
                slot.status == PlayerStatus::Disconnected && !taken(index)
            })
            .or_else(|| find(&self.slots, &|index, _| !taken(index)))
        })?;
        let slot = self.slot(player);
        slot.status = PlayerStatus::Connected;
        slot.lost = None;
        Some(player)
    }

    /// The next free place for a device whose button was pressed.
    fn join_next(&mut self, controller: Option<&str>) -> Option<u8> {
        if self.join != Join::Press {
            return None;
        }
        let place = |status| self.slots.iter().position(|slot| slot.status == status);
        let index = place(PlayerStatus::Disconnected).or_else(|| place(PlayerStatus::Open))?;
        let slot = &mut self.slots[index];
        slot.status = PlayerStatus::Connected;
        slot.lost = None;
        slot.last = Some(match controller {
            Some(_) => DeviceClass::Gamepad,
            None => DeviceClass::Keyboard,
        });
        Some(index as u8 + 1)
    }

    /// A player used a device. That also ends a disconnection.
    fn active(&mut self, player: Option<u8>, class: DeviceClass) {
        if let Some(player) = player {
            let slot = self.slot(player);
            slot.status = PlayerStatus::Connected;
            slot.last = Some(class);
        }
    }

    fn press(&mut self, action: &str, device: String, player: Option<u8>) {
        let source = ActionSource {
            action: action.to_owned(),
            device,
            player: player.unwrap_or(0),
        };
        if self.pressed.len() < 256 && !self.pressed.contains(&source) {
            self.pressed.push(source);
        }
    }

    /// A HUD button or a tap on the game. These have no mapping.
    pub fn touch_action(&mut self, action: &str) {
        if !self.menu_open
            && self.settings.is_button(&self.actions, action)
            && !self.touch.actions.iter().any(|queued| queued == action)
        {
            self.touch.actions.push(action.to_owned());
        }
    }

    /// Movement of on-screen sticks, and look in degrees. Lasts for one tick.
    pub fn touch_axes(&mut self, movement: [f32; 2], look: [f32; 2]) {
        self.touch.movement = movement;
        self.touch.look = look;
    }

    /// Release everything, for example after a loss of focus. Buttons that
    /// stay down must be released before they act again.
    pub fn clear(&mut self) {
        self.keys.clear();
        self.pressed.clear();
        self.touch = Touch::default();
        for pad in self.pads.values_mut() {
            pad.fresh = true;
            pad.on.clear();
            pad.waiting = pad.state.down().collect();
            pad.centered.clear();
        }
    }

    // Values.

    /// The controls of one tick. Presses since the last call appear once.
    pub fn take(&mut self) -> Input {
        let mut input = Input::default();
        let touch = std::mem::take(&mut self.touch);
        if self.menu_open {
            self.pressed.clear();
            return self.with_status(input);
        }
        let mut sums: BTreeMap<u8, Sum> = BTreeMap::new();
        for (key, armed) in &self.keys {
            for (seat, player) in self.seats.iter().enumerate() {
                let Some(channel) = self.owner(seat, key) else {
                    continue;
                };
                let sum = sums.entry(player.unwrap_or(0)).or_default();
                match channel.kind {
                    ChannelKind::Button if *armed => {
                        sum.held.insert(channel.control.clone());
                    }
                    ChannelKind::Button => {}
                    _ => {
                        sum.directions.insert(channel.id.clone(), 1.);
                    }
                }
            }
        }
        for pad in self.pads.values() {
            let bindings = &self.bindings[usize::from(pad.player.unwrap_or(1)) - 1];
            let sum = sums.entry(pad.player.unwrap_or(0)).or_default();
            sum.held.extend(pad.on.iter().cloned());
            for channel in &self.channels {
                for bound in &bindings[&channel.id].gamepad {
                    match channel.kind {
                        ChannelKind::Button => {}
                        ChannelKind::Direction => {
                            let value = sum.directions.entry(channel.id.clone()).or_default();
                            *value = value.max(pad.value(bound));
                        }
                        ChannelKind::Axis => {
                            let value = pad.value(bound);
                            let current = sum.axes.entry(channel.control.clone()).or_default();
                            if value.abs() > current.abs() {
                                *current = value;
                            }
                        }
                        ChannelKind::Stick => {
                            let value = pad.stick(bound);
                            let current = sum.sticks.entry(channel.control.clone()).or_default();
                            if value[0].hypot(value[1]) > current[0].hypot(current[1]) {
                                *current = value;
                            }
                        }
                    }
                }
            }
        }
        // The screen belongs to the first player unless devices have to join.
        let screen = u8::from(self.join == Join::Automatic);
        if !touch.actions.is_empty() || touch.movement != [0.; 2] {
            if screen == 1 {
                self.slot(1).status = PlayerStatus::Connected;
            }
            for action in &touch.actions {
                self.press(action, "touch".into(), Some(screen));
            }
        }
        sums.entry(screen).or_default();
        for source in &self.pressed {
            sums.entry(source.player).or_default();
        }
        for (player, sum) in sums {
            let mut values = self.values(&sum);
            if player == screen {
                for index in 0..2 {
                    values.movement[index] =
                        (values.movement[index] + touch.movement[index]).clamp(-1., 1.);
                    values.look[index] += touch.look[index];
                }
            }
            for source in self.pressed.iter().filter(|source| source.player == player) {
                if !values.actions.contains(&source.action) {
                    values.actions.push(source.action.clone());
                }
            }
            if player == 0 || self.slots.len() == 1 {
                input.actions = values.actions;
                input.held = values.held;
                input.movement = values.movement;
                input.look = values.look;
                input.axes = values.axes;
            } else {
                input.players.insert(player, values);
            }
        }
        input.sources = std::mem::take(&mut self.pressed);
        self.with_status(input)
    }

    fn with_status(&self, mut input: Input) -> Input {
        for (player, slot) in (1..).zip(&self.slots) {
            input.players.entry(player).or_default().status = Some(slot.status);
        }
        input
    }

    fn values(&self, sum: &Sum) -> PlayerInput {
        let direction = |control: &str, name: &str| {
            let id = format!("{control}.{name}");
            sum.directions.get(&id).copied().unwrap_or(0.)
        };
        let pair = |control: &str, [left, right, up, down]: [&str; 4]| {
            let stick = sum.sticks.get(control).copied().unwrap_or_default();
            let unit = |value: f32| value.clamp(-1., 1.);
            [
                unit(direction(control, right) - direction(control, left) + stick[0]),
                unit(direction(control, up) - direction(control, down) + stick[1]),
            ]
        };
        const ARROWS: [&str; 4] = ["left", "right", "up", "down"];
        let axes = self
            .settings
            .controls
            .iter()
            .filter_map(|(name, control)| {
                let value = match control.kind {
                    ControlKind::Button => return None,
                    ControlKind::Axis => {
                        let axis = sum.axes.get(name).copied().unwrap_or(0.);
                        let keys = direction(name, "positive") - direction(name, "negative");
                        AxisValue::Axis((keys + axis).clamp(-1., 1.))
                    }
                    ControlKind::Axis2d => AxisValue::Stick(pair(name, ARROWS)),
                };
                Some((name.clone(), value))
            })
            .collect();
        PlayerInput {
            held: sum.held.iter().cloned().collect(),
            movement: pair("move", ["left", "right", "forward", "back"]),
            look: pair("look", ARROWS).map(|value| value * LOOK_SPEED),
            axes,
            ..Default::default()
        }
    }

    // Controls menu.

    /// While the menu is open the game gets no input.
    pub fn set_menu_open(&mut self, open: bool) {
        self.menu_open = open;
        self.steps.clear();
        self.capture = None;
        self.message.clear();
        self.clear();
    }

    /// Menu steps since the last call.
    pub fn take_steps(&mut self) -> Vec<MenuStep> {
        std::mem::take(&mut self.steps)
    }

    /// Whether a mapping changed since the last call, so that it can be saved.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    pub fn menu_open(&self) -> bool {
        self.menu_open
    }

    /// Bind the next input of a device class to a channel.
    pub fn begin_capture(&mut self, player: u8, channel: &str, class: DeviceClass) -> Result<()> {
        self.editable(player, channel, class)?;
        self.capture = Some(Capture {
            player,
            channel: channel.to_owned(),
            class,
        });
        self.message = match class {
            DeviceClass::Keyboard => "Press a key or a mouse button.",
            DeviceClass::Gamepad => "Press a controller button or move a stick.",
        }
        .into();
        Ok(())
    }

    pub fn cancel_capture(&mut self) -> bool {
        self.message.clear();
        self.capture.take().is_some()
    }

    pub fn is_capturing(&self) -> bool {
        self.capture.is_some()
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn set_message(&mut self, message: impl Into<String>) {
        self.message = message.into();
    }

    fn capturing(&self, class: DeviceClass) -> bool {
        self.capture
            .as_ref()
            .is_some_and(|capture| capture.class == class)
    }

    fn captured(&mut self, input: Physical) {
        let Some(capture) = self.capture.take() else {
            return;
        };
        match self.bind(capture.player, &capture.channel, input) {
            Ok(()) => self.message.clear(),
            Err(error) => {
                self.message = format!("{error:#}");
                self.capture = Some(capture);
            }
        }
    }

    /// The input that a pad offers to the control being changed.
    fn capture_input(&self, id: u32, new: &[u16]) -> Option<ControllerInput> {
        let capture = self.capture.as_ref()?;
        let pad = &self.pads[&id];
        let owned = |pad: &Pad| pad.player == Some(capture.player);
        if !owned(pad) && self.pads.values().any(owned) {
            return None;
        }
        let device = (!pad.state.standard).then(|| pad.state.name.clone());
        let kind = self.channel(&capture.channel).ok()?.kind;
        let digital = matches!(kind, ChannelKind::Button | ChannelKind::Direction);
        if digital && let Some(button) = new.first() {
            return Some(ControllerInput::button(device, *button));
        }
        let (axis, value) = pad
            .state
            .axes
            .iter()
            .filter(|(axis, _)| pad.centered.contains(&pad.group(**axis)))
            .map(|(axis, value)| (*axis, *value))
            .find(|(_, value)| value.abs() > CAPTURED)?;
        let direction = if value > 0. {
            Direction::Positive
        } else {
            Direction::Negative
        };
        match kind {
            ChannelKind::Stick => device
                .is_none()
                .then(|| ControllerInput::stick(if axis < 2 { Stick::Left } else { Stick::Right })),
            ChannelKind::Axis => Some(ControllerInput::axis(device, axis, None)),
            // A supported controller swaps buttons with buttons only.
            _ if self.style == RemapStyle::FixedLayout => None,
            _ => Some(ControllerInput::axis(device, axis, Some(direction))),
        }
    }

    fn channel(&self, id: &str) -> Result<&Channel> {
        self.channels
            .iter()
            .find(|channel| channel.id == id)
            .with_context(|| format!("unknown control {id}"))
    }

    fn locked(&self, channel: &Channel) -> bool {
        self.menu.contains(&channel.control)
    }

    fn editable(&self, player: u8, id: &str, class: DeviceClass) -> Result<()> {
        ensure!(
            (1..=self.players()).contains(&player),
            "unknown player {player}"
        );
        let channel = self.channel(id)?;
        ensure!(
            class == DeviceClass::Gamepad
                || matches!(channel.kind, ChannelKind::Button | ChannelKind::Direction),
            "Bind keys to the directions of {}",
            channel.control
        );
        if self.style == RemapStyle::FixedLayout {
            let layout = match class {
                DeviceClass::Keyboard => Layout::Keyboard,
                DeviceClass::Gamepad => Layout::StandardGamepad,
            };
            ensure!(
                self.layouts.contains(&layout),
                "This game does not change that device"
            );
            ensure!(
                !self.locked(channel),
                "{} is used by the menus and stays in place",
                title(id)
            );
        }
        Ok(())
    }

    fn bind(&mut self, player: u8, id: &str, input: Physical) -> Result<()> {
        let class = match &input {
            Physical::Key(_) => DeviceClass::Keyboard,
            Physical::Pad(_) => DeviceClass::Gamepad,
        };
        self.editable(player, id, class)?;
        if let Physical::Key(Key::Code(code)) = &input {
            ensure!(valid_key(code), "This key cannot be used");
        }
        let mut bindings = self.bindings.clone();
        let own = &mut bindings[usize::from(player) - 1];
        if self.style == RemapStyle::FixedLayout {
            self.swap(own, &self.defaults[usize::from(player) - 1], id, &input)?;
        } else {
            if let Some((other, control)) = self.taken(player, id, &input) {
                let owner = match other == player {
                    true => title(control),
                    false => format!("{} of player {other}", title(control)),
                };
                let label = match &input {
                    Physical::Key(key) => key_label(key),
                    Physical::Pad(input) => input_label(input),
                };
                bail!("{label} is already bound to {owner}");
            }
            let kept = &self.defaults[usize::from(player) - 1][id];
            let locked = self.locked(self.channel(id)?);
            let binding = own.get_mut(id).expect("known channel");
            // Menu controls keep their defaults beside the player's choice.
            let start = if locked {
                kept.clone()
            } else {
                ResolvedBinding::default()
            };
            match input {
                Physical::Key(key) => {
                    (binding.keyboard, binding.mouse) = (start.keyboard, start.mouse);
                    match key {
                        Key::Code(code) if !binding.keyboard.contains(&code) => {
                            binding.keyboard.push(code);
                        }
                        Key::Mouse(button) if !binding.mouse.contains(&button) => {
                            binding.mouse.push(button);
                        }
                        _ => {}
                    }
                }
                Physical::Pad(input) => {
                    binding.gamepad = start.gamepad;
                    if !binding.gamepad.contains(&input) {
                        binding.gamepad.push(input);
                    }
                }
            }
        }
        validate(&self.channels, &bindings)?;
        self.bindings = bindings;
        self.changed = true;
        Ok(())
    }

    /// Another control that already uses this input.
    fn taken(&self, player: u8, id: &str, input: &Physical) -> Option<(u8, &str)> {
        // Players share the keyboard and mouse. Each has a controller.
        (1..).zip(&self.bindings).find_map(|(other, bindings)| {
            bindings.iter().find_map(|(control, binding)| {
                let used = match input {
                    Physical::Key(key) => binding.has(key),
                    Physical::Pad(input) => {
                        other == player && binding.gamepad.iter().any(|own| own.overlaps(input))
                    }
                };
                (used && (other != player || control != id)).then_some((other, control.as_str()))
            })
        })
    }

    /// Trade the positions of two controls, or move one to a free position.
    fn swap(
        &self,
        own: &mut Bindings,
        defaults: &Bindings,
        id: &str,
        target: &Physical,
    ) -> Result<()> {
        let channel = self.channel(id)?;
        let from = match target {
            Physical::Pad(input) => {
                ensure!(
                    input.mapping == ControllerMapping::Standard,
                    "This controller is not supported"
                );
                own[id].gamepad.first().cloned().map(Physical::Pad)
            }
            Physical::Key(key) => {
                let known = defaults.values().any(|binding| binding.has(key));
                ensure!(known, "The game does not use this key");
                own[id].key().map(Physical::Key)
            }
        }
        .with_context(|| format!("{} is not on this device", title(id)))?;
        let other = self
            .channels
            .iter()
            .find(|channel| own[&channel.id].contains(target))
            .cloned();
        if let Some(other) = other {
            ensure!(
                !self.locked(&other),
                "{} is used by the menus and stays in place",
                title(&other.id)
            );
            ensure!(
                other.kind == channel.kind,
                "{} cannot trade places with {}",
                title(id),
                title(&other.id)
            );
            own.get_mut(&other.id)
                .expect("known channel")
                .replace(target, &from);
            if other.id == id {
                return Ok(());
            }
        }
        own.get_mut(id)
            .expect("known channel")
            .replace(&from, target);
        Ok(())
    }

    /// Remove the inputs of one device class. Menu controls keep their defaults.
    pub fn unbind(&mut self, player: u8, id: &str, class: DeviceClass) -> Result<()> {
        self.editable(player, id, class)?;
        ensure!(
            self.style == RemapStyle::Free,
            "Every control stays assigned in this game"
        );
        let index = usize::from(player) - 1;
        let start = if self.locked(self.channel(id)?) {
            self.defaults[index][id].clone()
        } else {
            ResolvedBinding::default()
        };
        let binding = self.bindings[index].get_mut(id).expect("known channel");
        match class {
            DeviceClass::Keyboard => {
                (binding.keyboard, binding.mouse) = (start.keyboard, start.mouse);
            }
            DeviceClass::Gamepad => binding.gamepad = start.gamepad,
        }
        self.changed = true;
        self.capture = None;
        self.message.clear();
        Ok(())
    }

    /// Return every player to the project's defaults.
    pub fn reset(&mut self) {
        self.bindings.clone_from(&self.defaults);
        self.changed = true;
        self.capture = None;
        self.message.clear();
    }

    /// What the players changed, by player, channel and device.
    pub fn preferences(&self) -> Value {
        let mut players = serde_json::Map::new();
        for (player, (own, defaults)) in (1..).zip(self.bindings.iter().zip(&self.defaults)) {
            let mut changed = serde_json::Map::new();
            for (id, binding) in own {
                let default = &defaults[id];
                let mut entry = serde_json::Map::new();
                if (&binding.keyboard, &binding.mouse) != (&default.keyboard, &default.mouse) {
                    entry.insert("keyboard".into(), json!(binding.keyboard));
                    entry.insert("mouse".into(), json!(binding.mouse));
                }
                if binding.gamepad != default.gamepad {
                    entry.insert("gamepad".into(), json!(binding.gamepad));
                }
                if !entry.is_empty() {
                    changed.insert(id.clone(), entry.into());
                }
            }
            if !changed.is_empty() {
                players.insert(player.to_string(), changed.into());
            }
        }
        players.into()
    }

    /// Apply saved preferences. Controls that the game no longer has are
    /// skipped. A record that breaks the rules changes nothing.
    pub fn restore(&mut self, version: u32, saved: &Value) -> Result<()> {
        type Saved = BTreeMap<String, crate::Binding>;
        let players: BTreeMap<u8, Saved> = match version {
            1 => [(1, serde_json::from_value(saved.clone())?)].into(),
            PREFERENCES => serde_json::from_value(saved.clone())?,
            _ => bail!("unsupported input preferences version {version}"),
        };
        let mut bindings = self.defaults.clone();
        for (player, saved) in players {
            let index = usize::from(player).wrapping_sub(1);
            let Some(own) = bindings.get_mut(index) else {
                continue;
            };
            for (id, saved) in saved {
                let Some(binding) = own.get_mut(&id) else {
                    continue;
                };
                if let Some(keys) = saved.keyboard {
                    binding.keyboard = keys;
                }
                if let Some(buttons) = saved.mouse {
                    binding.mouse = buttons;
                }
                if let Some(inputs) = saved.gamepad {
                    binding.gamepad = inputs;
                }
            }
            for channel in self.channels.iter().filter(|channel| self.locked(channel)) {
                let (own, default) = (&own[&channel.id], &self.defaults[index][&channel.id]);
                ensure!(
                    default
                        .keyboard
                        .iter()
                        .all(|key| own.keyboard.contains(key))
                        && default.mouse.iter().all(|key| own.mouse.contains(key))
                        && default
                            .gamepad
                            .iter()
                            .all(|input| own.gamepad.contains(input)),
                    "{} lost its menu default",
                    channel.id
                );
            }
            if self.style == RemapStyle::FixedLayout {
                self.check_layout(own, &self.defaults[index])?;
            }
        }
        validate(&self.channels, &bindings)?;
        self.bindings = bindings;
        Ok(())
    }

    fn check_layout(&self, own: &Bindings, defaults: &Bindings) -> Result<()> {
        for (id, binding) in own {
            let default = &defaults[id];
            let keys = |binding: &ResolvedBinding| binding.keyboard.len() + binding.mouse.len();
            ensure!(
                keys(binding) == keys(default)
                    && binding.gamepad.len() == default.gamepad.len()
                    && binding
                        .gamepad
                        .iter()
                        .all(|input| input.mapping == ControllerMapping::Standard),
                "{id} left its layout"
            );
        }
        let keys = |bindings: &Bindings| -> BTreeSet<Key> {
            bindings.values().flat_map(ResolvedBinding::keys).collect()
        };
        ensure!(keys(own) == keys(defaults), "a key left its layout");
        Ok(())
    }

    /// The label of the input that a player would use now, for prompts. Takes
    /// a control such as `jump` or `move`, or one channel such as `move.left`.
    pub fn prompt(&self, player: u8, control: &str) -> Option<String> {
        let index = usize::from(player).checked_sub(1)?;
        let slot = self.slots.get(index)?;
        let pad = self.pads.values().any(|pad| pad.player == Some(player));
        let keys = self.seats.contains(&Some(player));
        let class = slot.last.unwrap_or(match (pad, keys) {
            (true, false) => DeviceClass::Gamepad,
            _ => DeviceClass::Keyboard,
        });
        let channels: Vec<_> = self
            .channels
            .iter()
            .filter(|channel| channel.id == control || channel.control == control)
            .collect();
        if channels.is_empty() {
            return None;
        }
        let whole =
            |channel: &&&Channel| matches!(channel.kind, ChannelKind::Stick | ChannelKind::Axis);
        let labels = |class: DeviceClass| -> Vec<String> {
            let label = |channel: &&Channel| {
                let binding = &self.bindings[index][&channel.id];
                match class {
                    DeviceClass::Keyboard => binding.key().map(|key| key_label(&key)),
                    DeviceClass::Gamepad => binding.gamepad.first().map(input_label),
                }
            };
            // A stick says more than its four directions.
            if class == DeviceClass::Gamepad
                && let Some(label) = channels.iter().filter(whole).find_map(label)
            {
                return vec![label];
            }
            channels.iter().filter_map(label).collect()
        };
        let found = labels(class);
        let found = if found.is_empty() {
            labels(match class {
                DeviceClass::Keyboard => DeviceClass::Gamepad,
                DeviceClass::Gamepad => DeviceClass::Keyboard,
            })
        } else {
            found
        };
        Some(if found.is_empty() {
            "Unassigned".into()
        } else {
            found.join(" ")
        })
    }

    /// Everything a controls menu shows.
    pub fn report(&self) -> MappingReport {
        let row = |player: u8, channel: &Channel| {
            let binding = &self.bindings[usize::from(player) - 1][&channel.id];
            let editable = |class| self.editable(player, &channel.id, class).is_ok();
            ControlRow {
                id: channel.id.clone(),
                title: title(&channel.id),
                locked: self.locked(channel),
                keyboard: binding.keys().iter().map(key_label).collect(),
                gamepad: binding.gamepad.iter().map(input_label).collect(),
                change_keyboard: editable(DeviceClass::Keyboard),
                change_gamepad: editable(DeviceClass::Gamepad),
            }
        };
        MappingReport {
            style: self.style,
            capturing: self.capture.is_some(),
            message: self.message.clone(),
            controllers: self.pads.len(),
            players: (1..)
                .zip(&self.slots)
                .map(|(player, slot)| PlayerReport {
                    player,
                    status: slot.status,
                    controls: self
                        .channels
                        .iter()
                        .map(|channel| row(player, channel))
                        .collect(),
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MappingReport {
    pub style: RemapStyle,
    pub capturing: bool,
    pub message: String,
    pub controllers: usize,
    pub players: Vec<PlayerReport>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerReport {
    pub player: u8,
    pub status: PlayerStatus,
    pub controls: Vec<ControlRow>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlRow {
    pub id: String,
    pub title: String,
    pub locked: bool,
    pub keyboard: Vec<String>,
    pub gamepad: Vec<String>,
    pub change_keyboard: bool,
    pub change_gamepad: bool,
}

impl ResolvedBinding {
    fn has(&self, key: &Key) -> bool {
        match key {
            Key::Code(code) => self.keyboard.contains(code),
            Key::Mouse(button) => self.mouse.contains(button),
        }
    }

    fn contains(&self, input: &Physical) -> bool {
        match input {
            Physical::Key(key) => self.has(key),
            Physical::Pad(input) => self.gamepad.contains(input),
        }
    }

    fn keys(&self) -> Vec<Key> {
        let keys = self.keyboard.iter().cloned().map(Key::Code);
        keys.chain(self.mouse.iter().copied().map(Key::Mouse))
            .collect()
    }

    fn key(&self) -> Option<Key> {
        self.keys().into_iter().next()
    }

    fn replace(&mut self, from: &Physical, to: &Physical) {
        match (from, to) {
            (Physical::Pad(from), Physical::Pad(to)) => {
                for input in &mut self.gamepad {
                    if input == from {
                        *input = to.clone();
                    }
                }
            }
            (Physical::Key(from), Physical::Key(to)) => {
                if let (Key::Code(from), Key::Code(to)) = (from, to) {
                    for code in &mut self.keyboard {
                        if code == from {
                            code.clone_from(to);
                        }
                    }
                    return;
                }
                // A key and a mouse button sit in different lists.
                match from {
                    Key::Code(from) => self.keyboard.retain(|code| code != from),
                    Key::Mouse(from) => self.mouse.retain(|button| button != from),
                }
                match to {
                    Key::Code(to) => self.keyboard.push(to.clone()),
                    Key::Mouse(to) => self.mouse.push(*to),
                }
            }
            _ => {}
        }
    }
}

impl Pad {
    /// Both axes of a standard stick rest and act together.
    fn group(&self, axis: u16) -> u16 {
        if self.state.standard { axis / 2 } else { axis }
    }

    fn axis(&self, axis: u16) -> f32 {
        self.state.axes.get(&axis).copied().unwrap_or(0.)
    }

    fn at_rest(&self, axis: u16) -> bool {
        if self.state.standard {
            let first = axis / 2 * 2;
            stick(self.axis(first), self.axis(first + 1)) == [0.; 2]
        } else {
            stick(self.axis(axis), 0.) == [0.; 2]
        }
    }

    fn moved(&self) -> bool {
        self.state
            .axes
            .keys()
            .any(|axis| self.centered.contains(&self.group(*axis)) && !self.at_rest(*axis))
    }

    /// Two axes with positive values right and up.
    fn stick(&self, input: &ControllerInput) -> [f32; 2] {
        let group = match input.stick {
            Some(Stick::Left) => 0,
            Some(Stick::Right) => 1,
            None => return [0.; 2],
        };
        if !self.state.standard || !self.centered.contains(&group) {
            return [0.; 2];
        }
        stick(self.axis(group * 2), self.axis(group * 2 + 1))
    }

    /// A button or half axis from 0 to 1, or a whole axis from -1 to 1.
    fn value(&self, input: &ControllerInput) -> f32 {
        let device = (!self.state.standard).then_some(self.state.name.as_str());
        if input.device.as_deref() != device {
            return 0.;
        }
        if let Some(button) = input.button {
            let value = self.state.buttons.get(&button).copied().unwrap_or(0.);
            if self.waiting.contains(&button) {
                return 0.;
            }
            // The triggers of a standard controller are analog.
            let analog = self.state.standard && matches!(button, 6 | 7) && value > 0.05;
            return if analog {
                value.min(1.)
            } else {
                f32::from(value >= PRESSED)
            };
        }
        let Some(axis) = input.axis else { return 0. };
        if !self.centered.contains(&self.group(axis)) {
            return 0.;
        }
        let value = stick(self.axis(axis), 0.)[0];
        match input.direction {
            None => value,
            Some(Direction::Positive) => value.max(0.),
            Some(Direction::Negative) => (-value).max(0.),
        }
    }
}

fn title(id: &str) -> String {
    let spaced = id.trim_end_matches(".stick").trim_end_matches(".axis");
    let mut text = String::new();
    for (index, c) in spaced.chars().enumerate() {
        match c {
            '.' | '_' | '-' if index > 0 => text.push(' '),
            c if index == 0 => text.extend(c.to_uppercase()),
            c => text.push(c),
        }
    }
    text
}

fn key_label(key: &Key) -> String {
    let code = match key {
        Key::Mouse(0) => return "Left mouse button".into(),
        Key::Mouse(1) => return "Middle mouse button".into(),
        Key::Mouse(2) => return "Right mouse button".into(),
        Key::Mouse(button) => return format!("Mouse button {}", button + 1),
        Key::Code(code) => code,
    };
    let short = |prefix| code.strip_prefix(prefix).filter(|rest| rest.len() == 1);
    if let Some(letter) = short("Key").or_else(|| short("Digit")) {
        return letter.into();
    }
    if let Some(name) = code.strip_prefix("Arrow") {
        return name.into();
    }
    // ShiftLeft becomes Shift Left.
    let mut text = String::new();
    for c in code.chars() {
        if c.is_ascii_uppercase() && text.ends_with(|c: char| c.is_ascii_lowercase()) {
            text.push(' ');
        }
        text.push(c);
    }
    text
}

fn input_label(input: &ControllerInput) -> String {
    const BUTTONS: [&str; 17] = [
        "A",
        "B",
        "X",
        "Y",
        "LB",
        "RB",
        "LT",
        "RT",
        "View",
        "Menu",
        "L3",
        "R3",
        "D-pad up",
        "D-pad down",
        "D-pad left",
        "D-pad right",
        "Home",
    ];
    if let Some(side) = input.stick {
        return match side {
            Stick::Left => "Left stick",
            Stick::Right => "Right stick",
        }
        .into();
    }
    let sign = match input.direction {
        None => "",
        Some(Direction::Positive) => " +",
        Some(Direction::Negative) => " -",
    };
    let part = match (input.button, input.axis) {
        (Some(button), _) => match BUTTONS.get(usize::from(button)) {
            Some(name) if input.device.is_none() => (*name).to_owned(),
            _ => format!("Button {button}"),
        },
        (_, Some(axis)) => format!("Axis {axis}{sign}"),
        _ => String::new(),
    };
    match &input.device {
        Some(device) => format!("{device} {part}"),
        None => part,
    }
}

#[cfg(test)]
#[path = "input_map_tests.rs"]
mod tests;
