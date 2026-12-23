//! Error window, log file and crash notice shared by the native players. It
//! uses only the engine font and overlay, so it works without the game's
//! scripts, assets or HUD.
use crate::{
    DesktopSurface,
    native_host::{Display, NativeHost},
    ui_layout::{HudLayout, HudNode, HudStyle, Length, layout_hud_scaled},
};
use anyhow::Result;
use rgine_runtime::{
    BuildIdentity, BuildMode, BundlePlayer, Defect, FailureReport, Session, error_code,
    install_panic_hook, take_panic,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        mpsc::{self, SyncSender},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const MAX_LOG: u64 = 1024 * 1024;
/// A key or tap already on its way must not dismiss a new window unseen.
const GUARD: Duration = Duration::from_millis(400);
const PLATFORM: &str = std::env::consts::OS;

/// Run player code and turn a panic on any engine thread into an error.
pub fn catch<T>(run: impl FnOnce() -> Result<T>) -> Result<T> {
    let result = catch_unwind(AssertUnwindSafe(run));
    match (result, take_panic()) {
        (Ok(Ok(value)), None) => Ok(value),
        (Ok(Err(error)), None) => Err(error),
        (_, Some(panic)) => {
            let error = anyhow::Error::from(Defect::new(Defect::PANIC, panic.message));
            Err(match panic.trace {
                Some(trace) => error.context(Trace(trace)),
                None => error,
            })
        }
        (Err(_), None) => Err(Defect::new(Defect::PANIC, "panic without a message").into()),
    }
}

/// Stack carried beside a panic. It appears in the report, not in the message.
#[derive(Debug)]
struct Trace(String);

impl std::fmt::Display for Trace {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("engine panic")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Resume,
    Restart,
    Copy,
    Quit,
}

impl Choice {
    fn name(self) -> &'static str {
        match self {
            Self::Resume => "resume",
            Self::Restart => "restart",
            Self::Copy => "copy",
            Self::Quit => "quit",
        }
    }
}

enum Entry {
    Line(String),
    Running(bool),
    Flush(mpsc::Sender<()>),
}

/// Lines go to a background thread, so the game loop does no file access.
struct LogFile {
    sender: SyncSender<Entry>,
    path: PathBuf,
}

impl LogFile {
    /// Returns the end of the last log when that run did not finish.
    fn open(data_dir: &Path, name: &str) -> Result<(Self, Option<String>)> {
        let directory = data_dir.join("logs");
        fs::create_dir_all(&directory)?;
        let stem: String = name
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .take(64)
            .collect();
        let path = directory.join(format!("{stem}.log"));
        let mut marker = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join(format!("{stem}.running")))?;
        // Another copy of the game holds the lock while it runs normally.
        let alone = !matches!(marker.try_lock(), Err(fs::TryLockError::WouldBlock));
        let mut state = String::new();
        if alone {
            marker.read_to_string(&mut state)?;
        }
        let crashed = (!state.is_empty()).then(|| tail(&path)).transpose()?;
        let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
        let previous = directory.join(format!("{stem}.previous.log"));
        let current = path.clone();
        let (sender, entries) = mpsc::sync_channel::<Entry>(256);
        std::thread::Builder::new()
            .name("rgine-log".into())
            .spawn(move || {
                for entry in entries {
                    let written = match entry {
                        Entry::Line(line) => {
                            rotate(&mut file, &current, &previous, line.len() as u64)
                                .and_then(|()| writeln!(file, "{line}"))
                        }
                        Entry::Running(on) if alone => mark(&mut marker, on),
                        Entry::Running(_) => Ok(()),
                        Entry::Flush(done) => {
                            let _ = done.send(());
                            Ok(())
                        }
                    };
                    if let Err(error) = written {
                        eprintln!("Could not write the game log: {error}");
                    }
                }
            })?;
        Ok((Self { sender, path }, crashed))
    }

    /// A full queue drops the line. The session keeps the newest records.
    fn line(&self, line: String) {
        let _ = self.sender.try_send(Entry::Line(line));
    }

    fn important(&self, entry: Entry) {
        let (done, wait) = mpsc::channel();
        if self.sender.send(entry).is_ok() && self.sender.send(Entry::Flush(done)).is_ok() {
            let _ = wait.recv_timeout(Duration::from_secs(2));
        }
    }
}

