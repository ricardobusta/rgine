//! Native modules inside a session, without the build tools around them.
use anyhow::{Result, ensure};
use rgine_module_api::{
    CommandV1, GameModuleV1, ModuleErrorV1, ModuleV1, PhaseV1, PoseV1, StateV1, TickInputV1,
    TickOutputV1, json,
};
use rgine_runtime::{Input, LinkedModule, Project, Session, error_code};
use serde_json::Value;

/// Version 2 stores the count under another name.
struct Counter;

impl GameModuleV1 for Counter {
    fn update(&self, input: TickInputV1, state: StateV1) -> Result<TickOutputV1, ModuleErrorV1> {
        let count = state.whole("total").unwrap_or(0) + u64::from(input.action("increment"));
        let mut output = TickOutputV1::state(json!({"total": count}));
        if input.action("save") {
            output.request_checkpoint()?;
        }
        Ok(output)
    }

    fn migrate(&self, from: u32, saved: StateV1) -> Result<StateV1, ModuleErrorV1> {
        match (from, saved.whole("count")) {
            (1, Some(count)) => Ok(StateV1::new(json!({"total": count}))),
            _ => Err(ModuleErrorV1::new("bad-save", "expected a count")),
        }
    }
}

struct Probe;

impl GameModuleV1 for Probe {
    fn update(
        &self,
        mut input: TickInputV1,
        state: StateV1,
    ) -> Result<TickOutputV1, ModuleErrorV1> {
        let mut output = TickOutputV1::state(json!({
            "calls": state.whole("calls").unwrap_or(0) + 1,
            "entered": input.phase == PhaseV1::Enter,
            "script": input.scene_state,
            "at": input.poses.as_ref().map(|poses| poses["box"].position[0]),
            "entities": input.entities.to_vec(),
            "random": input.random.unit(),
        }));
        let pose = |x| CommandV1::Pose {
            entity: "box".into(),
            pose: PoseV1 {
                position: [x, 0., 0.],
                yaw: 0.,
            },
        };
        if input.action("move") {
            output.request(pose(input.tick as f64))?;
        }
        if input.action("twice") {
            output.request(pose(1.))?;
            output.request(pose(2.))?;
        }
        if input.action("sound") {
            output.request(CommandV1::Sound("none".into()))?;
        }
        if input.action("save") {
            output.request_checkpoint()?;
        }
        if input.action("invalid") {
            output = TickOutputV1::state(json!([]));
        }
        if input.action("fail") {
            return Err(ModuleErrorV1::new("rule", "asked to fail"));
        }
        assert!(!input.action("panic"), "asked to panic");
        Ok(output)
    }
}

static COUNTER: ModuleV1 = ModuleV1 {
    id: "counter",
    state_version: 2,
    create: || Box::new(Counter),
};
static PROBE: ModuleV1 = ModuleV1 {
    id: "probe",
    state_version: 1,
    create: || Box::new(Probe),
};

static LINKED: [LinkedModule; 2] = [
    LinkedModule {
        module: &COUNTER,
        source: "c",
    },
    LinkedModule {
        module: &PROBE,
        source: "p",
    },
];

#[unsafe(no_mangle)]
fn rgine_game_modules() -> &'static [LinkedModule] {
    &LINKED
}

