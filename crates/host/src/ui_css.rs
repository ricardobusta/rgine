//! Stylesheets of HUDs that need document layout: selectors, media queries,
//! the cascade and computed values. Lengths resolve to physical pixels.
use crate::{
    ui_html::HudMarkupNode,
    ui_layout::{HeldControl, HudRect},
};
use anyhow::{Result, ensure};
use rgine_runtime::Viewport;
use std::{cmp::Ordering, collections::BTreeMap, sync::Arc};

/// What a browser applies before the HUD's own rules, and what the web
/// player's page adds for HUD elements.
const DEFAULTS: &str = "
main{display:block;position:fixed;inset:0;color:#fff;font:16px system-ui}
div,section,p,h1,h2,h3{display:block}
p{margin:1em 0}
h1{font-size:2em;margin:.67em 0;font-weight:bold}
h2{font-size:1.5em;margin:.83em 0;font-weight:bold}
h3{font-size:1.17em;margin:1em 0;font-weight:bold}
strong{font-weight:bold}
em{font-style:italic}
small{font-size:.8333em}
button{display:inline-block;box-sizing:border-box;padding:1px 6px;border:2px solid #767676;background:#efefef;
color:#000;font:13.3333px system-ui;text-align:center;letter-spacing:normal;text-transform:none;text-shadow:none}
[data-stick],[data-button]{position:absolute;box-sizing:border-box;border-radius:50%;border:1px solid #ffffff8c;
background:#10122170;color:#fff;bottom:calc(env(safe-area-inset-bottom) + 24px)}
[data-stick]{width:clamp(96px,25vmin,152px);aspect-ratio:1;left:calc(env(safe-area-inset-left) + 24px)}
[data-stick=\"look\"]{left:auto;right:calc(env(safe-area-inset-right) + 24px)}
[data-stick]::after{content:\"\";position:absolute;inset:32%;background:currentColor;border-radius:50%;
transform:translate(var(--stick-x,0px),var(--stick-y,0px));box-shadow:0 2px 12px #0005;opacity:.85}
[data-button]{width:clamp(64px,17vmin,92px);aspect-ratio:1;right:calc(env(safe-area-inset-right) + 24px);font:bold 16px system-ui}
[data-safe-area] [data-stick],[data-safe-area] [data-button]{bottom:24px}
[data-safe-area] [data-stick]{left:24px}
[data-safe-area] [data-stick=\"look\"]{left:auto;right:24px}
[data-safe-area] [data-button]{right:24px}
[data-stick][data-floating]{left:0;right:auto;top:0;bottom:0;width:50%;aspect-ratio:auto;border:0;border-radius:0;background:none;opacity:.5}
[data-stick][data-floating]::before,[data-stick][data-floating]::after{content:\"\";position:absolute;inset:auto;box-sizing:border-box;
border-radius:50%;left:var(--anchor-x,calc(env(safe-area-inset-left) + 88px));top:var(--anchor-y,calc(100% - env(safe-area-inset-bottom) - 88px))}
[data-stick][data-floating]::before{width:128px;height:128px;margin:-64px 0 0 -64px;border:1px solid #ffffff8c;background:#10122170}
[data-stick][data-floating]::after{width:46px;height:46px;margin:-23px 0 0 -23px}
[data-safe-area] [data-floating]::before,[data-safe-area] [data-floating]::after{left:var(--anchor-x,88px);top:var(--anchor-y,calc(100% - 88px))}
[data-active]{background:#39436faa;border-color:currentColor}
[data-stick][data-floating][data-active]{background:none;opacity:1}
[hidden]{display:none}
[data-safe-area]{position:fixed!important;box-sizing:border-box;top:env(safe-area-inset-top)!important;
right:env(safe-area-inset-right)!important;bottom:env(safe-area-inset-bottom)!important;left:env(safe-area-inset-left)!important}
";
const ROOT_FONT: f32 = 16.;
const MAX_RULES: usize = 1024;

/// One element of the HUD. The first is the `main` element around it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Element {
    /// The same path the engine canvas uses. Empty for `main`.
    pub id: String,
    pub tag: String,
    pub attributes: BTreeMap<String, String>,
    pub parent: Option<usize>,
    pub children: Vec<Child>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Child {
    Element(usize),
    Text(String),
}

/// The part of an element's state that selectors can see.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Shown {
    pub hidden: bool,
    pub pressed: bool,
    pub empty: bool,
    /// A finger or the mouse holds this control, and moved the knob of a stick
    /// by these authored pixels.
    pub contact: Option<HeldControl>,
}

pub(crate) fn elements(markup: &[HudMarkupNode]) -> Vec<Element> {
    fn visit(markup: &[HudMarkupNode], parent: usize, output: &mut Vec<Element>) {
        let mut index = 0;
        for node in markup {
            match node {
                HudMarkupNode::Text(text) => {
                    let child = Child::Text(decode_entities(text));
                    output[parent].children.push(child);
                }
                HudMarkupNode::Element(element) if element.tag == "style" => {}
                HudMarkupNode::Element(element) => {
                    let id = if element.tag == "br" {
                        String::new()
                    } else {
                        index += 1;
                        match output[parent].id.as_str() {
                            "" => (index - 1).to_string(),
                            path => format!("{path}.{}", index - 1),
                        }
                    };
                    let at = output.len();
                    output[parent].children.push(Child::Element(at));
                    output.push(Element {
                        id,
                        tag: element.tag.clone(),
                        attributes: element.attributes.clone(),
                        parent: Some(parent),
                        children: Vec::new(),
                    });
                    visit(&element.children, at, output);
                }
            }
        }
    }
    let mut output = vec![Element {
        id: String::new(),
        tag: "main".into(),
        attributes: BTreeMap::new(),
        parent: None,
        children: Vec::new(),
    }];
    visit(markup, 0, &mut output);
    output
}

pub(crate) fn decode_entities(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        output.push_str(&rest[..start]);
        rest = &rest[start..];
        let decoded = rest[1..]
            .find(';')
            .filter(|end| *end <= 10)
            .and_then(|end| {
                let name = &rest[1..end + 1];
                let character = match name {
                    "nbsp" => '\u{a0}',
                    "amp" => '&',
                    "lt" => '<',
                    "gt" => '>',
                    "quot" => '"',
                    "apos" => '\'',
                    "middot" => '·',
                    "times" => '×',
                    "copy" => '©',
                    "hellip" => '…',
                    "ndash" => '–',
                    "mdash" => '—',
                    "larr" => '←',
                    "uarr" => '↑',
                    "rarr" => '→',
                    "darr" => '↓',
                    _ => {
                        let number = name.strip_prefix('#')?;
                        let code = match number.strip_prefix(['x', 'X']) {
                            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                            None => number.parse().ok()?,
                        };
                        char::from_u32(code)?
                    }
                };
                Some((character, end + 2))
            });
        match decoded {
            Some((character, length)) => {
                output.push(character);
                rest = &rest[length..];
            }
            None => {
                output.push('&');
                rest = &rest[1..];
            }
        }
    }
    output.push_str(rest);
    output
}

// Selectors.

#[derive(Clone, Copy, Debug, PartialEq)]
enum Combinator {
    Descendant,
    Child,
}

#[derive(Clone, Debug, PartialEq)]
enum Pseudo {
    Empty,
    First,
    Last,
    Not(Box<Compound>),
    /// A state the engine does not track, such as `:hover`.
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Generated {
    Before,
    After,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Compound {
    tag: Option<String>,
    classes: Vec<String>,
    attributes: Vec<(String, Option<String>)>,
    pseudos: Vec<Pseudo>,
}

#[derive(Clone, Debug, PartialEq)]
struct Selector {
    /// From the subject outwards, each with its relation to the one before.
    parts: Vec<(Combinator, Compound)>,
    generated: Option<Generated>,
    specificity: [u8; 2],
}

impl Selector {
    fn parse(source: &str) -> Option<Self> {
        let mut parts = Vec::new();
        let mut generated = None;
        let mut relation = Combinator::Descendant;
        let mut rest = source.trim();
        while !rest.is_empty() {
            if let Some(next) = rest.strip_prefix('>') {
                relation = Combinator::Child;
                rest = next.trim_start();
                continue;
            }
            if generated.is_some() {
                return None;
            }
            let (compound, pseudo, length) = Compound::parse(rest)?;
            generated = pseudo;
            parts.push((relation, compound));
            relation = Combinator::Descendant;
            rest = rest[length..].trim_start();
        }
        if parts.is_empty() || relation == Combinator::Child {
            return None;
        }
        let mut specificity = [0u8; 2];
        for (_, compound) in &parts {
            let [classes, tags] = compound.specificity();
            specificity[0] = specificity[0].saturating_add(classes);
            specificity[1] = specificity[1].saturating_add(tags);
        }
        // The relation of each part describes how it follows the one before.
        let relations: Vec<_> = parts.iter().map(|part| part.0).collect();
        let count = parts.len();
        let parts = parts
            .into_iter()
            .enumerate()
            .rev()
            .map(|(index, (_, compound))| {
                let relation = relations.get(index + 1).filter(|_| index + 1 < count);
                (*relation.unwrap_or(&Combinator::Descendant), compound)
            })
            .collect();
        Some(Self {
            parts,
            generated,
            specificity,
        })
    }

    fn matches(&self, document: &[Element], shown: &[Shown], element: usize, rtl: bool) -> bool {
        fn outer(
            parts: &[(Combinator, Compound)],
            document: &[Element],
            shown: &[Shown],
            element: usize,
            rtl: bool,
        ) -> bool {
            let Some((relation, compound)) = parts.first() else {
                return true;
            };
            let mut at = document[element].parent;
            while let Some(ancestor) = at {
                if compound.matches(document, shown, ancestor, rtl)
                    && outer(&parts[1..], document, shown, ancestor, rtl)
                {
                    return true;
                }
                if *relation == Combinator::Child {
                    return false;
                }
                at = document[ancestor].parent;
            }
            false
        }
        self.parts[0].1.matches(document, shown, element, rtl)
            && outer(&self.parts[1..], document, shown, element, rtl)
    }
}

fn direction(rtl: bool) -> &'static str {
    if rtl { "rtl" } else { "ltr" }
}

fn name_length(source: &str) -> usize {
    source
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_')))
        .unwrap_or(source.len())
}

impl Compound {
    /// Returns the compound, its pseudo-element and the bytes read.
    fn parse(source: &str) -> Option<(Self, Option<Generated>, usize)> {
        let mut compound = Self::default();
        let mut generated = None;
        let mut at = 0;
        if source.starts_with('*') {
            at = 1;
        } else {
            let length = name_length(source);
            if length > 0 {
                compound.tag = Some(source[..length].to_ascii_lowercase());
                at = length;
            }
        }
        while let Some(kind) = source[at..].chars().next() {
            if kind.is_whitespace() || kind == '>' {
                break;
            }
            if generated.is_some() {
                return None;
            }
            let rest = &source[at + kind.len_utf8()..];
            at += 1;
            match kind {
                '.' => {
                    let length = name_length(rest);
                    if length == 0 {
                        return None;
                    }
                    compound.classes.push(rest[..length].to_owned());
                    at += length;
                }
                '[' => {
                    let end = rest.find(']')?;
                    let (name, value) = match rest[..end].split_once('=') {
                        Some((name, value)) => {
                            let value = value.trim().trim_matches(['"', '\'']);
                            (name.trim(), Some(value.to_owned()))
                        }
                        None => (rest[..end].trim(), None),
                    };
                    if name.is_empty() || name_length(name) != name.len() {
                        return None;
                    }
                    let attribute = (name.to_ascii_lowercase(), value);
                    compound.attributes.push(attribute);
                    at += end + 1;
                }
                ':' => {
                    let double = rest.starts_with(':');
                    let rest = rest.strip_prefix(':').unwrap_or(rest);
                    at += usize::from(double);
                    let length = name_length(rest);
                    at += length;
                    match &rest[..length] {
                        "before" => generated = Some(Generated::Before),
                        "after" => generated = Some(Generated::After),
                        _ if double => return None,
                        "empty" => compound.pseudos.push(Pseudo::Empty),
                        "first-child" => compound.pseudos.push(Pseudo::First),
                        "last-child" => compound.pseudos.push(Pseudo::Last),
                        "hover" | "active" | "focus" | "focus-visible" | "focus-within"
                        | "disabled" => compound.pseudos.push(Pseudo::Never),
                        "not" => {
                            let inner = rest[length..].strip_prefix('(')?;
                            let end = inner.find(')')?;
                            let (not, none, read) = Self::parse(inner[..end].trim())?;
                            if none.is_some() || read != inner[..end].trim().len() {
                                return None;
                            }
                            compound.pseudos.push(Pseudo::Not(Box::new(not)));
                            at += end + 2;
                        }
                        _ => return None,
                    }
                }
                _ => return None,
            }
        }
        (at > 0).then_some((compound, generated, at))
    }

    fn specificity(&self) -> [u8; 2] {
        let mut classes = (self.classes.len() + self.attributes.len()) as u8;
        let mut tags = u8::from(self.tag.is_some());
        for pseudo in &self.pseudos {
            if let Pseudo::Not(inner) = pseudo {
                let [inner_classes, inner_tags] = inner.specificity();
                classes = classes.saturating_add(inner_classes);
                tags = tags.saturating_add(inner_tags);
            } else {
                classes = classes.saturating_add(1);
            }
        }
        [classes, tags]
    }

    fn matches(&self, document: &[Element], shown: &[Shown], index: usize, rtl: bool) -> bool {
        let element = &document[index];
        if self.tag.as_ref().is_some_and(|tag| *tag != element.tag) {
            return false;
        }
        let has_class = |class: &String| {
            let classes = element.attributes.get("class");
            classes.is_some_and(|list| list.split_ascii_whitespace().any(|item| item == class))
        };
        let has_attribute = |(name, value): &(String, Option<String>)| {
            if name == "hidden" {
                return shown[index].hidden && value.is_none();
            }
            if name == "data-active" {
                return shown[index].contact.is_some() && value.is_none();
            }
            if name == "dir" && index == 0 {
                return value.as_ref().is_none_or(|value| value == direction(rtl));
            }
            if name == "aria-pressed" && element.attributes.contains_key("data-locale") {
                let pressed = shown[index].pressed.to_string();
                return value.as_ref().is_none_or(|value| *value == pressed);
            }
            let found = element.attributes.get(name);
            found.is_some_and(|found| value.as_ref().is_none_or(|value| value == found))
        };
        let sibling = |last: bool| {
            let Some(parent) = element.parent else {
                return false;
            };
            let mut siblings = document[parent].children.iter();
            let is_element = |child: &&Child| matches!(child, Child::Element(_));
            let found = if last {
                siblings.rfind(is_element)
            } else {
                siblings.find(is_element)
            };
            found == Some(&Child::Element(index))
        };
        self.classes.iter().all(has_class)
            && self.attributes.iter().all(has_attribute)
            && self.pseudos.iter().all(|pseudo| match pseudo {
                Pseudo::Empty => shown[index].empty,
                Pseudo::First => sibling(false),
                Pseudo::Last => sibling(true),
                Pseudo::Not(inner) => !inner.matches(document, shown, index, rtl),
                Pseudo::Never => false,
            })
    }
}

// Media queries.

#[derive(Clone, Debug, PartialEq)]
enum Condition {
    /// Name, lower bound and length in authored pixels.
    Size {
        height: bool,
        min: bool,
        px: f32,
    },
    Aspect {
        min: bool,
        ratio: f32,
    },
    Portrait(bool),
    CoarsePointer(bool),
    Always(bool),
}

/// Alternatives of conditions that must all hold.
type Media = Vec<Vec<Condition>>;

fn parse_media(source: &str) -> Option<Media> {
    source
        .split(',')
        .map(|query| {
            query
                .split(" and ")
                .map(|part| {
                    let part = part.trim();
                    let Some(feature) = part.strip_prefix('(') else {
                        return match part {
                            "all" | "screen" => Some(Condition::Always(true)),
                            "print" => Some(Condition::Always(false)),
                            _ => None,
                        };
                    };
                    let (name, value) = feature.strip_suffix(')')?.split_once(':')?;
                    let (name, value) = (name.trim(), value.trim());
                    let min = name.starts_with("min-");
                    Some(match name {
                        "min-width" | "max-width" | "min-height" | "max-height" => {
                            Condition::Size {
                                height: name.ends_with("height"),
                                min,
                                px: value.strip_suffix("px")?.trim().parse().ok()?,
                            }
                        }
                        "min-aspect-ratio" | "max-aspect-ratio" => {
                            let (width, height) = value.split_once('/').unwrap_or((value, "1"));
                            let width: f32 = width.trim().parse().ok()?;
                            let height: f32 = height.trim().parse().ok()?;
                            let ratio = width / height;
                            Condition::Aspect { min, ratio }
                        }
                        "orientation" => Condition::Portrait(value == "portrait"),
                        "pointer" | "any-pointer" => Condition::CoarsePointer(value == "coarse"),
                        "hover" | "any-hover" => Condition::CoarsePointer(value == "none"),
                        "prefers-reduced-motion" => Condition::Always(value != "reduce"),
                        _ => return None,
                    })
                })
                .collect()
        })
        .collect()
}

/// The screen a HUD is drawn on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Screen {
    pub viewport: Viewport,
    /// Physical pixels in an authored one.
    pub scale: f32,
    pub touch: bool,
    /// The language runs from right to left.
    pub rtl: bool,
}

impl Screen {
    fn size(&self) -> [f32; 2] {
        [self.viewport.width as f32, self.viewport.height as f32]
    }

    fn matches(&self, media: &Media) -> bool {
        let [width, height] = self.size();
        let test = |condition: &Condition| match *condition {
            Condition::Size {
                height: vertical,
                min,
                px,
            } => {
                let size = if vertical { height } else { width } / self.scale;
                if min { size >= px } else { size <= px }
            }
            Condition::Aspect { min, ratio } => {
                let aspect = width / height;
                if min {
                    aspect >= ratio
                } else {
                    aspect <= ratio
                }
            }
            Condition::Portrait(portrait) => (height >= width) == portrait,
            Condition::CoarsePointer(coarse) => self.touch == coarse,
            Condition::Always(value) => value,
        };
        media.iter().any(|all| all.iter().all(test))
    }
}

// Rules.

#[derive(Clone, Debug, PartialEq)]
struct Declaration {
    name: String,
    value: String,
    important: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Rule {
    selector: Selector,
    media: Vec<Arc<Media>>,
    declarations: Arc<Vec<Declaration>>,
    authored: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Sheet {
    rules: Vec<Rule>,
    /// Rules and values the engine cannot draw.
    pub unsupported: Vec<String>,
}

/// Split at a separator outside brackets and quotes.
fn split_top(source: &str, separator: impl Fn(char) -> bool) -> Vec<&str> {
    let (mut depth, mut quote, mut start) = (0usize, None, 0);
    let mut parts = Vec::new();
    for (at, character) in source.char_indices() {
        match character {
            _ if quote == Some(character) => quote = None,
            _ if quote.is_some() => {}
            '"' | '\'' => quote = Some(character),
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 && separator(character) => {
                parts.push(source[start..at].trim());
                start = at + character.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(source[start..].trim());
    parts.retain(|part| !part.is_empty());
    parts
}

fn words(source: &str) -> Vec<&str> {
    split_top(source, char::is_whitespace)
}

fn parse_declarations(source: &str) -> Vec<Declaration> {
    split_top(source, |c| c == ';')
        .into_iter()
        .filter_map(|entry| entry.split_once(':'))
        .map(|(name, value)| {
            let value = value.trim();
            let plain = value.strip_suffix("!important");
            let name = name.trim();
            Declaration {
                name: if name.starts_with("--") {
                    name.to_owned()
                } else {
                    name.to_ascii_lowercase()
                },
                value: plain.unwrap_or(value).trim().to_owned(),
                important: plain.is_some(),
            }
        })
        .collect()
}

impl Sheet {
    pub fn parse<'a>(sources: impl IntoIterator<Item = &'a str>) -> Result<Self> {
        let mut sheet = Self::default();
        sheet.read(DEFAULTS, false, &[])?;
        for source in sources {
            sheet.read(source, true, &[])?;
        }
        Ok(sheet)
    }

    fn read(&mut self, source: &str, authored: bool, media: &[Arc<Media>]) -> Result<()> {
        let mut rest = source;
        while let Some(open) = rest.find('{') {
            let header = rest[..open].trim();
            let mut depth = 1;
            let body = &rest[open + 1..];
            let end = body.char_indices().find_map(|(at, character)| {
                match character {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    _ => {}
                }
                (depth == 0).then_some(at)
            });
            // Browsers close open blocks at the end of the sheet.
            let (body, next) = end.map_or((body, ""), |end| (&body[..end], &body[end + 1..]));
            rest = next;
            if let Some(query) = header.strip_prefix("@media") {
                match parse_media(query.trim()) {
                    Some(query) => {
                        let mut media = media.to_vec();
                        media.push(Arc::new(query));
                        self.read(body, authored, &media)?;
                    }
                    None => self.unsupported.push(header.to_owned()),
                }
                continue;
            }
            if header.starts_with('@') {
                self.unsupported.push(header.to_owned());
                continue;
            }
            let declarations = Arc::new(parse_declarations(body));
            // One unknown selector discards the whole list, as in browsers.
            let selectors: Option<Vec<_>> = split_top(header, |c| c == ',')
                .into_iter()
                .map(Selector::parse)
                .collect();
            let Some(selectors) = selectors else {
                self.unsupported.push(header.to_owned());
                continue;
            };
            for selector in selectors {
                ensure!(
                    self.rules.len() < MAX_RULES,
                    "HUD stylesheet rule limit exceeded"
                );
                self.rules.push(Rule {
                    selector,
                    media: media.to_vec(),
                    declarations: Arc::clone(&declarations),
                    authored,
                });
            }
        }
        Ok(())
    }

    /// The style of an element, or of the box generated before or after its
    /// content. `None` when no rule generates that box.
    pub fn compute(
        &self,
        document: &[Element],
        shown: &[Shown],
        index: usize,
        generated: Option<Generated>,
        parent: Option<&Computed>,
        screen: &Screen,
    ) -> Option<Computed> {
        let mut matched: Vec<_> = self
            .rules
            .iter()
            .enumerate()
            .filter(|(_, rule)| {
                rule.selector.generated == generated
                    && rule.media.iter().all(|media| screen.matches(media))
                    && rule.selector.matches(document, shown, index, screen.rtl)
            })
            .map(|(order, rule)| {
                let key = (rule.authored, rule.selector.specificity, order);
                (key, rule.declarations.as_slice())
            })
            .collect();
        matched.sort_by_key(|rule| rule.0);
        let inline = document[index]
            .attributes
            .get("style")
            .filter(|_| generated.is_none())
            .map(|style| parse_declarations(style));
        let knob = shown[index].contact.filter(|_| generated.is_none());
        let knob: Vec<_> = knob
            .into_iter()
            .flat_map(
                |HeldControl {
                     knob: [x, y],
                     anchor,
                 }| {
                    let anchor = anchor.map(|[x, y]| [("--anchor-x", x), ("--anchor-y", y)]);
                    [("--stick-x", x), ("--stick-y", y)]
                        .into_iter()
                        .chain(anchor.into_iter().flatten())
                },
            )
            .map(|(name, offset)| Declaration {
                name: name.into(),
                value: format!("{offset}px"),
                important: false,
            })
            .collect();
        let mut declarations: Vec<&Declaration> = matched
            .iter()
            .flat_map(|(_, list)| list.iter())
            .chain(&knob)
            .chain(inline.iter().flatten())
            .collect();
        declarations.sort_by(|a, b| match (a.important, b.important) {
            (false, true) => Ordering::Less,
            (true, false) => Ordering::Greater,
            _ => Ordering::Equal,
        });
        if generated.is_some() && !declarations.iter().any(|d| d.name == "content") {
            return None;
        }
        Some(Computed::new(&declarations, parent, screen))
    }

    /// Everything in the sheet and in `style` attributes that has no effect.
    pub fn problems(&self, document: &[Element]) -> Vec<String> {
        let screen = Screen {
            viewport: Viewport {
                width: 1280,
                height: 720,
                insets: [0; 4],
            },
            scale: 1.,
            touch: false,
            rtl: false,
        };
        let mut problems = self.unsupported.clone();
        let inline: Vec<_> = document
            .iter()
            .filter_map(|element| element.attributes.get("style"))
            .flat_map(|style| parse_declarations(style))
            .collect();
        let rules = self.rules.iter().filter(|rule| rule.authored);
        let authored = rules.flat_map(|rule| rule.declarations.iter());
        for declaration in authored.chain(&inline) {
            if declaration.value.contains("var(") || declaration.name.starts_with("--") {
                continue;
            }
            let mut style = Computed::initial(&screen);
            if !style.apply(&declaration.name, &declaration.value, None, &screen) {
                problems.push(format!("{}:{}", declaration.name, declaration.value));
            }
        }
        problems.sort();
        problems.dedup();
        problems
    }
}

// Computed values.

/// A length with a part relative to its container.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Size {
    pub px: f32,
    /// 1 is the whole container.
    pub fraction: f32,
}

impl Size {
    pub const fn px(px: f32) -> Self {
        Self { px, fraction: 0. }
    }

    pub fn of(self, whole: f32) -> f32 {
        self.px + self.fraction * whole
    }
}

/// `None` is `auto`, or `none` for a maximum.
pub(crate) type Auto = Option<Size>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Display {
    None,
    Block,
    Inline,
    Flex,
    Grid,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LineHeight {
    Normal,
    Factor(f32),
    Px(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Align {
    /// Where lines begin in the language of the text.
    Start,
    Left,
    Center,
    Right,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    pub offset: [f32; 2],
    pub blur: f32,
    pub spread: f32,
    pub color: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GradientShape {
    /// Direction in radians, clockwise from up.
    Linear(f32),
    /// Centre as fractions of the box. The end shape reaches the farthest
    /// corner.
    Radial { center: [f32; 2], circle: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Gradient {
    pub shape: GradientShape,
    /// Colours with their positions. A position can be missing.
    pub stops: Vec<([f32; 4], Option<Size>)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Track {
    Auto,
    Fixed(Size),
    Fraction { min_content: bool, fr: f32 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Placement {
    #[default]
    Auto,
    Line(i16),
    Span(u16),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Position {
    Static,
    Relative,
    Absolute,
    Fixed,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Computed {
    variables: BTreeMap<String, String>,
    // Inherited.
    pub color: [f32; 4],
    pub font_size: f32,
    pub weight: u16,
    pub italic: bool,
    pub line_height: LineHeight,
    pub letter_spacing: f32,
    pub uppercase: bool,
    /// Text and columns run from right to left.
    pub rtl: bool,
    pub align: Align,
    pub wrap: bool,
    pub text_shadow: Vec<Glow>,
    // Not inherited.
    pub display: Display,
    /// An inline-level box that lays out its own content.
    pub inline_level: bool,
    pub position: Position,
    /// Top, right, bottom, left, as in every list of edges.
    pub inset: [Auto; 4],
    pub margin: [Auto; 4],
    pub padding: [Size; 4],
    pub border: [f32; 4],
    border_color: Option<[f32; 4]>,
    pub radius: Size,
    pub size: [Auto; 2],
    pub min: [Auto; 2],
    pub max: [Auto; 2],
    pub aspect: Option<f32>,
    pub border_box: bool,
    pub background: Option<[f32; 4]>,
    pub gradients: Vec<Gradient>,
    pub box_shadow: Vec<Glow>,
    pub opacity: f32,
    pub translate: [Size; 2],
    /// Radians.
    pub rotate: f32,
    pub zoom: f32,
    pub content: String,
    pub pixelated: bool,
    pub visible: bool,
    pub column: bool,
    pub reverse: bool,
    pub flex_wrap: bool,
    pub grow: f32,
    pub shrink: f32,
    pub basis: Auto,
    pub gap: [Size; 2],
    pub align_items: Option<taffy::AlignItems>,
    pub align_self: Option<taffy::AlignItems>,
    pub justify_items: Option<taffy::AlignItems>,
    pub justify_self: Option<taffy::AlignItems>,
    pub align_content: Option<taffy::AlignContent>,
    pub justify_content: Option<taffy::AlignContent>,
    pub columns: Vec<Track>,
    pub rows: Vec<Track>,
    pub grid_column: [Placement; 2],
    pub grid_row: [Placement; 2],
    pub flow_column: bool,
}

/// Units of the element whose value is read.
struct Units<'a> {
    em: f32,
    screen: &'a Screen,
}

impl Units<'_> {
    /// A number, length or percentage, or a function of them. `px` and
    /// `fraction` are both zero for a plain number, which comes separately.
    fn read(&self, source: &str) -> Option<(f32, Size)> {
        let source = source.trim();
        if let Some(open) = source.find('(')
            && let Some(arguments) = source[open + 1..].strip_suffix(')')
        {
            let list = || {
                split_top(arguments, |c| c == ',')
                    .into_iter()
                    .map(|part| self.sum(part))
                    .collect::<Option<Vec<_>>>()
            };
            // Without the container's size only like units compare.
            let compare = |a: &(f32, Size), b: &(f32, Size)| {
                if a.1.fraction == b.1.fraction {
                    Some((a.0 + a.1.px).total_cmp(&(b.0 + b.1.px)))
                } else if a.0 + a.1.px == b.0 + b.1.px {
                    Some(a.1.fraction.total_cmp(&b.1.fraction))
                } else {
                    None
                }
            };
            let pick = |values: Vec<(f32, Size)>, wanted: Ordering| {
                values.into_iter().map(Some).reduce(|a, b| {
                    let (a, b) = (a?, b?);
                    Some(if compare(&b, &a)? == wanted { b } else { a })
                })?
            };
            return match &source[..open] {
                "calc" | "" => self.sum(arguments),
                "min" => pick(list()?, Ordering::Less),
                "max" => pick(list()?, Ordering::Greater),
                "clamp" => {
                    let [low, value, high] = <[_; 3]>::try_from(list()?).ok()?;
                    pick(
                        vec![pick(vec![value, high], Ordering::Less)?, low],
                        Ordering::Greater,
                    )
                }
                "env" => {
                    let name = arguments.split(',').next()?.trim();
                    let edge = ["top", "right", "bottom", "left"]
                        .iter()
                        .position(|edge| name.strip_prefix("safe-area-inset-") == Some(*edge));
                    let inset = edge.map_or(0, |edge| self.screen.viewport.insets[edge]);
                    Some((0., Size::px(inset as f32)))
                }
                _ => None,
            };
        }
        let digits = source
            .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+')))
            .unwrap_or(source.len());
        let number: f32 = source[..digits].parse().ok()?;
        let [width, height] = self.screen.size();
        let scale = self.screen.scale;
        let px = match source[digits..].to_ascii_lowercase().as_str() {
            "" => return Some((number, Size::default())),
            "%" => {
                let fraction = number / 100.;
                return Some((0., Size { px: 0., fraction }));
            }
            "px" => number * scale,
            "em" => number * self.em,
            "rem" => number * ROOT_FONT * scale,
            "ch" => number * crate::ui_font::zero_width(self.em),
            "vw" | "dvw" | "svw" | "lvw" => number * width / 100.,
            "vh" | "dvh" | "svh" | "lvh" => number * height / 100.,
            "vmin" => number * width.min(height) / 100.,
            "vmax" => number * width.max(height) / 100.,
            "pt" => number * scale * 4. / 3.,
            _ => return None,
        };
        px.is_finite().then_some((0., Size::px(px)))
    }

    fn sum(&self, source: &str) -> Option<(f32, Size)> {
        // CSS requires spaces around + and -.
        let mut total = (0., Size::default());
        let (mut sign, mut expect) = (1., true);
        let mut products: Vec<String> = Vec::new();
        for word in words(source) {
            // `a * b` and `a*b` are the same product.
            let joins = word.starts_with(['*', '/'])
                || products
                    .last()
                    .is_some_and(|last| last.ends_with(['*', '/']));
            match products.last_mut() {
                Some(last) if joins => last.push_str(word),
                _ => products.push(word.to_owned()),
            }
        }
        for word in &products {
            match word.as_str() {
                "+" if !expect => (sign, expect) = (1., true),
                "-" if !expect => (sign, expect) = (-1., true),
                word if expect => {
                    let (number, size) = self.product(word)?;
                    total.0 += sign * number;
                    total.1.px += sign * size.px;
                    total.1.fraction += sign * size.fraction;
                    expect = false;
                }
                _ => return None,
            }
        }
        (!expect).then_some(total)
    }

    fn product(&self, source: &str) -> Option<(f32, Size)> {
        let mut result: Option<(f32, Size)> = None;
        let mut divide = false;
        let mut rest = source;
        loop {
            let mut depth = 0;
            let end = rest.char_indices().find_map(|(at, character)| {
                match character {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    '*' | '/' if depth == 0 => return Some(at),
                    _ => {}
                }
                None
            });
            let value = self.read(&rest[..end.unwrap_or(rest.len())])?;
            result = Some(match result {
                None => value,
                Some((number, size)) => {
                    let plain = |value: &(f32, Size)| value.1 == Size::default();
                    let ((number, size), factor) = if divide {
                        (plain(&value) && value.0 != 0.)
                            .then_some(((number, size), 1. / value.0))?
                    } else if plain(&value) {
                        ((number, size), value.0)
                    } else {
                        (plain(&(number, size))).then_some((value, number))?
                    };
                    let (px, fraction) = (size.px * factor, size.fraction * factor);
                    (number * factor, Size { px, fraction })
                }
            });
            let Some(end) = end else { return result };
            divide = rest.as_bytes()[end] == b'/';
            rest = &rest[end + 1..];
        }
    }

    fn size(&self, source: &str) -> Option<Size> {
        let (number, size) = self.read(source)?;
        // Only zero can leave out its unit.
        (number == 0. && size.px.is_finite() && size.fraction.is_finite()).then_some(size)
    }

    fn px(&self, source: &str) -> Option<f32> {
        self.size(source)
            .filter(|size| size.fraction == 0.)
            .map(|size| size.px)
    }

    fn number(&self, source: &str) -> Option<f32> {
        let (number, size) = self.read(source)?;
        (size == Size::default() && number.is_finite()).then_some(number)
    }
}

pub(crate) fn color(source: &str) -> Option<[f32; 4]> {
    let source = source.trim();
    if source.starts_with('#') {
        return (!source.contains(char::is_whitespace))
            .then(|| crate::ui_html::css_color(source))
            .flatten();
    }
    let lower = source.to_ascii_lowercase();
    if let Some(arguments) = lower
        .strip_prefix("rgba(")
        .or_else(|| lower.strip_prefix("rgb("))
    {
        let parts: Vec<_> = arguments
            .strip_suffix(')')?
            .split(|c: char| matches!(c, ',' | '/') || c.is_whitespace())
            .filter(|part| !part.is_empty())
            .collect();
        let channel = |part: &str, whole: f32| match part.strip_suffix('%') {
            Some(percent) => percent.parse::<f32>().ok().map(|value| value / 100.),
            None => part.parse::<f32>().ok().map(|value| value / whole),
        };
        let alpha = match parts.len() {
            3 => 1.,
            4 => channel(parts[3], 1.)?,
            _ => return None,
        };
        let mut rgba = [0., 0., 0., alpha];
        for (value, part) in rgba.iter_mut().zip(&parts[..3]) {
            *value = channel(part, 255.)?;
        }
        return Some(rgba.map(|value| value.clamp(0., 1.)));
    }
    let hex = match lower.as_str() {
        "transparent" => "#0000",
        "black" => "#000",
        "white" => "#fff",
        "red" => "#f00",
        "lime" => "#0f0",
        "green" => "#008000",
        "blue" => "#00f",
        "yellow" => "#ff0",
        "orange" => "#ffa500",
        "purple" => "#800080",
        "cyan" | "aqua" => "#0ff",
        "magenta" | "fuchsia" => "#f0f",
        "gold" => "#ffd700",
        "pink" => "#ffc0cb",
        "brown" => "#a52a2a",
        "navy" => "#000080",
        "teal" => "#008080",
        "silver" => "#c0c0c0",
        "gray" | "grey" => "#808080",
        "darkgray" | "darkgrey" => "#a9a9a9",
        "lightgray" | "lightgrey" => "#d3d3d3",
        _ => return None,
    };
    crate::ui_html::css_color(hex)
}

fn align_items(source: &str) -> Option<taffy::AlignItems> {
    Some(match source {
        "start" | "self-start" | "left" => taffy::AlignItems::START,
        "end" | "self-end" | "right" => taffy::AlignItems::END,
        "flex-start" => taffy::AlignItems::FLEX_START,
        "flex-end" => taffy::AlignItems::FLEX_END,
        "center" => taffy::AlignItems::CENTER,
        "baseline" => taffy::AlignItems::BASELINE,
        "stretch" => taffy::AlignItems::STRETCH,
        "normal" | "auto" => taffy::AlignItems::NORMAL,
        _ => return None,
    })
}

fn align_content(source: &str) -> Option<taffy::AlignContent> {
    Some(match source {
        "start" | "left" => taffy::AlignContent::START,
        "end" | "right" => taffy::AlignContent::END,
        "flex-start" => taffy::AlignContent::FLEX_START,
        "flex-end" => taffy::AlignContent::FLEX_END,
        "center" => taffy::AlignContent::CENTER,
        "stretch" => taffy::AlignContent::STRETCH,
        "space-between" => taffy::AlignContent::SPACE_BETWEEN,
        "space-around" => taffy::AlignContent::SPACE_AROUND,
        "space-evenly" => taffy::AlignContent::SPACE_EVENLY,
        "normal" => taffy::AlignContent::NORMAL,
        _ => return None,
    })
}

/// One to four values for top, right, bottom and left.
fn edges<T: Copy>(values: &[T]) -> Option<[T; 4]> {
    Some(match *values {
        [all] => [all; 4],
        [y, x] => [y, x, y, x],
        [top, x, bottom] => [top, x, bottom, x],
        [top, right, bottom, left] => [top, right, bottom, left],
        _ => return None,
    })
}

const EDGES: [&str; 4] = ["top", "right", "bottom", "left"];

/// Properties that change nothing in a still image of the HUD.
const WITHOUT_EFFECT: &[&str] = &[
    "cursor",
    "pointer-events",
    "touch-action",
    "user-select",
    "-webkit-user-select",
    "-webkit-touch-callout",
    "-webkit-tap-highlight-color",
    "-webkit-font-smoothing",
    "outline",
    "outline-offset",
    "transition",
    "font-variant-numeric",
    "font-family",
    "will-change",
    "appearance",
];

impl Computed {
    pub fn initial(screen: &Screen) -> Self {
        Self {
            variables: BTreeMap::new(),
            color: [1.; 4],
            font_size: ROOT_FONT * screen.scale,
            weight: 400,
            italic: false,
            line_height: LineHeight::Normal,
            letter_spacing: 0.,
            uppercase: false,
            rtl: screen.rtl,
            align: Align::Start,
            wrap: true,
            text_shadow: Vec::new(),
            display: Display::Inline,
            inline_level: true,
            position: Position::Static,
            inset: [None; 4],
            margin: [Some(Size::default()); 4],
            padding: [Size::default(); 4],
            border: [0.; 4],
            border_color: None,
            radius: Size::default(),
            size: [None; 2],
            min: [None; 2],
            max: [None; 2],
            aspect: None,
            border_box: false,
            background: None,
            gradients: Vec::new(),
            box_shadow: Vec::new(),
            opacity: 1.,
            translate: [Size::default(); 2],
            rotate: 0.,
            zoom: 1.,
            content: String::new(),
            pixelated: false,
            visible: true,
            column: false,
            reverse: false,
            flex_wrap: false,
            grow: 0.,
            shrink: 1.,
            basis: None,
            gap: [Size::default(); 2],
            align_items: None,
            align_self: None,
            justify_items: None,
            justify_self: None,
            align_content: None,
            justify_content: None,
            columns: Vec::new(),
            rows: Vec::new(),
            grid_column: [Placement::Auto; 2],
            grid_row: [Placement::Auto; 2],
            flow_column: false,
        }
    }

    /// The style of a box without rules of its own.
    pub fn inherit(parent: &Self, screen: &Screen) -> Self {
        Self {
            variables: parent.variables.clone(),
            color: parent.color,
            font_size: parent.font_size,
            weight: parent.weight,
            italic: parent.italic,
            line_height: parent.line_height,
            letter_spacing: parent.letter_spacing,
            uppercase: parent.uppercase,
            rtl: parent.rtl,
            align: parent.align,
            wrap: parent.wrap,
            text_shadow: parent.text_shadow.clone(),
            visible: parent.visible,
            ..Self::initial(screen)
        }
    }

    fn new(declarations: &[&Declaration], parent: Option<&Self>, screen: &Screen) -> Self {
        let mut style = parent.map_or_else(
            || Self::initial(screen),
            |parent| Self::inherit(parent, screen),
        );
        for declaration in declarations.iter().filter(|d| d.name.starts_with("--")) {
            let value = style.substitute(&declaration.value, 0);
            if let Some(value) = value {
                style.variables.insert(declaration.name.clone(), value);
            }
        }
        let values: Vec<_> = declarations
            .iter()
            .filter(|d| !d.name.starts_with("--"))
            .filter_map(|d| Some((d.name.as_str(), style.substitute(&d.value, 0)?)))
            .collect();
        // Every other length can depend on the font size.
        for (name, value) in &values {
            match *name {
                "font-size" => {
                    style.set_font_size(value, parent, screen);
                }
                "font" => {
                    style.set_font(value, parent, screen, true);
                }
                // `inset-inline-start` and its like depend on it.
                "direction" => {
                    style.apply(name, value, parent, screen);
                }
                _ => {}
            }
        }
        for (name, value) in &values {
            style.apply(name, value, parent, screen);
        }
        style
    }

    fn substitute(&self, value: &str, depth: usize) -> Option<String> {
        let Some(start) = value.find("var(") else {
            return Some(value.to_owned());
        };
        if depth > 16 {
            return None;
        }
        let mut open = 1;
        let inner = &value[start + 4..];
        let end = inner.char_indices().find_map(|(at, character)| {
            match character {
                '(' => open += 1,
                ')' => open -= 1,
                _ => {}
            }
            (open == 0).then_some(at)
        })?;
        let (name, fallback) = match inner[..end].split_once(',') {
            Some((name, fallback)) => (name.trim(), Some(fallback.trim())),
            None => (inner[..end].trim(), None),
        };
        let replacement = self.variables.get(name).map(String::as_str).or(fallback)?;
        let text = format!("{}{replacement}{}", &value[..start], &inner[end + 1..]);
        self.substitute(&text, depth + 1)
    }

    fn set_font_size(&mut self, value: &str, parent: Option<&Self>, screen: &Screen) -> bool {
        let em = parent.map_or(ROOT_FONT * screen.scale, |parent| parent.font_size);
        let px = |px: f32| Some(px * screen.scale);
        let size = match value {
            "inherit" => Some(em),
            "smaller" => Some(em / 1.2),
            "larger" => Some(em * 1.2),
            "small" => px(13.),
            "medium" => px(16.),
            "large" => px(18.),
            _ => Units { em, screen }.size(value).map(|size| size.of(em)),
        };
        if let Some(size) = size.filter(|size| size.is_finite()) {
            self.font_size = size.clamp(0., 512.);
        }
        size.is_some()
    }

    /// `font: STYLE WEIGHT SIZE/LINE-HEIGHT FAMILY`. The size applies first,
    /// because other declarations use it.
    fn set_font(
        &mut self,
        value: &str,
        parent: Option<&Self>,
        screen: &Screen,
        only_size: bool,
    ) -> bool {
        if value == "inherit" {
            if let Some(parent) = parent {
                if only_size {
                    self.font_size = parent.font_size;
                } else {
                    self.weight = parent.weight;
                    self.italic = parent.italic;
                    self.line_height = parent.line_height;
                }
            }
            return true;
        }
        let (mut weight, mut italic) = (400, false);
        for word in words(value) {
            if let Some(number) = font_weight(word) {
                weight = number;
                continue;
            }
            match word {
                "italic" | "oblique" => italic = true,
                "normal" => {}
                _ => {
                    // The next word is the size. A family follows it.
                    let parts = split_top(word, |c| c == '/');
                    if only_size {
                        return self.set_font_size(parts[0], parent, screen);
                    }
                    self.weight = weight;
                    self.italic = italic;
                    self.line_height = LineHeight::Normal;
                    return parts
                        .get(1)
                        .is_none_or(|line| self.set_line_height(line, screen));
                }
            }
        }
        false
    }

    fn set_line_height(&mut self, value: &str, screen: &Screen) -> bool {
        let em = self.font_size;
        let units = Units { em, screen };
        let height = if value == "normal" {
            Some(LineHeight::Normal)
        } else if let Some(factor) = units.number(value) {
            Some(LineHeight::Factor(factor))
        } else {
            units.size(value).map(|size| LineHeight::Px(size.of(em)))
        };
        if let Some(height) = height {
            self.line_height = height;
        }
        height.is_some()
    }

    fn glow(&self, value: &str, units: &Units<'_>) -> Option<Glow> {
        let (mut lengths, mut tint) = (Vec::new(), self.color);
        for word in words(value) {
            match units.px(word) {
                Some(length) => lengths.push(length),
                None => tint = self.paint(word)?,
            }
        }
        let axis = |index: usize| lengths.get(index).copied().unwrap_or(0.);
        (2..=4).contains(&lengths.len()).then(|| Glow {
            offset: [axis(0), axis(1)],
            blur: axis(2).max(0.),
            spread: axis(3),
            color: tint,
        })
    }

    fn paint(&self, value: &str) -> Option<[f32; 4]> {
        if value.eq_ignore_ascii_case("currentcolor") {
            Some(self.color)
        } else {
            color(value)
        }
    }

    fn gradient(&self, value: &str, units: &Units<'_>) -> Option<Gradient> {
        let (radial, arguments) = match value.strip_prefix("linear-gradient(") {
            Some(arguments) => (false, arguments),
            None => (true, value.strip_prefix("radial-gradient(")?),
        };
        let mut parts = split_top(arguments.strip_suffix(')')?, |c| c == ',');
        let head = parts.first()?;
        let mut shape = if radial {
            GradientShape::Radial {
                center: [0.5; 2],
                circle: false,
            }
        } else {
            GradientShape::Linear(std::f32::consts::PI)
        };
        if self.paint(words(head).first()?).is_none() {
            if radial {
                let (form, place) = head.split_once("at ").unwrap_or((head, "center"));
                let circle = match form.trim() {
                    "circle" | "circle farthest-corner" => true,
                    "" | "ellipse" | "farthest-corner" | "ellipse farthest-corner" => false,
                    _ => return None,
                };
                let mut center = [0.5; 2];
                for (index, word) in words(place).into_iter().enumerate() {
                    match word {
                        "center" => {}
                        "left" => center[0] = 0.,
                        "right" => center[0] = 1.,
                        "top" => center[1] = 0.,
                        "bottom" => center[1] = 1.,
                        _ => {
                            let place = units.size(word).filter(|size| size.px == 0.)?;
                            *center.get_mut(index)? = place.fraction;
                        }
                    }
                }
                shape = GradientShape::Radial { center, circle };
            } else if let Some(degrees) = head.strip_suffix("deg") {
                shape = GradientShape::Linear(degrees.trim().parse::<f32>().ok()?.to_radians());
            } else {
                shape = GradientShape::Linear(match *head {
                    "to top" => 0.,
                    "to right" => std::f32::consts::FRAC_PI_2,
                    "to bottom" => std::f32::consts::PI,
                    "to left" => 1.5 * std::f32::consts::PI,
                    _ => return None,
                });
            }
            parts.remove(0);
        }
        let mut stops = Vec::new();
        for part in parts {
            let words = words(part);
            let tint = self.paint(words.first()?)?;
            if words.len() == 1 {
                stops.push((tint, None));
            }
            for place in &words[1..] {
                stops.push((tint, Some(units.size(place)?)));
            }
        }
        (2..=16)
            .contains(&stops.len())
            .then_some(Gradient { shape, stops })
    }

    fn set_background(&mut self, value: &str, units: &Units<'_>) -> bool {
        let (mut tint, mut gradients) = (None, Vec::new());
        for layer in split_top(value, |c| c == ',') {
            if layer == "none" {
            } else if let Some(color) = self.paint(layer) {
                tint = Some(color);
            } else if let Some(gradient) = self.gradient(layer, units) {
                gradients.push(gradient);
            } else {
                return false;
            }
        }
        self.background = tint;
        self.gradients = gradients;
        true
    }

    fn set_border(&mut self, value: &str, edges: &[usize], units: &Units<'_>) -> bool {
        let (mut width, mut visible) = (3. * units.screen.scale, false);
        for word in words(value) {
            if matches!(word, "none" | "hidden" | "0") {
                visible = false;
                width = 0.;
            } else if matches!(
                word,
                "solid" | "outset" | "inset" | "double" | "dashed" | "dotted" | "ridge" | "groove"
            ) {
                visible = true;
            } else if let Some(length) = units.px(word) {
                width = length;
            } else if let Some(tint) = self.paint(word) {
                self.border_color = Some(tint);
            } else {
                return false;
            }
        }
        for &edge in edges {
            self.border[edge] = if visible { width.max(0.) } else { 0. };
        }
        true
    }

    fn set_transform(&mut self, value: &str, units: &Units<'_>) -> bool {
        (self.translate, self.rotate, self.zoom) = ([Size::default(); 2], 0., 1.);
        if value == "none" {
            return true;
        }
        for function in words(value) {
            let Some((name, arguments)) = function
                .strip_suffix(')')
                .and_then(|function| function.split_once('('))
            else {
                return false;
            };
            let parts = split_top(arguments, |c| c == ',');
            let size = |index: usize| match parts.get(index) {
                Some(part) => units.size(part),
                None => Some(Size::default()),
            };
            let applied = match name {
                "translate" => size(0).zip(size(1)).map(|(x, y)| self.translate = [x, y]),
                "translateX" => size(0).map(|x| self.translate[0] = x),
                "translateY" => size(0).map(|y| self.translate[1] = y),
                "scale" => units.number(arguments).map(|zoom| self.zoom = zoom),
                "rotate" => arguments
                    .strip_suffix("deg")
                    .and_then(|degrees| degrees.trim().parse::<f32>().ok())
                    .map(|degrees| self.rotate = degrees.to_radians()),
                _ => None,
            };
            if applied.is_none() {
                return false;
            }
        }
        true
    }

    fn set_flex(&mut self, value: &str, units: &Units<'_>) -> bool {
        let zero = Some(Size::default());
        (self.grow, self.shrink, self.basis) = match value {
            "none" => (0., 0., None),
            "auto" => (1., 1., None),
            "initial" => (0., 1., None),
            _ => (1., 1., zero),
        };
        if matches!(value, "none" | "auto" | "initial") {
            return true;
        }
        let mut numbers = 0;
        for word in words(value) {
            if let Some(number) = units.number(word) {
                if numbers == 0 {
                    self.grow = number;
                } else {
                    self.shrink = number;
                }
                numbers += 1;
            } else if word == "auto" {
                self.basis = None;
            } else if let Some(size) = units.size(word) {
                self.basis = Some(size);
            } else {
                return false;
            }
        }
        true
    }

    /// Returns whether the engine draws the value as a browser would.
    fn apply(&mut self, name: &str, value: &str, parent: Option<&Self>, screen: &Screen) -> bool {
        let em = self.font_size;
        let units = Units { em, screen };
        let auto = |value: &str| match value {
            "auto" | "none" => Some(None),
            _ => units.size(value).map(Some),
        };
        fn set<T>(target: &mut T, value: Option<T>) -> bool {
            match value {
                Some(value) => {
                    *target = value;
                    true
                }
                None => false,
            }
        }
        let list =
            |value: &str| -> Option<Vec<Auto>> { words(value).into_iter().map(auto).collect() };
        if WITHOUT_EFFECT.contains(&name) {
            return true;
        }
        if value == "inherit" {
            let Some(parent) = parent else { return true };
            match name {
                "color" => self.color = parent.color,
                "font" => return self.set_font(value, Some(parent), screen, false),
                "background" | "background-color" => self.background = parent.background,
                "font-weight" => self.weight = parent.weight,
                "font-size" => {}
                _ => return false,
            }
            return true;
        }
        let (first, last) = if self.rtl { (1, 3) } else { (3, 1) };
        let edge = |prefix: &str| {
            let edge = name.strip_prefix(prefix)?;
            match edge {
                "block-start" => Some(0),
                "inline-end" => Some(last),
                "block-end" => Some(2),
                "inline-start" => Some(first),
                _ if prefix == "inset-" => None,
                _ => EDGES.iter().position(|name| *name == edge),
            }
            .filter(|_| !prefix.is_empty() || !edge.contains('-'))
        };
        if let Some(edge) = edge("inset-").or_else(|| edge("")) {
            return set(&mut self.inset[edge], auto(value));
        }
        if let Some(edge) = edge("margin-") {
            return set(&mut self.margin[edge], auto(value));
        }
        if let Some(edge) = edge("padding-") {
            return set(&mut self.padding[edge], units.size(value));
        }
        if let Some(edge) = edge("border-") {
            return self.set_border(value, &[edge], &units);
        }
        match name {
            "display" => {
                let (display, inline) = match value {
                    "none" => (Display::None, false),
                    "block" => (Display::Block, false),
                    "inline" => (Display::Inline, true),
                    "inline-block" => (Display::Block, true),
                    "flex" => (Display::Flex, false),
                    "inline-flex" => (Display::Flex, true),
                    "grid" => (Display::Grid, false),
                    "inline-grid" => (Display::Grid, true),
                    _ => return false,
                };
                (self.display, self.inline_level) = (display, inline);
                true
            }
            "position" => set(
                &mut self.position,
                match value {
                    "static" => Some(Position::Static),
                    "relative" => Some(Position::Relative),
                    "absolute" => Some(Position::Absolute),
                    "fixed" => Some(Position::Fixed),
                    _ => None,
                },
            ),
            "inset" => set(&mut self.inset, list(value).and_then(|v| edges(&v))),
            "direction" => {
                self.rtl = value == "rtl";
                matches!(value, "rtl" | "ltr")
            }
            "margin" => set(&mut self.margin, list(value).and_then(|v| edges(&v))),
            "padding" => {
                let sizes: Option<Vec<_>> =
                    words(value).into_iter().map(|v| units.size(v)).collect();
                set(&mut self.padding, sizes.and_then(|v| edges(&v)))
            }
            "border" => self.set_border(value, &[0, 1, 2, 3], &units),
            "border-color" => {
                let tint = self.paint(value);
                set(&mut self.border_color, tint.map(Some))
            }
            "border-width" => {
                let sizes: Option<Vec<_>> = words(value).into_iter().map(|v| units.px(v)).collect();
                set(&mut self.border, sizes.and_then(|v| edges(&v)))
            }
            "border-radius" => set(&mut self.radius, units.size(value)),
            "width" => set(&mut self.size[0], auto(value)),
            "height" => set(&mut self.size[1], auto(value)),
            "min-width" => set(&mut self.min[0], auto(value)),
            "min-height" => set(&mut self.min[1], auto(value)),
            "max-width" => set(&mut self.max[0], auto(value)),
            "max-height" => set(&mut self.max[1], auto(value)),
            "aspect-ratio" if value == "auto" => {
                self.aspect = None;
                true
            }
            "aspect-ratio" => {
                let (width, height) = value.split_once('/').unwrap_or((value, "1"));
                let ratio = units.number(width).zip(units.number(height));
                set(&mut self.aspect, ratio.map(|(w, h)| Some(w / h)))
            }
            "box-sizing" => {
                self.border_box = value == "border-box";
                matches!(value, "border-box" | "content-box")
            }
            "color" => {
                let tint = match value {
                    "currentColor" | "currentcolor" => Some(self.color),
                    _ => color(value),
                };
                set(&mut self.color, tint)
            }
            "background" => self.set_background(value, &units),
            "background-color" => {
                let tint = self.paint(value);
                set(&mut self.background, tint.map(Some))
            }
            "box-shadow" | "text-shadow" => {
                let glows = if value == "none" {
                    Some(Vec::new())
                } else {
                    split_top(value, |c| c == ',')
                        .into_iter()
                        .map(|part| self.glow(part, &units))
                        .collect()
                };
                let target = if name == "box-shadow" {
                    &mut self.box_shadow
                } else {
                    &mut self.text_shadow
                };
                set(target, glows)
            }
            "opacity" => set(
                &mut self.opacity,
                units.number(value).map(|n| n.clamp(0., 1.)),
            ),
            "visibility" => {
                self.visible = value == "visible";
                matches!(value, "visible" | "hidden")
            }
            "transform" => self.set_transform(value, &units),
            "font" => self.set_font(value, parent, screen, false),
            "font-size" => {
                let mut probe = self.clone();
                probe.set_font_size(value, parent, screen)
            }
            "font-weight" => set(&mut self.weight, font_weight(value)),
            "font-style" => {
                self.italic = matches!(value, "italic" | "oblique");
                true
            }
            "line-height" => self.set_line_height(value, screen),
            "letter-spacing" => {
                let spacing = if value == "normal" {
                    Some(0.)
                } else {
                    units.px(value)
                };
                set(&mut self.letter_spacing, spacing)
            }
            "text-transform" => {
                self.uppercase = value == "uppercase";
                matches!(value, "uppercase" | "none")
            }
            "text-align" => set(
                &mut self.align,
                match value {
                    "start" => Some(Align::Start),
                    "left" => Some(Align::Left),
                    "center" => Some(Align::Center),
                    "right" => Some(Align::Right),
                    "end" => Some(Align::End),
                    _ => None,
                },
            ),
            "white-space" => {
                self.wrap = value == "normal";
                matches!(value, "normal" | "nowrap")
            }
            "content" => {
                let text = value.trim_matches(['"', '\'']);
                self.content = text.to_owned();
                text.len() + 2 == value.len()
            }
            "image-rendering" => {
                self.pixelated = value == "pixelated";
                true
            }
            "flex-direction" => {
                self.column = value.starts_with("column");
                self.reverse = value.ends_with("-reverse");
                value.starts_with("row") || self.column
            }
            "flex-wrap" => {
                self.flex_wrap = value == "wrap";
                matches!(value, "wrap" | "nowrap")
            }
            "flex-flow" => words(value).into_iter().all(|word| {
                let name = if word.contains("wrap") {
                    "flex-wrap"
                } else {
                    "flex-direction"
                };
                self.apply(name, word, parent, screen)
            }),
            "flex" => self.set_flex(value, &units),
            "flex-grow" => set(&mut self.grow, units.number(value)),
            "flex-shrink" => set(&mut self.shrink, units.number(value)),
            "flex-basis" => set(&mut self.basis, auto(value)),
            "gap" => {
                let sizes: Option<Vec<_>> =
                    words(value).into_iter().map(|v| units.size(v)).collect();
                let gap = sizes.and_then(|sizes| match *sizes {
                    [both] => Some([both; 2]),
                    [row, column] => Some([row, column]),
                    _ => None,
                });
                set(&mut self.gap, gap)
            }
            "row-gap" => set(&mut self.gap[0], units.size(value)),
            "column-gap" => set(&mut self.gap[1], units.size(value)),
            "align-items" => set(&mut self.align_items, align_items(value).map(Some)),
            "align-self" => set(&mut self.align_self, align_items(value).map(Some)),
            "justify-items" => set(&mut self.justify_items, align_items(value).map(Some)),
            "justify-self" => set(&mut self.justify_self, align_items(value).map(Some)),
            "align-content" => set(&mut self.align_content, align_content(value).map(Some)),
            "justify-content" => set(&mut self.justify_content, align_content(value).map(Some)),
            "place-items" | "place-self" | "place-content" => {
                let parts = words(value);
                let (Some(block), Some(inline)) = (parts.first(), parts.last()) else {
                    return false;
                };
                let kind = &name["place-".len()..];
                self.apply(&format!("align-{kind}"), block, parent, screen)
                    && self.apply(&format!("justify-{kind}"), inline, parent, screen)
            }
            "grid-template-columns" => set(&mut self.columns, tracks(value, &units)),
            "grid-template-rows" => set(&mut self.rows, tracks(value, &units)),
            "grid-column" => set(&mut self.grid_column, placement(value)),
            "grid-row" => set(&mut self.grid_row, placement(value)),
            "grid-auto-flow" => {
                self.flow_column = value == "column";
                matches!(value, "row" | "column")
            }
            _ => false,
        }
    }

    /// The area inside the border.
    pub fn padding_box(&self, rect: HudRect) -> HudRect {
        let [top, right, bottom, left] = self.border;
        HudRect {
            x: rect.x + left,
            y: rect.y + top,
            width: (rect.width - left - right).max(0.),
            height: (rect.height - top - bottom).max(0.),
        }
    }

    pub fn border_color(&self) -> [f32; 4] {
        self.border_color.unwrap_or(self.color)
    }
}

fn font_weight(value: &str) -> Option<u16> {
    match value {
        "normal" => Some(400),
        "bold" | "bolder" => Some(700),
        "lighter" => Some(300),
        _ => value
            .parse()
            .ok()
            .filter(|weight| (1..=1000).contains(weight)),
    }
}

fn tracks(value: &str, units: &Units<'_>) -> Option<Vec<Track>> {
    let track = |word: &str| -> Option<Track> {
        let fraction = |word: &str| word.strip_suffix("fr")?.parse().ok();
        if word == "auto" {
            return Some(Track::Auto);
        }
        if let Some(fr) = fraction(word) {
            return Some(Track::Fraction {
                min_content: true,
                fr,
            });
        }
        if let Some(range) = word.strip_prefix("minmax(") {
            let (min, max) = range.strip_suffix(')')?.split_once(',')?;
            let zero = units.size(min).is_some_and(|size| size == Size::default());
            return zero.then_some(Track::Fraction {
                min_content: false,
                fr: fraction(max.trim())?,
            });
        }
        units.size(word).map(Track::Fixed)
    };
    let mut output = Vec::new();
    if value == "none" {
        return Some(output);
    }
    for word in words(value) {
        if let Some(repeat) = word.strip_prefix("repeat(") {
            let (count, list) = repeat.strip_suffix(')')?.split_once(',')?;
            let count: usize = count.trim().parse().ok()?;
            let list: Option<Vec<_>> = words(list).into_iter().map(track).collect();
            let list = list?;
            if count * list.len() > 64 {
                return None;
            }
            for _ in 0..count {
                output.extend(&list);
            }
        } else {
            output.push(track(word)?);
        }
    }
    (output.len() <= 64).then_some(output)
}

fn placement(value: &str) -> Option<[Placement; 2]> {
    let line = |part: &str| -> Option<Placement> {
        let part = part.trim();
        if part == "auto" {
            return Some(Placement::Auto);
        }
        if let Some(count) = part.strip_prefix("span ") {
            let count: u16 = count.trim().parse().ok()?;
            return (1..=64).contains(&count).then_some(Placement::Span(count));
        }
        let line: i16 = part.parse().ok()?;
        (line != 0 && line.abs() <= 65).then_some(Placement::Line(line))
    };
    let mut parts = value.split('/');
    let start = line(parts.next()?)?;
    let end = parts.next().map_or(Some(Placement::Auto), line)?;
    Some([start, end])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_html::HudDocument;

    fn screen(width: u32, height: u32) -> Screen {
        Screen {
            viewport: Viewport {
                width,
                height,
                insets: [10, 0, 30, 0],
            },
            scale: 2.,
            touch: false,
            rtl: false,
        }
    }

    /// The computed style of the first element with class `x`.
    fn style(css: &str, markup: &str, screen: &Screen) -> Computed {
        let document = HudDocument::parse(markup.as_bytes(), &[]).unwrap();
        let elements = elements(document.children());
        let sheet = Sheet::parse([css]).unwrap();
        let shown = vec![Shown::default(); elements.len()];
        let target = elements
            .iter()
            .position(|e| e.attributes.get("class").is_some_and(|c| c == "x"))
            .unwrap();
        let mut path = vec![target];
        while let Some(parent) = elements[path[path.len() - 1]].parent {
            path.push(parent);
        }
        let mut computed: Option<Computed> = None;
        for index in path.into_iter().rev() {
            computed = sheet.compute(&elements, &shown, index, None, computed.as_ref(), screen);
        }
        computed.unwrap()
    }

    #[test]
    fn selectors_cascade_and_inherit() {
        let markup =
            r#"<section class="a"><div><p class="x" data-move="KeyW">A</p></div></section>"#;
        let width = |css: &str| style(css, markup, &screen(800, 600)).size[0].map(|w| w.px);
        assert_eq!(width("p{width:1px}.x{width:2px}p{width:3px}"), Some(4.));
        assert_eq!(width(".a .x{width:5px}.x{width:2px}"), Some(10.));
        assert_eq!(width(".a>.x{width:5px}"), None);
        assert_eq!(width("div > .x{width:5px}"), Some(10.));
        assert_eq!(width("[data-move=KeyW]{width:5px}"), Some(10.));
        assert_eq!(width("p:not([hidden]){width:5px}"), Some(10.));
        assert_eq!(width("p:hover,p:first-child{width:5px}"), Some(10.));
        assert_eq!(
            width(".x{width:5px!important}.a div .x{width:1px}"),
            Some(10.)
        );
        assert_eq!(width("p,p::selection{width:5px}"), None);
        let inherited = style(
            "section{--ink:#f00;color:var(--ink);font:italic 700 20px/1.5 system-ui}div{letter-spacing:.1em}",
            markup,
            &screen(800, 600),
        );
        assert_eq!(inherited.color, [1., 0., 0., 1.]);
        assert_eq!((inherited.font_size, inherited.weight), (40., 700));
        assert!(inherited.italic && (inherited.letter_spacing - 4.).abs() < 1e-4);
        assert_eq!(inherited.line_height, LineHeight::Factor(1.5));
    }

    #[test]
    fn lengths_and_media_queries_follow_the_screen() {
        let markup = r#"<div class="x"></div>"#;
        let read = |value: &str| {
            let computed = style(&format!(".x{{width:{value}}}"), markup, &screen(800, 600));
            computed.size[0].map(|size| (size.px, size.fraction))
        };
        assert_eq!(read("10vw"), Some((80., 0.)));
        assert_eq!(read("min(500px,91vw)"), Some((728., 0.)));
        assert_eq!(read("clamp(10px,50vw,30px)"), Some((60., 0.)));
        assert_eq!(read("calc(50% + 19px)"), Some((38., 0.5)));
        assert_eq!(read("calc(2 * (3px + 1em))"), Some((76., 0.)));
        assert_eq!(
            read("max(12px,env(safe-area-inset-bottom))"),
            Some((30., 0.))
        );
        assert_eq!(read("min(50%,4px)"), None);
        let wide = |query: &str, screen: &Screen| {
            let css = format!("@media{query}{{.x{{width:1px}}}}");
            style(&css, markup, screen).size[0].is_some()
        };
        assert!(wide("(max-width:400px)", &screen(800, 600)));
        assert!(!wide("(max-width:399px)", &screen(800, 600)));
        assert!(wide(
            "(pointer:coarse),(max-width:700px)",
            &screen(800, 600)
        ));
        assert!(!wide(
            "(pointer:coarse) and (max-width:700px)",
            &screen(800, 600)
        ));
        assert!(wide("(max-aspect-ratio:3/5)", &screen(300, 600)));
    }

    #[test]
    fn values_without_support_are_reported() {
        let css =
            "p{color:#fff;float:left;width:min(50%,4px)}p::marker{color:#000}@supports(x:y){}";
        let sheet = Sheet::parse([css]).unwrap();
        assert_eq!(
            sheet.problems(&[]),
            [
                "@supports(x:y)",
                "float:left",
                "p::marker",
                "width:min(50%,4px)"
            ]
        );
        assert_eq!(decode_entities("a&nbsp;&lt;&#183;&x &"), "a\u{a0}<·&x &");
    }
}