fn rotate(file: &mut File, path: &Path, previous: &Path, extra: u64) -> std::io::Result<()> {
    if file.metadata()?.len() + extra > MAX_LOG {
        fs::copy(path, previous)?;
        file.set_len(0)?;
    }
    Ok(())
}

fn mark(marker: &mut File, on: bool) -> std::io::Result<()> {
    marker.set_len(0)?;
    marker.seek(SeekFrom::Start(0))?;
    marker.write_all(if on { b"running" } else { b"" })
}

fn tail(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let start = file.metadata()?.len().saturating_sub(16 * 1024);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    let text = match (start, text.split_once('\n')) {
        (1.., Some((_, rest))) => rest,
        _ => text.as_ref(),
    };
    // Older runs in the same file say nothing about this one.
    let run = text.rfind("\nStarted ").map_or(text, |at| &text[at + 1..]);
    Ok(run.trim_end().to_owned())
}

struct Panel {
    title: &'static str,
    summary: String,
    details: String,
    count: u64,
    resumable: bool,
    scroll: usize,
    rows: usize,
    lines: usize,
    copied: Option<bool>,
    opened: Instant,
    pressed: Option<Choice>,
    drag: Option<f32>,
}

/// Counts and shows the failures of one player process.
pub struct Failures {
    build: BuildIdentity,
    name: String,
    graphics: String,
    seen: Vec<(String, u64)>,
    total: u64,
    panel: Option<Panel>,
    log: Option<LogFile>,
    cursor: u64,
}

