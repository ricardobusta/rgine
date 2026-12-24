//! Device input and the controls menu of the native players. A player reports
//! what its devices do. This maps it to the project's controls, lets the user
//! change the mapping and keeps the changes with the saved game.
use crate::{
    native_checkpoint::open_saves,
    native_failure::wrap,
    platform::{Display, SaveSlots, Storage},
    ui_layout::{HudLayout, HudNode, HudStyle, Length, layout_hud_scaled},
};
use anyhow::Result;
use rgine_runtime::{
    ControlRow, CookTarget, DeviceClass, Gamepad, Input, InputMapper, MappingReport, MenuStep,
    PREFERENCES, Pointer, PointerPhase, Project, RemapStyle,
};

const SLOT: &str = "input-bindings";
const TARGET: Option<CookTarget> = if cfg!(target_os = "windows") {
    Some(CookTarget::Windows)
} else if cfg!(target_os = "macos") {
    Some(CookTarget::Macos)
} else if cfg!(target_os = "ios") {
    Some(CookTarget::Ios)
} else if cfg!(target_os = "android") {
    Some(CookTarget::Android)
} else if cfg!(target_os = "linux") {
    Some(CookTarget::Linux)
} else {
    // Other systems use the bindings that apply to every target.
    None
};
const TOUCH: bool = cfg!(any(target_os = "ios", target_os = "android"));

#[derive(Default)]
pub struct NativeControls {
    mapper: Option<InputMapper>,
    saves: Option<Box<dyn SaveSlots>>,
    look: [f32; 2],
    screen: Option<Screen>,
}

impl NativeControls {
    /// Read the project's controls and the user's changes. A failed read
    /// leaves the defaults in place and is returned for the log.
    pub(crate) fn open(&mut self, project: &Project, storage: &dyn Storage) -> Result<Result<()>> {
        let mut mapper = InputMapper::new(&project.manifest, TARGET)?;
        let restored = if mapper.configurable() {
            self.restore(&mut mapper, storage, project.manifest.save_id.as_deref())
        } else {
            Ok(())
        };
        self.mapper = Some(mapper);
        Ok(restored)
    }

    fn restore(
        &mut self,
        mapper: &mut InputMapper,
        storage: &dyn Storage,
        save_id: Option<&str>,
    ) -> Result<()> {
        self.saves = open_saves(storage, save_id)?;
        if let Some(saves) = &self.saves
            && let Some((version, payload)) = saves.load(SLOT)?
        {
            mapper.restore(version, &payload)?;
        }
        Ok(())
    }

    pub(crate) fn is_ready(&self) -> bool {
        self.mapper.is_some()
    }

    /// The mapping in use, for prompts in the HUD.
    pub fn mapper(&self) -> Option<&InputMapper> {
        self.mapper.as_ref()
    }

    /// `code` is the physical key and `text` what it types. Returns whether a
    /// control or the menu uses it.
    pub fn key(&mut self, code: &str, text: &str, down: bool, repeat: bool) -> bool {
        let used = self
            .mapper
            .as_mut()
            .is_some_and(|mapper| mapper.key(code, text, down, repeat));
        self.follow_menu();
        used
    }

    /// Mouse buttons use the browser's numbers.
    pub fn mouse(&mut self, button: u8, down: bool) -> bool {
        // Clicks in the menu choose cells. Only a capture takes a button.
        let used = self
            .mapper
            .as_mut()
            .is_some_and(|mapper| mapper.mouse(button, down));
        self.follow_menu();
        used
    }

    pub fn gamepads(&mut self, connected: Vec<Gamepad>) {
        if let Some(mapper) = &mut self.mapper {
            mapper.gamepads(connected);
        }
        self.follow_menu();
    }

    /// Motion of a captured mouse, in degrees.
    pub fn look(&mut self, x: f32, y: f32) {
        if self.screen.is_none() {
            self.look[0] += x;
            self.look[1] += y;
        }
    }

    /// A HUD button.
    pub(crate) fn action(&mut self, action: &str) {
        if let Some(mapper) = &mut self.mapper {
            mapper.touch_action(action);
        }
    }

    /// Release everything, for example when the window loses the focus.
    pub fn clear(&mut self) {
        self.look = [0.; 2];
        if let Some(mapper) = &mut self.mapper {
            mapper.clear();
        }
    }

