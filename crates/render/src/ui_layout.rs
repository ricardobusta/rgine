//! Geometry shared by native HUD compositing and pointer hit testing.
//! The safe-area node has a fixed platform rectangle; its siblings retain
//! the full viewport and its children use the safe rectangle as their base.

use anyhow::{Result, ensure};
use rgine_runtime::{Locale, Localization, Pointer, PointerPhase, Viewport};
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

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HudStyle {
    pub safe_area: bool,
    /// Authored sRGB background, preserved for the native overlay pass.
    pub background: Option<[f32; 4]>,
    pub color: Option<[f32; 4]>,
    pub font_size: Option<f32>,
    pub text_centered: bool,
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
    pub binding: Option<String>,
    pub message: Option<String>,
    pub visible: Option<String>,
    pub text: Option<String>,
    pub children: Vec<Self>,
}

impl HudNode {
    pub fn new(id: impl Into<String>, style: HudStyle) -> Self {
        Self {
            id: id.into(),
            style,
            action: None,
            binding: None,
            message: None,
            visible: None,
            text: None,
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

#[derive(Clone, Debug, PartialEq)]
pub struct PlacedHudNode {
    pub id: String,
    pub rect: HudRect,
    pub action: Option<String>,
    pub background: Option<[f32; 4]>,
    pub color: Option<[f32; 4]>,
    pub font_size: Option<f32>,
    pub text_centered: bool,
    pub text: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudLayout {
    pub nodes: Vec<PlacedHudNode>,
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
}

pub struct HudPointerRoute {
    pub pointer: Option<Pointer>,
    pub action: Option<String>,
}

impl HudPointerRouter {
    pub fn clear(&mut self) {
        self.pressed.clear();
    }

    /// Keep a HUD press out of world input and activate only its original node
    /// when the same pointer is released inside it.
    pub fn route(&mut self, layout: Option<&HudLayout>, pointer: Pointer) -> HudPointerRoute {
        let mut action = None;
        let consumed = match pointer.phase {
            PointerPhase::Down => {
                self.pressed.remove(&pointer.id);
                let target = layout.and_then(|layout| {
                    layout.nodes.iter().rev().find(|node| {
                        node.action.is_some() && node.rect.contains(pointer.x, pointer.y)
                    })
                });
                if let Some(node) = target.filter(|_| self.pressed.len() < 64) {
                    self.pressed.insert(pointer.id, node.id.clone());
                    true
                } else {
                    false
                }
            }
            PointerPhase::Move => self.pressed.contains_key(&pointer.id),
            PointerPhase::Up | PointerPhase::Cancel => {
                if let Some(id) = self.pressed.remove(&pointer.id) {
                    if matches!(pointer.phase, PointerPhase::Up) {
                        action = layout
                            .and_then(|layout| layout.nodes.iter().find(|node| node.id == id))
                            .filter(|node| node.rect.contains(pointer.x, pointer.y))
                            .and_then(|node| node.action.clone());
                    }
                    true
                } else {
                    false
                }
            }
        };
        HudPointerRoute {
            pointer: (!consumed).then_some(pointer),
            action,
        }
    }
}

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
    safe: HudRect,
    scale: f32,
    state: Option<&'a Value>,
    catalog: Option<(&'a Locale, &'a Locale)>,
    seen: &'a mut BTreeSet<String>,
    output: &'a mut Vec<PlacedHudNode>,
}

fn state_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|value| value != 0.),
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Bool(true) | Value::Array(_) | Value::Object(_)) => true,
    }
}

fn bound_text(value: Option<&Value>) -> String {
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

fn place(
    node: &HudNode,
    parent: HudRect,
    inside_safe: bool,
    depth: usize,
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
    let rect = if node.style.safe_area {
        context.safe
    } else {
        let (x, width) = axis(
            parent.x,
            parent.width,
            node.style.left,
            node.style.right,
            node.style.width,
            context.scale,
        )?;
        let (y, height) = axis(
            parent.y,
            parent.height,
            node.style.top,
            node.style.bottom,
            node.style.height,
            context.scale,
        )?;
        HudRect {
            x,
            y,
            width,
            height,
        }
    };
    let text = if let (Some(state), Some(key)) = (context.state, node.binding.as_deref()) {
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
    } else {
        node.text.clone()
    };
    context.output.push(PlacedHudNode {
        id: node.id.clone(),
        rect,
        action: node.action.clone(),
        background: node.style.background,
        color: node.style.color,
        font_size: text
            .as_ref()
            .map(|_| node.style.font_size.unwrap_or(16.) * context.scale),
        text_centered: node.style.text_centered,
        text,
    });
    for child in &node.children {
        place(
            child,
            rect,
            inside_safe || node.style.safe_area,
            depth + 1,
            context,
        )?;
    }
    Ok(())
}

pub fn layout_hud(nodes: &[HudNode], viewport: Viewport) -> Result<HudLayout> {
    layout_hud_scaled(nodes, viewport, 1.)
}

pub fn layout_hud_scaled(nodes: &[HudNode], viewport: Viewport, scale: f32) -> Result<HudLayout> {
    layout_hud_inner(nodes, viewport, scale, None, None)
}

pub fn layout_hud_state(
    nodes: &[HudNode],
    viewport: Viewport,
    scale: f32,
    state: &Value,
) -> Result<HudLayout> {
    layout_hud_inner(nodes, viewport, scale, Some(state), None)
}

pub fn layout_hud_localized(
    nodes: &[HudNode],
    viewport: Viewport,
    scale: f32,
    state: &Value,
    localization: Option<&Localization>,
    selected: Option<&str>,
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
    layout_hud_inner(nodes, viewport, scale, Some(state), catalog)
}

fn layout_hud_inner(
    nodes: &[HudNode],
    viewport: Viewport,
    scale: f32,
    state: Option<&Value>,
    catalog: Option<(&Locale, &Locale)>,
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
        safe,
        scale,
        state,
        catalog,
        seen: &mut seen,
        output: &mut output.nodes,
    };
    for node in nodes {
        place(node, full, false, 0, &mut context)?;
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
}