impl Failures {
    pub fn new(build: BuildIdentity, name: &str, data_dir: Option<&Path>) -> Self {
        install_panic_hook();
        let mut failures = Self {
            build,
            name: name.into(),
            graphics: "graphics not started".into(),
            seen: Vec::new(),
            total: 0,
            panel: None,
            log: None,
            cursor: 0,
        };
        let Some(data_dir) = data_dir else {
            return failures;
        };
        match LogFile::open(data_dir, name) {
            Ok((log, crashed)) => {
                let started = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |time| time.as_secs());
                let build = &failures.build;
                let known = |value: &Option<String>| value.clone().unwrap_or("unknown".into());
                log.important(Entry::Line(format!(
                    "Started {name}, build {}, engine {}, {PLATFORM}, Unix time {started}",
                    known(&build.build_id),
                    known(&build.engine.commit)
                )));
                log.important(Entry::Running(true));
                failures.log = Some(log);
                if let Some(details) = crashed {
                    failures.show(
                        "The last run ended unexpectedly",
                        "The game closed before it could show an error. This is the end of its log."
                            .into(),
                        details,
                        1,
                        true,
                    );
                    // The newest lines are closest to the cause.
                    failures.scroll(isize::MAX);
                }
            }
            Err(error) => eprintln!("Game log unavailable: {error:#}"),
        }
        failures
    }

    pub fn development(&self) -> bool {
        self.build.mode() == BuildMode::Development
    }

    pub fn total(&self) -> u64 {
        self.total
    }

    pub fn log_path(&self) -> Option<&Path> {
        self.log.as_ref().map(|log| log.path.as_path())
    }

    pub fn is_open(&self) -> bool {
        self.panel.is_some()
    }

    /// Copy new session records to the log file.
    pub fn follow(&mut self, session: &Session) {
        let Some(log) = &self.log else { return };
        for record in session.log().follow(&mut self.cursor) {
            let line = record.to_string();
            if self.build.mode() == BuildMode::Development {
                eprintln!("{line}");
            }
            log.line(line);
        }
    }

    /// Whether the process is expected to be alive. A suspended mobile game
    /// can be ended by the system without a fault of its own.
    pub fn set_running(&self, on: bool) {
        if let Some(log) = &self.log {
            log.important(Entry::Running(on));
        }
    }

    /// Log a failure and open the window, or count a repeat in the open one.
    pub fn report(&mut self, error: &anyhow::Error, session: Option<&Session>, resumable: bool) {
        if let Some(session) = session {
            self.follow(session);
        }
        let code = error_code(error);
        let trace = error.downcast_ref::<Trace>().map(|trace| trace.0.as_str());
        let message = match trace {
            Some(_) => error.root_cause().to_string(),
            None => format!("{error:#}"),
        };
        let key = format!("{code}: {message}");
        self.total += 1;
        let count = match self.seen.iter_mut().find(|(seen, _)| *seen == key) {
            Some((_, count)) => {
                *count += 1;
                *count
            }
            None => {
                if self.seen.len() < 64 {
                    self.seen.push((key, 1));
                }
                1
            }
        };
        let details = FailureReport {
            code,
            message: &message,
            count,
            build: &self.build,
            platform: &format!("{PLATFORM} {}", std::env::consts::ARCH),
            graphics: &self.graphics,
            game: session,
            trace,
        }
        .to_string();
        eprintln!("{details}");
        if let Some(log) = &self.log {
            log.important(Entry::Line(details.clone()));
        }
        let (title, summary) = if self.development() {
            ("The game stopped on an error", message)
        } else {
            (
                "Something went wrong",
                "The game ran into a problem. You can try to continue. If it happens again, \
                 restart the game and send the text below to its developer."
                    .into(),
            )
        };
        self.show(title, summary, details, count, resumable);
    }

    fn show(
        &mut self,
        title: &'static str,
        summary: String,
        details: String,
        count: u64,
        resumable: bool,
    ) {
        self.panel = Some(Panel {
            title,
            summary,
            details,
            count,
            resumable,
            scroll: 0,
            rows: 1,
            lines: usize::MAX,
            copied: None,
            opened: Instant::now(),
            pressed: None,
            drag: None,
        });
    }

    pub fn details(&self) -> Option<&str> {
        self.panel.as_ref().map(|panel| panel.details.as_str())
    }

    /// The label under which a keyboard key reaches the window.
    pub fn key(&mut self, code: &str) -> Option<Choice> {
        let panel = self.panel.as_mut()?;
        let page = panel.rows.saturating_sub(1).max(1) as isize;
        match code {
            "ArrowUp" => panel.scroll_by(-1),
            "ArrowDown" => panel.scroll_by(1),
            "PageUp" => panel.scroll_by(-page),
            "PageDown" => panel.scroll_by(page),
            _ => {}
        }
        if panel.opened.elapsed() < GUARD {
            return None;
        }
        match code {
            "Enter" | "NumpadEnter" if panel.resumable => Some(Choice::Resume),
            "Enter" | "NumpadEnter" | "KeyR" => Some(Choice::Restart),
            "KeyC" => Some(Choice::Copy),
            "KeyQ" => Some(Choice::Quit),
            _ => None,
        }
    }

    pub fn scroll(&mut self, lines: isize) {
        if let Some(panel) = &mut self.panel {
            panel.scroll_by(lines);
        }
    }

    /// Follow one mouse button or finger. A choice needs a press and release
    /// on the same button. A drag scrolls the details.
    pub fn pointer(
        &mut self,
        display: Display,
        down: Option<bool>,
        x: f32,
        y: f32,
    ) -> Option<Choice> {
        let hit = self.layout(display).ok()?;
        let hit = hit.action_at(x, y).map(str::to_owned);
        let panel = self.panel.as_mut()?;
        let choice = [Choice::Resume, Choice::Restart, Choice::Copy, Choice::Quit]
            .into_iter()
            .find(|choice| hit.as_deref() == Some(choice.name()));
        match down {
            Some(true) => {
                panel.pressed = choice.filter(|_| panel.opened.elapsed() >= GUARD);
                panel.drag = choice.is_none().then_some(y);
                None
            }
            None => {
                let line = LINE * display.hud_scale;
                if let Some(from) = panel.drag {
                    let lines = ((from - y) / line).trunc();
                    if lines != 0. {
                        panel.drag = Some(from - lines * line);
                        panel.scroll_by(lines as isize);
                    }
                }
                None
            }
            Some(false) => {
                panel.drag = None;
                panel
                    .pressed
                    .take()
                    .filter(|pressed| choice == Some(*pressed))
            }
        }
    }

    pub fn touch(&mut self, display: Display, touch: winit::event::Touch) -> Option<Choice> {
        use winit::event::TouchPhase;
        let down = match touch.phase {
            TouchPhase::Started => Some(true),
            TouchPhase::Moved => None,
            TouchPhase::Ended => Some(false),
            TouchPhase::Cancelled => return None,
        };
        let [x, y] = [touch.location.x as f32, touch.location.y as f32];
        self.pointer(display, down, x, y)
    }

    pub fn copy(&mut self, copy: impl FnOnce(&str) -> Result<()>) {
        if let Some(panel) = &mut self.panel {
            let copied = copy(&panel.details);
            if let Err(error) = &copied {
                eprintln!("Could not copy the error: {error:#}");
            }
            panel.copied = Some(copied.is_ok());
        }
    }

    pub fn close(&mut self) {
        self.panel = None;
    }

    pub fn layout(&mut self, display: Display) -> Result<HudLayout> {
        let log = self.log_path().map(|path| path.display().to_string());
        let Some(panel) = &mut self.panel else {
            return Ok(HudLayout::default());
        };
        panel.layout(display, log.as_deref())
    }

    /// Mark counted errors and notices over a running game.
    pub fn decorate(
        &self,
        hud: Option<HudLayout>,
        display: Display,
        notice: Option<&str>,
    ) -> Result<Option<HudLayout>> {
        let errors = (self.development() && self.total > 0).then(|| match self.total {
            1 => "1 error".to_owned(),
            total => format!("{total} errors"),
        });
        if errors.is_none() && notice.is_none() {
            return Ok(hud);
        }
        let mut root = HudNode::new(
            "rgine-notices",
            HudStyle {
                safe_area: true,
                ..Default::default()
            },
        );
        for (id, text, top, color) in [
            (
                "rgine-errors",
                errors.as_deref(),
                true,
                [0.61, 0.11, 0.19, 1.],
            ),
            ("rgine-notice", notice, false, [0.13, 0.11, 0.19, 0.9]),
        ] {
            let Some(text) = text else { continue };
            let mut node = HudNode::new(
                id,
                HudStyle {
                    right: Some(Length::Px(0.)),
                    top: top.then_some(Length::Px(0.)),
                    bottom: (!top).then_some(Length::Px(0.)),
                    width: Some(Length::Px(width(text, 13.) + 16.)),
                    height: Some(Length::Px(24.)),
                    background: Some(color),
                    color: Some([1.; 4]),
                    font_size: Some(13.),
                    text_centered: true,
                    ..Default::default()
                },
            );
            node.text = Some(text.into());
            root = root.with_child(node);
        }
        let mut layout = hud.unwrap_or_default();
        layout
            .nodes
            .extend(layout_hud_scaled(&[root], display.viewport, display.hud_scale)?.nodes);
        Ok(Some(layout))
    }
}

