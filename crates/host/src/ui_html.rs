//! Bounded parsing of the HUD markup subset shared with the browser host.
//! Native geometry reads a bounded subset of inline and stylesheet rules.
//! Direct text is retained for the native compositor.

use crate::ui_layout::{
    HudLayout, HudNode, HudStyle, Length, Reference, Shadow, layout_hud_localized,
    layout_hud_scaled, state_truthy,
};
use anyhow::{Context, Result, ensure};
use rgine_runtime::{
    Defect, HudValues, InputMapper, Localization, MAX_PLAYERS, Project, Session, TextDirection,
    Viewport,
};
use serde_json::Value;
#[cfg(not(target_arch = "wasm32"))]
use std::collections::BTreeSet;
use std::{collections::BTreeMap, sync::Arc};

const TAGS: &[&str] = &[
    "div", "section", "span", "button", "strong", "em", "br", "p", "h1", "h2", "h3", "small",
    "label", "output", "style",
];
const ATTRIBUTES: &[&str] = &[
    "style",
    "class",
    "data-action",
    "data-bind",
    "data-capture",
    "data-release",
    "data-visible",
    "data-move",
    "data-stick",
    "data-deadzone",
    "data-floating",
    "data-button",
    "data-look",
    "data-l10n",
    "data-locale",
    "data-presentation",
    "data-prompt",
    "data-player",
    "data-controls",
    "data-fake-reward",
    "data-fake-review",
    "data-service-diagnostic",
    "data-safe-area",
    "data-image",
    "data-opacity",
    "data-reference",
    "data-shift",
    "data-selectable",
    "aria-label",
    "aria-live",
    "role",
];

/// The routed action of a `data-controls` button. No project action can have
/// this name.
pub const OPEN_CONTROLS: &str = "open controls";

#[derive(Clone, Debug, PartialEq)]
pub enum HudMarkupNode {
    Text(String),
    Element(HudElement),
}

#[derive(Clone, Debug, PartialEq)]
pub struct HudElement {
    pub tag: String,
    pub attributes: BTreeMap<String, String>,
    pub children: Vec<HudMarkupNode>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HudDocument {
    children: Vec<HudMarkupNode>,
    nodes: Vec<HudNode>,
    styles: Vec<CssRule>,
    /// Set for documents that need more than positioned boxes.
    #[cfg(not(target_arch = "wasm32"))]
    flow: Option<crate::ui_flow::Flow>,
    #[cfg(not(target_arch = "wasm32"))]
    fonts: Option<Arc<crate::ui_shape::FontSet>>,
}

/// Where a HUD reads its texts and state from.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy)]
pub struct HudSource<'a> {
    pub state: HudValues<'a>,
    pub localization: Option<&'a Localization>,
    pub selected: Option<&'a str>,
    pub inputs: Option<&'a InputMapper>,
    /// See [`crate::ui_layout::HudPointerRouter::contacts`].
    pub contacts: Option<&'a BTreeMap<String, crate::ui_layout::HeldControl>>,
}

fn any_visible(nodes: &[HudNode], state: HudValues<'_>, wanted: &dyn Fn(&HudNode) -> bool) -> bool {
    nodes.iter().any(|node| {
        let shown = |key: &String| state_truthy(state.get(key));
        node.visible.as_ref().is_none_or(shown)
            && (wanted(node) || any_visible(&node.children, state, wanted))
    })
}

impl HudDocument {
    pub fn parse(bytes: &[u8], actions: &[String]) -> Result<Self> {
        ensure!(bytes.len() <= 1_048_576, "HUD source exceeds 1 MiB");
        let source = std::str::from_utf8(bytes).context("HUD is not UTF-8")?;
        ensure!(!source.contains('\0'), "HUD contains a NUL byte");
        let mut parser = Parser {
            source,
            offset: 0,
            count: 0,
            actions,
        };
        let children = parser.children(None, false, 0)?;
        ensure!(parser.offset == source.len(), "trailing HUD markup");
        check_resources(&children)?;
        let styles = collect_styles(&children)?;
        let nodes = layout_nodes(&children, &styles);
        #[allow(unused_mut)]
        let mut document = Self {
            children,
            nodes,
            styles,
            #[cfg(not(target_arch = "wasm32"))]
            flow: None,
            #[cfg(not(target_arch = "wasm32"))]
            fonts: None,
        };
        #[cfg(not(target_arch = "wasm32"))]
        if !document.canvas_ready() {
            document.flow = Some(crate::ui_flow::Flow::new(&document.children)?);
        }
        Ok(document)
    }