const MANIFEST: &str = r#"version = 1
name = "Modules"
description = "Modules in a session"
entry = "room"
save_id = "modules"
actions = ["increment", "save", "move", "twice", "sound", "invalid", "fail", "panic", "keep", "both", "leave"]
[scenes]
room = "room.json"
hall = "hall.json"
[assets.box]
path = "box.rgm"
[[modules]]
id = "counter"
interface = "v1"
state_version = 2
scenes = ["room"]
capabilities = ["checkpoint"]
[[modules]]
id = "probe"
interface = "v1"
state_version = 1
scenes = ["room", "hall"]
capabilities = ["scene-state", "poses", "presentation"]
"#;
const SCRIPT: &str = r#"fn update(state, event) {
    if state == #{} { state = #{ticks: 0, seen: 0, saved: ()}; }
    state.ticks += 1;
    let counter = event.modules.get("counter");
    if counter != () { state.seen = counter.total; }
    if event.input.saved != () { state.saved = event.input.saved; }
    let result = #{state: state};
    if "keep" in event.input.actions { result.checkpoint = #{level: 3}; }
    if "both" in event.input.actions { result.poses = #{box: [5.0, 0.0, 0.0, 0.0]}; }
    if "leave" in event.input.actions { result.scene = "hall"; }
    result
}"#;

fn project(manifest: &str, order: Value) -> Result<Project> {
    let scene = |id: &str, order: &Value| {
        json!({"version":1, "id":id, "script":"room.rhai", "module_order":order,
            "required":["box"], "entities":[
            {"id":"box", "movable":true, "position":[4, 0, 0], "components":{"asset":"box"}}, {"id":"wall", "position":[0, 0, 0]}]})
        .to_string()
    };
    Project::read(|path| {
        if path == "box.rgm" {
            return Ok(include_bytes!("../../../fixtures/players/box.rgm").to_vec());
        }
        Ok(match path {
            "game.toml" => manifest.to_owned(),
            "room.json" => scene("room", &order),
            "hall.json" => scene("hall", &json!([])),
            _ => SCRIPT.to_owned(),
        }
        .into_bytes())
    })
}

fn start() -> Result<Session> {
    Session::start(project(MANIFEST, json!([]))?, 7)
}

fn press(actions: &[&str]) -> Input {
    Input {
        actions: actions.iter().map(|name| (*name).to_owned()).collect(),
        ..Default::default()
    }
}

fn restore(saved: Value) -> Input {
    Input {
        saved: Some(saved),
        ..Default::default()
    }
}

/// A failed tick leaves nothing behind.
fn rejects(game: &mut Session, input: &Input, code: &str, reason: &str) -> Result<()> {
    let before = game.snapshot();
    let error = game.step(input).expect_err(reason);
    ensure!(format!("{error:#}").contains(reason), "{error:#}");
    assert_eq!(error_code(&error), code, "{error:#}");
    assert_eq!(game.snapshot(), before);
    Ok(())
}

#[test]
fn participants_see_the_last_committed_values() -> Result<()> {
    let mut game = start()?;
    assert_eq!(game.frame.modules["counter"], json!({"total": 0}));
    assert_eq!(game.frame.modules["probe"]["entered"], true);
    assert_eq!(
        game.frame.modules["probe"]["entities"],
        json!(["box", "wall"])
    );
    game.step(&press(&["increment", "move"]))?;
    assert_eq!(game.frame.modules["counter"], json!({"total": 1}));
    // The script and the module both read what the tick started with.
    assert_eq!(game.frame.state["seen"], 0);
    assert_eq!(game.frame.modules["probe"]["script"]["ticks"], 1);
    assert_eq!(game.frame.modules["probe"]["at"], 4);
    assert_eq!(game.frame.poses["box"], [1., 0., 0., 0.]);
    game.step(&press(&[]))?;
    assert_eq!(game.frame.state["seen"], 1);
    assert_eq!(game.frame.modules["probe"]["at"], 1);
    Ok(())
}

#[test]
fn a_rejected_tick_changes_nothing_and_play_continues() -> Result<()> {
    let mut game = start()?;
    game.step(&press(&["increment"]))?;
    for (actions, reason) in [
        (
            ["increment", "fail"],
            "module probe failed in step: rule: asked to fail",
        ),
        (["increment", "invalid"], "the state must be an object"),
        (["increment", "twice"], "repeats a request"),
        (["increment", "sound"], "undeclared audio asset none"),
    ] {
        let code = if reason.contains("undeclared") {
            "RG-ENGINE"
        } else {
            "RG-MODULE"
        };
        rejects(&mut game, &press(&actions), code, reason)?;
    }
    rejects(
        &mut game,
        &press(&["move", "both"]),
        "RG-MODULE",
        "both set the pose of box",
    )?;
    let mut held = start()?;
    held.step(&press(&["increment"]))?;
    game.step(&press(&["increment"]))?;
    held.step(&press(&["increment"]))?;
    assert_eq!(game.snapshot(), held.snapshot());
    Ok(())
}

#[test]
fn a_request_needs_its_capability() -> Result<()> {
    let manifest = MANIFEST.replace(r#"capabilities = ["checkpoint"]"#, "");
    let mut game = Session::start(project(&manifest, json!([]))?, 7)?;
    rejects(
        &mut game,
        &press(&["save"]),
        "RG-MODULE",
        "module counter: the request needs the capability checkpoint",
    )
}

#[test]
fn a_panic_ends_the_session() -> Result<()> {
    let mut game = start()?;
    rejects(
        &mut game,
        &press(&["panic"]),
        "RG-PANIC",
        "module probe panicked in step: asked to panic",
    )?;
    rejects(&mut game, &press(&[]), "RG-PANIC", "the session ended")
}

#[test]
fn saves_keep_modules_beside_the_script() -> Result<()> {
    let manifest = MANIFEST.replace(r#"["scene-state", "#, r#"["checkpoint", "scene-state", "#);
    let open = || Session::start(project(&manifest, json!([]))?, 7);
    let mut game = open()?;
    game.step(&press(&["increment", "keep"]))?;
    let first = game.frame.checkpoint.clone().expect("a script checkpoint");
    assert_eq!(first["level"], 3);
    assert_eq!(
        first["modules"]["counter"],
        json!({"interface":"v1", "version":2, "state":{"total":1}})
    );
    // A module that saves alone does not erase the script's progress.
    game.step(&press(&["increment", "save"]))?;
    let saved = game.frame.checkpoint.clone().expect("a module checkpoint");
    assert_eq!(saved["level"], 3);
    assert_eq!(saved["modules"]["counter"]["state"]["total"], 2);

    let mut next = open()?;
    next.step(&restore(saved.clone()))?;
    assert_eq!(next.frame.modules["counter"]["total"], 2);
    assert_eq!(next.frame.state["saved"], json!({"level":3}));
    next.step(&press(&["save"]))?;
    assert_eq!(next.frame.checkpoint.as_ref().unwrap()["level"], 3);

    // The order of the requests of one tick has no effect on what is saved.
    let mut old = open()?;
    let version_1 =
        json!({"modules":{"counter":{"interface":"v1", "version":1, "state":{"count":5}}}});
    old.step(&restore(version_1.clone()))?;
    assert_eq!(old.frame.modules["counter"], json!({"total":5}));
    assert_eq!(old.frame.state["saved"], json!({}));

    let edited = |pointer: &str, value: Value| {
        let mut save = version_1.clone();
        *save.pointer_mut(pointer).expect("field") = value;
        save
    };
    let mut other = saved;
    other["modules"]["removed"] = other["modules"]["counter"].clone();
    for (save, reason) in [
        (
            edited("/modules/counter/version", json!(3)),
            "reads up to version 2",
        ),
        (
            edited("/modules/counter/interface", json!("v2")),
            "state version 1 (v2)",
        ),
        (
            edited("/modules/counter/state", json!({})),
            "failed in migrate: bad-save",
        ),
        (
            edited("/modules/counter", json!(1)),
            "invalid modules in the save",
        ),
        (other, "needs the module removed"),
    ] {
        rejects(&mut open()?, &restore(save), "RG-MODULE", reason)?;
    }
    Ok(())
}

#[test]
fn scenes_choose_their_modules_and_order() -> Result<()> {
    let mut game = start()?;
    game.step(&press(&["increment", "leave"]))?;
    assert_eq!(game.frame.scene, "hall");
    // The state of a module outlives the scenes that run it.
    assert_eq!(game.frame.modules["counter"]["total"], 1);
    assert_eq!(game.frame.modules["probe"]["entered"], true);
    game.step(&press(&["increment"]))?;
    assert_eq!(game.frame.modules["counter"]["total"], 1);

    // Order changes the record of a replay, not its result.
    let mut swapped = Session::start(project(MANIFEST, json!(["probe", "counter"]))?, 7)?;
    let mut game = start()?;
    for session in [&mut swapped, &mut game] {
        session.step(&press(&["increment", "move"]))?;
    }
    assert_eq!(swapped.frame.modules, game.frame.modules);
    assert_ne!(swapped.frame.module_digest, game.frame.module_digest);
    for order in [
        json!(["counter"]),
        json!(["counter", "counter"]),
        json!(["counter", "x"]),
    ] {
        let error = project(MANIFEST, order).err().expect("an invalid order");
        assert!(format!("{error:#}").contains("module_order"), "{error:#}");
    }
    Ok(())
}

#[test]
fn declarations_match_the_program() -> Result<()> {
    let start = |from: &str, to: &str| {
        let manifest = MANIFEST.replacen(from, to, 1);
        assert_ne!(manifest, MANIFEST);
        let error = project(&manifest, json!([]))
            .and_then(|project| Session::start(project, 1))
            .err()
            .expect("a rejected declaration");
        format!("{error:#}")
    };
    for (from, to, reason) in [
        (
            r#"id = "counter""#,
            r#"id = "other""#,
            "does not contain the module other",
        ),
        (
            "state_version = 2",
            "state_version = 3",
            "its code has version 2",
        ),
        (r#""v1""#, r#""v2""#, "this engine provides v1"),
        (r#"["room"]"#, r#"["attic"]"#, "unknown scene attic"),
        (
            r#"id = "counter""#,
            r#"id = "probe""#,
            "duplicate module probe",
        ),
        (
            r#""checkpoint""#,
            r#""network""#,
            "module counter needs the capability network",
        ),
    ] {
        let error = start(from, to);
        assert!(error.contains(reason), "{error}");
    }
    let mut changed = project(MANIFEST, json!([]))?;
    let before = changed.revision.clone();
    changed.set_module_sources([("counter".into(), "newer".into())].into());
    assert_ne!(changed.revision, before);
    let error = Session::start(changed, 1).err().expect("a stale program");
    assert!(error.to_string().contains("changed after"), "{error:#}");
    Ok(())
}