fn font() -> &'static fontdue::Font {
    static FONT: OnceLock<fontdue::Font> = OnceLock::new();
    FONT.get_or_init(|| {
        let bytes: &[u8] = include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf");
        fontdue::Font::from_bytes(bytes, Default::default()).expect("the bundled font is valid")
    })
}

pub(crate) fn width(text: &str, size: f32) -> f32 {
    text.chars()
        .map(|c| font().metrics(c, size).advance_width)
        .sum()
}

/// Break at spaces where possible. Long paths and hashes break anywhere.
pub(crate) fn wrap(text: &str, size: f32, limit: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for source in text.lines() {
        let mut line = String::new();
        let mut used = 0.;
        for c in source.chars().map(|c| if c.is_control() { ' ' } else { c }) {
            let advance = font().metrics(c, size).advance_width;
            if used + advance > limit && !line.is_empty() {
                let rest = match line.rfind(' ').filter(|at| *at * 2 > line.len()) {
                    Some(at) => line.split_off(at + 1),
                    None => String::new(),
                };
                lines.push(std::mem::take(&mut line));
                used = width(&rest, size);
                line = rest;
            }
            line.push(c);
            used += advance;
        }
        lines.push(line);
    }
    lines
}

const LINE: f32 = 18.;
const DETAIL: f32 = 13.;
const BUTTON: f32 = 44.;

impl Panel {
    fn scroll_by(&mut self, lines: isize) {
        self.scroll = self
            .scroll
            .saturating_add_signed(lines)
            .min(self.lines.saturating_sub(self.rows));
    }