    /// The controls of one tick, with what the HUD's controls add.
    pub(crate) fn take(&mut self, movement: [f32; 2], turn: [f32; 2]) -> Input {
        let look = std::mem::take(&mut self.look);
        match &mut self.mapper {
            Some(mapper) => {
                mapper.touch_axes(movement, [look[0] + turn[0], look[1] + turn[1]]);
                mapper.take()
            }
            None => Input::default(),
        }
    }

    // Controls menu.

    pub(crate) fn configurable(&self) -> bool {
        self.mapper.as_ref().is_some_and(InputMapper::configurable)
    }

    pub fn is_open(&self) -> bool {
        self.screen.is_some()
    }

    /// Open or close the menu. The game keeps running without input.
    pub fn show(&mut self, open: bool) {
        let open = open && self.configurable();
        if open == self.is_open() {
            return;
        }
        self.look = [0.; 2];
        if let Some(mapper) = &mut self.mapper {
            mapper.set_menu_open(open);
        }
        self.screen = open.then(Screen::default);
    }

    /// Apply controller and keyboard steps, and save a changed mapping.
    fn follow_menu(&mut self) {
        let steps = match &mut self.mapper {
            Some(mapper) => mapper.take_steps(),
            None => return,
        };
        for step in steps {
            let Some(screen) = &mut self.screen else {
                return;
            };
            let Some(mapper) = &self.mapper else { return };
            if let Some(choice) = screen.step(step, &mapper.report()) {
                self.choose(choice);
            }
        }
        self.save();
    }

    fn save(&mut self) {
        let Some(mapper) = &mut self.mapper else {
            return;
        };
        if !mapper.take_changed() {
            return;
        }
        let message = match &mut self.saves {
            None => "Controls apply until the game closes.",
            Some(saves) => match saves.replace(SLOT, PREFERENCES, &mapper.preferences()) {
                Ok(()) => "Controls saved.",
                Err(error) => {
                    eprintln!("Controls could not be saved: {error:#}");
                    "Controls apply until the game closes. They could not be saved."
                }
            },
        };
        mapper.set_message(message);
    }

    fn choose(&mut self, choice: Choice) {
        let (Some(mapper), Some(screen)) = (&mut self.mapper, &mut self.screen) else {
            return;
        };
        let player = screen.player + 1;
        let result = match choice {
            Choice::Done => {
                self.show(false);
                return;
            }
            Choice::Reset => {
                mapper.reset();
                Ok(())
            }
            Choice::Player => {
                screen.player = (screen.player + 1) % mapper.players();
                mapper.cancel_capture();
                Ok(())
            }
            Choice::Clear => match screen.chosen(&mapper.report()) {
                Some((row, class)) => mapper.unbind(player, &row.id, class),
                None => Ok(()),
            },
            Choice::Cell(row, class) => {
                screen.cell = (row, class);
                match screen.chosen(&mapper.report()) {
                    Some((row, class)) => mapper.begin_capture(player, &row.id, class),
                    None => Ok(()),
                }
            }
        };
        if let Err(error) = result {
            mapper.set_message(format!("{error:#}"));
        }
        self.save();
    }

    /// Follow a mouse button or finger while the menu is open. A choice needs
    /// a press and release at the same place. A drag scrolls.
    pub(crate) fn pointer(&mut self, display: Display, pointer: &Pointer) {
        let Some(report) = self.mapper.as_ref().map(InputMapper::report) else {
            return;
        };
        let Some(screen) = &mut self.screen else {
            return;
        };
        let hit = screen
            .layout(display, &report)
            .ok()
            .and_then(|layout| layout.action_at(pointer.x, pointer.y).map(str::to_owned))
            .and_then(|name| Choice::parse(&name));
        match pointer.phase {
            PointerPhase::Down => {
                screen.pressed = hit;
                screen.drag = Some(pointer.y);
            }
            PointerPhase::Move => {
                let row = ROW * display.hud_scale;
                if let Some(from) = screen.drag {
                    let rows = ((from - pointer.y) / row).trunc();
                    if rows != 0. {
                        screen.drag = Some(from - rows * row);
                        screen.pressed = None;
                        screen.scroll(rows as isize, &report);
                    }
                }
            }
            PointerPhase::Up | PointerPhase::Cancel => {
                screen.drag = None;
                let pressed = screen.pressed.take();
                if matches!(pointer.phase, PointerPhase::Up)
                    && let Some(choice) = pressed.filter(|pressed| hit == Some(*pressed))
                {
                    self.choose(choice);
                }
            }
        }
    }

