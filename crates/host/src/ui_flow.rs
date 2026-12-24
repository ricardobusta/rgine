//! Layout of HUDs that use normal flow, flex and grid. Native players and
//! captures draw them from the same HTML and CSS that a browser shows. HUDs
//! made only of positioned boxes keep the simpler path in [`crate::ui_layout`],
//! which the web canvas shares.
use crate::{
    ui_css::{
        Align, Auto, Child, Computed, Display, Element, Generated, Glow, Gradient, GradientShape,
        LineHeight, Placement, Position, Screen, Sheet, Shown, Size, Track, elements,
    },
    ui_font,
    ui_html::{HudMarkupNode, OPEN_CONTROLS},
    ui_layout::{
        HeldControl, HudControl, HudLayout, HudRect, PlacedHudNode, bound_runs, bound_text,
        state_truthy,
    },
    ui_shape::{FontSet, Glyph, Shaper, has_rtl},
};
use anyhow::{Context, Result, ensure};
use rgine_runtime::{HudValues, InputMapper, Localization, TextDirection, Viewport};
use std::{
    collections::BTreeMap,
    rc::Rc,
    sync::{Arc, Mutex, PoisonError},
};
use taffy::{AvailableSpace, NodeId, TaffyTree};
use unicode_bidi::{BidiInfo, Level};

/// `x' = a x + c y + e` and `y' = b x + d y + f`.
pub type Matrix = [f32; 6];
const IDENTITY: Matrix = [1., 0., 0., 1., 0., 0.];

/// One thing to draw, in painting order. Colours are sRGB without
/// premultiplied alpha, and lengths are physical pixels before `matrix`.
#[derive(Clone, Debug, PartialEq)]
pub struct Paint {
    pub matrix: Matrix,
    pub opacity: f32,
    pub shape: Shape,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Box(BoxShape),
    Shadow {
        /// The box that casts the shadow. Nothing is drawn under it.
        rect: HudRect,
        radius: f32,
        glow: Glow,
    },
    Text(TextRun),
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoxShape {
    pub rect: HudRect,
    pub radius: f32,
    /// Top, right, bottom and left.
    pub border: [f32; 4],
    pub border_color: [f32; 4],
    pub fill: Fill,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fill {
    Color([f32; 4]),
    Gradient {
        shape: GradientLine,
        /// Colours and ascending positions from 0 to 1.
        stops: Vec<([f32; 4], f32)>,
    },
    /// A project image stretched over the box inside its border.
    Image {
        asset: String,
        pixelated: bool,
    },
}

/// Where a gradient is at 0 and 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GradientLine {
    /// The position of a point is `(point - start) · direction`.
    Linear {
        start: [f32; 2],
        direction: [f32; 2],
    },
    /// The position is the distance from the centre in units of the radii.
    Radial { center: [f32; 2], radii: [f32; 2] },
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextRun {
    pub size: f32,
    /// Extra stem width that makes the regular font bold.
    pub bold: f32,
    pub italic: bool,
    pub color: [f32; 4],
    /// The first is on top.
    pub shadows: Vec<Glow>,
    /// The words in reading order.
    pub text: String,
    pub fonts: Arc<FontSet>,
    /// Glyphs with their pen positions on the baseline.
    pub glyphs: Vec<Glyph>,
}

/// What the scene shows in an element now.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub hidden: bool,
    /// The button of the selected language.
    pub pressed: bool,
    /// See [`Shown::contact`].
    pub contact: Option<HeldControl>,
    /// Replaces the content of the element.
    pub text: Option<String>,
}

/// Where a HUD reads its state from.
#[derive(Clone, Copy, Default)]
pub(crate) struct Source<'a> {
    pub state: Option<HudValues<'a>>,
    pub localization: Option<&'a Localization>,
    pub selected: Option<&'a str>,
    pub inputs: Option<&'a InputMapper>,
    /// Held controls by node ID, with the offset of a stick's knob.
    pub contacts: Option<&'a BTreeMap<String, HeldControl>>,
}

impl Source<'_> {
    fn locale<'a>(&'a self, localization: &'a Localization) -> &'a str {
        self.selected
            .filter(|tag| localization.locales.contains_key(*tag))
            .unwrap_or(&localization.default)
    }

    fn rtl(&self) -> bool {
        self.localization.is_some_and(|localization| {
            let locale = localization.locales.get(self.locale(localization));
            locale.is_some_and(|locale| matches!(locale.direction, TextDirection::Rtl))
        })
    }

    fn read(&self, element: &Element) -> Result<State> {
        let attribute = |name: &str| element.attributes.get(name);
        let contacts = self.contacts.filter(|_| !element.id.is_empty());
        let mut state = State {
            contact: contacts.and_then(|contacts| contacts.get(&element.id).copied()),
            ..Default::default()
        };
        if let Some(localization) = self.localization {
            let selected = self.locale(localization);
            state.pressed = attribute("data-locale").is_some_and(|tag| tag == selected);
            if let Some(key) = attribute("data-l10n") {
                let message = [selected, &localization.fallback]
                    .iter()
                    .find_map(|tag| localization.locales.get(*tag)?.messages.get(key));
                let missing = || format!("missing HUD localization key {key}");
                state.text = Some(message.with_context(missing)?.clone());
            }
        } else {
            ensure!(
                attribute("data-l10n").is_none() || self.state.is_none(),
                "HUD localization catalog is missing"
            );
        }
        // Later sources win, in the order of the web player.
        if let Some(values) = self.state {
            if let Some(key) = attribute("data-visible") {
                state.hidden = !state_truthy(values.get(key));
            }
            if let Some(key) = attribute("data-bind") {
                let value = values.get(key);
                let text = bound_runs(value).map(|(text, _)| text);
                state.text = Some(text.unwrap_or_else(|| bound_text(value)));
            }
            if attribute("data-service-diagnostic").is_some() {
                state.text = Some(values.callback().unwrap_or_default());
            }
            if attribute("data-presentation").is_some() {
                state.text = Some(values.cue().unwrap_or_default().to_owned());
            }
        }
        if let Some(control) = attribute("data-prompt") {
            let player = attribute("data-player").and_then(|player| player.parse().ok());
            let prompt = self
                .inputs
                .and_then(|inputs| inputs.prompt(player.unwrap_or(1), control));
            state.text = Some(prompt.unwrap_or_default());
        }
        Ok(state)
    }
}

#[derive(Debug)]
pub(crate) struct Flow {
    elements: Vec<Element>,
    sheet: Sheet,
    /// The last layout, because most frames change nothing in the HUD.
    last: Mutex<Option<(Screen, Vec<State>, HudLayout)>>,
}

impl Clone for Flow {
    fn clone(&self) -> Self {
        Self {
            elements: self.elements.clone(),
            sheet: self.sheet.clone(),
            last: Mutex::default(),
        }
    }
}

impl PartialEq for Flow {
    fn eq(&self, other: &Self) -> bool {
        self.elements == other.elements && self.sheet == other.sheet
    }
}

impl Flow {
    pub fn new(markup: &[HudMarkupNode]) -> Result<Self> {
        fn sources<'a>(markup: &'a [HudMarkupNode], output: &mut Vec<&'a str>) {
            for node in markup {
                let HudMarkupNode::Element(element) = node else {
                    continue;
                };
                if element.tag != "style" {
                    sources(&element.children, output);
                } else if let Some(HudMarkupNode::Text(source)) = element.children.first() {
                    output.push(source);
                }
            }
        }
        let mut styles = Vec::new();
        sources(markup, &mut styles);
        let styles: Vec<_> = styles
            .into_iter()
            .map(crate::ui_html::strip_css_comments)
            .collect();
        let elements = elements(markup);
        for name in ["data-opacity", "data-reference", "data-shift"] {
            ensure!(
                !elements
                    .iter()
                    .any(|element| element.attributes.contains_key(name)),
                "{name} needs a HUD made only of positioned boxes and supported CSS"
            );
        }
        Ok(Self {
            elements,
            sheet: Sheet::parse(styles.iter().map(String::as_str))?,
            last: Mutex::default(),
        })
    }

    pub fn problems(&self) -> Vec<String> {
        self.sheet.problems(&self.elements)
    }

    pub fn layout(
        &self,
        viewport: Viewport,
        scale: f32,
        source: &Source<'_>,
        fonts: &Arc<FontSet>,
    ) -> Result<HudLayout> {
        ensure!(
            scale.is_finite() && (0.25..=16.).contains(&scale),
            "invalid HUD display scale"
        );
        let [top, right, bottom, left] = viewport.insets;
        ensure!(
            top.saturating_add(bottom) < viewport.height
                && left.saturating_add(right) < viewport.width,
            "invalid safe area"
        );
        let screen = Screen {
            viewport,
            scale,
            touch: cfg!(any(target_os = "android", target_os = "ios")),
            rtl: source.rtl(),
        };
        let states = self.elements.iter().map(|element| source.read(element));
        let states: Vec<_> = states.collect::<Result<_>>()?;
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((old_screen, old_states, layout)) = last.as_ref()
            && *old_screen == screen
            && *old_states == states
        {
            return Ok(layout.clone());
        }
        let shown: Vec<_> = self
            .elements
            .iter()
            .zip(&states)
            .map(|(element, state)| Shown {
                hidden: state.hidden,
                pressed: state.pressed,
                contact: state.contact,
                empty: match &state.text {
                    Some(text) => text.is_empty(),
                    None => element.children.is_empty(),
                },
            })
            .collect();
        let shaper = Shaper::new(fonts);
        let mut builder = Builder {
            shaper: &shaper,
            elements: &self.elements,
            sheet: &self.sheet,
            states: &states,
            shown: &shown,
            screen: &screen,
            tree: TaffyTree::new(),
            boxes: Vec::new(),
        };
        // Boxes snap to pixels when they are drawn, as in browsers.
        builder.tree.disable_rounding();
        let mut output = HudLayout::default();
        let root =
            Rc::new(builder.style(0, None, None).unwrap_or_else(|| {
                unreachable!("the page always has a style for its main element")
            }));
        if root.display != Display::None {
            let node = builder.element(0, &root)?;
            let size = [viewport.width as f32, viewport.height as f32];
            let mut style = builder.tree.style(node)?.clone();
            style.position = taffy::Position::Relative;
            style.inset = taffy::Rect::auto();
            style.size = taffy::Size {
                width: taffy::Dimension::length(size[0]),
                height: taffy::Dimension::length(size[1]),
            };
            style.box_sizing = taffy::BoxSizing::BorderBox;
            builder.tree.set_style(node, style)?;
            builder.compute(node, size.map(AvailableSpace::Definite))?;
            let mut painter = Painter {
                builder: &builder,
                paint: Vec::new(),
                nodes: Vec::new(),
            };
            painter.paint(node, [0.; 2], IDENTITY, 1.)?;
            output.paint = Arc::new(painter.paint);
            output.nodes = painter.nodes;
        }
        *last = Some((screen, states, output.clone()));
        Ok(output)
    }
}

