//! Geometry shared by native HUD compositing and pointer hit testing.
//! The safe-area node has a fixed platform rectangle; its siblings retain
//! the full viewport and its children use the safe rectangle as their base.

use anyhow::{Result, ensure};
use rgine_runtime::{
    HudValues, InputMapper, Locale, Localization, Pointer, PointerPhase, Viewport,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Px(f32),
    /// CSS-style percentage: `Percent(50.)` is half of the containing axis.
    Percent(f32),
}

impl Length {
    fn resolve(self, total: f32, scale: f32) -> Result<f32> {
        let value = match self {
            Self::Px(value) => value * scale,
            Self::Percent(value) => total * value / 100.,
        };
        ensure!(value.is_finite(), "invalid HUD length");
        Ok(value)
    }
}

/// The authored size a HUD is measured against. Lengths grow with the viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reference {
    /// Without a width, only the height sets the scale.
    pub width: Option<f32>,
    pub height: f32,
}

impl Reference {
    fn scale(self, viewport: HudRect) -> f32 {
        let height = viewport.height / self.height;
        self.width
            .map_or(height, |width| height.min(viewport.width / width))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub offset: [f32; 2],
    pub color: [f32; 4],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudStyle {
    pub safe_area: bool,
    /// Authored sRGB background, preserved for the native overlay pass.
    pub background: Option<[f32; 4]>,
    pub color: Option<[f32; 4]>,
    pub font_size: Option<f32>,
    pub text_centered: bool,
    /// Asset ID of a project TTF font.
    pub font: Option<String>,
    pub shadow: Option<Shadow>,
    /// Bottom colour of a vertical text gradient.
    pub color_end: Option<[f32; 4]>,
    pub wrap: bool,
    pub pixelated: bool,
    pub left: Option<Length>,
    pub right: Option<Length>,
    pub top: Option<Length>,
    pub bottom: Option<Length>,
    pub width: Option<Length>,
    pub height: Option<Length>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HudNode {
    pub id: String,
    pub style: HudStyle,
    pub action: Option<String>,
    pub capture: bool,
    /// Activates on contact.
    pub press: bool,
    pub binding: Option<String>,
    pub message: Option<String>,
    pub visible: Option<String>,
    /// Needs the cursor while it is visible.
    pub release: bool,
    /// Shows the input that a player would use for a control now.
    pub prompt: Option<(u8, String)>,
    pub text: Option<String>,
    /// Asset ID of a project PNG stretched over the node.
    pub image: Option<String>,
    /// State key of a number from 0 to 1 for the node and its descendants.
    pub opacity: Option<String>,
    /// State key of an `[x, y]` list that moves the node by authored pixels.
    pub shift: Option<String>,
    pub reference: Option<Reference>,
    pub children: Vec<Self>,
}

impl HudNode {
    pub fn new(id: impl Into<String>, style: HudStyle) -> Self {
        Self {
            id: id.into(),
            style,
            action: None,
            capture: false,
            press: false,
            binding: None,
            message: None,
            visible: None,
            release: false,
            prompt: None,
            text: None,
            image: None,
            opacity: None,
            shift: None,
            reference: None,
            children: Vec::new(),
        }
    }

    pub fn with_child(mut self, child: Self) -> Self {
        self.children.push(child);
        self
    }

    pub fn with_action(mut self, action: impl Into<String>) -> Self {
        self.action = Some(action.into());
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HudRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl HudRect {
    pub fn as_array(self) -> [f32; 4] {
        [self.x, self.y, self.width, self.height]
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.width && y < self.y + self.height
    }
}

/// What an element does besides its action.
#[derive(Clone, Debug, PartialEq)]
pub enum HudControl {
    /// A round pad for moving or looking around.
    Stick {
        look: bool,
        /// Part of the way to the rim that has no effect.
        deadzone: f32,
        /// Its middle is where the finger lands in the element.
        floating: bool,
    },
    /// Repeats its action every tick while it is held.
    Hold,
    /// Moves right and forward by these amounts while it is held.
    Move([f32; 2]),
    /// Selects a language.
    Locale(String),
    /// While it shows, a drag on the scene looks around and a click does this
    /// action. The element itself takes no input.
    Aim(String),
}

impl HudControl {
    pub fn read(attributes: &BTreeMap<String, String>) -> Option<Self> {
        let attribute = |name: &str| attributes.get(name).map(String::as_str);
        if let Some(tag) = attribute("data-locale") {
            return Some(Self::Locale(tag.to_owned()));
        }
        if let Some(kind) = attribute("data-stick") {
            return Some(Self::Stick {
                look: kind == "look",
                deadzone: attribute("data-deadzone")
                    .map_or(Some(0.14), |zone| zone.trim().parse().ok())?,
                floating: attribute("data-floating").is_some(),
            });
        }
        if attribute("data-button") == Some("hold") {
            return Some(Self::Hold);
        }
        if let Some(key) = attribute("data-move") {
            return Some(Self::Move(match key {
                "KeyD" | "ArrowRight" => [1., 0.],
                "KeyA" | "ArrowLeft" => [-1., 0.],
                "KeyW" | "ArrowUp" => [0., 1.],
                "KeyS" | "ArrowDown" => [0., -1.],
                _ => return None,
            }));
        }
        attribute("data-look").map(|action| Self::Aim(action.to_owned()))
    }

    fn takes_pointers(&self) -> bool {
        !matches!(self, Self::Aim(_))
    }
}

/// Colours for consecutive character counts of a text.
pub type Runs = Vec<(usize, [f32; 4])>;

#[derive(Clone, Debug, PartialEq)]
pub struct PlacedHudNode {
    pub id: String,
    pub rect: HudRect,
    pub action: Option<String>,
    pub capture: bool,
    /// Activates on contact.
    pub press: bool,
    pub control: Option<HudControl>,
    pub background: Option<[f32; 4]>,
    pub color: Option<[f32; 4]>,
    pub font_size: Option<f32>,
    pub text_centered: bool,
    pub text: Option<String>,
    pub runs: Runs,
    pub font: Option<String>,
    pub shadow: Option<Shadow>,
    pub color_end: Option<[f32; 4]>,
    pub wrap: bool,
    pub image: Option<String>,
    pub pixelated: bool,
    pub opacity: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudLayout {
    pub nodes: Vec<PlacedHudNode>,
    /// What a HUD with document layout draws, below the nodes. Its own nodes
    /// only receive input.
    #[cfg(not(target_arch = "wasm32"))]
    pub paint: std::sync::Arc<Vec<crate::ui_flow::Paint>>,
    /// Fonts for the text of the nodes, if the bundled ones are not enough.
    #[cfg(not(target_arch = "wasm32"))]
    pub fonts: Option<std::sync::Arc<crate::ui_shape::FontSet>>,
    /// The language of the nodes runs from right to left.
    pub rtl: bool,
}

impl PlacedHudNode {
    /// A rectangle that draws nothing.
    pub fn empty(id: String, rect: HudRect) -> Self {
        Self {
            id,
            rect,
            action: None,
            capture: false,
            press: false,
            control: None,
            background: None,
            color: None,
            font_size: None,
            text_centered: false,
            text: None,
            runs: Vec::new(),
            font: None,
            shadow: None,
            color_end: None,
            wrap: false,
            image: None,
            pixelated: false,
            opacity: 1.,
        }
    }
}

impl HudLayout {
    pub fn rect(&self, id: &str) -> Option<HudRect> {
        self.nodes
            .iter()
            .find(|node| node.id == id)
            .map(|node| node.rect)
    }

    /// Later nodes are painted over earlier siblings and receive input first.
    pub fn action_at(&self, x: f32, y: f32) -> Option<&str> {
        self.nodes.iter().rev().find_map(|node| {
            (node.rect.contains(x, y))
                .then_some(node.action.as_deref())
                .flatten()
        })
    }
}

#[derive(Default)]
pub struct HudPointerRouter {
    pressed: BTreeMap<u32, String>,
    contacts: BTreeMap<u32, Contact>,
    /// Physical pixels in one authored pixel, or none for one.
    scale: Option<f32>,
}

/// What the HUD shows of a held control, in authored pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeldControl {
    /// From the middle of a stick to its knob.
    pub knob: [f32; 2],
    /// The middle of a floating stick, from the corner of its element.
    pub anchor: Option<[f32; 2]>,
}

/// A pointer that holds a control.
struct Contact {
    node: String,
    control: HudControl,
    /// Direction and strength of a stick, with forward up.
    value: [f32; 2],
    /// Physical pixels from the middle of a stick to its knob.
    knob: [f32; 2],
    /// Middle of a floating stick, from the corner of its element.
    anchor: Option<[f32; 2]>,
}

impl Contact {
    fn drag(&mut self, rect: HudRect, pointer: Pointer, scale: f32) {
        let HudControl::Stick {
            deadzone, floating, ..
        } = self.control
        else {
            return;
        };
        let place = [pointer.x - rect.x, pointer.y - rect.y];
        let (middle, radius) = if floating {
            (*self.anchor.get_or_insert(place), FLOATING_RADIUS * scale)
        } else {
            let side = rect.width.min(rect.height);
            ([rect.width / 2., rect.height / 2.], (side * 0.32).max(1.))
        };
        let x = (place[0] - middle[0]) / radius;
        let y = (place[1] - middle[1]) / radius;
        let distance = x.hypot(y);
        let length = distance.min(1.);
        let unit = [x, y].map(|axis| if distance == 0. { 0. } else { axis / distance });
        let power = (length - deadzone).max(0.) / (1. - deadzone);
        self.value = [unit[0] * power, -unit[1] * power];
        self.knob = unit.map(|axis| axis * length * radius);
    }
}

pub struct HudPointerRoute {
    pub pointer: Option<Pointer>,
    /// The activated button also captures the mouse.
    pub capture: bool,
    pub action: Option<String>,
    /// The language of the activated button.
    pub locale: Option<String>,
}

/// What the held controls do in one tick.
#[derive(Debug, Default, PartialEq)]
pub struct HudHeld {
    pub movement: [f32; 2],
    /// Degrees to the right and up.
    pub look: [f32; 2],
    pub actions: Vec<String>,
}

impl HudPointerRouter {
    pub fn clear(&mut self) {
        self.pressed.clear();
        self.contacts.clear();
    }

    /// Set the physical pixels in one authored pixel.
    pub fn set_scale(&mut self, scale: f32) {
        self.scale = Some(scale);
    }

    /// Whether any control is held.
    pub fn holds(&self) -> bool {
        !self.contacts.is_empty()
    }

    /// The held controls by node.
    pub fn contacts(&self, scale: f32) -> BTreeMap<String, HeldControl> {
        let authored = |place: [f32; 2]| place.map(|axis| axis / scale);
        self.contacts
            .values()
            .filter(|contact| !matches!(contact.control, HudControl::Move(_)))
            .map(|contact| {
                let held = HeldControl {
                    knob: authored(contact.knob),
                    anchor: contact.anchor.map(authored),
                };
                (contact.node.clone(), held)
            })
            .collect()
    }

    /// Read the held controls. One that no longer shows is released.
    pub fn sample(&mut self, layout: Option<&HudLayout>) -> HudHeld {
        let mut held = HudHeld::default();
        let mut pressed = [[false; 2]; 2];
        self.contacts.retain(|_, contact| {
            let node = layout.and_then(|layout| {
                let mut nodes = layout.nodes.iter();
                nodes.find(|node| node.id == contact.node)
            });
            let Some(node) = node else { return false };
            let [x, y] = contact.value;
            match &contact.control {
                HudControl::Stick { look: false, .. } => {
                    held.movement[0] = (held.movement[0] + x).clamp(-1., 1.);
                    held.movement[1] = (held.movement[1] + y).clamp(-1., 1.);
                }
                HudControl::Stick { look: true, .. } => {
                    held.look[0] += x * STICK_LOOK;
                    held.look[1] += y * STICK_LOOK;
                }
                HudControl::Hold => held.actions.extend(node.action.clone()),
                HudControl::Move(way) => {
                    for (axis, sides) in pressed.iter_mut().enumerate() {
                        sides[0] |= way[axis] < 0.;
                        sides[1] |= way[axis] > 0.;
                    }
                }
                HudControl::Locale(_) | HudControl::Aim(_) => {}
            }
            true
        });
        // Two fingers on one direction are not faster than one.
        for (axis, [less, more]) in pressed.into_iter().enumerate() {
            let step = f32::from(more) - f32::from(less);
            held.movement[axis] = (held.movement[axis] + step).clamp(-1., 1.);
        }
        held
    }

    /// Keep a HUD press out of world input and activate only its original node
    /// when the same pointer is released inside it. A `press` node and a held
    /// control activate on contact instead.
    pub fn route(&mut self, layout: Option<&HudLayout>, pointer: Pointer) -> HudPointerRoute {
        let (mut action, mut capture, mut locale) = (None, false, None);
        let find = |id: &str| {
            let mut nodes = layout?.nodes.iter();
            nodes.find(|node| node.id == id)
        };
        let scale = self.scale.unwrap_or(1.);
        let consumed = match pointer.phase {
            PointerPhase::Down => {
                self.pressed.remove(&pointer.id);
                self.contacts.remove(&pointer.id);
                let target = layout.and_then(|layout| {
                    layout.nodes.iter().rev().find(|node| {
                        let control = node.control.as_ref();
                        (node.action.is_some() || control.is_some_and(HudControl::takes_pointers))
                            && node.rect.contains(pointer.x, pointer.y)
                    })
                });
                if let Some(node) = target.filter(|_| self.pressed.len() < 64) {
                    let control = node.control.clone();
                    let held = control.filter(|control| !matches!(control, HudControl::Locale(_)));
                    // The first finger keeps a stick or button.
                    let taken = self.contacts.values().any(|other| other.node == node.id);
                    let shared = matches!(held, Some(HudControl::Move(_)));
                    let acts = node.press || matches!(held, Some(HudControl::Hold));
                    if acts && !taken {
                        action.clone_from(&node.action);
                        capture = node.capture;
                    }
                    if let Some(control) = held.filter(|_| shared || !taken) {
                        let mut contact = Contact {
                            node: node.id.clone(),
                            control,
                            value: [0.; 2],
                            knob: [0.; 2],
                            anchor: None,
                        };
                        contact.drag(node.rect, pointer, scale);
                        self.contacts.insert(pointer.id, contact);
                    }
                    self.pressed.insert(pointer.id, node.id.clone());
                    true
                } else {
                    false
                }
            }
            PointerPhase::Move => {
                if let Some(contact) = self.contacts.get_mut(&pointer.id)
                    && let Some(node) = find(&contact.node)
                {
                    contact.drag(node.rect, pointer, scale);
                }
                self.pressed.contains_key(&pointer.id)
            }
            PointerPhase::Up | PointerPhase::Cancel => {
                self.contacts.remove(&pointer.id);
                if let Some(id) = self.pressed.remove(&pointer.id) {
                    if matches!(pointer.phase, PointerPhase::Up) {
                        let node = find(&id).filter(|node| {
                            !node.press
                                && !matches!(node.control, Some(HudControl::Hold))
                                && node.rect.contains(pointer.x, pointer.y)
                        });
                        action = node.and_then(|node| node.action.clone());
                        capture = node.is_some_and(|node| node.capture);
                        if let Some(HudControl::Locale(tag)) =
                            node.and_then(|node| node.control.as_ref())
                        {
                            locale = Some(tag.clone());
                            action = None;
                        }
                    }
                    true
                } else {
                    false
                }
            }
        };
        HudPointerRoute {
            pointer: (!consumed).then_some(pointer),
            capture,
            action,
            locale,
        }
    }
}

/// Degrees that a look stick turns in one tick, as in the web player.
const STICK_LOOK: f32 = 2.5;

/// Authored pixels from the anchor of a floating stick to its full strength,
/// as in the web player.
const FLOATING_RADIUS: f32 = 44.;

fn axis(
    origin: f32,
    total: f32,
    start: Option<Length>,
    end: Option<Length>,
    size: Option<Length>,
    scale: f32,
) -> Result<(f32, f32)> {
    let start = start
        .map(|length| length.resolve(total, scale))
        .transpose()?;
    let end = end.map(|length| length.resolve(total, scale)).transpose()?;
    let size = size
        .map(|length| length.resolve(total, scale))
        .transpose()?;
    let span = size.unwrap_or(total - start.unwrap_or(0.) - end.unwrap_or(0.));
    let point = origin + start.unwrap_or_else(|| end.map_or(0., |end| total - span - end));
    ensure!(
        span.is_finite() && span >= 0. && point.is_finite(),
        "invalid HUD rectangle"
    );
    Ok((point, span))
}

struct Placement<'a> {
    full: HudRect,
    safe: HudRect,
    state: Option<HudValues<'a>>,
    catalog: Option<(&'a Locale, &'a Locale)>,
    inputs: Option<&'a InputMapper>,
    seen: &'a mut BTreeSet<String>,
    output: &'a mut Vec<PlacedHudNode>,
}

pub(crate) fn state_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|value| value != 0.),
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Bool(true) | Value::Array(_) | Value::Object(_)) => true,
    }
}