    pub fn scroll(&mut self, rows: isize) {
        if let (Some(mapper), Some(screen)) = (&self.mapper, &mut self.screen) {
            screen.scroll(rows, &mapper.report());
        }
    }

    /// Replace the HUD with the open menu. Touch devices without a button for
    /// it in the HUD get one from the engine.
    pub(crate) fn decorate(
        &mut self,
        hud: Option<HudLayout>,
        display: Display,
        has_button: bool,
    ) -> Result<Option<HudLayout>> {
        if let (Some(mapper), Some(screen)) = (&self.mapper, &mut self.screen) {
            return screen.layout(display, &mapper.report()).map(Some);
        }
        if !TOUCH || has_button || !self.configurable() {
            return Ok(hud);
        }
        let style = HudStyle {
            safe_area: true,
            ..Default::default()
        };
        let mut button = HudNode::new(
            "rgine-controls",
            HudStyle {
                right: Some(Length::Px(12.)),
                top: Some(Length::Px(12.)),
                width: Some(Length::Px(88.)),
                height: Some(Length::Px(44.)),
                ..button_style(false)
            },
        )
        .with_action(crate::ui_html::OPEN_CONTROLS);
        button.text = Some("Controls".into());
        let root = HudNode::new("rgine-controls-area", style).with_child(button);
        let mut layout = hud.unwrap_or_default();
        layout
            .nodes
            .extend(layout_hud_scaled(&[root], display.viewport, display.hud_scale)?.nodes);
        Ok(Some(layout))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Cell(usize, DeviceClass),
    Done,
    Player,
    Clear,
    Reset,
}

impl Choice {
    fn name(self) -> String {
        match self {
            Self::Cell(row, DeviceClass::Keyboard) => format!("key {row}"),
            Self::Cell(row, DeviceClass::Gamepad) => format!("pad {row}"),
            Self::Done => "done".into(),
            Self::Player => "player".into(),
            Self::Clear => "clear".into(),
            Self::Reset => "reset".into(),
        }
    }

    fn parse(name: &str) -> Option<Self> {
        if let Some((device, row)) = name.split_once(' ') {
            let class = match device {
                "key" => DeviceClass::Keyboard,
                "pad" => DeviceClass::Gamepad,
                _ => return None,
            };
            return Some(Self::Cell(row.parse().ok()?, class));
        }
        [Self::Done, Self::Player, Self::Clear, Self::Reset]
            .into_iter()
            .find(|choice| choice.name() == name)
    }
}

struct Screen {
    player: u8,
    cell: (usize, DeviceClass),
    /// The highlighted button under the list, if the highlight left the list.
    button: Option<usize>,
    first: usize,
    rows: usize,
    pressed: Option<Choice>,
    drag: Option<f32>,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            player: 0,
            cell: (0, DeviceClass::Keyboard),
            button: None,
            first: 0,
            rows: 1,
            pressed: None,
            drag: None,
        }
    }
}

const ROW: f32 = 44.;
const WHITE: [f32; 4] = [1.; 4];
const MUTED: [f32; 4] = [0.68, 0.71, 0.85, 1.];
const GOLD: [f32; 4] = [1., 0.82, 0.4, 1.];
const DARK: [f32; 4] = [0.08, 0.09, 0.16, 1.];

fn button_style(chosen: bool) -> HudStyle {
    HudStyle {
        background: Some(if chosen { GOLD } else { [0.2, 0.23, 0.37, 1.] }),
        color: Some(if chosen { DARK } else { WHITE }),
        font_size: Some(14.),
        text_centered: true,
        ..Default::default()
    }
}