/// A box in the layout tree. Its index is the context of its node.
struct LayoutBox {
    element: Option<usize>,
    style: Rc<Computed>,
    text: Option<Paragraph>,
}

struct Builder<'a> {
    shaper: &'a Shaper<'a>,
    elements: &'a [Element],
    sheet: &'a Sheet,
    states: &'a [State],
    shown: &'a [Shown],
    screen: &'a Screen,
    tree: TaffyTree<usize>,
    boxes: Vec<LayoutBox>,
}

/// Content of a box in document order.
enum Item {
    Inline(Piece),
    Box(NodeId),
}

fn length(size: Size) -> taffy::LengthPercentage {
    // Percentages and pixels do not mix outside insets.
    if size.fraction == 0. {
        taffy::LengthPercentage::length(size.px)
    } else {
        taffy::LengthPercentage::percent(size.fraction)
    }
}

fn length_or_auto(size: Auto) -> taffy::LengthPercentageAuto {
    match size {
        None => taffy::LengthPercentageAuto::auto(),
        Some(size) if size.fraction == 0. => taffy::LengthPercentageAuto::length(size.px),
        Some(size) => taffy::LengthPercentageAuto::percent(size.fraction),
    }
}

fn dimension(size: Auto) -> taffy::Dimension {
    match size {
        None => taffy::Dimension::auto(),
        Some(size) if size.fraction == 0. => taffy::Dimension::length(size.px),
        Some(size) => taffy::Dimension::percent(size.fraction),
    }
}

fn track(track: &Track) -> taffy::TrackSizingFunction {
    use taffy::prelude::{FromFr, FromLength, TaffyAuto, minmax};
    match *track {
        Track::Auto => TaffyAuto::AUTO,
        Track::Fixed(size) => length(size).into(),
        Track::Fraction {
            min_content: true,
            fr,
        } => FromFr::from_fr(fr),
        Track::Fraction { fr, .. } => minmax(
            taffy::MinTrackSizingFunction::from_length(0.),
            taffy::MaxTrackSizingFunction::from_fr(fr),
        ),
    }
}

fn grid_lines([start, end]: [Placement; 2]) -> taffy::Line<taffy::GridPlacement> {
    use taffy::prelude::{TaffyAuto, TaffyGridLine, TaffyGridSpan};
    let line = |placement| match placement {
        Placement::Auto => taffy::GridPlacement::AUTO,
        Placement::Line(line) => taffy::GridPlacement::from_line_index(line),
        Placement::Span(count) => taffy::GridPlacement::from_span(count),
    };
    taffy::Line {
        start: line(start),
        end: line(end),
    }
}

fn layout_style(style: &Computed, button: bool) -> taffy::Style {
    let rect = |[top, right, bottom, left]: [Auto; 4]| taffy::Rect {
        left: length_or_auto(left),
        right: length_or_auto(right),
        top: length_or_auto(top),
        bottom: length_or_auto(bottom),
    };
    let mut margin = style.margin;
    // `calc(50% + 19px)` in an inset is a percentage and a margin.
    if matches!(style.position, Position::Absolute | Position::Fixed) {
        for (margin, inset) in margin.iter_mut().zip(style.inset) {
            if let (Some(margin), Some(inset)) = (margin, inset)
                && inset.fraction != 0.
            {
                margin.px += inset.px;
            }
        }
    }
    let [top, right, bottom, left] = style.padding.map(length);
    let border = style.border.map(taffy::LengthPercentage::length);
    let mut result = taffy::Style {
        direction: if style.rtl {
            taffy::Direction::Rtl
        } else {
            taffy::Direction::Ltr
        },
        display: match style.display {
            Display::None => taffy::Display::None,
            Display::Block | Display::Inline => taffy::Display::Block,
            Display::Flex => taffy::Display::Flex,
            Display::Grid => taffy::Display::Grid,
        },
        position: match style.position {
            // A moved box also contains its positioned descendants.
            Position::Static if style.translate == [Size::default(); 2] && style.rotate == 0. => {
                taffy::Position::Static
            }
            Position::Static => taffy::Position::Relative,
            Position::Relative => taffy::Position::Relative,
            Position::Absolute => taffy::Position::Absolute,
            Position::Fixed => taffy::Position::Fixed,
        },
        inset: if style.position == Position::Static {
            taffy::Rect::auto()
        } else {
            rect(style.inset)
        },
        margin: rect(margin),
        padding: taffy::Rect {
            left,
            right,
            top,
            bottom,
        },
        border: taffy::Rect {
            left: border[3],
            right: border[1],
            top: border[0],
            bottom: border[2],
        },
        size: taffy::Size {
            width: dimension(style.size[0]),
            height: dimension(style.size[1]),
        },
        min_size: taffy::Size {
            width: length_or_auto(style.min[0]),
            height: length_or_auto(style.min[1]),
        },
        max_size: taffy::Size {
            width: length_or_auto(style.max[0]),
            height: length_or_auto(style.max[1]),
        },
        aspect_ratio: style.aspect,
        box_sizing: if style.border_box {
            taffy::BoxSizing::BorderBox
        } else {
            taffy::BoxSizing::ContentBox
        },
        flex_direction: match (style.column, style.reverse) {
            (false, false) => taffy::FlexDirection::Row,
            (false, true) => taffy::FlexDirection::RowReverse,
            (true, false) => taffy::FlexDirection::Column,
            (true, true) => taffy::FlexDirection::ColumnReverse,
        },
        flex_wrap: if style.flex_wrap {
            taffy::FlexWrap::Wrap
        } else {
            taffy::FlexWrap::NoWrap
        },
        flex_grow: style.grow,
        flex_shrink: style.shrink,
        flex_basis: dimension(style.basis),
        gap: taffy::Size {
            width: length(style.gap[1]),
            height: length(style.gap[0]),
        },
        align_items: style.align_items.unwrap_or_default(),
        align_self: style.align_self,
        justify_items: style.justify_items.unwrap_or_default(),
        justify_self: style.justify_self,
        align_content: style.align_content.unwrap_or_default(),
        justify_content: style.justify_content.unwrap_or_default(),
        grid_template_columns: style.columns.iter().map(|t| track(t).into()).collect(),
        grid_template_rows: style.rows.iter().map(|t| track(t).into()).collect(),
        grid_auto_flow: if style.flow_column {
            taffy::GridAutoFlow::Column
        } else {
            taffy::GridAutoFlow::Row
        },
        grid_column: grid_lines(style.grid_column),
        grid_row: grid_lines(style.grid_row),
        ..Default::default()
    };
    if button && style.display == Display::Block {
        // A button centres its content when it is taller than that content.
        result.display = taffy::Display::Flex;
        result.flex_direction = taffy::FlexDirection::Column;
        result.justify_content = taffy::JustifyContent::CENTER;
    }
    result
}