    /// Draw with more fonts than the bundled ones.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_fonts(mut self, fonts: Arc<crate::ui_shape::FontSet>) -> Self {
        self.fonts = Some(fonts);
        self
    }

    /// Whether it has elements that change what the keyboard does.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn steers(&self) -> bool {
        self.uses("data-look") || self.uses("data-button")
    }

    /// All authored text.
    #[cfg(not(target_arch = "wasm32"))]
    fn text(&self) -> String {
        fn collect(nodes: &[HudMarkupNode], output: &mut String) {
            for node in nodes {
                match node {
                    HudMarkupNode::Text(text) => {
                        output.push_str(&crate::ui_css::decode_entities(text));
                    }
                    HudMarkupNode::Element(element) if element.tag == "style" => {}
                    HudMarkupNode::Element(element) => collect(&element.children, output),
                }
            }
        }
        let mut output = String::new();
        collect(&self.children, &mut output);
        output
    }

    /// Whether an element has the attribute.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn uses(&self, attribute: &str) -> bool {
        fn any(nodes: &[HudMarkupNode], attribute: &str) -> bool {
            nodes.iter().any(|node| {
                matches!(node, HudMarkupNode::Element(element)
                    if element.attributes.contains_key(attribute) || any(&element.children, attribute))
            })
        }
        any(&self.children, attribute)
    }

    /// Selectors and CSS values that native players ignore.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn unsupported_css(&self) -> Vec<String> {
        self.flow
            .as_ref()
            .map_or_else(Vec::new, crate::ui_flow::Flow::problems)
    }

    /// State keys the document reads, with the attribute that names each one.
    pub fn state_keys(&self) -> Vec<(&'static str, String)> {
        fn collect(nodes: &[HudMarkupNode], keys: &mut Vec<(&'static str, String)>) {
            for node in nodes {
                if let HudMarkupNode::Element(element) = node {
                    for attribute in ["data-bind", "data-visible", "data-opacity", "data-shift"] {
                        if let Some(key) = element.attributes.get(attribute) {
                            keys.push((attribute, key.clone()));
                        }
                    }
                    collect(&element.children, keys);
                }
            }
        }
        let mut keys = Vec::new();
        collect(&self.children, &mut keys);
        keys
    }

    /// Assets named by `data-image`.
    pub fn images(&self) -> Vec<String> {
        fn collect(nodes: &[HudNode], images: &mut Vec<String>) {
            for node in nodes {
                images.extend(node.image.clone());
                collect(&node.children, images);
            }
        }
        let mut images = Vec::new();
        collect(&self.nodes, &mut images);
        images
    }

    /// Languages that the document's buttons select.
    fn locales(&self) -> Vec<String> {
        fn collect(nodes: &[HudMarkupNode], locales: &mut Vec<String>) {
            for node in nodes {
                if let HudMarkupNode::Element(element) = node {
                    locales.extend(element.attributes.get("data-locale").cloned());
                    collect(&element.children, locales);
                }
            }
        }
        let mut locales = Vec::new();
        collect(&self.children, &mut locales);
        locales
    }

    /// Whether a visible button captures the mouse. A press on the scene then
    /// waits for that button.
    pub fn captures<'a>(&self, state: impl Into<HudValues<'a>>) -> bool {
        any_visible(&self.nodes, state.into(), &|node| node.capture)
    }

    /// Whether a visible element needs the cursor.
    pub fn frees_mouse<'a>(&self, state: impl Into<HudValues<'a>>) -> bool {
        any_visible(&self.nodes, state.into(), &|node| {
            node.capture || node.release
        })
    }

    /// Resolve the compiled box styles into physical HUD rectangles.
    pub fn layout(&self, viewport: Viewport) -> Result<HudLayout> {
        self.layout_scaled(viewport, 1.)
    }

    pub fn layout_scaled(&self, viewport: Viewport, scale: f32) -> Result<HudLayout> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(flow) = &self.flow {
            return self.flow_layout(flow, viewport, scale, &Default::default());
        }
        layout_hud_scaled(&self.nodes, viewport, scale)
    }

    pub fn layout_state(&self, viewport: Viewport, scale: f32, state: &Value) -> Result<HudLayout> {
        self.layout_localized(viewport, scale, state, None, None, None)
    }

    pub fn layout_localized<'a>(
        &self,
        viewport: Viewport,
        scale: f32,
        state: impl Into<HudValues<'a>>,
        localization: Option<&Localization>,
        selected: Option<&str>,
        inputs: Option<&InputMapper>,
    ) -> Result<HudLayout> {
        #[cfg(not(target_arch = "wasm32"))]
        return self.layout_native(
            viewport,
            scale,
            HudSource {
                state: state.into(),
                localization,
                selected,
                inputs,
                contacts: None,
            },
        );
        #[cfg(target_arch = "wasm32")]
        layout_hud_localized(
            &self.nodes,
            viewport,
            scale,
            state.into(),
            localization,
            selected,
            inputs,
        )
    }

    /// The layout of native players, which draw every HUD themselves.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn layout_native(
        &self,
        viewport: Viewport,
        scale: f32,
        source: HudSource<'_>,
    ) -> Result<HudLayout> {
        if let Some(flow) = &self.flow {
            let source = crate::ui_flow::Source {
                state: Some(source.state),
                localization: source.localization,
                selected: source.selected,
                inputs: source.inputs,
                contacts: source.contacts,
            };
            return self.flow_layout(flow, viewport, scale, &source);
        }
        let mut layout = layout_hud_localized(
            &self.nodes,
            viewport,
            scale,
            source.state,
            source.localization,
            source.selected,
            source.inputs,
        )?;
        layout.fonts.clone_from(&self.fonts);
        layout.rtl = source.localization.is_some_and(|localization| {
            let tag = source.selected.unwrap_or(&localization.default);
            let locale = localization.locales.get(tag);
            locale.is_some_and(|locale| matches!(locale.direction, TextDirection::Rtl))
        });
        Ok(layout)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn flow_layout(
        &self,
        flow: &crate::ui_flow::Flow,
        viewport: Viewport,
        scale: f32,
        source: &crate::ui_flow::Source<'_>,
    ) -> Result<HudLayout> {
        let bundled = crate::ui_shape::FontSet::bundled()?;
        flow.layout(
            viewport,
            scale,
            source,
            self.fonts.as_ref().unwrap_or(&bundled),
        )
    }

    /// Whether the document has its own button for the controls menu.
    pub fn opens_controls(&self) -> bool {
        fn find(nodes: &[HudNode]) -> bool {
            nodes
                .iter()
                .any(|node| node.action.as_deref() == Some(OPEN_CONTROLS) || find(&node.children))
        }
        find(&self.nodes)
    }

    fn prompts(&self) -> Vec<(u8, String)> {
        fn collect(nodes: &[HudNode], prompts: &mut Vec<(u8, String)>) {
            for node in nodes {
                prompts.extend(node.prompt.clone());
                collect(&node.children, prompts);
            }
        }
        let mut prompts = Vec::new();
        collect(&self.nodes, &mut prompts);
        prompts
    }

    pub fn canvas_locale_ready(&self, localization: Option<&Localization>, selected: &str) -> bool {
        fn keys<'a>(nodes: &'a [HudNode], output: &mut Vec<(&'a str, f32)>) {
            for node in nodes {
                if let Some(key) = node.message.as_deref() {
                    output.push((key, node.style.font_size.unwrap_or(16.)));
                }
                keys(&node.children, output);
            }
        }
        let mut used = Vec::new();
        keys(&self.nodes, &mut used);
        if used.is_empty() {
            return true;
        }
        let Some(localization) = localization else {
            return false;
        };
        let Some(chosen) = localization.locales.get(selected) else {
            return false;
        };
        let Some(fallback) = localization.locales.get(&localization.fallback) else {
            return false;
        };
        matches!(chosen.direction, TextDirection::Ltr)
            && used.into_iter().all(|(key, size)| {
                if let Some(message) = chosen.messages.get(key) {
                    crate::ui_font::supports_simple_text(message, size)
                } else {
                    matches!(fallback.direction, TextDirection::Ltr)
                        && fallback.messages.get(key).is_some_and(|message| {
                            crate::ui_font::supports_simple_text(message, size)
                        })
                }
            })
    }

    pub fn element_count(&self) -> usize {
        fn count(nodes: &[HudMarkupNode]) -> usize {
            nodes
                .iter()
                .map(|node| match node {
                    HudMarkupNode::Text(_) => 0,
                    HudMarkupNode::Element(element) => 1 + count(&element.children),
                })
                .sum()
        }
        count(&self.children)
    }

    pub fn children(&self) -> &[HudMarkupNode] {
        &self.children
    }

    /// Select the engine canvas only when every authored element fits the
    /// currently implemented box-and-direct-text subset.
    pub fn canvas_ready(&self) -> bool {
        fn supported_element(element: &HudElement, styles: &[CssRule]) -> bool {
            if element.tag == "style" {
                return element.attributes.is_empty()
                    && matches!(element.children.as_slice(), [HudMarkupNode::Text(source)] if canvas_stylesheet(source));
            }
            if element.tag == "br"
                || element.attributes.keys().any(|name| {
                    !matches!(
                        name.as_str(),
                        "style"
                            | "class"
                            | "data-action"
                            | "data-safe-area"
                            | "data-bind"
                            | "data-l10n"
                            | "data-visible"
                            | "data-capture"
                            | "data-button"
                            | "data-image"
                            | "data-opacity"
                            | "data-reference"
                            | "data-shift"
                            | "data-prompt"
                            | "data-player"
                            | "data-controls"
                    )
                })
            {
                return false;
            }
            // A held button needs the browser's own controls.
            let button = element.attributes.get("data-button");
            if button.is_some_and(|kind| kind != "press") {
                return false;
            }
            if [
                "data-bind",
                "data-l10n",
                "data-visible",
                "data-opacity",
                "data-shift",
            ]
            .iter()
            .any(|name| {
                element.attributes.get(*name).is_some_and(|key| {
                    key.is_empty()
                        || key.len() > 128
                        || !key
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
                })
            }) {
                return false;
            }
            let style = element
                .attributes
                .get("style")
                .map(String::as_str)
                .unwrap_or("");
            if supported_style(style).is_none() {
                return false;
            }
            let (_, positioned) = computed_style(element, styles);
            if !positioned && !element.attributes.contains_key("data-safe-area") {
                return false;
            }
            let has_child_element = element
                .children
                .iter()
                .any(|child| matches!(child, HudMarkupNode::Element(_)));
            let sources = ["data-bind", "data-l10n", "data-prompt"]
                .iter()
                .filter(|name| element.attributes.contains_key(**name))
                .count();
            if sources > 1 || (sources == 1 && has_child_element) {
                return false;
            }
            let direct = element.children.iter().filter_map(|child| match child {
                HudMarkupNode::Text(text) => Some(text),
                HudMarkupNode::Element(_) => None,
            });
            let (mut chars, mut has_text) = (0, false);
            for text in direct {
                chars += text.chars().count();
                has_text |= !text.trim().is_empty();
                if text.contains('&') || chars > 1024 {
                    return false;
                }
            }
            (!has_text || !has_child_element)
                && element.children.iter().all(|child| match child {
                    HudMarkupNode::Text(_) => true,
                    HudMarkupNode::Element(element) => supported_element(element, styles),
                })
        }
        self.children.iter().all(|node| match node {
            HudMarkupNode::Text(text) => text.trim().is_empty(),
            HudMarkupNode::Element(element) => supported_element(element, &self.styles),
        })
    }
}