    fn layout(&mut self, display: Display, log: Option<&str>) -> Result<HudLayout> {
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
        let mut id = 0;
        let mut add = |x: f32,
                       y: f32,
                       w: f32,
                       h: f32,
                       style: HudStyle,
                       text: Option<String>,
                       action: Option<Choice>| {
            id += 1;
            // The overlay insets text that is not centered by 12 pixels.
            let inset = if text.is_some() && !style.text_centered {
                12. / scale
            } else {
                0.
            };
            let (x, y) = (x - inset, y - inset);
            let mut node = HudNode::new(
                action.map_or_else(
                    || format!("rgine-error-{id}"),
                    |a| format!("rgine-error-{}", a.name()),
                ),
                HudStyle {
                    left: Some(Length::Px(x)),
                    top: Some(Length::Px(y)),
                    width: Some(Length::Px(w.max(0.))),
                    height: Some(Length::Px(h.max(0.))),
                    ..style
                },
            );
            node.text = text.filter(|text| !text.trim().is_empty());
            node.action = action.map(|action| action.name().into());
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
        const WHITE: [f32; 4] = [1.; 4];
        const MUTED: [f32; 4] = [0.68, 0.71, 0.85, 1.];
        const GOLD: [f32; 4] = [1., 0.82, 0.4, 1.];
        let x = left as f32 / scale + (safe[0] - card[0]) / 2.;
        let mut y = top as f32 / scale + (safe[1] - card[1]) / 2.;
        let end = y + card[1];
        add(
            0.,
            0.,
            full[0],
            full[1],
            fill([0.02, 0.03, 0.08, 0.72]),
            None,
            None,
        );
        add(
            x,
            y,
            card[0],
            card[1],
            fill([0.08, 0.09, 0.16, 1.]),
            None,
            None,
        );
        add(x, y, card[0], 5., fill([0.9, 0.28, 0.3, 1.]), None, None);
        let x = x + 20.;
        y += 16.;
        add(
            x,
            y,
            inner,
            28.,
            text(WHITE, 20.),
            Some(self.title.into()),
            None,
        );
        y += 34.;
        let mut lines = wrap(&self.summary, 15., inner);
        lines.truncate(4);
        for line in lines {
            add(x, y, inner, 22., text(WHITE, 15.), Some(line), None);
            y += 22.;
        }
        if self.count > 1 {
            let count = format!("This error happened {} times.", self.count);
            add(x, y, inner, 22., text(GOLD, 15.), Some(count), None);
            y += 22.;
        }
        if !self.resumable {
            let note = "The game cannot continue safely. Restart it to play again.";
            add(x, y, inner, 22., text(MUTED, 14.), Some(note.into()), None);
            y += 22.;
        }
        y += 8.;
        let foot = end - 16. - BUTTON - 26.;
        let rows = ((foot - y - 12.) / LINE).max(1.);
        self.rows = rows as usize;
        let details = wrap(&self.details, DETAIL, inner - 16.);
        self.lines = details.len();
        self.scroll_by(0);
        add(
            x,
            y,
            inner,
            foot - y,
            fill([0.035, 0.05, 0.11, 1.]),
            None,
            None,
        );
        let shown = details.into_iter().skip(self.scroll).take(self.rows);
        for (row, line) in shown.enumerate() {
            let y = y + 6. + row as f32 * LINE;
            add(
                x + 8.,
                y,
                inner - 16.,
                LINE,
                text([0.81, 0.84, 0.96, 1.], DETAIL),
                Some(line),
                None,
            );
        }
        let hint = if self.lines > self.rows {
            let last = self.scroll + self.rows;
            format!(
                "Lines {} to {last} of {}. Scroll for more.",
                self.scroll + 1,
                self.lines
            )
        } else {
            log.map(|path| format!("Log: {path}")).unwrap_or_default()
        };
        let hint = wrap(&hint, 12., inner).into_iter().next();
        add(x, foot + 4., inner, 18., text(MUTED, 12.), hint, None);
        let copy = match self.copied {
            None => "Copy",
            Some(true) => "Copied",
            Some(false) => "Not copied",
        };
        let buttons: Vec<_> = [
            (Choice::Resume, "Continue"),
            (Choice::Restart, "Restart"),
            (Choice::Copy, copy),
            (Choice::Quit, "Quit"),
        ]
        .into_iter()
        .filter(|(choice, _)| self.resumable || *choice != Choice::Resume)
        .collect();
        let count = buttons.len() as f32;
        let wide = ((inner - (count - 1.) * 8.) / count).min(120.);
        for (index, (choice, label)) in buttons.into_iter().enumerate() {
            let primary = index == 0;
            let style = HudStyle {
                background: Some(if primary { GOLD } else { [0.2, 0.23, 0.37, 1.] }),
                color: Some(if primary {
                    [0.08, 0.09, 0.16, 1.]
                } else {
                    WHITE
                }),
                font_size: Some(14.),
                text_centered: true,
                ..Default::default()
            };
            let x = x + index as f32 * (wide + 8.);
            add(
                x,
                end - 16. - BUTTON,
                wide,
                BUTTON,
                style,
                Some(label.into()),
                Some(choice),
            );
        }
        layout_hud_scaled(&nodes, display.viewport, scale)
    }
}

/// A packaged game with its failures. Players own the window and its events.
pub struct NativeGame {
    pub host: NativeHost,
    pub failures: Failures,
    open: Box<dyn Fn() -> Result<BundlePlayer>>,
    data_dir: PathBuf,
}

impl NativeGame {
    /// `package` is the packaged `project.json`.
    pub fn new(
        package: &[u8],
        name: &str,
        data_dir: &Path,
        log_dir: Option<&Path>,
        open: impl Fn() -> Result<BundlePlayer> + 'static,
    ) -> Result<Self> {
        let build: BuildIdentity = serde_json::from_slice(package)?;
        let mode = build.mode();
        let failures = Failures::new(build, name, log_dir);
        Ok(Self {
            host: NativeHost::new(open()?, data_dir.to_owned(), mode),
            failures,
            open: Box::new(open),
            data_dir: data_dir.to_owned(),
        })
    }