impl Builder<'_> {
    fn style(
        &self,
        element: usize,
        generated: Option<Generated>,
        parent: Option<&Computed>,
    ) -> Option<Computed> {
        self.sheet.compute(
            self.elements,
            self.shown,
            element,
            generated,
            parent,
            self.screen,
        )
    }

    fn leaf(&mut self, paragraph: Paragraph, style: Rc<Computed>) -> Result<NodeId> {
        let context = self.boxes.len();
        self.boxes.push(LayoutBox {
            element: None,
            style,
            text: Some(paragraph),
        });
        let style = taffy::Style {
            display: taffy::Display::Block,
            ..Default::default()
        };
        Ok(self.tree.new_leaf_with_context(style, context)?)
    }

    /// Lay out an element as a block-level box.
    fn element(&mut self, element: usize, style: &Rc<Computed>) -> Result<NodeId> {
        let blocks = matches!(style.display, Display::Flex | Display::Grid);
        let mut items = Vec::new();
        self.content(element, style, blocks, &mut items)?;
        let button = self.elements[element].tag == "button";
        self.container(items, Some(element), style, button)
    }

    fn container(
        &mut self,
        items: Vec<Item>,
        element: Option<usize>,
        style: &Rc<Computed>,
        button: bool,
    ) -> Result<NodeId> {
        // Text next to a block-level box gets an anonymous box of its own.
        let mut children = Vec::new();
        let mut pieces = Vec::new();
        for item in items {
            match item {
                Item::Inline(piece) => pieces.push(piece),
                Item::Box(node) => {
                    // A positioned box does not interrupt the text around it.
                    if self.tree.style(node)?.position.is_out_of_flow() {
                        children.push(node);
                        continue;
                    }
                    if let Some(text) =
                        Paragraph::new(std::mem::take(&mut pieces), style, self.shaper)
                    {
                        children.push(self.leaf(text, Rc::clone(style))?);
                    }
                    children.push(node);
                }
            }
        }
        if let Some(text) = Paragraph::new(pieces, style, self.shaper) {
            children.push(self.leaf(text, Rc::clone(style))?);
        }
        let node = self
            .tree
            .new_with_children(layout_style(style, button), &children)?;
        let context = self.boxes.len();
        self.boxes.push(LayoutBox {
            element,
            style: Rc::clone(style),
            text: None,
        });
        self.tree.set_node_context(node, Some(context))?;
        Ok(node)
    }

    /// Collect the boxes and text inside an element. `blocks` turns every
    /// child into a box, as flex and grid containers do.
    fn content(
        &mut self,
        element: usize,
        style: &Rc<Computed>,
        blocks: bool,
        items: &mut Vec<Item>,
    ) -> Result<()> {
        self.generated(element, Generated::Before, style, blocks, items)?;
        if let Some(text) = &self.states[element].text {
            self.text(text, element, style, blocks, items)?;
        } else {
            let elements = self.elements;
            for child in &elements[element].children {
                match child {
                    Child::Text(text) => self.text(text, element, style, blocks, items)?,
                    Child::Element(child) => self.child(*child, style, blocks, items)?,
                }
            }
        }
        self.generated(element, Generated::After, style, blocks, items)
    }

    fn text(
        &mut self,
        text: &str,
        element: usize,
        style: &Rc<Computed>,
        blocks: bool,
        items: &mut Vec<Item>,
    ) -> Result<()> {
        let mut pieces = Vec::new();
        split_text(text, element, style, &mut pieces);
        if !blocks {
            items.extend(pieces.into_iter().map(Item::Inline));
        } else if let Some(paragraph) = Paragraph::new(pieces, style, self.shaper) {
            let node = self.leaf(paragraph, Rc::clone(style))?;
            items.push(Item::Box(node));
        }
        Ok(())
    }

    fn generated(
        &mut self,
        element: usize,
        kind: Generated,
        parent: &Rc<Computed>,
        blocks: bool,
        items: &mut Vec<Item>,
    ) -> Result<()> {
        let Some(style) = self.style(element, Some(kind), Some(parent)) else {
            return Ok(());
        };
        let style = Rc::new(style);
        let mut pieces = Vec::new();
        split_text(&style.content, element, &style, &mut pieces);
        let inner = pieces.into_iter().map(Item::Inline).collect();
        self.place(style, blocks, items, |builder, style| {
            builder.container(inner, None, style, false)
        })
    }

    fn child(
        &mut self,
        element: usize,
        parent: &Rc<Computed>,
        blocks: bool,
        items: &mut Vec<Item>,
    ) -> Result<()> {
        if self.elements[element].tag == "br" {
            if !blocks {
                items.push(Item::Inline(Piece::Break));
            }
            return Ok(());
        }
        let Some(style) = self.style(element, None, Some(parent)) else {
            return Ok(());
        };
        let style = Rc::new(style);
        if style.display == Display::Inline
            && !blocks
            && matches!(style.position, Position::Static | Position::Relative)
        {
            let edge = |side: usize| {
                let size = |size: Size| size.of(0.);
                style.margin[side].map_or(0., size) + style.border[side] + size(style.padding[side])
            };
            items.push(Item::Inline(Piece::Edge {
                element,
                style: Rc::clone(&style),
                open: true,
                width: edge(if style.rtl { 1 } else { 3 }),
            }));
            self.content(element, &style, false, items)?;
            items.push(Item::Inline(Piece::Edge {
                element,
                width: edge(if style.rtl { 3 } else { 1 }),
                style,
                open: false,
            }));
            return Ok(());
        }
        self.place(style, blocks, items, |builder, style| {
            builder.element(element, style)
        })
    }

    /// Add a box to its parent's content, in the text if it is inline.
    fn place(
        &mut self,
        style: Rc<Computed>,
        blocks: bool,
        items: &mut Vec<Item>,
        build: impl FnOnce(&mut Self, &Rc<Computed>) -> Result<NodeId>,
    ) -> Result<()> {
        if style.display == Display::None {
            return Ok(());
        }
        let node = build(self, &style)?;
        let in_flow = matches!(style.position, Position::Static | Position::Relative);
        if blocks || !in_flow || !style.inline_level {
            items.push(Item::Box(node));
            return Ok(());
        }
        self.compute(node, [AvailableSpace::MaxContent; 2])?;
        let limit = self.screen.viewport.width as f32;
        if self.tree.layout(node)?.size.width > limit {
            self.compute(
                node,
                [AvailableSpace::Definite(limit), AvailableSpace::MaxContent],
            )?;
        }
        let layout = self.tree.layout(node)?;
        let size = [layout.size.width, layout.size.height];
        let margin = layout.margin;
        let baseline = self.baseline(node)?.unwrap_or(size[1] + margin.bottom);
        items.push(Item::Inline(Piece::Atomic {
            node,
            margin: [margin.top, margin.right, margin.bottom, margin.left],
            size,
            baseline,
        }));
        Ok(())
    }

    fn compute(&mut self, node: NodeId, [width, height]: [AvailableSpace; 2]) -> Result<()> {
        let boxes = &self.boxes;
        self.tree.compute_layout_with_measure(
            node,
            taffy::Size { width, height },
            |inputs, _, context, style| {
                taffy::compute_leaf_layout(
                    inputs,
                    style,
                    |_, _| 0.,
                    |known, available| {
                        let text = context.and_then(|index| boxes[*index].text.as_ref());
                        let Some(text) = text else {
                            return taffy::Size::ZERO;
                        };
                        let limit = known.width.unwrap_or(match available.width {
                            AvailableSpace::Definite(width) => width,
                            AvailableSpace::MinContent => 0.,
                            AvailableSpace::MaxContent => f32::INFINITY,
                        });
                        let lines = text.lines(limit);
                        let mut width =
                            lines.iter().fold(0f32, |width, line| width.max(line.width));
                        // Wrapped text takes all the width it was offered.
                        if lines.len() > text.breaks + 1 && limit.is_finite() {
                            width = width.max(limit);
                        }
                        taffy::Size {
                            width: known.width.unwrap_or(width),
                            height: known
                                .height
                                .unwrap_or_else(|| lines.iter().map(Line::height).sum()),
                        }
                    },
                )
            },
        )?;
        Ok(())
    }

    /// Distance from the top of a box to its first line of text.
    fn baseline(&self, node: NodeId) -> Result<Option<f32>> {
        if let Some(index) = self.tree.get_node_context(node)
            && let Some(text) = &self.boxes[*index].text
        {
            let lines = text.lines(self.tree.layout(node)?.size.width);
            return Ok(lines.first().map(|line| line.ascent));
        }
        for child in self.tree.children(node)? {
            if !self.tree.style(child)?.position.is_out_of_flow()
                && let Some(baseline) = self.baseline(child)?
            {
                return Ok(Some(self.tree.layout(child)?.location.y + baseline));
            }
        }
        Ok(None)
    }
}

// Text.

#[derive(Clone, Debug)]
enum Piece {
    /// Characters that stay together, with glyphs from the left end.
    Word {
        element: usize,
        style: Rc<Computed>,
        text: String,
        glyphs: Vec<Glyph>,
        width: f32,
        /// A line can break before it even without a space.
        breaks: bool,
    },
    Space {
        style: Rc<Computed>,
        width: f32,
    },
    /// The start or end of an inline element, with the margin, border and
    /// padding on that side.
    Edge {
        element: usize,
        style: Rc<Computed>,
        open: bool,
        width: f32,
    },
    /// A box in a line of text.
    Atomic {
        node: NodeId,
        margin: [f32; 4],
        size: [f32; 2],
        baseline: f32,
    },
    Break,
}