pub(crate) fn bound_text(value: Option<&Value>) -> String {
    fn stringify(value: &Value) -> String {
        match value {
            Value::Null => String::new(),
            Value::String(value) => value.clone(),
            Value::Array(values) => values.iter().map(stringify).collect::<Vec<_>>().join(","),
            Value::Object(_) => "[object Object]".into(),
            value => value.to_string(),
        }
    }
    value
        .map(stringify)
        .unwrap_or_default()
        .chars()
        .take(1024)
        .collect()
}

fn bound_shift(value: Option<&Value>) -> [f32; 2] {
    let axis = |index| {
        let value = value.and_then(|value| value.get(index)?.as_f64());
        value.unwrap_or(0.).clamp(-8192., 8192.) as f32
    };
    [axis(0), axis(1)]
}

/// Read a list of `{text, color}` parts as one text with coloured runs.
pub(crate) fn bound_runs(value: Option<&Value>) -> Option<(String, Runs)> {
    let parts = value?.as_array()?;
    let (mut text, mut runs, mut left) = (String::new(), Vec::new(), 1024);
    for part in parts {
        let words: String = part.get("text")?.as_str()?.chars().take(left).collect();
        let color = crate::ui_html::css_color(part.get("color")?.as_str()?)?;
        let count = words.chars().count();
        left -= count;
        text.push_str(&words);
        runs.push((count, color));
    }
    (!parts.is_empty()).then_some((text, runs))
}