    /// Report an error from play. Returns an error when no window can show it.
    pub fn fail(
        &mut self,
        error: anyhow::Error,
        surface: &mut Option<DesktopSurface>,
    ) -> Result<()> {
        let code = error_code(&error);
        let panicked = code == Defect::PANIC;
        // A panic may leave the session in any state, so do not read it.
        let session = if panicked { None } else { self.host.session() };
        self.failures.report(&error, session, !panicked);
        // The renderer may be the part that failed. Give the window a new one.
        if (panicked || code == Defect::GRAPHICS)
            && let Some(old) = surface.take()
        {
            let window = old.handle();
            let _ = catch(|| {
                drop(old);
                Ok(())
            });
            *surface = Some(catch(|| DesktopSurface::new(window))?);
        }
        Ok(())
    }

    /// Draw the game behind the window, or the window alone if that fails.
    pub fn draw_window(&mut self, surface: &mut DesktopSurface, display: Display) -> Result<()> {
        let layout = self.failures.layout(display)?;
        let session = self.host.session();
        if let Some(session) = session
            && catch(|| surface.draw_with_hud(session, Some(&layout))).is_ok()
        {
            return Ok(());
        }
        catch(|| surface.draw_hud(&layout))
    }

    pub fn restart(&mut self) -> Result<()> {
        let mode = if self.failures.development() {
            BuildMode::Development
        } else {
            BuildMode::Release
        };
        let host = NativeHost::new((self.open)()?, self.data_dir.clone(), mode);
        let old = std::mem::replace(&mut self.host, host);
        let _ = catch(|| {
            drop(old);
            Ok(())
        });
        self.failures.cursor = 0;
        self.failures.close();
        Ok(())
    }

    /// Record a started renderer in later reports.
    pub fn started(&mut self, surface: &DesktopSurface) {
        self.failures.graphics = format!("{} {}", surface.backend, surface.adapter);
    }

    /// Finish the log. Development runs fail after any error, so scripts and
    /// developers notice errors that were dismissed.
    pub fn finish(&self) -> Result<()> {
        self.failures.set_running(false);
        let total = self.failures.total();
        if self.failures.development() && total > 0 {
            let log = self
                .failures
                .log_path()
                .unwrap_or(Path::new("standard error"));
            anyhow::bail!("the game reported {total} errors, see {}", log.display());
        }
        Ok(())
    }