impl Piece {
    fn width(&self) -> f32 {
        match self {
            Self::Word { width, .. } | Self::Space { width, .. } | Self::Edge { width, .. } => {
                *width
            }
            Self::Atomic { margin, size, .. } => margin[3] + size[0] + margin[1],
            Self::Break => 0.,
        }
    }

    /// Fill in the glyphs and the width of a text.
    fn shape(&mut self, rtl: bool, shaper: &Shaper<'_>) {
        match self {
            Self::Word {
                style,
                text,
                glyphs,
                width,
                ..
            } => {
                let size = style.font_size.max(0.01);
                let mut parts = shaper.split(text);
                if rtl {
                    parts.reverse();
                }
                for (range, face) in parts {
                    let (part, advance) =
                        shaper.shape(&text[range], face, rtl, size, style.letter_spacing);
                    glyphs.extend(part.into_iter().map(|mut glyph| {
                        glyph.at[0] += *width;
                        glyph
                    }));
                    *width += advance;
                }
            }
            Self::Space { style, width } => {
                let size = style.font_size.max(0.01);
                *width = shaper.shape(" ", 0, false, size, style.letter_spacing).1;
            }
            Self::Edge { .. } | Self::Atomic { .. } | Self::Break => {}
        }
    }

    /// Whether it makes its line exist.
    fn visible(&self) -> bool {
        match self {
            Self::Word { .. } | Self::Atomic { .. } => true,
            Self::Edge { width, .. } => *width != 0.,
            Self::Space { .. } | Self::Break => false,
        }
    }
}

/// Extra stem width of a synthetic bold, as Chrome draws it.
fn boldness(style: &Computed) -> f32 {
    let part = ((style.font_size - 9.) / 27.).clamp(0., 1.);
    let stem = style.font_size * (1. / 24. + part * (1. / 32. - 1. / 24.));
    if style.weight >= 600 { stem } else { 0. }
}

/// Scripts that break between any two characters.
fn breaks_anywhere(character: char) -> bool {
    matches!(character, '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}' | '\u{20000}'..='\u{3ffff}')
}

/// Punctuation that no line starts with.
fn closes(character: char) -> bool {
    "、。，．・：；？！ゝゞヽヾ々〻゛゜…‥％）」』】〕〉》｝］｠〙〗、｡､･!),.:;?]}%"
        .contains(character)
}

/// Brackets that no line ends with.
fn opens(character: char) -> bool {
    "（「『【〔〈《｛［｟〘〖｢([{".contains(character)
}

/// Words are shaped later, when the order of the whole paragraph is known.
fn split_text(text: &str, element: usize, style: &Rc<Computed>, pieces: &mut Vec<Piece>) {
    let upper;
    let text = if style.uppercase {
        upper = text.to_uppercase();
        &upper
    } else {
        text
    };
    let finish = |word: &mut String, breaks, pieces: &mut Vec<Piece>| {
        if !word.is_empty() {
            pieces.push(Piece::Word {
                element,
                style: Rc::clone(style),
                text: std::mem::take(word),
                glyphs: Vec::new(),
                width: 0.,
                breaks,
            });
        }
    };
    let mut word = String::new();
    // Whether the word can start a line.
    let mut breaks = false;
    for character in text.chars() {
        if character.is_ascii_whitespace() {
            finish(&mut word, breaks, pieces);
            breaks = false;
            pieces.push(Piece::Space {
                style: Rc::clone(style),
                width: 0.,
            });
            continue;
        }
        if let Some(last) = word.chars().last()
            && (breaks_anywhere(character) || breaks_anywhere(last))
            && !closes(character)
            && !opens(last)
        {
            finish(&mut word, breaks, pieces);
            breaks = true;
        } else if word.is_empty() && breaks_anywhere(character) && !closes(character) {
            breaks = true;
        }
        word.push(character);
    }
    finish(&mut word, breaks, pieces);
}

/// The direction of each piece of a paragraph, as the level of nesting that
/// Unicode gives it. Odd levels run from right to left. Words split where the
/// direction changes. No levels when the whole paragraph runs left to right.
fn directions(pieces: &mut Vec<Piece>, rtl: bool) -> Vec<Level> {
    let turns = |piece: &Piece| matches!(piece, Piece::Word { text, .. } if has_rtl(text));
    if !rtl && !pieces.iter().any(turns) {
        return Vec::new();
    }
    let base = if rtl { Level::rtl() } else { Level::ltr() };
    let mut text = String::new();
    for piece in pieces.iter() {
        match piece {
            Piece::Word { text: word, .. } => text.push_str(word),
            Piece::Space { .. } => text.push(' '),
            Piece::Atomic { .. } => text.push('\u{fffc}'),
            Piece::Break => text.push('\n'),
            Piece::Edge { .. } => {}
        }
    }
    let all = BidiInfo::new(&text, Some(base)).levels;
    let mut levels: Vec<Option<Level>> = Vec::with_capacity(pieces.len());
    let mut split = Vec::with_capacity(pieces.len());
    let mut at = 0;
    for piece in pieces.drain(..) {
        let length = match &piece {
            Piece::Word { text, .. } => text.len(),
            Piece::Space { .. } | Piece::Break => 1,
            Piece::Atomic { .. } => '\u{fffc}'.len_utf8(),
            Piece::Edge { .. } => 0,
        };
        let own = &all[at..at + length];
        at += length;
        let Piece::Word {
            element,
            style,
            text,
            breaks,
            ..
        } = piece
        else {
            levels.push(own.first().copied());
            split.push(piece);
            continue;
        };
        let mut start = 0;
        for part in own.chunk_by(|a, b| a == b) {
            levels.push(Some(part[0]));
            split.push(Piece::Word {
                element,
                style: Rc::clone(&style),
                text: text[start..start + part.len()].to_owned(),
                glyphs: Vec::new(),
                width: 0.,
                breaks: breaks && start == 0,
            });
            start += part.len();
        }
    }
    *pieces = split;
    // An edge stays between the texts beside it.
    let before = levels.iter().scan(base, |last, level| {
        *last = level.unwrap_or(*last);
        Some(*last)
    });
    let before: Vec<_> = before.collect();
    let mut after = base;
    let mut output = vec![base; levels.len()];
    for (index, level) in levels.iter().enumerate().rev() {
        after = level.unwrap_or(after);
        output[index] = level.unwrap_or(before[index].min(after));
    }
    output
}

/// Text and inline boxes that share lines.
#[derive(Clone, Debug)]
struct Paragraph {
    pieces: Vec<Piece>,
    /// Baseline and depth of an empty line.
    strut: [f32; 2],
    /// Lines that the author ends.
    breaks: usize,
    /// See [`directions`].
    levels: Vec<Level>,
    rtl: bool,
}

#[derive(Debug, Default)]
struct Line {
    /// Piece index and left edge.
    pieces: Vec<(usize, f32)>,
    width: f32,
    ascent: f32,
    descent: f32,
}

impl Line {
    fn height(&self) -> f32 {
        self.ascent + self.descent
    }
}

/// Space above and below the baseline that a font asks for in a line.
fn extents(style: &Computed) -> [f32; 2] {
    let [ascent, descent] = ui_font::extents(style.font_size);
    let height = match style.line_height {
        LineHeight::Normal => ascent + descent,
        LineHeight::Factor(factor) => factor * style.font_size,
        LineHeight::Px(height) => height,
    };
    let leading = (height - ascent - descent) / 2.;
    [ascent + leading, descent + leading]
}

impl Paragraph {
    /// Collapse white space. `None` when nothing is left to draw.
    fn new(pieces: Vec<Piece>, style: &Computed, shaper: &Shaper<'_>) -> Option<Self> {
        let mut kept: Vec<Piece> = Vec::with_capacity(pieces.len());
        let mut after_space = true;
        for piece in pieces {
            match &piece {
                Piece::Space { .. } if after_space => continue,
                Piece::Space { .. } | Piece::Break => after_space = true,
                Piece::Edge { .. } => {}
                Piece::Word { .. } | Piece::Atomic { .. } => after_space = false,
            }
            kept.push(piece);
        }
        let visible = |piece: &Piece| piece.visible() || matches!(piece, Piece::Break);
        let visible = kept.iter().any(visible);
        let breaks = kept
            .iter()
            .filter(|piece| matches!(piece, Piece::Break))
            .count();
        if !visible {
            return None;
        }
        let levels = directions(&mut kept, style.rtl);
        for (index, piece) in kept.iter_mut().enumerate() {
            piece.shape(levels.get(index).is_some_and(Level::is_rtl), shaper);
        }
        Some(Self {
            pieces: kept,
            breaks,
            strut: extents(style),
            levels,
            rtl: style.rtl,
        })
    }

    /// Put the pieces of a finished line in the order that they are seen.
    /// They stay in reading order in the list and only change their place.
    fn reorder(&self, line: &mut Line) {
        let visible = |(index, _): &(usize, f32)| self.pieces[*index].visible();
        let end = line.pieces.iter().rposition(visible).map_or(0, |at| at + 1);
        let (shown, spaces) = line.pieces.split_at_mut(end);
        let levels: Vec<_> = shown.iter().map(|(index, _)| self.levels[*index]).collect();
        let mut pen = 0.;
        for at in BidiInfo::reorder_visual(&levels) {
            shown[at].1 = pen;
            pen += self.pieces[shown[at].0].width();
        }
        // Spaces at the end of a line take no room.
        for (_, place) in spaces {
            *place = if self.rtl { 0. } else { pen };
        }
    }