impl Screen {
    fn list<'a>(&self, report: &'a MappingReport) -> &'a [ControlRow] {
        report
            .players
            .get(usize::from(self.player))
            .map_or(&[], |player| player.controls.as_slice())
    }

    fn chosen<'a>(&self, report: &'a MappingReport) -> Option<(&'a ControlRow, DeviceClass)> {
        self.list(report)
            .get(self.cell.0)
            .map(|row| (row, self.cell.1))
    }

    fn buttons(report: &MappingReport) -> Vec<(Choice, String)> {
        let mut buttons = vec![(Choice::Done, "Done".to_owned())];
        if report.players.len() > 1 {
            buttons.push((Choice::Player, "Next player".into()));
        }
        if report.style == RemapStyle::Free {
            buttons.push((Choice::Clear, "Clear".into()));
        }
        buttons.push((Choice::Reset, "Defaults".into()));
        buttons
    }

    fn scroll(&mut self, rows: isize, report: &MappingReport) {
        let last = self.list(report).len().saturating_sub(self.rows);
        self.first = self.first.saturating_add_signed(rows).min(last);
    }

    fn step(&mut self, step: MenuStep, report: &MappingReport) -> Option<Choice> {
        let buttons = Self::buttons(report);
        let last = self.list(report).len().saturating_sub(1);
        match (step, self.button) {
            (MenuStep::Back, _) => return Some(Choice::Done),
            (MenuStep::Accept, Some(button)) => {
                return Some(buttons[button.min(buttons.len() - 1)].0);
            }
            (MenuStep::Accept, None) => return Some(Choice::Cell(self.cell.0, self.cell.1)),
            (MenuStep::Up, Some(_)) => self.button = None,
            (MenuStep::Up, None) => self.cell.0 = self.cell.0.saturating_sub(1),
            (MenuStep::Down, None) if self.cell.0 >= last => self.button = Some(0),
            (MenuStep::Down, None) => self.cell.0 += 1,
            (MenuStep::Down, Some(_)) => {}
            (MenuStep::Left, Some(button)) => self.button = Some(button.saturating_sub(1)),
            (MenuStep::Right, Some(button)) => {
                self.button = Some((button + 1).min(buttons.len() - 1));
            }
            (MenuStep::Left, None) => self.cell.1 = DeviceClass::Keyboard,
            (MenuStep::Right, None) => self.cell.1 = DeviceClass::Gamepad,
        }
        // Keep the highlight in view.
        self.first = self
            .first
            .clamp((self.cell.0 + 1).saturating_sub(self.rows), self.cell.0);
        None
    }

    fn layout(&mut self, display: Display, report: &MappingReport) -> Result<HudLayout> {
        let scale = display.hud_scale;
        let [top, right, bottom, left] = display.viewport.insets;
        let full = [display.viewport.width, display.viewport.height].map(|v| v as f32 / scale);
        let safe = [
            full[0] - (left + right) as f32 / scale,
            full[1] - (top + bottom) as f32 / scale,
        ];
        let card = [
            (safe[0] - 24.).clamp(1., 760.),
            (safe[1] - 24.).clamp(1., 620.),
        ];
        let inner = (card[0] - 40.).max(1.);
        let mut nodes = Vec::new();
        let mut add = |rect: [f32; 4], style: HudStyle, text: &str, choice: Option<Choice>| {
            // The overlay insets text that is not centered by 12 pixels.
            let inset = if text.is_empty() || style.text_centered {
                0.
            } else {
                12. / scale
            };
            let id = choice.map_or_else(|| format!("line-{}", nodes.len()), Choice::name);
            let mut node = HudNode::new(
                format!("rgine-controls-{id}"),
                HudStyle {
                    left: Some(Length::Px(rect[0] - inset)),
                    top: Some(Length::Px(rect[1] - inset)),
                    width: Some(Length::Px(rect[2].max(0.))),
                    height: Some(Length::Px(rect[3].max(0.))),
                    ..style
                },
            );
            // One line of text. A cell shows the start of a long device name.
            let line = wrap(text, 14., (rect[2] - 8.).max(1.)).into_iter().next();
            node.text = line.filter(|line| !line.trim().is_empty());
            node.action = choice.map(Choice::name);
            nodes.push(node);
        };
        let fill = |background| HudStyle {
            background: Some(background),
            ..Default::default()
        };
        let text = |color, size| HudStyle {
            color: Some(color),
            font_size: Some(size),
            ..Default::default()
        };
        let x = left as f32 / scale + (safe[0] - card[0]) / 2.;
        let mut y = top as f32 / scale + (safe[1] - card[1]) / 2.;
        let end = y + card[1];
        add(
            [0., 0., full[0], full[1]],
            fill([0.02, 0.03, 0.08, 0.72]),
            "",
            None,
        );
        add([x, y, card[0], card[1]], fill(DARK), "", None);
        let x = x + 20.;
        y += 16.;
        let title = match report.players.len() {
            1 => "Controls".to_owned(),
            _ => format!("Controls of player {}", self.player + 1),
        };
        add([x, y, inner, 28.], text(WHITE, 20.), &title, None);
        y += 32.;
        let line = if !report.message.is_empty() {
            report.message.as_str()
        } else if report.style == RemapStyle::FixedLayout {
            "Choose a control and press the button to trade places with."
        } else {
            "Choose a cell and press the new input."
        };
        let tone = if report.capturing { GOLD } else { MUTED };
        add([x, y, inner, 22.], text(tone, 14.), line, None);
        y += 30.;
        let third = (inner - 16.) / 3.;
        let list = report
            .players
            .get(usize::from(self.player))
            .map_or(&[][..], |player| &player.controls);
        let foot = end - 16. - ROW;
        self.rows = (((foot - 8. - y) / ROW) as usize).max(1);
        self.first = self.first.min(list.len().saturating_sub(self.rows));
        for (index, row) in list.iter().enumerate().skip(self.first).take(self.rows) {
            add([x, y + 10., third, ROW], text(WHITE, 14.), &row.title, None);
            for (column, class, inputs, editable) in [
                (
                    1.,
                    DeviceClass::Keyboard,
                    &row.keyboard,
                    row.change_keyboard,
                ),
                (2., DeviceClass::Gamepad, &row.gamepad, row.change_gamepad),
            ] {
                let chosen = self.button.is_none() && self.cell == (index, class);
                let mut style = button_style(chosen);
                if !editable {
                    style.background = chosen.then_some([0.3, 0.3, 0.36, 1.]);
                    style.color = Some(MUTED);
                }
                let label = match inputs.as_slice() {
                    [] if editable => "Unassigned".to_owned(),
                    [] => "-".to_owned(),
                    inputs => inputs.join(", "),
                };
                let rect = [x + column * (third + 8.), y, third, ROW - 6.];
                add(rect, style, &label, Some(Choice::Cell(index, class)));
            }
            y += ROW;
        }
        let buttons = Self::buttons(report);
        let count = buttons.len() as f32;
        let wide = ((inner - (count - 1.) * 8.) / count).min(120.);
        for (index, (choice, label)) in buttons.into_iter().enumerate() {
            let rect = [x + index as f32 * (wide + 8.), foot, wide, ROW];
            let style = button_style(self.button == Some(index));
            add(rect, style, &label, Some(choice));
        }
        layout_hud_scaled(&nodes, display.viewport, scale)
    }
}