    /// Last resort when the engine cannot draw its own window.
    pub fn show_system_dialog(&self, error: &anyhow::Error) {
        let details = self.failures.details().unwrap_or_default();
        let text = format!("{details}\nThe error window could not open: {error:#}");
        system_dialog(&self.failures.name, &text);
    }
}

/// Show text without the engine renderer. The log already has the error, so
/// a system without a dialog tool only loses the window.
pub fn system_dialog(title: &str, text: &str) {
    eprintln!("{title}: {text}");
    #[cfg(target_os = "macos")]
    let shown = std::process::Command::new("osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "display dialog (item 2 of argv) with title (item 1 of argv) buttons {\"Close\"} default button 1 with icon stop",
            "-e",
            "end run",
            title,
            text,
        ])
        .stdout(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    #[cfg(target_os = "linux")]
    let shown = [
        (
            "zenity",
            vec!["--error", "--no-markup", "--title", title, "--text", text],
        ),
        ("kdialog", vec!["--title", title, "--error", text]),
        ("xmessage", vec!["-center", text]),
    ]
    .into_iter()
    .any(|(tool, args)| std::process::Command::new(tool).args(args).status().is_ok());
    #[cfg(target_os = "windows")]
    let shown = {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBoxW(
                window: *mut core::ffi::c_void,
                text: *const u16,
                title: *const u16,
                kind: u32,
            ) -> i32;
        }
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<_>>();
        let (text, title) = (wide(text), wide(title));
        // SAFETY: both strings end in zero and outlive the call. 0x10 is MB_ICONERROR.
        unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), 0x10) != 0 }
    };
    // Mobile systems have no blocking dialog. The next launch offers the log.
    #[cfg(any(target_os = "ios", target_os = "android"))]
    let shown = false;
    if !shown {
        eprintln!("No system dialog is available");
    }
}