    /// Fill lines up to `limit`. A word that is too long keeps its own line.
    fn lines(&self, limit: f32) -> Vec<Line> {
        let mut lines = vec![Line::default()];
        let mut pen = 0.;
        // Where the current line can break: pieces before, and their width.
        let mut chance: Option<usize> = None;
        for (index, piece) in self.pieces.iter().enumerate() {
            let line = lines.last_mut().expect("a line always exists");
            match piece {
                Piece::Break => {
                    line.pieces.push((index, pen));
                    lines.push(Line::default());
                    (pen, chance) = (0., None);
                    continue;
                }
                Piece::Space { style, width } => {
                    if line
                        .pieces
                        .iter()
                        .all(|(i, _)| matches!(self.pieces[*i], Piece::Edge { .. }))
                    {
                        continue;
                    }
                    line.pieces.push((index, pen));
                    pen += width;
                    if style.wrap {
                        chance = Some(line.pieces.len());
                    }
                    continue;
                }
                Piece::Word { breaks: true, .. } | Piece::Atomic { .. }
                    if !line.pieces.is_empty() =>
                {
                    // Keep the opening edge with its content.
                    let edges = line.pieces.iter().rev().take_while(|(i, _)| {
                        matches!(self.pieces[*i], Piece::Edge { open: true, .. })
                    });
                    let at = line.pieces.len() - edges.count();
                    let wraps = match piece {
                        Piece::Word { style, .. } => style.wrap,
                        _ => true,
                    };
                    if at > 0 && wraps {
                        chance = Some(at);
                    }
                }
                _ => {}
            }
            let width = piece.width();
            if width > 0.
                && pen + width > limit + 0.05
                && let Some(at) = chance.take()
            {
                let mut moved = line.pieces.split_off(at);
                let origin = moved.first().map_or(pen, |piece| piece.1);
                for piece in &mut moved {
                    piece.1 -= origin;
                }
                pen -= origin;
                lines.push(Line {
                    pieces: moved,
                    ..Default::default()
                });
            }
            let line = lines.last_mut().expect("a line always exists");
            line.pieces.push((index, pen));
            pen += width;
            if let Piece::Atomic { .. } = piece {
                chance = Some(line.pieces.len());
            }
        }
        // A break at the end does not open another line.
        let empty = |line: &Line| line.pieces.iter().all(|(i, _)| !self.pieces[*i].visible());
        if lines.len() > 1 && lines.last().is_some_and(empty) {
            lines.pop();
        }
        for line in &mut lines {
            [line.ascent, line.descent] = self.strut;
            for &(index, x) in &line.pieces {
                let piece = &self.pieces[index];
                if piece.visible() {
                    line.width = line.width.max(x + piece.width());
                }
                let [ascent, descent] = match piece {
                    // An inline element without text also has the height of its line.
                    Piece::Word { style, .. } | Piece::Edge { style, .. } => extents(style),
                    Piece::Atomic {
                        margin,
                        size,
                        baseline,
                        ..
                    } => [margin[0] + baseline, size[1] - baseline + margin[2]],
                    _ => continue,
                };
                line.ascent = line.ascent.max(ascent);
                line.descent = line.descent.max(descent);
            }
            if !self.levels.is_empty() {
                self.reorder(line);
            }
        }
        lines
    }
}

/// A line of text on its own, for HUDs without document layout.
pub struct ShapedLine {
    pub width: f32,
    /// Glyphs from the left end, with the index of their part of the text.
    pub glyphs: Vec<(usize, Glyph)>,
}

/// Break a text into lines up to `limit`, with the glyphs of any script. The
/// parts follow each other in reading order.
pub fn shape_lines<'a>(
    parts: impl IntoIterator<Item = &'a str>,
    size: f32,
    rtl: bool,
    limit: f32,
    fonts: &Arc<FontSet>,
) -> Vec<ShapedLine> {
    let mut style = Computed::initial(&Screen {
        viewport: Viewport {
            width: 1,
            height: 1,
            insets: [0; 4],
        },
        scale: 1.,
        touch: false,
        rtl,
    });
    style.font_size = size;
    let style = Rc::new(style);
    let mut pieces = Vec::new();
    for (index, part) in parts.into_iter().enumerate() {
        for (row, text) in part.split('\n').enumerate() {
            if row > 0 {
                pieces.push(Piece::Break);
            }
            split_text(text, index, &style, &mut pieces);
        }
    }
    let Some(paragraph) = Paragraph::new(pieces, &style, &Shaper::new(fonts)) else {
        return Vec::new();
    };
    let place = |line: Line| {
        let words = line.pieces.iter().filter_map(|&(index, x)| {
            let Piece::Word {
                element, glyphs, ..
            } = &paragraph.pieces[index]
            else {
                return None;
            };
            Some(glyphs.iter().map(move |glyph| {
                let [left, y] = glyph.at;
                let at = [x + left, y];
                (*element, Glyph { at, ..*glyph })
            }))
        });
        ShapedLine {
            width: line.width,
            glyphs: words.flatten().collect(),
        }
    };
    paragraph.lines(limit).into_iter().map(place).collect()
}

// Painting.

/// The part of an inline element in one line.
struct Span {
    element: usize,
    style: Rc<Computed>,
    /// Ends of the content, from the left end of the line.
    content: Option<[f32; 2]>,
    /// Place of the opening edge, if it is in this line.
    start: Option<f32>,
    closed: bool,
}

impl Span {
    fn new(element: usize, style: &Rc<Computed>, start: Option<f32>) -> Self {
        Self {
            element,
            style: Rc::clone(style),
            content: None,
            start,
            closed: false,
        }
    }

    fn grow(spans: &mut [Self], element: usize, x: f32, width: f32) {
        if let Some(span) = spans.iter_mut().rfind(|span| span.element == element) {
            let [from, to] = span.content.unwrap_or([x, x]);
            span.content = Some([from.min(x), to.max(x + width)]);
        }
    }

    /// Ends of the painted box, without the margins.
    fn edges(&self) -> [f32; 2] {
        let style = &self.style;
        let pad = |side: usize| style.padding[side].of(0.) + style.border[side];
        // An empty element is as wide as its edges.
        let place = |start: f32| {
            let side = if style.rtl { 1 } else { 3 };
            let at = start + pad(side) + style.margin[side].map_or(0., |margin| margin.of(0.));
            [at; 2]
        };
        let [from, to] = self.content.or(self.start.map(place)).unwrap_or_default();
        let (left, right) = if style.rtl {
            (self.closed, self.start.is_some())
        } else {
            (self.start.is_some(), self.closed)
        };
        let side = |shown, side| if shown { pad(side) } else { 0. };
        [from - side(left, 3), to + side(right, 1)]
    }
}

struct Painter<'a> {
    builder: &'a Builder<'a>,
    paint: Vec<Paint>,
    nodes: Vec<PlacedHudNode>,
}

fn multiply(outer: Matrix, inner: Matrix) -> Matrix {
    let [a, b, c, d, e, f] = outer;
    let [g, h, i, j, k, l] = inner;
    [
        a * g + c * h,
        b * g + d * h,
        a * i + c * j,
        b * i + d * j,
        a * k + c * l + e,
        b * k + d * l + f,
    ]
}

/// The smallest upright rectangle around a transformed one.
fn bounds(matrix: Matrix, rect: HudRect) -> HudRect {
    let [a, b, c, d, e, f] = matrix;
    let corners = [
        [rect.x, rect.y],
        [rect.x + rect.width, rect.y],
        [rect.x, rect.y + rect.height],
        [rect.x + rect.width, rect.y + rect.height],
    ]
    .map(|[x, y]| [a * x + c * y + e, b * x + d * y + f]);
    let fold = |axis: usize, pick: fn(f32, f32) -> f32| {
        corners
            .iter()
            .map(|corner| corner[axis])
            .reduce(pick)
            .unwrap_or(0.)
    };
    let (x, y) = (fold(0, f32::min), fold(1, f32::min));
    HudRect {
        x,
        y,
        width: fold(0, f32::max) - x,
        height: fold(1, f32::max) - y,
    }
}

