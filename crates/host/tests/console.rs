//! A console without a window, built only from the crate's public interfaces.
//! It keeps its picture, sound and saves in memory and has its own clock.
use anyhow::{Result, bail, ensure};
use rgine_host::{
    native_failure::NativeGame,
    platform::{AudioSink, Display, Event, Graphics, Platform, SaveSlots, Storage, Touch},
    player::run,
    ui_layout::HudLayout,
};
use rgine_runtime::{
    AudioMixer, BundlePlayer, Defect, Gamepad, MusicTrack, PointerPhase, Project, Session,
    SpatialVoice, Viewport,
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

const MANIFEST: &str = r#"version = 1
name = "Console"
description = "Mock console host"
entry = "room"
save_id = "rgine.console"
actions = ["jump", "tap", "break"]
[input.bindings]
jump = { gamepad = [{ mapping = "standard", button = 0 }] }
break = { gamepad = [{ mapping = "standard", button = 3 }] }
[scenes]
room = "room.json"
[assets.ui-room]
path = "room.html"
[assets.tone]
path = "tone.wav"
"#;

const SCRIPT: &str = r#"
fn update(state, event) {
    let input = event.input;
    if event.phase == "enter" { state = #{jumps:0, taps:0, suspends:0, resumes:0, restored:0}; }
    if input.saved != () { state.jumps = input.saved.jumps; state.restored += 1; }
    if input.lifecycle == "resume" { state.resumes += 1; }
    if input.lifecycle == "suspend" {
        state.suspends += 1;
        return #{state:state, checkpoint:#{jumps:state.jumps}};
    }
    if event.phase != "step" { return #{state:state}; }
    if "break" in input.actions { throw "injected failure"; }
    if "tap" in input.actions { state.taps += 1; }
    if "jump" in input.actions {
        state.jumps += 1;
        return #{state:state, sound:"tone"};
    }
    #{state:state}
}
"#;

const HUD: &str = r#"<style>
.jumps{position:absolute;left:24px;top:24px;width:200px;height:40px;background:#26304a;color:#fff}
.tap{position:absolute;left:24px;top:100px;width:120px;height:48px;background:#a33;color:#fff}
</style>
<output class="jumps" data-bind="jumps"></output>
<button class="tap" data-action="tap">Tap</button>"#;

const SCREEN: Display = Display {
    viewport: Viewport {
        width: 1280,
        height: 720,
        insets: [36, 64, 36, 64],
    },
    hud_scale: 1.,
};

/// What the user and the system do, in order.
enum Step {
    Event(Event),
    /// Hold these controller buttons.
    Pad(&'static [u16]),
    /// Keep running frames until this holds.
    Until(&'static str, fn(&System) -> bool),
    /// The error window ignores choices for a moment of real time.
    WaitForWindow,
    LoseGraphics,
}

type Records = BTreeMap<(String, String), (u32, Value)>;

/// State of the mock system that outlives the game's own objects.
#[derive(Default)]
struct System {
    steps: VecDeque<Step>,
    held: &'static [u16],
    waited: u32,
    renderers: u32,
    lost: bool,
    /// Game state and texts of the last picture. An empty screen has no state.
    state: Option<Value>,
    texts: Vec<String>,
    peak: f32,
    messages: Vec<String>,
    copied: Option<String>,
    records: Records,
    without: &'static [&'static str],
}

impl System {
    fn shows(&self, text: &str) -> bool {
        self.texts.iter().any(|shown| shown.contains(text))
    }

    fn count(&self, name: &str) -> i64 {
        let state = self.state.as_ref();
        state.map_or(-1, |state| state[name].as_i64().unwrap())
    }

    fn need(&self, part: &str) -> Result<()> {
        ensure!(!self.without.contains(&part), "the console has no {part}");
        Ok(())
    }
}

type Shared = Rc<RefCell<System>>;

struct Screen {
    system: Shared,
    lost: bool,
}

impl Screen {
    fn new(system: &Shared) -> Result<Self> {
        system.borrow().need("graphics")?;
        system.borrow_mut().renderers += 1;
        Ok(Self {
            system: system.clone(),
            lost: false,
        })
    }

    fn show(&mut self, game: Option<&Session>, hud: Option<&HudLayout>) -> Result<()> {
        let mut system = self.system.borrow_mut();
        self.lost |= std::mem::take(&mut system.lost);
        if self.lost {
            return Err(Defect::new(Defect::GRAPHICS, "the device is gone").into());
        }
        system.state = game.map(|game| serde_json::Value::clone(&game.frame.state));
        let nodes = hud.map_or(&[][..], |hud| &hud.nodes);
        system.texts = nodes.iter().filter_map(|node| node.text.clone()).collect();
        Ok(())
    }
}

impl Graphics for Screen {
    fn description(&self) -> String {
        "mock graphics".into()
    }

    fn draw(&mut self, game: &Session, hud: Option<&HudLayout>) -> Result<bool> {
        self.show(Some(game), hud)?;
        Ok(true)
    }

    fn draw_hud(&mut self, hud: &HudLayout) -> Result<()> {
        self.show(None, Some(hud))
    }

    fn restart(self) -> Result<Self> {
        Self::new(&self.system)
    }
}

/// Mixes with the engine and hands the samples to an imaginary stream.
struct Speaker {
    system: Shared,
    mixer: AudioMixer,
}

impl AudioSink for Speaker {
    fn clear(&mut self) -> Result<()> {
        AudioSink::clear(&mut self.mixer)
    }

    fn play_wav(&mut self, bytes: &[u8], gain: f32, pan: f32) -> Result<()> {
        self.mixer.play_wav(bytes, gain, pan)
    }

    fn play_wav_with_pitch(&mut self, bytes: &[u8], gain: f32, pan: f32, pitch: f32) -> Result<()> {
        self.mixer.play_wav_with_pitch(bytes, gain, pan, pitch)
    }

    fn play_spatial_wav(&mut self, bytes: &[u8], voice: &SpatialVoice) -> Result<()> {
        self.mixer.play_spatial_wav(bytes, voice)
    }

    fn sync_spatial_voices(&mut self, voices: &[SpatialVoice]) -> Result<()> {
        self.mixer.sync_spatial_voices(voices)
    }

    // The engine calls this at the end of every tick.
    fn sync_music(&mut self, track: Option<MusicTrack>) -> Result<()> {
        self.mixer.sync_music(track)?;
        let mut block = [[0.; 2]; 800];
        self.mixer.render(&mut block);
        let mut system = self.system.borrow_mut();
        system.peak = block
            .iter()
            .flatten()
            .fold(system.peak, |a, b| a.max(b.abs()));
        Ok(())
    }
}

struct Memory(Shared);

impl Storage for Memory {
    fn open(&self, save_id: &str) -> Result<Box<dyn SaveSlots>> {
        self.0.borrow().need("storage")?;
        Ok(Box::new(Slots(self.0.clone(), save_id.into())))
    }
}

struct Slots(Shared, String);

impl SaveSlots for Slots {
    fn load(&self, slot: &str) -> Result<Option<(u32, Value)>> {
        let key = (self.1.clone(), slot.into());
        Ok(self.0.borrow().records.get(&key).cloned())
    }

    fn replace(&mut self, slot: &str, version: u32, payload: &Value) -> Result<()> {
        let old = self.load(slot)?;
        ensure!(old.is_none_or(|old| old.0 <= version), "newer record");
        let key = (self.1.clone(), slot.into());
        let record = (version, payload.clone());
        self.0.borrow_mut().records.insert(key, record);
        Ok(())
    }
}

struct Console {
    system: Shared,
    clock: Instant,
}

impl Platform for Console {
    type Graphics = Screen;
    type Audio = Speaker;

    fn graphics(&mut self) -> Result<Screen> {
        Screen::new(&self.system)
    }

    fn audio(&mut self) -> Result<Speaker> {
        self.system.borrow().need("audio")?;
        Ok(Speaker {
            system: self.system.clone(),
            mixer: AudioMixer::new(48_000, 8)?,
        })
    }

    fn event(&mut self) -> Option<Event> {
        let mut system = self.system.borrow_mut();
        loop {
            if let Some(&Step::Until(name, done)) = system.steps.front() {
                if !done(&system) {
                    system.waited += 1;
                    assert!(
                        system.waited < 5000,
                        "never reached: {name}. State {:?}, texts {:?}",
                        system.state,
                        system.texts
                    );
                    return None;
                }
                system.waited = 0;
            }
            match system.steps.pop_front() {
                None => return Some(Event::Quit),
                Some(Step::Event(event)) => return Some(event),
                Some(Step::Pad(held)) => {
                    system.held = held;
                    // One frame sees the change.
                    return None;
                }
                Some(Step::Until(..)) => {}
                Some(Step::WaitForWindow) => std::thread::sleep(Duration::from_millis(450)),
                Some(Step::LoseGraphics) => system.lost = true,
            }
        }
    }

    fn gamepads(&mut self) -> Vec<Gamepad> {
        vec![Gamepad {
            id: 1,
            name: "Mock".into(),
            standard: true,
            buttons: (0..17)
                .map(|button| {
                    (
                        button,
                        f32::from(self.system.borrow().held.contains(&button)),
                    )
                })
                .collect(),
            axes: (0..4).map(|axis| (axis, 0.)).collect(),
        }]
    }

    fn display(&self) -> Display {
        SCREEN
    }

    fn now(&self) -> Instant {
        self.clock
    }

    /// Time jumps. Only the thread that loads content needs real time.
    fn wait(&mut self, until: Instant) {
        self.clock = self.clock.max(until);
        std::thread::sleep(Duration::from_micros(200));
    }

    fn message(&mut self, title: &str, text: &str) {
        let message = format!("{title}: {text}");
        self.system.borrow_mut().messages.push(message);
    }

    fn copy_text(&mut self, text: &str) -> Result<()> {
        self.system.borrow_mut().copied = Some(text.into());
        Ok(())
    }
}

fn package() -> Result<impl Fn() -> Result<BundlePlayer>> {
    let files: BTreeMap<&str, &[u8]> = BTreeMap::from([
        ("game.toml", MANIFEST.as_bytes()),
        (
            "room.json",
            br#"{"version":1,"id":"room","script":"room.rhai","required":["ui-room","tone"]}"#,
        ),
        ("room.rhai", SCRIPT.as_bytes()),
        ("room.html", HUD.as_bytes()),
        (
            "tone.wav",
            include_bytes!("../../../fixtures/failures/tone.wav"),
        ),
    ]);
    let project = Project::read(|path| Ok(files[path].to_vec()))?;
    let mut hashes = BTreeMap::new();
    let mut blobs: BTreeMap<[u8; 32], Arc<[u8]>> = BTreeMap::new();
    for (path, bytes) in files {
        let hash = project.source_hash(path);
        hashes.insert(path, hash.to_hex().to_string());
        blobs.insert(*hash.as_bytes(), bytes.into());
    }
    let index = serde_json::from_value(json!({"files":hashes, "grids":{}}))?;
    Ok(move || {
        let blobs = blobs.clone();
        BundlePlayer::open(&index, 1, move |hash| match blobs.get(hash.as_bytes()) {
            Some(bytes) => Ok(bytes.clone()),
            None => bail!("missing packed resource"),
        })
    })
}

/// Start the console with the records of an earlier run and play the steps.
fn play(
    mode: &str,
    records: Records,
    without: &'static [&'static str],
    steps: Vec<Step>,
) -> Result<(Result<()>, System)> {
    let system = Rc::new(RefCell::new(System {
        steps: steps.into(),
        records,
        without,
        ..Default::default()
    }));
    let package_json = json!({ "buildProfile": mode }).to_string();
    let storage = Rc::new(Memory(system.clone()));
    let mut game = NativeGame::new(
        package_json.as_bytes(),
        "Console",
        storage,
        None,
        package()?,
    )?;
    let mut console = Console {
        system: system.clone(),
        clock: Instant::now(),
    };
    let result = run(&mut console, &mut game);
    drop((console, game));
    let system = Rc::into_inner(system).expect("the engine released the console");
    Ok((result, system.into_inner()))
}

fn finger(phase: PointerPhase) -> Step {
    Step::Event(Event::Touch(Touch {
        id: 9,
        phase,
        x: 60.,
        y: 120.,
    }))
}

fn saved(system: &System) -> &Value {
    &system.records[&("rgine.console".into(), "checkpoint".into())].1
}

#[test]
fn a_console_plays_saves_and_restores_without_a_window() -> Result<()> {
    use Step::{Event as Send, Pad, Until};
    let (result, system) = play(
        "development",
        Records::new(),
        &[],
        vec![
            Until("first picture", |system| system.count("jumps") == 0),
            // The engine ignores buttons that a new controller already holds.
            Pad(&[]),
            Pad(&[0]),
            Until("jump", |system| system.count("jumps") == 1),
            Until("HUD text", |system| {
                system.shows("1") && system.shows("Tap")
            }),
            finger(PointerPhase::Down),
            finger(PointerPhase::Up),
            Until("tap", |system| system.count("taps") == 1),
            Send(Event::Suspend),
            // The save is there before the engine asks for the next event.
            Until("save", |system| {
                assert_eq!(saved(system), &json!({"jumps":1}));
                true
            }),
            Send(Event::Resume),
            Until("resume", |system| system.count("resumes") == 1),
            Pad(&[]),
            Pad(&[0]),
            Until("second jump", |system| system.count("jumps") == 2),
        ],
    )?;
    result?;
    assert!(system.peak > 0.01, "the console heard nothing");
    assert_eq!(system.renderers, 1);
    assert!(system.messages.is_empty());
    assert_eq!(saved(&system), &json!({"jumps":2}));

    let (result, system) = play(
        "development",
        system.records,
        &[],
        vec![Until("restored save", |system| {
            system.count("restored") == 1 && system.count("jumps") == 2
        })],
    )?;
    result?;
    assert_eq!(saved(&system), &json!({"jumps":2}));
    Ok(())
}

#[test]
fn a_controller_answers_the_error_window() -> Result<()> {
    use Step::{LoseGraphics, Pad, Until, WaitForWindow};
    let steps = || {
        vec![
            Until("first picture", |system| system.count("jumps") == 0),
            Pad(&[]),
            Pad(&[0]),
            Until("jump", |system| system.count("jumps") == 1),
            Pad(&[]),
            // A script error keeps the last tick behind the window.
            Pad(&[3]),
            Until("window", |system| {
                system.shows("Continue") && system.count("jumps") == 1
            }),
            Pad(&[]),
            WaitForWindow,
            Pad(&[0]),
            Pad(&[]),
            Until("play goes on", |system| !system.shows("Continue")),
            // The window needs a new renderer when the old one failed.
            LoseGraphics,
            Until("window on a new renderer", |system| {
                system.shows("RG-GRAPHICS") && system.renderers == 2
            }),
            WaitForWindow,
            Pad(&[15]),
            Pad(&[]),
            Pad(&[15]),
            Pad(&[]),
            Pad(&[0]),
            Until("copy", |system| system.shows("Copied")),
            Pad(&[]),
            Pad(&[14]),
            Pad(&[]),
            Pad(&[0]),
            Until("restart", |system| {
                !system.shows("Continue") && system.count("jumps") == 0
            }),
        ]
    };
    for mode in ["development", "release"] {
        let (result, system) = play(mode, Records::new(), &[], steps())?;
        assert_eq!(result.is_err(), mode == "development");
        let copied = system.copied.as_deref().unwrap();
        assert!(copied.contains("the device is gone") && copied.contains("mock graphics"));
        assert!(system.messages.is_empty());
    }
    Ok(())
}

#[test]
fn missing_sound_and_storage_do_not_stop_play() -> Result<()> {
    use Step::{Pad, Until};
    let jump = |notice| {
        vec![
            Until("first picture", |system| system.count("jumps") == 0),
            Pad(&[]),
            Pad(&[0]),
            Until("jump", |system| system.count("jumps") == 1),
            notice,
        ]
    };
    let silent = Until("notice", |system| system.shows("Sound is unavailable"));
    play("release", Records::new(), &["audio"], jump(silent))?.0?;
    let unsaved = Until("notice", |system| system.shows("will not be saved"));
    let (result, system) = play("release", Records::new(), &["storage"], jump(unsaved))?;
    result?;
    assert!(system.records.is_empty());
    Ok(())
}

#[test]
fn a_console_without_graphics_reports_through_the_system() -> Result<()> {
    let (result, system) = play("release", Records::new(), &["graphics"], Vec::new())?;
    assert!(result.is_err());
    assert_eq!(system.messages.len(), 1);
    assert!(system.messages[0].contains("the console has no graphics"));
    Ok(())
}