struct Parser<'a> {
    source: &'a str,
    offset: usize,
    count: usize,
    actions: &'a [String],
}

impl Parser<'_> {
    fn remaining(&self) -> &str {
        &self.source[self.offset..]
    }

    fn skip_space(&mut self) {
        while self
            .remaining()
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_whitespace)
        {
            self.offset += 1;
        }
    }

    fn name(&mut self) -> Result<String> {
        let start = self.offset;
        while self
            .remaining()
            .as_bytes()
            .first()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            self.offset += 1;
        }
        ensure!(self.offset > start, "expected HUD name at byte {start}");
        Ok(self.source[start..self.offset].to_ascii_lowercase())
    }

    fn closing(&mut self) -> Result<String> {
        ensure!(
            self.remaining().starts_with("</"),
            "expected HUD closing tag"
        );
        self.offset += 2;
        self.skip_space();
        let tag = self.name()?;
        self.skip_space();
        ensure!(self.remaining().starts_with('>'), "incomplete closing tag");
        self.offset += 1;
        Ok(tag)
    }

    fn opening(&mut self) -> Result<(String, BTreeMap<String, String>, bool)> {
        ensure!(self.remaining().starts_with('<'), "expected HUD element");
        self.offset += 1;
        let tag = self.name()?;
        ensure!(
            tag != "link",
            "a HUD cannot link a stylesheet, put its rules in a <style> element"
        );
        ensure!(
            tag != "img",
            "show a project image with data-image=\"ID\" on a div instead of <img>"
        );
        ensure!(
            TAGS.contains(&tag.as_str()),
            "unsupported HUD element {tag}"
        );
        let mut attributes = BTreeMap::new();
        loop {
            self.skip_space();
            if self.remaining().starts_with("/>") {
                self.offset += 2;
                return Ok((tag, attributes, true));
            }
            if self.remaining().starts_with('>') {
                self.offset += 1;
                return Ok((tag.clone(), attributes, tag == "br"));
            }
            ensure!(
                !self.remaining().is_empty(),
                "unterminated HUD element {tag}"
            );
            let name = self.name()?;
            ensure!(
                ATTRIBUTES.contains(&name.as_str()),
                "unsupported HUD attribute {name}"
            );
            self.skip_space();
            let value = if self.remaining().starts_with('=') {
                self.offset += 1;
                self.skip_space();
                let quote = self.remaining().as_bytes().first().copied();
                if matches!(quote, Some(b'\'' | b'"')) {
                    self.offset += 1;
                    let start = self.offset;
                    let end = self
                        .remaining()
                        .find(char::from(quote.unwrap()))
                        .context("unterminated HUD attribute value")?;
                    self.offset += end;
                    let value = self.source[start..self.offset].to_owned();
                    self.offset += 1;
                    value
                } else {
                    let start = self.offset;
                    while self
                        .remaining()
                        .as_bytes()
                        .first()
                        .is_some_and(|byte| !byte.is_ascii_whitespace() && *byte != b'>')
                    {
                        self.offset += 1;
                    }
                    ensure!(self.offset > start, "empty HUD attribute value");
                    self.source[start..self.offset].to_owned()
                }
            } else {
                String::new()
            };
            ensure!(
                attributes.insert(name.clone(), value).is_none(),
                "duplicate HUD attribute {name}"
            );
        }
    }

    fn children(
        &mut self,
        expected: Option<&str>,
        inside_safe: bool,
        depth: usize,
    ) -> Result<Vec<HudMarkupNode>> {
        ensure!(depth <= 64, "HUD hierarchy limit exceeded");
        let mut children = Vec::new();
        while !self.remaining().is_empty() {
            if self.remaining().starts_with("<!--") {
                self.offset += 4;
                let end = self
                    .remaining()
                    .find("-->")
                    .context("unterminated HUD comment")?;
                self.offset += end + 3;
                continue;
            }
            if self.remaining().starts_with("</") {
                let tag = self.closing()?;
                ensure!(
                    expected == Some(tag.as_str()),
                    "unexpected closing HUD element {tag}"
                );
                return Ok(children);
            }
            if self.remaining().starts_with('<') {
                let (tag, attributes, closed) = self.opening()?;
                self.count += 1;
                ensure!(self.count <= 4096, "HUD node limit exceeded");
                let safe = attributes.contains_key("data-safe-area");
                if safe {
                    ensure!(
                        matches!(tag.as_str(), "div" | "section")
                            && attributes["data-safe-area"].is_empty()
                            && !inside_safe,
                        "data-safe-area requires a non-nested div or section"
                    );
                }
                if let Some(value) = attributes.get("data-reference") {
                    reference(value)?;
                }
                if let Some(action) = attributes.get("data-action") {
                    ensure!(
                        self.actions.iter().any(|candidate| candidate == action),
                        "undeclared HUD action {action}"
                    );
                }
                if let Some(player) = attributes.get("data-player") {
                    let valid = player
                        .parse()
                        .is_ok_and(|player| (1..=MAX_PLAYERS).contains(&player));
                    ensure!(
                        valid && attributes.contains_key("data-prompt"),
                        "data-player names the player of a data-prompt"
                    );
                }
                check_control(&tag, &attributes)?;
                if attributes.contains_key("data-controls") {
                    ensure!(
                        tag == "button" && !attributes.contains_key("data-action"),
                        "data-controls requires a button without data-action"
                    );
                }
                let nested = if closed {
                    Vec::new()
                } else if tag == "style" {
                    let end = self
                        .remaining()
                        .as_bytes()
                        .windows(8)
                        .position(|window| window.eq_ignore_ascii_case(b"</style>"))
                        .context("unterminated HUD style")?;
                    let text = self.remaining()[..end].to_owned();
                    self.offset += end;
                    ensure!(self.closing()? == "style", "invalid HUD style end");
                    vec![HudMarkupNode::Text(text)]
                } else {
                    self.children(Some(&tag), inside_safe || safe, depth + 1)?
                };
                children.push(HudMarkupNode::Element(HudElement {
                    tag,
                    attributes,
                    children: nested,
                }));
            } else {
                let end = self.remaining().find('<').unwrap_or(self.remaining().len());
                children.push(HudMarkupNode::Text(self.remaining()[..end].to_owned()));
                self.offset += end;
            }
        }
        ensure!(
            expected.is_none(),
            "unclosed HUD element {}",
            expected.unwrap_or_default()
        );
        Ok(children)
    }
}