/// Put text on the clipboard with the tools of a desktop system.
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
pub fn copy_text(text: &str) -> Result<()> {
    use std::process::{Command, Stdio};
    #[cfg(target_os = "macos")]
    let tools: &[&[&str]] = &[&["pbcopy"]];
    #[cfg(target_os = "linux")]
    let tools: &[&[&str]] = &[
        &["wl-copy"],
        &["xclip", "-selection", "clipboard"],
        &["xsel", "--clipboard", "--input"],
    ];
    #[cfg(target_os = "windows")]
    let tools: &[&[&str]] = &[&["clip"]];
    // clip.exe reads other encodings only with a byte order mark.
    let bytes: Vec<u8> = if cfg!(target_os = "windows") {
        let units = [0xfeff].into_iter().chain(text.encode_utf16());
        units.flat_map(u16::to_le_bytes).collect()
    } else {
        text.into()
    };
    for tool in tools {
        let mut command = Command::new(tool[0]);
        // Finder starts apps without a locale, and pbcopy then garbles accents.
        #[cfg(target_os = "macos")]
        command.env("LC_ALL", "en_US.UTF-8");
        let child = command
            .args(&tool[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = child else { continue };
        let written = child
            .stdin
            .take()
            .ok_or_else(|| anyhow::anyhow!("missing clipboard input"))?
            .write_all(&bytes);
        if written.is_ok() && child.wait()?.success() {
            return Ok(());
        }
    }
    anyhow::bail!("no clipboard tool accepted the text")
}

#[cfg(target_os = "ios")]
pub fn copy_text(text: &str) -> Result<()> {
    // SAFETY: the player calls this from the main thread, which owns UIKit.
    unsafe {
        let board = objc2_ui_kit::UIPasteboard::generalPasteboard();
        board.setString(Some(&objc2_foundation::NSString::from_str(text)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgine_runtime::Viewport;

    fn phone(width: u32, height: u32) -> Display {
        Display {
            viewport: Viewport {
                width,
                height,
                insets: [94, 0, 68, 0],
            },
            hud_scale: 2.,
        }
    }

    fn center(failures: &mut Failures, display: Display, choice: Choice) -> [f32; 2] {
        let layout = failures.layout(display).unwrap();
        let rect = layout
            .rect(&format!("rgine-error-{}", choice.name()))
            .unwrap();
        [rect.x + rect.width / 2., rect.y + rect.height / 2.]
    }

    #[test]
    fn the_window_fits_phones_and_needs_a_complete_tap() {
        let mut failures = Failures::new(BuildIdentity::default(), "Window", None);
        let error = anyhow::anyhow!("a long message without spaces {}", "x".repeat(2000));
        for _ in 0..2 {
            failures.report(&error, None, true);
        }
        for display in [phone(640, 1136), phone(1136, 640), phone(2400, 1600)] {
            let layout = failures.layout(display).unwrap();
            for node in &layout.nodes[1..] {
                let rect = node.rect;
                let [right, bottom] = [rect.x + rect.width, rect.y + rect.height];
                assert!(rect.x >= 0. && right <= display.viewport.width as f32);
                assert!(rect.y >= 94. && bottom <= display.viewport.height as f32 - 68.);
                assert!(node.text.as_ref().is_none_or(|text| text.len() <= 1024));
            }
            for choice in [Choice::Resume, Choice::Restart, Choice::Copy, Choice::Quit] {
                let rect = layout
                    .rect(&format!("rgine-error-{}", choice.name()))
                    .unwrap();
                assert!(rect.height >= 88. && rect.width >= 88., "{choice:?}");
            }
        }
        let display = phone(640, 1136);
        let [x, y] = center(&mut failures, display, Choice::Resume);
        // A tap in progress when the window opens does nothing.
        failures.pointer(display, Some(true), x, y);
        assert_eq!(failures.pointer(display, Some(false), x, y), None);
        assert_eq!(failures.key("Enter"), None);
        failures.panel.as_mut().unwrap().opened -= GUARD;
        failures.pointer(display, Some(true), x, y);
        assert_eq!(failures.pointer(display, Some(false), x, 0.), None);
        failures.pointer(display, Some(true), x, y);
        assert_eq!(
            failures.pointer(display, Some(false), x, y),
            Some(Choice::Resume)
        );
        assert_eq!(failures.key("Enter"), Some(Choice::Resume));
        // Dragging the text up scrolls down.
        failures.pointer(display, Some(true), x, 600.);
        failures.pointer(display, None, x, 600. - 3. * LINE * 2.);
        assert_eq!(failures.panel.as_ref().unwrap().scroll, 3);
        assert_eq!(failures.total(), 2);
        assert!(failures.details().unwrap().contains("Occurrences: 2"));
    }

    #[test]
    fn a_panic_becomes_an_error_that_cannot_resume() {
        let mut failures = Failures::new(BuildIdentity::default(), "Panic", None);
        let error = catch::<()>(|| panic!("broken invariant")).unwrap_err();
        assert_eq!(error_code(&error), Defect::PANIC);
        failures.report(&error, None, false);
        let details = failures.details().unwrap();
        assert!(details.starts_with("RG-PANIC: "), "{details}");
        assert!(details.contains("native_failure.rs:") && details.contains("broken invariant"));
        assert!(details.contains("\nStack:\n"));
        failures.panel.as_mut().unwrap().opened -= GUARD;
        assert_eq!(failures.key("Enter"), Some(Choice::Restart));
        assert!(catch(|| Ok(())).is_ok());
    }

    #[test]
    fn a_release_error_copies_the_text_of_the_log() -> Result<()> {
        let data = tempfile::tempdir()?;
        let build = serde_json::from_str(r#"{"buildProfile":"release"}"#)?;
        let mut failures = Failures::new(build, "Copy", Some(data.path()));
        assert!(!failures.development());
        failures.report(&anyhow::anyhow!("first line"), None, true);
        let mut copied = String::new();
        failures.copy(|text| {
            copied = text.into();
            Ok(())
        });
        let first = copied.lines().next().unwrap();
        assert!(first.starts_with("RG-") && first.ends_with("first line"));
        assert!(fs::read_to_string(failures.log_path().unwrap())?.contains(&copied));
        Ok(())
    }

    #[test]
    fn log_files_rotate_and_offer_an_unfinished_run() -> Result<()> {
        let data = tempfile::tempdir()?;
        let (log, crashed) = LogFile::open(data.path(), "A/B")?;
        assert!(crashed.is_none());
        log.important(Entry::Running(true));
        log.important(Entry::Line("Started first".into()));
        for _ in 0..3 {
            log.important(Entry::Line("x".repeat(MAX_LOG as usize / 2)));
        }
        log.important(Entry::Line("Started second".into()));
        log.important(Entry::Line("last words".into()));
        let path = log.path.clone();
        assert!(path.ends_with("logs/A-B.log"));
        assert!(fs::metadata(&path)?.len() <= MAX_LOG);
        assert!(path.with_file_name("A-B.previous.log").exists());
        // A second copy of the game must not mistake the first for a crash.
        assert!(LogFile::open(data.path(), "A/B")?.1.is_none());
        drop(log);
        let mut crashed = None;
        for _ in 0..100 {
            // The writer thread releases the lock shortly after the drop.
            crashed = LogFile::open(data.path(), "A/B")?.1;
            if crashed.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(crashed.as_deref(), Some("Started second\nlast words"));
        Ok(())
    }
}