fn gradient(gradient: &Gradient, rect: HudRect) -> Fill {
    let size = [rect.width, rect.height];
    let (shape, length) = match gradient.shape {
        GradientShape::Linear(angle) => {
            let direction = [angle.sin(), -angle.cos()];
            let length = (size[0] * direction[0]).abs() + (size[1] * direction[1]).abs();
            let length = length.max(1e-3);
            let start = [0, 1].map(|axis| {
                [rect.x, rect.y][axis] + size[axis] / 2. - direction[axis] * length / 2.
            });
            let direction = direction.map(|part| part / length);
            (GradientLine::Linear { start, direction }, length)
        }
        GradientShape::Radial { center, circle } => {
            let far = [0, 1].map(|axis| center[axis].max(1. - center[axis]) * size[axis]);
            let radii = if circle {
                [far[0].hypot(far[1]); 2]
            } else {
                // The ellipse keeps the ratio of the farthest sides.
                far.map(|radius| radius * std::f32::consts::SQRT_2)
            }
            .map(|radius| radius.max(1e-3));
            let center = [rect.x + center[0] * size[0], rect.y + center[1] * size[1]];
            (GradientLine::Radial { center, radii }, radii[0])
        }
    };
    let count = gradient.stops.len();
    let mut places: Vec<Option<f32>> = gradient
        .stops
        .iter()
        .map(|(_, place)| place.map(|place| place.of(length) / length))
        .collect();
    places[0].get_or_insert(0.);
    places[count - 1].get_or_insert(1.);
    // Positions never go back, and missing ones are spread evenly.
    let mut last = f32::NEG_INFINITY;
    for place in places.iter_mut().flatten() {
        last = last.max(*place);
        *place = last;
    }
    let mut stops = Vec::with_capacity(count);
    let mut from = 0;
    for index in 0..count {
        let place = match places[index] {
            Some(place) => {
                from = index;
                place
            }
            None => {
                let to = (index..count)
                    .find(|at| places[*at].is_some())
                    .unwrap_or(count - 1);
                let (low, high) = (places[from].unwrap_or(0.), places[to].unwrap_or(1.));
                low + (high - low) * (index - from) as f32 / (to - from) as f32
            }
        };
        stops.push((gradient.stops[index].0, place));
    }
    Fill::Gradient { shape, stops }
}

impl Painter<'_> {
    fn push(&mut self, matrix: Matrix, opacity: f32, shape: Shape) {
        self.paint.push(Paint {
            matrix,
            opacity,
            shape,
        });
    }

    /// Add an element to the rectangles that receive input.
    fn place(&mut self, element: usize, rect: HudRect, matrix: Matrix, opacity: f32) {
        let element = &self.builder.elements[element];
        if element.id.is_empty() {
            return;
        }
        let attribute = |name: &str| element.attributes.get(name);
        let controls = attribute("data-controls").map(|_| OPEN_CONTROLS.to_owned());
        self.nodes.push(PlacedHudNode {
            action: controls.or_else(|| attribute("data-action").cloned()),
            capture: attribute("data-capture").is_some(),
            press: attribute("data-button").is_some_and(|kind| kind == "press"),
            control: HudControl::read(&element.attributes),
            opacity,
            ..PlacedHudNode::empty(element.id.clone(), bounds(matrix, rect))
        });
    }

    fn paint(
        &mut self,
        node: NodeId,
        origin: [f32; 2],
        matrix: Matrix,
        opacity: f32,
    ) -> Result<()> {
        let builder = self.builder;
        let layout = builder.tree.layout(node)?;
        let rect = HudRect {
            x: origin[0] + layout.location.x,
            y: origin[1] + layout.location.y,
            width: layout.size.width,
            height: layout.size.height,
        };
        let index = *builder
            .tree
            .get_node_context(node)
            .expect("every box has a context");
        let LayoutBox {
            element,
            style,
            text,
        } = &builder.boxes[index];
        if let Some(text) = text {
            return self.paragraph(text, style, rect, matrix, opacity);
        }
        if style.display == Display::None {
            return Ok(());
        }
        let opacity = opacity * style.opacity;
        let matrix = self.transform(style, rect, matrix);
        if style.visible {
            let attributes = element.map(|element| &builder.elements[element].attributes);
            let image = attributes.and_then(|attributes| attributes.get("data-image"));
            self.decorate(style, image, rect, matrix, opacity);
            if let Some(element) = *element {
                self.place(element, rect, matrix, opacity);
            }
        }
        let origin = [rect.x, rect.y];
        for child in builder.tree.children(node)? {
            if !builder.tree.style(child)?.position.is_out_of_flow() {
                self.paint(child, origin, matrix, opacity)?;
            }
        }
        // Positioned boxes lie over the content of the box that contains them.
        let mut positioned = builder.tree.hoisted_children(node)?.to_vec();
        positioned.sort_by_key(|child| {
            let context = builder.tree.get_node_context(*child);
            context.and_then(|context| builder.boxes[*context].element)
        });
        for child in positioned {
            self.paint(child, origin, matrix, opacity)?;
        }
        Ok(())
    }

    fn transform(&self, style: &Computed, rect: HudRect, matrix: Matrix) -> Matrix {
        let mut shift = [
            style.translate[0].of(rect.width),
            style.translate[1].of(rect.height),
        ];
        if style.rotate == 0. && style.zoom == 1. {
            shift = shift.map(f32::round);
            return multiply(matrix, [1., 0., 0., 1., shift[0], shift[1]]);
        }
        let center = [rect.x + rect.width / 2., rect.y + rect.height / 2.];
        let (sin, cos) = style.rotate.sin_cos();
        let [a, b, c, d] = [cos, sin, -sin, cos].map(|part| part * style.zoom);
        let turn = [
            a,
            b,
            c,
            d,
            center[0] + shift[0] - a * center[0] - c * center[1],
            center[1] + shift[1] - b * center[0] - d * center[1],
        ];
        multiply(matrix, turn)
    }

    /// Draw the shadows, background and border of a box on whole pixels.
    fn decorate(
        &mut self,
        style: &Computed,
        image: Option<&String>,
        rect: HudRect,
        matrix: Matrix,
        opacity: f32,
    ) {
        let rect = snap(rect);
        if rect.width <= 0. || rect.height <= 0. {
            return;
        }
        let half = rect.width.min(rect.height) / 2.;
        let radius = style.radius.of(half * 2.).clamp(0., half);
        for glow in style
            .box_shadow
            .iter()
            .rev()
            .filter(|glow| glow.color[3] > 0.)
        {
            let shape = Shape::Shadow {
                rect,
                radius,
                glow: *glow,
            };
            self.push(matrix, opacity, shape);
        }
        let mut fills = Vec::new();
        if let Some(color) = style.background.filter(|color| color[3] > 0.) {
            fills.push(Fill::Color(color));
        }
        let inside = style.padding_box(rect);
        if let Some(asset) = image {
            fills.push(Fill::Image {
                asset: asset.clone(),
                pixelated: style.pixelated,
            });
        } else {
            fills.extend(style.gradients.iter().rev().map(|g| gradient(g, inside)));
        }
        let border_color = style.border_color();
        let bordered = border_color[3] > 0. && style.border.iter().any(|width| *width > 0.);
        if fills.is_empty() && bordered {
            fills.push(Fill::Color([0.; 4]));
        }
        let last = fills.len().saturating_sub(1);
        for (index, fill) in fills.into_iter().enumerate() {
            let shape = Shape::Box(BoxShape {
                rect,
                radius,
                border: if index == last { style.border } else { [0.; 4] },
                border_color,
                fill,
            });
            self.push(matrix, opacity, shape);
        }
    }

    fn paragraph(
        &mut self,
        text: &Paragraph,
        style: &Computed,
        rect: HudRect,
        matrix: Matrix,
        opacity: f32,
    ) -> Result<()> {
        let mut top = rect.y;
        // Inline elements that continue on the next line.
        let mut open: Vec<(usize, Rc<Computed>)> = Vec::new();
        let mut places: BTreeMap<usize, HudRect> = BTreeMap::new();
        for line in text.lines(rect.width) {
            let space = rect.width - line.width;
            let left = rect.x
                + match style.align {
                    Align::Center => (space / 2.).max(0.),
                    // Text that does not fit continues past its end.
                    Align::Start if style.rtl => space,
                    Align::End if style.rtl => space.min(0.),
                    Align::Start | Align::Left => 0.,
                    Align::End | Align::Right => space.max(0.),
                };
            let baseline = top + line.ascent;
            // Backgrounds of inline elements come before any text.
            let mut spans: Vec<Span> = open
                .iter()
                .map(|(element, style)| Span::new(*element, style, None))
                .collect();
            for &(index, x) in &line.pieces {
                let piece = &text.pieces[index];
                if let Piece::Edge {
                    element,
                    style,
                    open: opens,
                    width,
                } = piece
                {
                    if *opens {
                        for (outer, _) in &open {
                            Span::grow(&mut spans, *outer, x, *width);
                        }
                        open.push((*element, Rc::clone(style)));
                        spans.push(Span::new(*element, style, Some(x)));
                    } else {
                        open.retain(|(other, _)| other != element);
                        if let Some(span) = spans.iter_mut().rfind(|span| span.element == *element)
                        {
                            span.closed = true;
                        }
                        // The edge of an inner element is content of the outer.
                        for (outer, _) in &open {
                            Span::grow(&mut spans, *outer, x, *width);
                        }
                    }
                    continue;
                }
                for (element, _) in &open {
                    Span::grow(&mut spans, *element, x, piece.width());
                }
            }
            for span in spans {
                let Span { element, style, .. } = &span;
                let [ascent, descent] = ui_font::extents(style.font_size);
                let pad = |side: usize| style.padding[side].of(0.) + style.border[side];
                let [from, to] = span.edges();
                let span = HudRect {
                    x: left + from,
                    y: baseline - ascent - pad(0),
                    width: (to - from).max(0.),
                    height: ascent + descent + pad(0) + pad(2),
                };
                let attributes = &self.builder.elements[*element].attributes;
                let image = attributes.get("data-image");
                if style.visible {
                    self.decorate(style, image, span, matrix, opacity * style.opacity);
                }
                places
                    .entry(*element)
                    .and_modify(|whole| *whole = union(*whole, span))
                    .or_insert(span);
            }
            let mut run: Option<(Rc<Computed>, usize, TextRun)> = None;
            for &(index, x) in &line.pieces {
                match &text.pieces[index] {
                    Piece::Word {
                        element,
                        style,
                        text: word,
                        glyphs,
                        ..
                    } if style.visible => {
                        let same = run.as_ref().is_some_and(|(_, other, _)| other == element);
                        if !same {
                            self.finish(run.take(), matrix, opacity);
                        }
                        let (_, _, run) = run.get_or_insert_with(|| {
                            let run = TextRun {
                                size: style.font_size,
                                bold: boldness(style),
                                italic: style.italic,
                                color: style.color,
                                shadows: style.text_shadow.clone(),
                                text: String::new(),
                                fonts: Arc::clone(self.builder.shaper.fonts),
                                glyphs: Vec::new(),
                            };
                            (Rc::clone(style), *element, run)
                        });
                        run.text.push_str(word);
                        run.glyphs.extend(glyphs.iter().map(|glyph| Glyph {
                            at: [left + x + glyph.at[0], baseline + glyph.at[1]],
                            ..*glyph
                        }));
                    }
                    Piece::Atomic {
                        node,
                        margin,
                        baseline: own,
                        ..
                    } => {
                        self.finish(run.take(), matrix, opacity);
                        let location = self.builder.tree.layout(*node)?.location;
                        let origin = [
                            left + x + margin[3] - location.x,
                            baseline - own - location.y,
                        ];
                        self.paint(*node, origin, matrix, opacity)?;
                    }
                    _ => {}
                }
            }
            self.finish(run, matrix, opacity);
            top += line.height();
        }
        for (element, rect) in places {
            self.place(element, rect, matrix, opacity);
        }
        Ok(())
    }

    fn finish(
        &mut self,
        run: Option<(Rc<Computed>, usize, TextRun)>,
        matrix: Matrix,
        opacity: f32,
    ) {
        if let Some((style, _, run)) = run
            && !run.glyphs.is_empty()
            && run.size >= 1.
        {
            let opacity = if style.display == Display::Inline {
                opacity * style.opacity
            } else {
                opacity
            };
            self.push(matrix, opacity, Shape::Text(run));
        }
    }
}