/// The rules of the web player for sticks, held buttons and languages.
fn check_control(tag: &str, attributes: &BTreeMap<String, String>) -> Result<()> {
    if let Some(kind) = attributes.get("data-stick") {
        let zone = attributes
            .get("data-deadzone")
            .map_or(Some(0.14), |zone| zone.trim().parse::<f32>().ok());
        ensure!(
            matches!(kind.as_str(), "move" | "look")
                && zone.is_some_and(|zone| (0. ..1.).contains(&zone)),
            "expected data-stick move or look and data-deadzone in [0,1)"
        );
    }
    ensure!(
        !attributes.contains_key("data-floating")
            || attributes
                .get("data-stick")
                .is_some_and(|kind| kind == "move"),
        "data-floating needs data-stick move"
    );
    if let Some(kind) = attributes.get("data-button") {
        ensure!(
            matches!(kind.as_str(), "press" | "hold") && attributes.contains_key("data-action"),
            "virtual buttons need press or hold and a declared action"
        );
    }
    ensure!(
        !attributes.contains_key("data-locale") || tag == "button",
        "data-locale must be set on a button"
    );
    Ok(())
}

fn length(value: &str) -> Option<Length> {
    let value = value.trim();
    if value == "0" {
        return Some(Length::Px(0.));
    }
    if let Some(number) = value.strip_suffix("px") {
        return number.trim().parse().ok().map(Length::Px);
    }
    value
        .strip_suffix('%')?
        .trim()
        .parse()
        .ok()
        .map(Length::Percent)
}

pub(crate) fn css_color(value: &str) -> Option<[f32; 4]> {
    let hex = value.split_ascii_whitespace().next()?.strip_prefix('#')?;
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |digits: &str| {
        u8::from_str_radix(digits, 16)
            .ok()
            .map(|n| f32::from(n) / 255.)
    };
    match hex.len() {
        3 | 4 => {
            let one = |i: usize| {
                let digit = &hex[i..i + 1];
                byte(&format!("{digit}{digit}"))
            };
            Some([
                one(0)?,
                one(1)?,
                one(2)?,
                if hex.len() == 4 { one(3)? } else { 1. },
            ])
        }
        6 | 8 => Some([
            byte(&hex[0..2])?,
            byte(&hex[2..4])?,
            byte(&hex[4..6])?,
            if hex.len() == 8 {
                byte(&hex[6..8])?
            } else {
                1.
            },
        ]),
        _ => None,
    }
}

/// A quoted `font-family` names a TTF asset. Other families keep the
/// bundled font.
fn font_asset(value: &str) -> Option<String> {
    let name = value.strip_prefix(['\'', '"'])?;
    let name = name.strip_suffix(['\'', '"'])?;
    (!name.is_empty() && !name.contains(['\'', '"', ','])).then(|| name.to_owned())
}

/// `Xpx Ypx 0 #color`: a hard shadow without blur.
fn shadow(value: &str) -> Option<Shadow> {
    let parts: Vec<_> = value.split_ascii_whitespace().collect();
    let [x, y, "0", color] = parts.as_slice() else {
        return None;
    };
    let axis = |value: &str| match length(value)? {
        Length::Px(value) if value.abs() <= 64. => Some(value),
        _ => None,
    };
    Some(Shadow {
        offset: [axis(x)?, axis(y)?],
        color: css_color(color)?,
    })
}

/// `WIDTHxHEIGHT` fits both axes. `xHEIGHT` follows the height alone.
fn reference(value: &str) -> Result<Reference> {
    let size = value.split_once('x').and_then(|(width, height)| {
        let axis = |text: &str| {
            text.parse::<f32>()
                .ok()
                .filter(|size| (16. ..=8192.).contains(size))
        };
        Some(Reference {
            width: if width.is_empty() {
                None
            } else {
                Some(axis(width)?)
            },
            height: axis(height)?,
        })
    });
    size.with_context(|| format!("data-reference expects WIDTHxHEIGHT or xHEIGHT, got {value}"))
}

#[derive(Clone, Debug, PartialEq)]
enum CssSelector {
    Tag(String),
    Class(String),
    TagClass(String, String),
}

impl CssSelector {
    fn parse(source: &str) -> Option<Self> {
        let source = source.trim();
        let name = |value: &str| {
            !value.is_empty()
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        };
        if let Some(class) = source.strip_prefix('.') {
            return name(class).then(|| Self::Class(class.to_owned()));
        }
        if let Some((tag, class)) = source.split_once('.') {
            return (TAGS.contains(&tag) && name(class))
                .then(|| Self::TagClass(tag.to_owned(), class.to_owned()));
        }
        TAGS.contains(&source).then(|| Self::Tag(source.to_owned()))
    }

    fn specificity(&self) -> u8 {
        match self {
            Self::Tag(_) => 1,
            Self::Class(_) => 10,
            Self::TagClass(_, _) => 11,
        }
    }