fn place(
    node: &HudNode,
    parent: HudRect,
    inside_safe: bool,
    depth: usize,
    (scale, opacity): (f32, f32),
    context: &mut Placement<'_>,
) -> Result<()> {
    if let (Some(state), Some(key)) = (context.state, node.visible.as_deref())
        && !state_truthy(state.get(key))
    {
        return Ok(());
    }
    ensure!(
        depth <= 64 && context.output.len() < 4096,
        "HUD hierarchy limit exceeded"
    );
    ensure!(
        !node.id.is_empty() && context.seen.insert(node.id.clone()),
        "duplicate or empty HUD id"
    );
    ensure!(
        !node.style.safe_area || !inside_safe,
        "nested safe-area container"
    );
    let scale = node
        .reference
        .map_or(scale, |reference| reference.scale(context.full));
    let shift = match (context.state, node.shift.as_deref()) {
        (Some(state), Some(key)) => bound_shift(state.get(key)),
        _ => [0.; 2],
    };
    let rect = if node.style.safe_area {
        context.safe
    } else {
        let (x, width) = axis(
            parent.x,
            parent.width,
            node.style.left,
            node.style.right,
            node.style.width,
            scale,
        )?;
        let (y, height) = axis(
            parent.y,
            parent.height,
            node.style.top,
            node.style.bottom,
            node.style.height,
            scale,
        )?;
        HudRect {
            x: x + shift[0] * scale,
            y: y + shift[1] * scale,
            width,
            height,
        }
    };
    let opacity = match (context.state, node.opacity.as_deref()) {
        (Some(state), Some(key)) => {
            let value = state.get(key).and_then(Value::as_f64);
            opacity * value.unwrap_or(1.).clamp(0., 1.) as f32
        }
        _ => opacity,
    };
    let rich = match (context.state, node.binding.as_deref()) {
        (Some(state), Some(key)) => bound_runs(state.get(key)),
        _ => None,
    };
    let mut runs = Vec::new();
    let text = if let Some((value, colors)) = rich {
        runs = colors;
        (!value.is_empty()).then_some(value)
    } else if let (Some(state), Some(key)) = (context.state, node.binding.as_deref()) {
        let value = bound_text(state.get(key));
        (!value.is_empty()).then_some(value)
    } else if let Some(key) = node.message.as_deref() {
        let (selected, fallback) = context
            .catalog
            .ok_or_else(|| anyhow::anyhow!("HUD localization catalog is missing"))?;
        let value = selected
            .messages
            .get(key)
            .or_else(|| fallback.messages.get(key))
            .ok_or_else(|| anyhow::anyhow!("missing HUD localization key {key}"))?;
        (!value.is_empty()).then_some(value.clone())
    } else if let Some((player, control)) = &node.prompt {
        context
            .inputs
            .and_then(|inputs| inputs.prompt(*player, control))
    } else {
        node.text.clone()
    };
    context.output.push(PlacedHudNode {
        id: node.id.clone(),
        rect,
        action: node.action.clone(),
        capture: node.capture,
        press: node.press,
        control: None,
        background: node.style.background,
        color: node.style.color,
        font_size: text
            .as_ref()
            .map(|_| node.style.font_size.unwrap_or(16.) * scale),
        text_centered: node.style.text_centered,
        text,
        runs,
        font: node.style.font.clone(),
        shadow: node.style.shadow.map(|shadow| Shadow {
            offset: shadow.offset.map(|axis| axis * scale),
            ..shadow
        }),
        color_end: node.style.color_end,
        wrap: node.style.wrap,
        image: node.image.clone(),
        pixelated: node.style.pixelated,
        opacity,
    });
    for child in &node.children {
        place(
            child,
            rect,
            inside_safe || node.style.safe_area,
            depth + 1,
            (scale, opacity),
            context,
        )?;
    }
    Ok(())
}