fn snap(rect: HudRect) -> HudRect {
    let (x, y) = (rect.x.round(), rect.y.round());
    HudRect {
        x,
        y,
        width: (rect.x + rect.width).round() - x,
        height: (rect.y + rect.height).round() - y,
    }
}

fn union(a: HudRect, b: HudRect) -> HudRect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    HudRect {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_html::HudDocument;
    use serde_json::json;
    use std::{fs, path::Path};

    const SCREEN: Viewport = Viewport {
        width: 400,
        height: 300,
        insets: [0; 4],
    };

    fn hud(source: &str) -> HudDocument {
        let actions = ["go".to_owned(), "stop".to_owned()];
        HudDocument::parse(source.as_bytes(), &actions).unwrap()
    }

    fn rects<const N: usize>(layout: &HudLayout, ids: [&str; N]) -> [[f32; 4]; N] {
        ids.map(|id| layout.rect(id).unwrap().as_array().map(f32::round))
    }

    fn text(layout: &HudLayout) -> String {
        let runs = layout.paint.iter().filter_map(|paint| match &paint.shape {
            Shape::Text(run) => Some(run.text.clone()),
            _ => None,
        });
        runs.collect::<Vec<_>>().join("|")
    }

    #[test]
    fn menus_use_flow_flex_and_grid() {
        let menu = hud("<style>
main{display:grid;place-items:center}
section{width:300px}
h1{height:40px;margin:0 0 10px}
.grid{display:grid;grid-template-columns:repeat(2,1fr);gap:20px}
button{height:50px;padding:0;border:0}
.row{display:flex;justify-content:space-between;margin-top:10px}
.row span{width:50px;height:20px}
</style><section><h1>Title</h1><div class='grid'><button data-action='go'>A</button>\
<button data-action='stop'>B</button><button>C</button></div>\
<div class='row'><span>1</span><span>2</span></div></section>");
        assert!(menu.unsupported_css().is_empty());
        let layout = menu.layout(SCREEN).unwrap();
        let ids = ["0", "0.0", "0.1", "0.1.0", "0.1.1", "0.1.2", "0.2.1"];
        let placed = [
            [50., 50., 300., 200.],
            [50., 50., 300., 40.],
            [50., 100., 300., 120.],
            [50., 100., 140., 50.],
            [210., 100., 140., 50.],
            [50., 170., 140., 50.],
            [300., 230., 50., 20.],
        ];
        assert_eq!(rects(&layout, ids), placed);
        assert_eq!(layout.action_at(60., 110.), Some("go"));
        assert_eq!(layout.action_at(220., 110.), Some("stop"));
        assert_eq!(layout.action_at(200., 110.), None);
        // The same document at twice the density of a screen twice as large.
        let dense = Viewport {
            width: 800,
            height: 600,
            insets: [0; 4],
        };
        let dense = menu.layout_scaled(dense, 2.).unwrap();
        assert_eq!(rects(&dense, ids), placed.map(|rect| rect.map(|v| v * 2.)));
    }

    #[test]
    fn positioned_boxes_and_media_queries_follow_the_screen() {
        let source = "<style>
p{margin:0}
.badge{position:absolute;right:10px;top:calc(50% + 5px);width:40px;height:20px;transform:translate(-50%,-100%)}
.panel{position:relative;width:200px;height:100px}
.panel .badge{right:0;top:0;transform:none}
@media(max-width:300px){.badge{display:none}}
</style><div class='panel'><p>Text</p><div class='badge'></div></div><div class='badge'></div>";
        let layout = hud(source).layout(SCREEN).unwrap();
        assert_eq!(
            rects(&layout, ["0.1", "1"]),
            [[160., 0., 40., 20.], [330., 135., 40., 20.]]
        );
        let narrow = Viewport {
            width: 280,
            ..SCREEN
        };
        assert!(hud(source).layout(narrow).unwrap().rect("1").is_none());
    }

    #[test]
    fn safe_areas_and_inline_images_keep_their_place() {
        let screen = Viewport {
            insets: [20, 0, 10, 0],
            ..SCREEN
        };
        let source = "<div data-safe-area><p style='margin:0'>A <strong>bold</strong> word</p></div>\
<div data-image='icon' style='width:30px;height:30px'></div>";
        let layout = hud(source).layout(screen).unwrap();
        assert_eq!(
            rects(&layout, ["0", "1"]),
            [[0., 20., 400., 270.], [0., 0., 30., 30.]]
        );
        let bold = layout.rect("0.0.0").unwrap();
        assert!(bold.x > 5. && bold.y >= 20. && bold.width > 20.);
        assert_eq!(text(&layout), "A|bold|word");
        assert!(layout.paint.iter().any(|paint| matches!(
            &paint.shape,
            Shape::Box(BoxShape { fill: Fill::Image { asset, .. }, .. }) if asset == "icon"
        )));
    }

    #[test]
    fn text_wraps_and_collapses_like_a_document() {
        let lines = |width: u32, source: &str| {
            let source =
                format!("<p style='margin:0;width:{width}px;line-height:20px'>{source}</p>");
            let layout = hud(&source).layout(SCREEN).unwrap();
            (layout.rect("0").unwrap().height / 20.) as u32
        };
        assert_eq!(lines(300, "one  two\n three"), 1);
        assert_eq!(lines(70, "one two three four"), 3);
        assert_eq!(lines(300, "one<br>two<br>"), 2);
        assert_eq!(lines(20, "one&nbsp;two"), 1);
        assert_eq!(lines(20, "<span>one</span><span>two</span>"), 1);
        assert_eq!(lines(300, " <span> </span> "), 0);
        let layout = hud("<p>one  two\n<em>three</em></p>").layout(SCREEN);
        assert_eq!(text(&layout.unwrap()), "onetwo|three");
    }

    #[test]
    fn state_changes_text_visibility_and_input() {
        let menu = hud("<p>Score <output data-bind='score'></output></p>\
<button data-visible='open' data-action='go'>Go</button>");
        let show = |state| menu.layout_state(SCREEN, 1., &state).unwrap();
        let layout = show(json!({"score": 12, "open": true}));
        assert_eq!(text(&layout), "Score|12|Go");
        let button = layout.rect("1").unwrap();
        assert_eq!(layout.action_at(button.x + 2., button.y + 2.), Some("go"));
        let again = show(json!({"score": 12, "open": true}));
        assert!(Arc::ptr_eq(&layout.paint, &again.paint));
        let closed = show(json!({"score": 13, "open": false}));
        assert_eq!(text(&closed), "Score|13");
        assert_eq!(closed.action_at(button.x + 2., button.y + 2.), None);
    }

    fn languages() -> Localization {
        serde_json::from_value(json!({
            "default": "en", "fallback": "en",
            "locales": {
                "en": {"direction": "ltr", "messages": {"title": "Pocket"}},
                "ar": {"direction": "rtl", "messages": {"title": "مرحبا"}}
            }
        }))
        .unwrap()
    }

    fn in_language(document: &HudDocument, tag: &str) -> HudLayout {
        let state = json!({});
        document
            .layout_localized(SCREEN, 1., &state, Some(&languages()), Some(tag), None)
            .unwrap()
    }

    #[test]
    fn arabic_mirrors_the_layout() {
        let menu = hud("<style>
main{display:block}
.row{display:flex;gap:10px}
.row button{width:50px;height:20px;padding:0;border:0}
.back{position:absolute;inset-inline-start:10px;top:100px;width:30px;height:20px}
p{margin:0;padding-inline-start:40px}
</style><div class='row'><button data-locale='en'>A</button><button data-locale='ar'>B</button></div>\
<div class='back'></div><p data-l10n='title'>Title</p>");
        assert!(menu.unsupported_css().is_empty());
        let ids = ["0.0", "0.1", "1"];
        let english = in_language(&menu, "en");
        assert_eq!(
            rects(&english, ids),
            [
                [0., 0., 50., 20.],
                [60., 0., 50., 20.],
                [10., 100., 30., 20.]
            ]
        );
        let arabic = in_language(&menu, "ar");
        assert_eq!(
            rects(&arabic, ids),
            [
                [350., 0., 50., 20.],
                [290., 0., 50., 20.],
                [360., 100., 30., 20.]
            ]
        );
        let left = |layout: &HudLayout, text: &str| {
            let runs = layout.paint.iter().filter_map(|paint| match &paint.shape {
                Shape::Text(run) if run.text == text => Some(run.glyphs[0].at[0]),
                _ => None,
            });
            runs.min_by(f32::total_cmp).unwrap()
        };
        assert_eq!(left(&english, "Pocket"), 40.);
        // The first glyph is the last letter, and the text ends at the edge.
        assert!((250. ..360.).contains(&left(&arabic, "مرحبا")));
    }

    /// Words in the order that they are seen, by line.
    fn seen(text: &str, rtl: bool, limit: f32) -> Vec<String> {
        let mut style = Computed::initial(&Screen {
            viewport: SCREEN,
            scale: 1.,
            touch: false,
            rtl,
        });
        style.font_size = 10.;
        let style = Rc::new(style);
        let mut pieces = Vec::new();
        split_text(text, 0, &style, &mut pieces);
        let fonts = FontSet::bundled().unwrap();
        let paragraph = Paragraph::new(pieces, &style, &Shaper::new(&fonts)).unwrap();
        let lines = paragraph.lines(limit).into_iter().map(|line| {
            let mut words: Vec<_> = line
                .pieces
                .iter()
                .filter_map(|&(index, x)| match &paragraph.pieces[index] {
                    Piece::Word { text, .. } => Some((x, text.as_str())),
                    _ => None,
                })
                .collect();
            words.sort_by(|a, b| a.0.total_cmp(&b.0));
            let words: Vec<_> = words.into_iter().map(|(_, word)| word).collect();
            words.join(" ")
        });
        lines.collect()
    }

    #[test]
    fn mixed_directions_keep_their_reading_order() {
        let all = f32::INFINITY;
        assert_eq!(seen("one two", false, all), ["one two"]);
        assert_eq!(seen("one two", true, all), ["one two"]);
        assert_eq!(seen("one אב גד two", false, all), ["one גד אב two"]);
        assert_eq!(seen("אב one two גד", true, all), ["גד one two אב"]);
        // Numbers read from the left, and signs at the end go to the left.
        assert_eq!(seen("אב 0 / 9", true, all), ["9 / 0 אב"]);
        assert_eq!(seen("one!", true, all), ["! one"]);
        // Words move to the next line before they are reordered.
        assert_eq!(seen("אבא גדג הוה", true, 45.), ["גדג אבא", "הוה"]);
    }

    #[test]
    fn japanese_breaks_between_characters_but_not_before_punctuation() {
        let words = |text| {
            let style = Computed::initial(&Screen {
                viewport: SCREEN,
                scale: 1.,
                touch: false,
                rtl: false,
            });
            let mut pieces = Vec::new();
            split_text(text, 0, &Rc::new(style), &mut pieces);
            let words = pieces.into_iter().filter_map(|piece| match piece {
                Piece::Word { text, .. } => Some(text),
                _ => None,
            });
            words.collect::<Vec<_>>()
        };
        assert_eq!(
            words("行の「括弧」、x y。"),
            ["行", "の", "「括", "弧」、", "x", "y。"]
        );
    }

    #[test]
    fn plain_huds_shape_their_text_as_well() {
        let fonts = FontSet::bundled().unwrap();
        let lines = shape_lines(["ab ", "cd\nef"], 10., false, f32::INFINITY, &fonts);
        let parts = |line: &ShapedLine| line.glyphs.iter().map(|g| g.0).collect::<Vec<_>>();
        assert_eq!(
            lines.iter().map(parts).collect::<Vec<_>>(),
            [vec![0, 0, 1, 1], vec![1, 1]]
        );
        assert!(shape_lines([" "], 10., false, 100., &fonts).is_empty());
    }

    #[test]
    fn held_sticks_move_their_knob() {
        let pad = hud(
            "<div data-stick='move'></div><button data-button='hold' data-action='go'>Go</button>",
        );
        let state = json!({});
        let show = |contacts: Option<&BTreeMap<String, HeldControl>>| {
            pad.layout_native(
                SCREEN,
                2.,
                crate::ui_html::HudSource {
                    state: (&state).into(),
                    localization: None,
                    selected: None,
                    inputs: None,
                    contacts,
                },
            )
            .unwrap()
        };
        let idle = show(None);
        assert_eq!(
            idle.nodes
                .iter()
                .map(|node| node.control.clone())
                .collect::<Vec<_>>(),
            [
                Some(HudControl::Stick {
                    look: false,
                    deadzone: 0.14,
                    floating: false,
                }),
                Some(HudControl::Hold)
            ]
        );
        let knob = |layout: &HudLayout| {
            let boxes = layout
                .paint
                .iter()
                .filter(|paint| matches!(paint.shape, Shape::Box(_)));
            let matrices: Vec<_> = boxes.map(|paint| paint.matrix).collect();
            matrices[1]
        };
        let held = show(Some(&BTreeMap::from([(
            "0".to_owned(),
            HeldControl {
                knob: [5., -3.],
                anchor: None,
            },
        )])));
        let (from, to) = (knob(&idle), knob(&held));
        assert_eq!([to[4] - from[4], to[5] - from[5]], [10., -6.]);
    }

    #[test]
    fn floating_sticks_show_where_the_finger_landed() {
        let pad = hud("<div data-stick='move' data-floating></div>");
        let state = json!({});
        let show = |contacts: Option<&BTreeMap<String, HeldControl>>| {
            let source = crate::ui_html::HudSource {
                state: (&state).into(),
                localization: None,
                selected: None,
                inputs: None,
                contacts,
            };
            let layout = pad.layout_native(SCREEN, 2., source).unwrap();
            // The middles of the ring and of the knob.
            let middles: Vec<_> = layout
                .paint
                .iter()
                .filter_map(|paint| match &paint.shape {
                    Shape::Box(shape) => Some([
                        paint.matrix[4] + shape.rect.x + shape.rect.width / 2.,
                        paint.matrix[5] + shape.rect.y + shape.rect.height / 2.,
                    ]),
                    _ => None,
                })
                .collect();
            (layout.nodes[0].rect, middles)
        };
        let (rect, idle) = show(None);
        assert_eq!(rect.width, SCREEN.width as f32 / 2.);
        assert_eq!(rect.height, SCREEN.height as f32);
        assert_eq!(idle[0], idle[1]);
        let held = HeldControl {
            knob: [5., -3.],
            anchor: Some([60., 70.]),
        };
        let (_, held) = show(Some(&BTreeMap::from([("0".to_owned(), held)])));
        assert_eq!(held, [[120., 140.], [130., 134.]]);
    }

    /// Everything the samples use must also work without a browser.
    #[test]
    fn sample_huds_use_only_supported_css() {
        fn visit(folder: &Path, count: &mut usize) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    visit(&path, count);
                } else if path.extension().is_some_and(|kind| kind == "html") {
                    let source = fs::read_to_string(&path).unwrap();
                    let actions = source.split("data-action=\"").skip(1);
                    let actions = actions.filter_map(|rest| rest.split('"').next());
                    let actions: Vec<_> = actions.map(str::to_owned).collect();
                    let hud = HudDocument::parse(source.as_bytes(), &actions).unwrap();
                    let problems = hud.unsupported_css();
                    assert!(problems.is_empty(), "{}: {problems:?}", path.display());
                    *count += 1;
                }
            }
        }
        let mut count = 0;
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/gallery/game");
        visit(&samples, &mut count);
        assert!(count >= 11);
    }
}