    fn matches(&self, element: &HudElement) -> bool {
        let has_class = |class: &str| {
            element
                .attributes
                .get("class")
                .is_some_and(|classes| classes.split_ascii_whitespace().any(|item| item == class))
        };
        match self {
            Self::Tag(tag) => element.tag == *tag,
            Self::Class(class) => has_class(class),
            Self::TagClass(tag, class) => element.tag == *tag && has_class(class),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct CssRule {
    selector: CssSelector,
    declarations: Arc<Vec<(String, String)>>,
}

pub(crate) fn strip_css_comments(source: &str) -> String {
    let mut output = String::with_capacity(source.len());
    let mut cursor = 0;
    while let Some(start) = source[cursor..].find("/*") {
        let start = cursor + start;
        output.push_str(&source[cursor..start]);
        let Some(end) = source[start + 2..].find("*/") else {
            return output;
        };
        cursor = start + 2 + end + 2;
    }
    output.push_str(&source[cursor..]);
    output
}

fn supported_style(source: &str) -> Option<bool> {
    let mut positioned = false;
    for item in source.split(';').filter(|item| !item.trim().is_empty()) {
        let (name, value) = item.split_once(':')?;
        let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
        let valid = match name.as_str() {
            "position" => {
                positioned = matches!(value, "absolute" | "fixed");
                positioned
            }
            "background" | "background-color" | "color" => css_color(value).is_some(),
            "font-size" => value
                .strip_suffix("px")
                .and_then(|size| size.trim().parse::<f32>().ok())
                .is_some_and(|size| size.is_finite() && (1. ..=128.).contains(&size)),
            "text-align" => matches!(value, "left" | "start" | "center"),
            "font-family" => font_asset(value).is_some(),
            "text-shadow" => shadow(value).is_some(),
            "--text-end-color" => css_color(value).is_some(),
            "white-space" => value == "normal",
            "image-rendering" => value == "pixelated",
            "top" | "right" | "bottom" | "left" | "width" | "height" => length(value).is_some(),
            "inset" => {
                let edges = value.split_ascii_whitespace().collect::<Vec<_>>();
                matches!(edges.len(), 1 | 2 | 4) && edges.iter().all(|edge| length(edge).is_some())
            }
            _ => false,
        };
        if !valid {
            return None;
        }
    }
    Some(positioned)
}

fn canvas_stylesheet(source: &str) -> bool {
    // The native stylesheet parser skips unsupported rules. Canvas selection
    // must instead reject them so the visible result cannot silently diverge.
    let mut clean = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(start) = rest.find("/*") {
        if rest[..start].contains("*/") {
            return false;
        }
        clean.push_str(&rest[..start]);
        let Some(end) = rest[start + 2..].find("*/") else {
            return false;
        };
        rest = &rest[start + 2 + end + 2..];
    }
    if rest.contains("*/") {
        return false;
    }
    clean.push_str(rest);
    let mut rest = clean.trim();
    while !rest.is_empty() {
        let Some((header, after_open)) = rest.split_once('{') else {
            return false;
        };
        let Some((body, tail)) = after_open.split_once('}') else {
            return false;
        };
        if header.contains('}')
            || body.contains('{')
            || header
                .split(',')
                .any(|selector| CssSelector::parse(selector).is_none())
            || supported_style(body).is_none()
        {
            return false;
        }
        rest = tail.trim();
    }
    true
}

fn declarations(source: &str) -> Vec<(String, String)> {
    source
        .split(';')
        .filter_map(|entry| entry.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .filter(|(name, _)| {
            matches!(
                name.as_str(),
                "position"
                    | "background"
                    | "background-color"
                    | "color"
                    | "font-size"
                    | "text-align"
                    | "font-family"
                    | "text-shadow"
                    | "--text-end-color"
                    | "white-space"
                    | "image-rendering"
                    | "inset"
                    | "top"
                    | "right"
                    | "bottom"
                    | "left"
                    | "width"
                    | "height"
            )
        })
        .collect()
}

/// Reports HUD attributes that name a key the committed scene state lacks.
/// Every host runs it after a tick, so a misspelled key stops play and replays.
#[derive(Default)]
pub struct HudStateCheck {
    scene: String,
    revision: String,
    keys: Vec<(&'static str, String)>,
}

fn check_prompts(game: &Session, prompts: &[(u8, String)]) -> Result<(), String> {
    let manifest = &game.project.manifest;
    let settings = manifest.input.clone().unwrap_or_default();
    let channels = settings.channels(&manifest.actions);
    for (player, control) in prompts {
        if !channels
            .iter()
            .any(|channel| channel.id == *control || channel.control == *control)
        {
            return Err(format!(
                "data-prompt=\"{control}\" names an unknown control"
            ));
        }
        if *player > settings.max_players {
            return Err(format!("data-player=\"{player}\" exceeds max_players"));
        }
    }
    Ok(())
}

impl HudStateCheck {
    pub fn check(&mut self, game: &Session) -> Result<()> {
        if self.scene != game.frame.scene || self.revision != game.project.revision {
            let id = format!("ui-{}", game.frame.scene);
            self.keys = match game.assets.payload(&id) {
                Some(bytes) => {
                    let document = HudDocument::parse(bytes, &game.project.manifest.actions)
                        .with_context(|| id.clone())?;
                    check_prompts(game, &document.prompts())
                        .map_err(|message| Defect::new(Defect::HUD, format!("{id}: {message}")))?;
                    document.state_keys()
                }
                None => Vec::new(),
            };
            self.scene.clone_from(&game.frame.scene);
            self.revision.clone_from(&game.project.revision);
        }
        let values = game.frame.hud_values();
        for (attribute, key) in &self.keys {
            if values.get(key).is_none() {
                let id = format!("ui-{}", self.scene);
                let path = game.project.manifest.assets.get(&id);
                let message = format!(
                    "{}: {attribute}=\"{key}\" names a key missing from the state of scene {}",
                    path.map_or(id.as_str(), |asset| asset.path.as_str()),
                    self.scene
                );
                return Err(Defect::new(Defect::HUD, message).into());
            }
        }
        Ok(())
    }
}

/// A HUD ships as one file, so CSS cannot load others by address.
fn check_resources(markup: &[HudMarkupNode]) -> Result<()> {
    fn check(source: &str) -> Result<()> {
        let css = strip_css_comments(source).to_ascii_lowercase();
        ensure!(
            !css.contains("@import"),
            "a HUD cannot import a stylesheet, put its rules in a <style> element"
        );
        for (at, _) in css.match_indices("url(") {
            let address = css[at + 4..]
                .trim_start_matches(|c: char| c.is_ascii_whitespace() || matches!(c, '"' | '\''));
            ensure!(
                address.starts_with("data:"),
                "a HUD cannot load url({}, show a project PNG with data-image=\"ID\"",
                address
                    .split_inclusive(')')
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(80)
                    .collect::<String>()
            );
        }
        Ok(())
    }
    for node in markup {
        let HudMarkupNode::Element(element) = node else {
            continue;
        };
        if let Some(style) = element.attributes.get("style") {
            check(style)?;
        }
        if element.tag == "style" {
            if let Some(HudMarkupNode::Text(source)) = element.children.first() {
                check(source)?;
            }
        } else {
            check_resources(&element.children)?;
        }
    }
    Ok(())
}

/// Check the HUD of every scene, including scenes no replay opens.
pub fn check_project(project: &Project) -> Result<()> {
    for (scene, declared) in &project.scenes {
        let id = format!("ui-{scene}");
        let Some(asset) = project.manifest.assets.get(&id) else {
            continue;
        };
        let bytes = project.sources.get(&asset.path).context("missing HUD")?;
        let document = HudDocument::parse(bytes, &project.manifest.actions)
            .with_context(|| asset.path.clone())?;
        let locales = project.manifest.localization.as_ref().map(|l| &l.locales);
        for tag in document.locales() {
            ensure!(
                locales.is_some_and(|locales| locales.contains_key(&tag)),
                "{}: data-locale=\"{tag}\" selects an unavailable locale",
                asset.path
            );
        }
        for image in document.images() {
            let png = project.manifest.assets.get(&image);
            ensure!(
                png.is_some_and(|asset| asset.path.ends_with(".png")),
                "{}: data-image=\"{image}\" must name a PNG asset",
                asset.path
            );
            ensure!(
                declared.required.contains(&image) || declared.streamed.contains(&image),
                "{}: list the image {image} in the required assets of scene {scene}",
                asset.path
            );
        }
    }
    Ok(())
}

/// CSS that browsers apply and native players ignore, and text that they have
/// no font for.
#[cfg(not(target_arch = "wasm32"))]
pub fn native_warnings(project: &Project) -> Result<Vec<String>> {
    let mut warnings = Vec::new();
    let fonts = crate::ui_shape::FontSet::of_project(project)?;
    let check = |place: &str, text: &str| {
        let missing: BTreeSet<char> = text
            .chars()
            .filter(|character| {
                !character.is_control()
                    && !character.is_whitespace()
                    && !crate::ui_font::needs_shaping(*character)
                    && !fonts.has(*character)
            })
            .collect();
        let missing: String = missing.into_iter().take(20).collect();
        (!missing.is_empty()).then(|| {
            format!(
                "{place}: native players have no font for {missing}. Name one in localization.fonts"
            )
        })
    };
    for (tag, locale) in project
        .manifest
        .localization
        .iter()
        .flat_map(|l| &l.locales)
    {
        let texts: String = locale.messages.values().map(String::as_str).collect();
        warnings.extend(check(&format!("game.toml: locale {tag}"), &texts));
    }
    for scene in project.scenes.keys() {
        let Some(asset) = project.manifest.assets.get(&format!("ui-{scene}")) else {
            continue;
        };
        let bytes = project.sources.get(&asset.path).context("missing HUD")?;
        let document = HudDocument::parse(bytes, &project.manifest.actions)?;
        warnings.extend(check(&asset.path, &document.text()));
        let problems = document.unsupported_css();
        let warn = |problem| format!("{}: native players ignore {problem}", asset.path);
        warnings.extend(problems.into_iter().map(warn));
    }
    // Scenes can share a HUD.
    warnings.sort();
    warnings.dedup();
    Ok(warnings)
}

fn collect_styles(markup: &[HudMarkupNode]) -> Result<Vec<CssRule>> {
    fn parse(source: &str, output: &mut Vec<CssRule>) -> Result<()> {
        let source = strip_css_comments(source);
        let mut cursor = 0;
        while let Some(start) = source[cursor..].find('{') {
            let start = cursor + start;
            let header = source[cursor..start]
                .rsplit(';')
                .next()
                .unwrap_or("")
                .trim();
            let mut depth = 1usize;
            let mut end = start + 1;
            while end < source.len() && depth != 0 {
                match source.as_bytes()[end] {
                    b'{' => depth += 1,
                    b'}' => depth -= 1,
                    _ => {}
                }
                end += 1;
            }
            if depth != 0 {
                break;
            }
            let body = &source[start + 1..end - 1];
            if !header.starts_with('@') && !body.contains('{') {
                let declarations = Arc::new(declarations(body));
                if !declarations.is_empty() {
                    for selector in header.split(',').filter_map(CssSelector::parse) {
                        ensure!(output.len() < 256, "HUD stylesheet rule limit exceeded");
                        output.push(CssRule {
                            selector,
                            declarations: Arc::clone(&declarations),
                        });
                    }
                }
            }
            cursor = end;
        }
        Ok(())
    }

    fn visit(markup: &[HudMarkupNode], output: &mut Vec<CssRule>) -> Result<()> {
        for node in markup {
            if let HudMarkupNode::Element(element) = node {
                if element.tag == "style" {
                    if let Some(HudMarkupNode::Text(source)) = element.children.first() {
                        parse(source, output)?;
                    }
                } else {
                    visit(&element.children, output)?;
                }
            }
        }
        Ok(())
    }

    let mut output = Vec::new();
    visit(markup, &mut output)?;
    Ok(output)
}

fn apply_declarations(
    style: &mut HudStyle,
    positioned: &mut bool,
    background: &mut Option<[f32; 4]>,
    declarations: &[(String, String)],
) {
    for (name, value) in declarations {
        match name.as_str() {
            "position" if matches!(value.as_str(), "absolute" | "fixed") => *positioned = true,
            "position" if matches!(value.as_str(), "static" | "relative" | "sticky") => {
                *positioned = false
            }
            "background" | "background-color" => {
                if let Some(color) = css_color(value) {
                    *background = Some(color);
                }
            }
            "color" => style.color = css_color(value),
            "font-size" => {
                if let Some(size) = value
                    .strip_suffix("px")
                    .and_then(|size| size.trim().parse::<f32>().ok())
                    .filter(|size| size.is_finite() && (1. ..=128.).contains(size))
                {
                    style.font_size = Some(size);
                }
            }
            "text-align" if value == "center" => style.text_centered = true,
            "text-align" if matches!(value.as_str(), "left" | "start" | "right" | "end") => {
                style.text_centered = false
            }
            "font-family" => style.font = font_asset(value),
            "text-shadow" => style.shadow = shadow(value),
            "--text-end-color" => style.color_end = css_color(value),
            "white-space" => style.wrap = value == "normal",
            "image-rendering" => style.pixelated = value == "pixelated",
            "inset" => {
                let edges = value
                    .split_ascii_whitespace()
                    .map(length)
                    .collect::<Option<Vec<_>>>();
                if let Some(edges) = edges {
                    match edges.as_slice() {
                        [all] => {
                            style.top = Some(*all);
                            style.right = Some(*all);
                            style.bottom = Some(*all);
                            style.left = Some(*all);
                        }
                        [vertical, horizontal] => {
                            style.top = Some(*vertical);
                            style.bottom = Some(*vertical);
                            style.right = Some(*horizontal);
                            style.left = Some(*horizontal);
                        }
                        [top, right, bottom, left] => {
                            style.top = Some(*top);
                            style.right = Some(*right);
                            style.bottom = Some(*bottom);
                            style.left = Some(*left);
                        }
                        _ => {}
                    }
                }
            }
            "top" => style.top = length(value),
            "right" => style.right = length(value),
            "bottom" => style.bottom = length(value),
            "left" => style.left = length(value),
            "width" => style.width = length(value),
            "height" => style.height = length(value),
            _ => {}
        }
    }
}

fn computed_style(element: &HudElement, rules: &[CssRule]) -> (HudStyle, bool) {
    let mut style = HudStyle {
        safe_area: element.attributes.contains_key("data-safe-area"),
        text_centered: element.tag == "button",
        ..Default::default()
    };
    let mut positioned = style.safe_area;
    let mut background = None;
    let mut matching: Vec<_> = rules
        .iter()
        .filter(|rule| rule.selector.matches(element))
        .collect();
    matching.sort_by_key(|rule| rule.selector.specificity());
    for rule in matching {
        apply_declarations(
            &mut style,
            &mut positioned,
            &mut background,
            rule.declarations.as_slice(),
        );
    }
    if let Some(inline) = element.attributes.get("style") {
        apply_declarations(
            &mut style,
            &mut positioned,
            &mut background,
            &declarations(inline),
        );
    }
    if positioned {
        style.background = background;
    }
    (style, positioned)
}

fn layout_nodes(markup: &[HudMarkupNode], rules: &[CssRule]) -> Vec<HudNode> {
    fn visit(markup: &[HudMarkupNode], prefix: &str, rules: &[CssRule]) -> Vec<HudNode> {
        markup
            .iter()
            .filter_map(|node| match node {
                HudMarkupNode::Text(_) => None,
                HudMarkupNode::Element(element)
                    if element.tag == "style" || element.tag == "br" =>
                {
                    None
                }
                HudMarkupNode::Element(element) => Some(element),
            })
            .enumerate()
            .map(|(index, element)| {
                let id = if prefix.is_empty() {
                    index.to_string()
                } else {
                    format!("{prefix}.{index}")
                };
                let mut node = HudNode::new(&id, computed_style(element, rules).0);
                node.action = element.attributes.get("data-action").cloned();
                node.capture = element.attributes.contains_key("data-capture");
                node.release = element.attributes.contains_key("data-release");
                node.press = element
                    .attributes
                    .get("data-button")
                    .is_some_and(|kind| kind == "press");
                if element.attributes.contains_key("data-controls") {
                    node.action = Some(OPEN_CONTROLS.into());
                }
                node.prompt = element.attributes.get("data-prompt").map(|control| {
                    let player = element.attributes.get("data-player");
                    let player = player.and_then(|player| player.parse().ok()).unwrap_or(1);
                    (player, control.clone())
                });
                node.binding = element.attributes.get("data-bind").cloned();
                node.message = element.attributes.get("data-l10n").cloned();
                node.visible = element.attributes.get("data-visible").cloned();
                node.image = element.attributes.get("data-image").cloned();
                node.opacity = element.attributes.get("data-opacity").cloned();
                node.shift = element.attributes.get("data-shift").cloned();
                node.reference = element
                    .attributes
                    .get("data-reference")
                    .and_then(|value| reference(value).ok());
                let text = element
                    .children
                    .iter()
                    .filter_map(|child| match child {
                        HudMarkupNode::Text(text) => Some(text.as_str()),
                        HudMarkupNode::Element(_) => None,
                    })
                    .collect::<Vec<_>>()
                    .join("");
                let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                node.text = (!text.is_empty()).then_some(text);
                node.children = visit(&element.children, &id, rules);
                node
            })
            .collect()
    }
    visit(markup, "", rules)
}

#[cfg(test)]
mod tests {
    use super::{HudDocument, HudMarkupNode, OPEN_CONTROLS, css_color};
    use rgine_runtime::{InputMapper, Localization, Viewport};
    use serde_json::json;
    use std::{fs, path::PathBuf};

    #[test]
    fn inline_hex_colors_require_valid_channels() {
        assert_eq!(
            css_color("#123"),
            Some([17. / 255., 34. / 255., 51. / 255., 1.])
        );
        assert_eq!(
            css_color("#1234"),
            Some([17. / 255., 34. / 255., 51. / 255., 68. / 255.])
        );
        assert_eq!(css_color("#ff000080"), Some([1., 0., 0., 128. / 255.]));
        for invalid in ["red", "#12", "#12345", "#ggg", "#ééé"] {
            assert_eq!(css_color(invalid), None);
        }
    }

    #[test]
    fn stylesheet_selectors_cascade_before_inline_styles() {
        let source = b"<style>/* note */ button.accent{background:#00ff00;color:#ffffff;font-size:20px}button{background:#ff0000}.accent{background:#0000ff}</style><button class='accent' style='position:absolute;left:4px;top:5px;width:20px;height:10px'>A</button><button class='accent' style='position:absolute;left:30px;top:5px;width:20px;height:10px;background:#112233'>B</button>";
        let document = HudDocument::parse(source, &[]).unwrap();
        let layout = document
            .layout(Viewport {
                width: 100,
                height: 80,
                insets: [0; 4],
            })
            .unwrap();
        assert_eq!(layout.rect("0").unwrap().as_array(), [4., 5., 20., 10.]);
        assert_eq!(layout.nodes[0].background, Some([0., 1., 0., 1.]));
        assert_eq!(layout.nodes[0].color, Some([1.; 4]));
        assert_eq!(layout.nodes[0].font_size, Some(20.));
        assert_eq!(layout.nodes[0].text.as_deref(), Some("A"));
        assert!(layout.nodes[0].text_centered);
        assert_eq!(
            layout.nodes[1].background,
            Some([17. / 255., 34. / 255., 51. / 255., 1.])
        );
    }

    #[test]
    fn canvas_selection_rejects_unsupported_hud_behavior() {
        let simple = b"<div style='position: absolute; inset:0;background:#123'></div><section data-safe-area><button data-action='begin' style='position:absolute;right:24px;bottom:24px;width:80px;height:48px;background:#f00'>Go</button></section>";
        let actions = vec!["begin".to_owned()];
        assert!(HudDocument::parse(simple, &actions).unwrap().canvas_ready());
        let styled = b"<style>/* direct boxes */ .bleed{position:absolute;inset:0;background:#123}button.action{position:absolute;right:24px;bottom:24px;width:80px;height:48px;background:#f00}</style><div class='bleed'></div><section data-safe-area><button class='action' data-action='begin'>Go</button></section>";
        assert!(HudDocument::parse(styled, &actions).unwrap().canvas_ready());
        let pressed = b"<button data-button='press' data-action='begin' style='position:absolute'>Go</button>";
        assert!(
            HudDocument::parse(pressed, &actions)
                .unwrap()
                .canvas_ready()
        );
        let held =
            b"<button data-button='hold' data-action='begin' style='position:absolute'>Go</button>";
        assert!(!HudDocument::parse(held, &actions).unwrap().canvas_ready());
        for source in [
            "<style>button:hover{background:#f00}</style><button style='position:absolute'>Go</button>",
            "<style>@media(max-width:400px){button{background:#fff}}</style><button style='position:absolute'>Go</button>",
            "<style>button{display:flex}</style><button style='position:absolute'>Go</button>",
            "<style>button{background:#f00</style><button style='position:absolute'>Go</button>",
            "<button data-bind='label' style='position:absolute'><span>nested</span></button>",
            "<button data-visible='a.b' style='position:absolute'>Go</button>",
            "<button style='position:absolute;display:flex'>Go</button>",
            "<section><button style='position:absolute'>Go</button></section>",
            "<button style='position:absolute'>A<span style='position:absolute'>B</span></button>",
        ] {
            assert!(
                !HudDocument::parse(source.as_bytes(), &actions)
                    .unwrap()
                    .canvas_ready(),
                "{source}"
            );
        }
    }

    #[test]
    fn canvas_state_binding_and_visibility_share_layout_and_hit_regions() {
        let source = b"<style>.label{position:absolute;left:24px;top:24px;width:160px;height:48px;background:#f00}.control{position:absolute;right:24px;bottom:24px;width:80px;height:48px;background:#0f0}</style><output class='label' data-bind='caption'></output><section data-safe-area data-visible='show'><button class='control' data-action='begin'>Go</button></section>";
        let document = HudDocument::parse(source, &["begin".to_owned()]).unwrap();
        assert!(document.canvas_ready());
        let viewport = Viewport {
            width: 400,
            height: 800,
            insets: [40, 30, 30, 20],
        };
        let visible = document
            .layout_state(viewport, 1., &json!({"caption":"Ready","show":true}))
            .unwrap();
        assert_eq!(visible.nodes[0].text.as_deref(), Some("Ready"));
        assert_eq!(visible.action_at(300., 720.), Some("begin"));
        let hidden = document
            .layout_state(viewport, 1., &json!({"caption":"Done","show":false}))
            .unwrap();
        assert_eq!(hidden.nodes[0].text.as_deref(), Some("Done"));
        assert!(hidden.rect("1").is_none());
        assert_eq!(hidden.action_at(300., 720.), None);
    }

    #[test]
    fn images_fonts_runs_and_references_reach_the_layout() {
        let source = br#"<style>.words{position:absolute;left:10px;top:20px;width:100px;height:30px;font-family:"title";font-size:15px;text-shadow:-1px 1px 0 #000;white-space:normal;--text-end-color:#0f0}.icon{position:absolute;left:0;top:0;width:9px;height:9px;image-rendering:pixelated}</style><div data-reference='400x200' style='position:absolute;inset:0' data-opacity='shown'><p class='words' data-bind='tip'></p><div class='icon' data-image='cross' data-shift='at'></div></div><button data-reference='x100' data-capture data-action='go' style='position:absolute;left:0;top:0;width:10px;height:10px'></button>"#;
        let document = HudDocument::parse(source, &["go".to_owned()]).unwrap();
        assert!(document.canvas_ready() && document.captures(&json!({})));
        assert!(
            document
                .state_keys()
                .contains(&("data-opacity", "shown".into()))
        );
        let viewport = Viewport {
            width: 1000,
            height: 400,
            insets: [0; 4],
        };
        let state = json!({"at":[5,-1],"shown":0.5,"tip":[{"text":"Use ","color":"#ff0"},{"text":"Mouse","color":"#f00"}]});
        // The reference replaces the display scale.
        let layout = document.layout_state(viewport, 3., &state).unwrap();
        let words = &layout.nodes[1];
        assert_eq!(words.rect.as_array(), [20., 40., 200., 60.]);
        assert_eq!(words.text.as_deref(), Some("Use Mouse"));
        assert_eq!(words.runs, [(4, [1., 1., 0., 1.]), (5, [1., 0., 0., 1.])]);
        assert_eq!(words.font.as_deref(), Some("title"));
        assert_eq!(words.shadow.unwrap().offset, [-2., 2.]);
        assert_eq!(
            (words.font_size, words.opacity, words.wrap),
            (Some(30.), 0.5, true)
        );
        let icon = &layout.nodes[2];
        assert_eq!(
            (icon.image.as_deref(), icon.pixelated),
            (Some("cross"), true)
        );
        assert_eq!(icon.rect.as_array(), [10., -2., 18., 18.]);
        assert_eq!(layout.nodes[3].rect.as_array(), [0., 0., 40., 40.]);
        assert!(layout.nodes[3].capture);
        for source in [
            "<div data-reference='400'></div>",
            "<div data-reference='0x10'></div>",
        ] {
            assert!(HudDocument::parse(source.as_bytes(), &[]).is_err());
        }
    }

    #[test]
    fn canvas_localization_resolves_selected_and_fallback_messages() {
        let source = b"<style>.label{position:absolute;left:24px;top:24px;width:160px;height:48px;background:#f00}</style><output class='label' data-l10n='greeting'></output><button class='label' data-l10n='control' data-action='begin'></button>";
        let document = HudDocument::parse(source, &["begin".to_owned()]).unwrap();
        let localization: Localization = serde_json::from_value(json!({
            "default":"en", "fallback":"en", "locales":{
                "en":{"direction":"ltr","messages":{"greeting":"Ready","control":"Begin"}},
                "fr":{"direction":"ltr","messages":{"greeting":"Pret"}},
                "ar":{"direction":"rtl","messages":{"greeting":"Ready","control":"Begin"}}
            }
        }))
        .unwrap();
        assert!(document.canvas_ready());
        assert!(document.canvas_locale_ready(Some(&localization), "fr"));
        assert!(!document.canvas_locale_ready(Some(&localization), "ar"));
        let mut rtl_fallback = localization.clone();
        rtl_fallback.fallback = "ar".to_owned();
        assert!(!document.canvas_locale_ready(Some(&rtl_fallback), "fr"));
        let layout = document
            .layout_localized(
                Viewport {
                    width: 400,
                    height: 800,
                    insets: [0; 4],
                },
                1.,
                &json!({}),
                Some(&localization),
                Some("fr"),
                None,
            )
            .unwrap();
        assert_eq!(layout.nodes[0].text.as_deref(), Some("Pret"));
        assert_eq!(layout.nodes[1].text.as_deref(), Some("Begin"));
    }

    #[test]
    fn prompts_and_the_controls_button_need_no_script() {
        let place = "style='position:absolute;left:0;top:0;width:90px;height:40px'";
        let source = format!(
            "<output {place} data-prompt='jump'>Jump</output>\
             <output {place} data-prompt='jump' data-player='2'></output>\
             <button {place} data-controls>Options</button>"
        );
        let actions = ["jump".to_owned()];
        let hud = HudDocument::parse(source.as_bytes(), &actions).unwrap();
        assert!(hud.canvas_ready() && hud.opens_controls());
        let manifest = toml_manifest("[input]\nmax_players = 2");
        let inputs = InputMapper::new(&manifest, None).unwrap();
        let viewport = Viewport {
            width: 400,
            height: 800,
            insets: [0; 4],
        };
        let layout = hud
            .layout_localized(viewport, 1., &json!({}), None, None, Some(&inputs))
            .unwrap();
        let text: Vec<_> = layout
            .nodes
            .iter()
            .map(|node| node.text.as_deref())
            .collect();
        // The second player has no keys, so the prompt names a controller.
        assert_eq!(text, [Some("Space"), Some("A"), Some("Options")]);
        assert_eq!(layout.action_at(5., 5.), Some(OPEN_CONTROLS));
        for broken in [
            "<button data-controls data-action='jump'>Go</button>",
            "<div data-controls></div>",
            "<output data-prompt='jump' data-player='9'></output>",
            "<output data-player='1'></output>",
        ] {
            assert!(HudDocument::parse(broken.as_bytes(), &actions).is_err());
        }
    }

    fn toml_manifest(input: &str) -> rgine_runtime::Manifest {
        let source = format!(
            "version = 1\nname = 'Hud'\ndescription = 'Hud'\nentry = 'room'\n\
             actions = ['jump']\n{input}\n[scenes]\nroom = 'room.json'\n"
        );
        let project = rgine_runtime::Project::read(|path| {
            Ok(match path {
                "game.toml" => source.clone().into_bytes(),
                "room.json" => br#"{"version":1,"id":"room","script":"room.rhai"}"#.to_vec(),
                _ => b"fn update(state, event) { #{state:state} }".to_vec(),
            })
        });
        project.unwrap().manifest
    }

    #[test]
    fn canvas_localization_rejects_text_the_engine_cannot_draw() {
        let ready = |size: &str, message: &str| {
            let source = format!(
                "<output style='position:absolute;left:0;top:0;width:10px;height:10px;font-size:{size}' data-l10n='greeting'></output>"
            );
            let document = HudDocument::parse(source.as_bytes(), &[]).unwrap();
            assert!(document.canvas_ready());
            let localization: Localization = serde_json::from_value(json!({
                "default":"en", "fallback":"en", "locales":{
                    "en":{"direction":"ltr","messages":{"greeting":message}}
                }
            }))
            .unwrap();
            document.canvas_locale_ready(Some(&localization), "en")
        };
        assert!(ready("16px", ""));
        assert!(ready("16px", "Pr\u{ea}t"));
        assert!(!ready("16px", "Pre\u{302}t"));
        assert!(!ready("16px", "A\u{200f}B"));
        assert!(!ready("16px", "\u{5d0}"));
        assert!(!ready("16px", "one\ntwo"));
        // The same line fits until its glyph texture outgrows the portable limit.
        let line = "m".repeat(60);
        assert!(ready("16px", &line));
        assert!(!ready("32px", &line));
        assert!(!ready("16px", &"m".repeat(300)));
    }

    #[test]
    fn parses_safe_area_and_preserves_markup_for_compositing() {
        let actions = vec!["begin".to_owned()];
        let source = b"<style>.bleed{background:#123}</style><div class='bleed' style='position:absolute;inset:0'></div><section data-safe-area><button data-action='begin' style='position:absolute;right:24px;bottom:24px;width:80px;height:48px'>Begin</button></section>";
        let document = HudDocument::parse(source, &actions).unwrap();
        assert_eq!(document.element_count(), 4);
        assert!(
            matches!(&document.children[0], HudMarkupNode::Element(element) if element.tag == "style")
        );
        let layout = document
            .layout(Viewport {
                width: 390,
                height: 844,
                insets: [47, 0, 34, 0],
            })
            .unwrap();
        assert_eq!(layout.rect("0").unwrap().as_array(), [0., 0., 390., 844.]);
        assert_eq!(layout.rect("1").unwrap().as_array(), [0., 47., 390., 763.]);
        assert_eq!(
            layout.rect("1.0").unwrap().as_array(),
            [286., 738., 80., 48.]
        );
        assert_eq!(layout.action_at(300., 750.), Some("begin"));
    }

    #[test]
    fn rejects_unsupported_and_unsafe_markup() {
        let actions = vec!["begin".to_owned()];
        for source in [
            "<script>bad</script>",
            "<button onclick='bad'>Bad</button>",
            "<button data-action='missing'>Bad</button>",
            "<div data-safe-area><section data-safe-area></section></div>",
            "<div><span></div>",
        ] {
            assert!(
                HudDocument::parse(source.as_bytes(), &actions).is_err(),
                "{source}"
            );
        }
    }

    #[test]
    fn parses_engine_owned_sample_huds() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        for area in ["samples", "fixtures"] {
            for project in fs::read_dir(root.join(area)).unwrap() {
                let project = project.unwrap().path();
                let manifest = project.join("game.toml");
                if !manifest.exists() {
                    continue;
                }
                let manifest: toml::Value =
                    toml::from_str(&fs::read_to_string(manifest).unwrap()).unwrap();
                let actions: Vec<String> = manifest["actions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|action| action.as_str().unwrap().to_owned())
                    .collect();
                for file in fs::read_dir(&project).unwrap() {
                    let file = file.unwrap().path();
                    if file
                        .extension()
                        .is_some_and(|extension| extension == "html")
                    {
                        HudDocument::parse(&fs::read(&file).unwrap(), &actions)
                            .unwrap_or_else(|error| panic!("{}: {error:#}", file.display()));
                    }
                }
            }
        }
    }
}