#[cfg(all(test, feature = "sqlite"))]
mod tests {
    use super::*;
    use crate::native_checkpoint::SqliteStorage;
    use rgine_runtime::Viewport;
    use std::path::Path;

    fn project(input: &str) -> Result<Project> {
        let manifest = format!(
            "version = 1\nname = 'Menu'\ndescription = 'Controls'\nentry = 'room'\n\
             save_id = 'rgine.controls'\nactions = ['jump','fire']\n{input}\n\
             [scenes]\nroom = 'room.json'\n"
        );
        Project::read(|path| {
            Ok(match path {
                "game.toml" => manifest.clone().into_bytes(),
                "room.json" => br#"{"version":1,"id":"room","script":"room.rhai"}"#.to_vec(),
                _ => b"fn update(state, event) { #{state:state} }".to_vec(),
            })
        })
    }

    fn open(input: &str, data: &Path) -> Result<NativeControls> {
        let mut controls = NativeControls::default();
        controls.open(&project(input)?, &SqliteStorage(data.into()))??;
        Ok(controls)
    }

    fn display(width: u32, height: u32) -> Display {
        Display {
            viewport: Viewport {
                width,
                height,
                insets: [94, 0, 68, 0],
            },
            hud_scale: 2.,
        }
    }

    fn layout(controls: &mut NativeControls, display: Display) -> HudLayout {
        controls.decorate(None, display, false).unwrap().unwrap()
    }