pub fn layout_hud(nodes: &[HudNode], viewport: Viewport) -> Result<HudLayout> {
    layout_hud_scaled(nodes, viewport, 1.)
}

pub fn layout_hud_scaled(nodes: &[HudNode], viewport: Viewport, scale: f32) -> Result<HudLayout> {
    layout_hud_inner(nodes, viewport, scale, None, None, None)
}

pub fn layout_hud_localized(
    nodes: &[HudNode],
    viewport: Viewport,
    scale: f32,
    state: HudValues<'_>,
    localization: Option<&Localization>,
    selected: Option<&str>,
    inputs: Option<&InputMapper>,
) -> Result<HudLayout> {
    let catalog = if let Some(localization) = localization {
        let tag = selected.unwrap_or(&localization.default);
        let chosen = localization
            .locales
            .get(tag)
            .ok_or_else(|| anyhow::anyhow!("unavailable HUD locale {tag}"))?;
        let fallback = localization
            .locales
            .get(&localization.fallback)
            .ok_or_else(|| anyhow::anyhow!("missing HUD fallback locale"))?;
        Some((chosen, fallback))
    } else {
        None
    };
    layout_hud_inner(nodes, viewport, scale, Some(state), catalog, inputs)
}

fn layout_hud_inner(
    nodes: &[HudNode],
    viewport: Viewport,
    scale: f32,
    state: Option<HudValues<'_>>,
    catalog: Option<(&Locale, &Locale)>,
    inputs: Option<&InputMapper>,
) -> Result<HudLayout> {
    ensure!(
        scale.is_finite() && (0.25..=16.).contains(&scale),
        "invalid HUD display scale"
    );
    let [top, right, bottom, left] = viewport.insets;
    ensure!(
        top.saturating_add(bottom) < viewport.height && left.saturating_add(right) < viewport.width,
        "invalid safe area"
    );
    let full = HudRect {
        x: 0.,
        y: 0.,
        width: viewport.width as f32,
        height: viewport.height as f32,
    };
    let safe = HudRect {
        x: left as f32,
        y: top as f32,
        width: (viewport.width - left - right) as f32,
        height: (viewport.height - top - bottom) as f32,
    };
    let mut output = HudLayout::default();
    let mut seen = BTreeSet::new();
    let mut context = Placement {
        full,
        safe,
        state,
        catalog,
        inputs,
        seen: &mut seen,
        output: &mut output.nodes,
    };
    for node in nodes {
        place(node, full, false, 0, (scale, 1.), &mut context)?;
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::{HudNode, HudPointerRouter, HudStyle, Length, layout_hud, layout_hud_scaled};
    use rgine_runtime::{Pointer, PointerPhase, Viewport};

    fn hud() -> Vec<HudNode> {
        vec![
            HudNode::new("bleed", HudStyle::default()),
            HudNode::new(
                "safe",
                HudStyle {
                    safe_area: true,
                    ..Default::default()
                },
            )
            .with_child(
                HudNode::new(
                    "jump",
                    HudStyle {
                        right: Some(Length::Px(24.)),
                        bottom: Some(Length::Px(24.)),
                        width: Some(Length::Px(80.)),
                        height: Some(Length::Px(48.)),
                        ..Default::default()
                    },
                )
                .with_action("jump"),
            ),
        ]
    }

    #[test]
    fn safe_container_and_full_viewport_sibling_reflow_together() {
        let portrait = layout_hud(
            &hud(),
            Viewport {
                width: 390,
                height: 844,
                insets: [47, 0, 34, 0],
            },
        )
        .unwrap();
        assert_eq!(
            portrait.rect("bleed").unwrap().as_array(),
            [0., 0., 390., 844.]
        );
        assert_eq!(
            portrait.rect("safe").unwrap().as_array(),
            [0., 47., 390., 763.]
        );
        assert_eq!(
            portrait.rect("jump").unwrap().as_array(),
            [286., 738., 80., 48.]
        );
        assert_eq!(portrait.action_at(320., 760.), Some("jump"));
        assert_eq!(portrait.action_at(320., 830.), None);

        let landscape = layout_hud(
            &hud(),
            Viewport {
                width: 844,
                height: 390,
                insets: [0, 20, 0, 20],
            },
        )
        .unwrap();
        assert_eq!(
            landscape.rect("bleed").unwrap().as_array(),
            [0., 0., 844., 390.]
        );
        assert_eq!(
            landscape.rect("safe").unwrap().as_array(),
            [20., 0., 804., 390.]
        );
        assert_eq!(
            landscape.rect("jump").unwrap().as_array(),
            [720., 318., 80., 48.]
        );
    }

    #[test]
    fn hud_tap_activates_on_release_and_consumes_only_its_pointer() {
        let layout = layout_hud(
            &hud(),
            Viewport {
                width: 390,
                height: 844,
                insets: [47, 0, 34, 0],
            },
        )
        .unwrap();
        let mut router = HudPointerRouter::default();
        let event = |id, phase, x, y| Pointer { id, phase, x, y };
        assert!(
            router
                .route(Some(&layout), event(2, PointerPhase::Down, 320., 760.))
                .pointer
                .is_none()
        );
        assert!(
            router
                .route(Some(&layout), event(3, PointerPhase::Down, 20., 30.))
                .pointer
                .is_some()
        );
        assert!(
            router
                .route(Some(&layout), event(2, PointerPhase::Move, 320., 830.))
                .pointer
                .is_none()
        );
        let outside = router.route(Some(&layout), event(2, PointerPhase::Up, 320., 830.));
        assert!(outside.pointer.is_none());
        assert!(outside.action.is_none());
        router.route(Some(&layout), event(2, PointerPhase::Down, 320., 760.));
        let inside = router.route(Some(&layout), event(2, PointerPhase::Up, 320., 760.));
        assert!(inside.pointer.is_none());
        assert_eq!(inside.action.as_deref(), Some("jump"));
        router.route(Some(&layout), event(2, PointerPhase::Down, 320., 760.));
        let cancelled = router.route(Some(&layout), event(2, PointerPhase::Cancel, 320., 760.));
        assert!(cancelled.action.is_none());
        assert!(
            router
                .route(Some(&layout), event(2, PointerPhase::Up, 320., 760.))
                .pointer
                .is_some()
        );
    }

    #[test]
    fn a_press_button_activates_once_on_contact() {
        let mut hud = hud();
        fn press(nodes: &mut [HudNode]) {
            for node in nodes {
                node.press = node.action.is_some();
                press(&mut node.children);
            }
        }
        press(&mut hud);
        let viewport = Viewport {
            width: 390,
            height: 844,
            insets: [47, 0, 34, 0],
        };
        let layout = layout_hud(&hud, viewport).unwrap();
        let mut router = HudPointerRouter::default();
        let mut at = |phase| {
            let (x, y) = (320., 760.);
            router.route(Some(&layout), Pointer { id: 2, phase, x, y })
        };
        assert_eq!(at(PointerPhase::Down).action.as_deref(), Some("jump"));
        let released = at(PointerPhase::Up);
        assert!(released.pointer.is_none() && released.action.is_none());
    }

    #[test]
    fn invalid_safe_area_and_nested_safe_container_are_rejected() {
        assert!(
            layout_hud(
                &hud(),
                Viewport {
                    width: 390,
                    height: 844,
                    insets: [500, 0, 500, 0],
                }
            )
            .is_err()
        );
        let nested = vec![
            HudNode::new(
                "outer",
                HudStyle {
                    safe_area: true,
                    ..Default::default()
                },
            )
            .with_child(HudNode::new(
                "inner",
                HudStyle {
                    safe_area: true,
                    ..Default::default()
                },
            )),
        ];
        assert!(
            layout_hud(
                &nested,
                Viewport {
                    width: 390,
                    height: 844,
                    insets: [47, 0, 34, 0],
                }
            )
            .is_err()
        );
    }

    #[test]
    fn percentage_offsets_resolve_within_parent_and_safe_node_stays_fixed() {
        let nodes = vec![
            HudNode::new(
                "panel",
                HudStyle {
                    left: Some(Length::Px(20.)),
                    top: Some(Length::Px(10.)),
                    width: Some(Length::Px(200.)),
                    height: Some(Length::Px(100.)),
                    ..Default::default()
                },
            )
            .with_child(HudNode::new(
                "half",
                HudStyle {
                    left: Some(Length::Percent(50.)),
                    width: Some(Length::Percent(50.)),
                    ..Default::default()
                },
            ))
            .with_child(HudNode::new(
                "safe",
                HudStyle {
                    safe_area: true,
                    ..Default::default()
                },
            )),
        ];
        let layout = layout_hud(
            &nodes,
            Viewport {
                width: 390,
                height: 844,
                insets: [47, 0, 34, 0],
            },
        )
        .unwrap();
        assert_eq!(
            layout.rect("half").unwrap().as_array(),
            [120., 10., 100., 100.]
        );
        assert_eq!(
            layout.rect("safe").unwrap().as_array(),
            [0., 47., 390., 763.]
        );
    }

    #[test]
    fn display_scale_changes_pixel_lengths_and_text_but_preserves_safe_rectangle() {
        let mut label = HudNode::new(
            "label",
            HudStyle {
                left: Some(Length::Px(24.)),
                top: Some(Length::Percent(50.)),
                width: Some(Length::Px(80.)),
                height: Some(Length::Px(48.)),
                font_size: Some(20.),
                ..Default::default()
            },
        );
        label.text = Some("Go".into());
        let nodes = vec![
            HudNode::new(
                "safe",
                HudStyle {
                    safe_area: true,
                    ..Default::default()
                },
            )
            .with_child(label),
        ];
        let layout = layout_hud_scaled(
            &nodes,
            Viewport {
                width: 800,
                height: 1600,
                insets: [80, 60, 60, 40],
            },
            2.,
        )
        .unwrap();
        assert_eq!(
            layout.rect("safe").unwrap().as_array(),
            [40., 80., 700., 1460.]
        );
        assert_eq!(
            layout.rect("label").unwrap().as_array(),
            [88., 810., 160., 96.]
        );
        assert_eq!(layout.nodes[1].font_size, Some(40.));
    }

    #[test]
    fn one_finger_holds_a_control_until_it_disappears() {
        use super::{HudControl, HudLayout, HudRect, PlacedHudNode};
        let node = |id: &str, x, control, action: Option<&str>| {
            let rect = HudRect {
                x,
                y: 0.,
                width: 100.,
                height: 100.,
            };
            let mut node = PlacedHudNode::empty(id.to_owned(), rect);
            node.control = Some(control);
            node.action = action.map(str::to_owned);
            node
        };
        let stick = |look| HudControl::Stick {
            look,
            deadzone: 0.2,
            floating: false,
        };
        let layout = HudLayout {
            nodes: vec![
                node("look", 0., stick(true), None),
                node("jump", 100., HudControl::Hold, Some("jump")),
                node("left", 200., HudControl::Move([-1., 0.]), None),
            ],
            ..Default::default()
        };
        let mut router = HudPointerRouter::default();
        let send = |router: &mut HudPointerRouter, id, phase, x, y| {
            router.route(Some(&layout), Pointer { id, phase, x, y })
        };
        use PointerPhase::{Down, Move, Up};
        // The middle of a stick does nothing, and the rim is its limit.
        send(&mut router, 1, Down, 53., 50.);
        assert_eq!(router.sample(Some(&layout)).look, [0., 0.]);
        send(&mut router, 1, Move, 300., 50.);
        assert_eq!(router.sample(Some(&layout)).look, [2.5, 0.]);
        assert_eq!(router.contacts(2.)["look"].knob, [16., 0.]);
        // A second finger neither takes the stick nor repeats the press.
        send(&mut router, 2, Down, 50., 90.);
        assert_eq!(router.sample(Some(&layout)).look, [2.5, 0.]);
        let press = send(&mut router, 3, Down, 150., 50.);
        assert_eq!(press.action.as_deref(), Some("jump"));
        assert_eq!(send(&mut router, 4, Down, 150., 50.).action, None);
        assert_eq!(router.sample(Some(&layout)).actions, ["jump"]);
        assert_eq!(send(&mut router, 3, Up, 150., 50.).action, None);
        assert!(router.sample(Some(&layout)).actions.is_empty());
        // Two fingers on one direction are not faster.
        send(&mut router, 5, Down, 250., 50.);
        send(&mut router, 6, Down, 250., 50.);
        assert_eq!(router.sample(Some(&layout)).movement, [-1., 0.]);
        assert!(router.holds());
        assert_eq!(router.sample(None), Default::default());
        assert!(!router.holds());
    }
}