    fn tap(controls: &mut NativeControls, display: Display, name: &str) {
        let rect = layout(controls, display)
            .rect(&format!("rgine-controls-{name}"))
            .unwrap();
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let pointer = Pointer {
                id: 1,
                phase,
                x: rect.x + rect.width / 2.,
                y: rect.y + rect.height / 2.,
            };
            controls.pointer(display, &pointer);
        }
    }

    fn row(controls: &NativeControls, id: &str) -> usize {
        let report = controls.mapper().unwrap().report();
        let mut rows = report.players[0].controls.iter();
        rows.position(|row| row.id == id).unwrap()
    }

    fn press(controls: &mut NativeControls, code: &str) {
        controls.key(code, "", true, false);
        controls.key(code, "", false, false);
    }

    #[test]
    fn the_menu_changes_and_saves_a_key() -> Result<()> {
        let data = tempfile::tempdir()?;
        let mut controls = open("[input]", data.path())?;
        let screen = display(1600, 1600);
        controls.show(true);
        assert!(controls.is_open());
        let jump = row(&controls, "jump");
        for _ in 0..jump {
            press(&mut controls, "ArrowDown");
        }
        press(&mut controls, "Enter");
        assert!(controls.mapper().unwrap().is_capturing());
        press(&mut controls, "KeyJ");
        assert_eq!(controls.mapper().unwrap().message(), "Controls saved.");
        assert!(controls.take([0.; 2], [0.; 2]).actions.is_empty());
        // The chosen cell can be cleared again, here by touch.
        let fire = row(&controls, "fire");
        controls.scroll(isize::MAX);
        tap(&mut controls, screen, &format!("key {fire}"));
        controls.mouse(0, true);
        assert_eq!(
            controls.mapper().unwrap().prompt(1, "fire").as_deref(),
            Some("Left mouse button")
        );
        tap(&mut controls, screen, "clear");
        tap(&mut controls, screen, "done");
        assert!(!controls.is_open());
        press(&mut controls, "Space");
        press(&mut controls, "KeyJ");
        assert_eq!(controls.take([0.; 2], [0.; 2]).actions, ["jump"]);

        let mut next = open("[input]", data.path())?;
        press(&mut next, "KeyJ");
        assert_eq!(next.take([0.; 2], [0.; 2]).actions, ["jump"]);
        // A saved mapping that no longer fits leaves the defaults.
        let taken = "[input]\n[input.bindings.fire]\nkeyboard = ['KeyJ']";
        let mut broken = NativeControls::default();
        assert!(
            broken
                .open(&project(taken)?, &SqliteStorage(data.path().into()))?
                .is_err()
        );
        press(&mut broken, "Space");
        assert_eq!(broken.take([0.; 2], [0.; 2]).actions, ["jump"]);
        Ok(())
    }

    #[test]
    fn the_menu_fits_phones_and_scrolls() -> Result<()> {
        let data = tempfile::tempdir()?;
        let mut controls = open("[input]\nmax_players = 2", data.path())?;
        controls.show(true);
        for screen in [display(640, 1136), display(1136, 640), display(2400, 1600)] {
            for _ in 0..40 {
                press(&mut controls, "ArrowDown");
            }
            for node in &layout(&mut controls, screen).nodes[1..] {
                let rect = node.rect;
                assert!(rect.x >= 0. && rect.x + rect.width <= screen.viewport.width as f32);
                assert!(rect.y >= 94.);
                if node.action.is_some() {
                    assert!(rect.y + rect.height <= screen.viewport.height as f32 - 68.);
                    assert!(rect.height >= 76. && rect.width >= 80.);
                }
            }
        }
        tap(&mut controls, display(640, 1136), "player");
        let titled = layout(&mut controls, display(640, 1136));
        let title = |text: &str| {
            titled
                .nodes
                .iter()
                .any(|node| node.text.as_deref() == Some(text))
        };
        assert!(title("Controls of player 2"));
        Ok(())
    }

    #[test]
    fn projects_without_an_input_table_have_no_menu() -> Result<()> {
        let data = tempfile::tempdir()?;
        let mut controls = open("", data.path())?;
        controls.show(true);
        assert!(!controls.is_open());
        assert!(
            controls
                .decorate(None, display(640, 1136), false)?
                .is_none()
        );
        Ok(())
    }
}
