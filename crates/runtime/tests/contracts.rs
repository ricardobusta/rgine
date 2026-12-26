use anyhow::{Result, bail};
use rgine_runtime::{Input, Project, Session, replay};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

fn fixture() -> Result<Project> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/contracts");
    Project::read(|path| Ok(fs::read(root.join(path))?))
}

#[cfg(all(feature = "physics-2d", feature = "physics-3d"))]
#[test]
fn physics_preserves_pending_events_across_retry_and_reload() -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/physics");
    let load = |radius: f32, speed: f32| {
        Project::read(|path| {
            let text = fs::read_to_string(root.join(path))?;
            Ok(match path {
                "gate.json" => text.replace("\"radius\": 0.25", &format!("\"radius\": {radius}")),
                "gate.rhai" => text.replace("0.25, 0.0", &format!("{speed}, 0.0")),
                _ => text,
            }
            .into_bytes())
        })
    };
    assert!(load(-1.0, 0.25).is_err());
    let mut project = load(0.25, 0.25)?;
    assert_eq!(project.web_features(), "physics-2d,physics-3d");
    assert!(
        project
            .guide()
            .contains("tools/build-web physics-2d,physics-3d")
    );
    let gate = project.scenes.remove("gate").unwrap();
    assert_eq!(project.web_features(), "physics-3d");
    project.scenes.clear();
    project.scenes.insert("gate".into(), gate);
    assert_eq!(project.web_features(), "physics-2d");
    assert_eq!(fixture()?.web_build_command(), "tools/build-web");
    let mut session = Session::start(load(0.25, 0.25)?, 12)?;
    for _ in 0..10 {
        session.step(&Input::default())?;
        if session.snapshot()["physics"]["events"][0]["kind"] == "sensor_entered" {
            break;
        }
    }
    let before = session.snapshot();
    assert_eq!(before["physics"]["events"][0]["kind"], "sensor_entered");
    assert!(act(&mut session, "invalid").is_err());
    assert_eq!(before, session.snapshot());
    assert!(session.reload(load(0.5, 0.25)?).is_err());
    assert_eq!(before, session.snapshot());
    session.reload(load(0.25, 0.125)?)?;
    assert_eq!(before["physics"], session.snapshot()["physics"]);
    session.step(&Input::default())?;
    assert_eq!(session.frame.state["entries"], 1);
    assert_eq!(
        session.snapshot()["physics"]["movements"]["actor"]["translation"][0],
        0.125
    );
    session.step(&Input::default())?;
    assert_eq!(session.frame.state["entries"], 1);
    assert_eq!(
        replay(load(0.25, 0.25)?, "crossing", None)?,
        replay(load(0.25, 0.25)?, "crossing", None)?
    );
    Ok(())
}

#[test]
fn localization_catalogs_validate_and_appear_in_project_schema() -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/contracts");
    let config = b"\n[localization]\ndefault = \"en\"\nfallback = \"en\"\n\
[localization.locales.en]\ndirection = \"ltr\"\n\
[localization.locales.en.messages]\nstart = \"Start\"\n";
    let project = Project::read(|path| {
        let mut bytes = fs::read(root.join(path))?;
        if path == "game.toml" {
            bytes.extend_from_slice(config);
        }
        Ok(bytes)
    })?;
    let localization = project.manifest.localization.as_ref().unwrap();
    assert_eq!(localization.default, "en");
    assert_eq!(localization.locales["en"].messages["start"], "Start");
    assert!(rgine_runtime::schemas()["game.toml"]["properties"]["localization"].is_object());

    let result = Project::read(|path| {
        let mut bytes = fs::read(root.join(path))?;
        if path == "game.toml" {
            bytes.extend_from_slice(config);
            bytes = String::from_utf8(bytes)?
                .replace("fallback = \"en\"", "fallback = \"missing\"")
                .into_bytes();
        }
        Ok(bytes)
    });
    let error = match result {
        Ok(_) => panic!("missing fallback locale was accepted"),
        Err(error) => error,
    };
    assert!(format!("{error:#}").contains("localization fallback locale is missing"));
    Ok(())
}

#[test]
fn replay_standalone_contract_probes() -> Result<()> {
    for name in ["offline", "reflow"] {
        let a = replay(fixture()?, name, None)?;
        let b = replay(fixture()?, name, None)?;
        assert_eq!(a, b);
        assert!(a["assertions"].as_u64().unwrap() > 5);
    }
    Ok(())
}

#[test]
fn cached_edits_match_a_clean_load_and_retire_only_replaced_assets() -> Result<()> {
    let mut game = Session::start(fixture()?, 7)?;
    let fence = game.assets.submitted();
    let mut scene: serde_json::Value = serde_json::from_slice(&game.project.sources["board.json"])?;
    scene["data"]["columns"] = json!(5);
    let mut sources = game.project.sources.clone();
    sources.insert("board.json".into(), serde_json::to_vec(&scene)?.into());
    let candidate = Project::read_cached(Some(&game.project), |name| Ok(sources[name].clone()))?;
    let clean = Project::read(|name| Ok(sources[name].to_vec()))?;
    assert_eq!(candidate.revision, clean.revision);
    assert!(std::rc::Rc::ptr_eq(
        &candidate.scripts["board"],
        &game.project.scripts["board"]
    ));
    game.reload(candidate)?;
    assert_eq!(game.snapshot()["state"]["board"]["columns"], 5);
    assert_eq!(game.assets.report()["pendingBytes"], 0);
    let old_size = sources["board.html"].len();
    sources.insert(
        "board.html".into(),
        b"<strong>Changed</strong>".as_slice().into(),
    );
    game.reload(Project::read_cached(Some(&game.project), |name| {
        Ok(sources[name].clone())
    })?)?;
    assert_eq!(game.assets.report()["pendingBytes"], old_size);
    game.assets.complete(fence);
    assert_eq!(game.assets.report()["pendingBytes"], 0);
    Ok(())
}

#[test]
fn ownership_survives_reload_and_releases_after_the_last_fence() -> Result<()> {
    let mut game = Session::start(fixture()?, 1)?;
    game.retain("music", "click")?;
    game.reload(fixture()?)?;
    let fence = game.assets.submitted();
    game.step(&Input {
        actions: vec!["bank".into()],
        ..Default::default()
    })?;
    let report = game.assets.report();
    assert_eq!(report["live"], 1);
    assert_eq!(report["owners"]["retain/music"], json!(["click"]));
    assert!(report["pendingBytes"].as_u64().unwrap() > 0);
    assert!(game.retain("another", "click").is_err());
    game.assets.complete(fence);
    assert_eq!(game.assets.report()["pendingBytes"], 0);
    game.release("music");
    assert_eq!(game.assets.report()["residentBytes"], 0);
    Ok(())
}

#[test]
fn invalid_mesh_and_cyclic_assets_are_rejected() -> Result<()> {
    let mut binary = b"RGM1".to_vec();
    binary.extend_from_slice(&[0; 72]);
    assert_eq!(rgine_runtime::Mesh::decode(&binary)?.vertices.len(), 3);
    binary[4..8].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(rgine_runtime::Mesh::decode(&binary).is_err());
    assert!(rgine_runtime::Mesh::decode(&binary[..52]).is_err());
    let mut textured = b"RGM2".to_vec();
    textured.extend_from_slice(&[0; 96]);
    let mesh = rgine_runtime::Mesh::decode(&textured)?;
    assert_eq!(mesh.vertices.len(), 3);
    assert_eq!(mesh.vertices[0][6..], [0., 0.]);
    textured[4 + 28..4 + 32].copy_from_slice(&1.1_f32.to_le_bytes());
    assert!(rgine_runtime::Mesh::decode(&textured).is_err());
    let mut sectioned = b"RGM3".to_vec();
    sectioned.extend(1_u32.to_le_bytes());
    sectioned.extend(7_u32.to_le_bytes());
    sectioned.extend(1_u32.to_le_bytes());
    let vertex: [f32; 15] = [
        0., 0., 0., 1., 1., 1., 0.5, 0.5, 0., 0., 1., 1., 0., 0., -1.,
    ];
    for _ in 0..3 {
        for value in vertex {
            sectioned.extend(value.to_le_bytes());
        }
    }
    let mesh = rgine_runtime::Mesh::decode(&sectioned)?;
    assert_eq!(mesh.sections.len(), 1);
    assert_eq!(mesh.sections[0].material_id, 7);
    assert_eq!(mesh.sections[0].vertices, 0..3);
    assert_eq!(mesh.normals[0], [0., 0., 1.]);
    assert_eq!(mesh.tangents[0], [1., 0., 0., -1.]);
    assert!(rgine_runtime::Mesh::decode(&sectioned[..sectioned.len() - 4]).is_err());
    sectioned[8 + 4..8 + 8].copy_from_slice(&0_u32.to_le_bytes());
    assert!(rgine_runtime::Mesh::decode(&sectioned).is_err());
    let mut project = fixture()?;
    project
        .manifest
        .assets
        .get_mut("click")
        .unwrap()
        .dependencies
        .push("ui-board".into());
    project
        .manifest
        .assets
        .get_mut("ui-board")
        .unwrap()
        .dependencies
        .push("click".into());
    assert!(project.cook(rgine_runtime::CookTarget::Web).is_err());
    Ok(())
}

#[test]
fn older_stream_indexes_default_material_grid_metadata() -> Result<()> {
    let index: rgine_runtime::StreamIndex =
        serde_json::from_value(json!({"files": {}, "grids": {}}))?;
    assert!(index.material_grids.is_empty());
    Ok(())
}

#[test]
fn rejects_broken_reloads_and_transitions_without_partial_updates() -> Result<()> {
    let mut game = Session::start(fixture()?, 7)?;
    let before = game.snapshot();
    let input = Input {
        actions: vec!["bad_transition".into()],
        ..Input::default()
    };
    assert!(game.step(&input).is_err());
    assert_eq!(game.snapshot(), before);
    let candidate = Project::read(|path| {
        if path == "board.rhai" {
            return Ok(b"fn update(state,event){loop {}}".to_vec());
        }
        Ok(game.project.sources[path].to_vec())
    })?;
    assert!(game.reload(candidate).is_err());
    assert_eq!(game.snapshot(), before);
    game.step(&Input::default())?;
    assert_eq!(game.frame.tick, 1);
    Ok(())
}

#[cfg(feature = "sqlite")]
#[test]
fn claim_migration_retry_and_relaunch() -> Result<()> {
    use rgine_runtime::saves::Saves;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("save.sqlite");
    let mut db = Saves::open(&path)?;
    db.transact("main", "init", 1, |_, _| Ok(json!({"pending":10})))?;
    let error = db.transact("main", "claim:1", 2, |_, _| bail!("simulated failure"));
    assert!(error.is_err());
    assert_eq!(db.load("main")?, Some((1, json!({"pending":10}))));
    let expected = db.transact("main", "claim:1", 2, |old, data| {
        assert_eq!(old, 1);
        Ok(json!({"credits":data["pending"],"pending":0}))
    })?;
    drop(db);
    let mut reopened = Saves::open(&path)?;
    assert_eq!(
        reopened.transact("main", "claim:1", 2, |_, _| bail!("duplicate claim"))?,
        expected
    );
    assert_eq!(reopened.load("main")?, Some((2, expected)));
    Ok(())
}

#[test]
fn pixel_grid_preserves_locked_axes_and_maps_pointers() -> Result<()> {
    use rgine_runtime::{Pointer, PointerPhase, Viewport};
    let sources = fixture()?.sources;
    for (lock, expected) in [
        ("width", (160, 115)),
        ("height", (200, 144)),
        ("fit", (160, 144)),
        ("expand", (200, 144)),
    ] {
        let project = Project::read(|name| {
            let mut bytes = sources[name].to_vec();
            if name == "game.toml" {
                bytes.extend_from_slice(
                    format!("\n[pixel]\nwidth=160\nheight=144\nlock='{lock}'\n").as_bytes(),
                );
            }
            Ok(bytes)
        })?;
        let mut game = Session::start(project, 3)?;
        game.step(&Input {
            viewport: Some(Viewport {
                width: 800,
                height: 576,
                insets: [0, 0, 0, 0],
            }),
            ..Default::default()
        })?;
        assert_eq!(
            (game.frame.viewport.width, game.frame.viewport.height),
            expected
        );
        if lock == "fit" {
            // 80 px left bar + 4x scale puts this tap at (80, 10) on the board.
            for phase in [PointerPhase::Down, PointerPhase::Up] {
                game.step(&Input {
                    pointers: vec![Pointer {
                        id: 1,
                        phase,
                        x: 400.,
                        y: 40.,
                    }],
                    ..Default::default()
                })?;
            }
            assert_eq!(game.frame.state["column"], 2);
            let small = game.project.manifest.pixel.unwrap().layout(Viewport {
                width: 80,
                height: 80,
                insets: [7, 2, 0, 4],
            });
            assert_eq!(
                (small.scale, small.top, small.viewport.insets),
                (0.5, 4, [6, 4, 0, 8])
            );
        }
    }
    Ok(())
}

/// Two scenes, one drawn at full resolution and one on a pixel grid.
fn styled(pixel_scene: &str, script: &str) -> Result<Session> {
    let project = Project::read(|path| {
        Ok(match path {
            "game.toml" => br#"version=1
name="Styles"
description="Change the view style with the scene"
entry="full"
actions=["swap"]
[scenes]
full="full.json"
grid="grid.json"
"#
            .to_vec(),
            "full.json" => br#"{"id":"full","version":1,"script":"full.rhai"}"#.to_vec(),
            "grid.json" => pixel_scene.as_bytes().to_vec(),
            "full.rhai" | "grid.rhai" => script.as_bytes().to_vec(),
            _ => anyhow::bail!("unexpected fixture file {path}"),
        })
    })?;
    Session::start(project, 1)
}

const RECORD: &str = r#"fn update(s,e) {
    if e.phase == "enter" { s.entered = [e.viewport.width, e.viewport.height]; }
    for p in e.input.pointers { s.at = [p.x, p.y]; }
    if "swap" in e.input.actions { return #{state:s, scene:"grid"}; }
    #{state:s}
}"#;

#[test]
fn each_scene_applies_its_own_view_style() -> Result<()> {
    use rgine_runtime::{Pointer, PointerPhase, Viewport};
    let grid = r#"{"id":"grid","version":1,"script":"grid.rhai",
        "view_style":{"kind":"pixel","width":160,"height":144,"lock":"fit"}}"#;
    let mut game = styled(grid, RECORD)?;
    let tap = |actions: &[&str]| Input {
        viewport: Some(Viewport {
            width: 400,
            height: 288,
            insets: [0; 4],
        }),
        pixel_ratio: Some(2.),
        actions: actions.iter().map(|action| action.to_string()).collect(),
        pointers: vec![Pointer {
            id: 1,
            phase: PointerPhase::Down,
            x: 200.,
            y: 20.,
        }],
        ..Default::default()
    };
    game.step(&tap(&[]))?;
    assert_eq!(game.frame.viewport.width, 400);
    assert_eq!(game.frame.state["at"], serde_json::json!([200., 20.]));
    assert!(game.snapshot().get("presentation").is_none());
    game.step(&tap(&["swap"]))?;
    // The new scene already sees its grid when it is entered.
    assert_eq!(game.frame.state["entered"], serde_json::json!([160, 144]));
    // 800 by 576 device pixels hold the grid at 4x, with 80 on each side.
    assert_eq!(game.snapshot()["presentation"]["scale"], 4.);
    game.step(&tap(&[]))?;
    assert_eq!(game.frame.state["at"], serde_json::json!([80., 10.]));
    Ok(())
}

#[test]
fn main_camera_area_places_the_viewport_and_pointers() -> Result<()> {
    use rgine_runtime::{Pointer, PointerPhase, Viewport};
    let scene = r#"{"id":"grid","version":1,"script":"grid.rhai","cameras":[
        {"id":"back"},
        {"id":"board","main":true,"area":[0.5,0,0.5,1],
         "view_style":{"kind":"pixel","width":50,"height":100,"lock":"fit"}}]}"#;
    let mut game = styled(scene, RECORD)?;
    game.step(&Input {
        actions: vec!["swap".into()],
        viewport: Some(Viewport {
            width: 200,
            height: 200,
            insets: [10, 20, 0, 30],
        }),
        ..Default::default()
    })?;
    let view = game.frame.viewport;
    // The left edge of the display does not reach this camera.
    assert_eq!(
        (view.width, view.height, view.insets),
        (50, 100, [5, 10, 0, 0])
    );
    game.step(&Input {
        pointers: vec![Pointer {
            id: 1,
            phase: PointerPhase::Down,
            x: 120.,
            y: 40.,
        }],
        ..Default::default()
    })?;
    assert_eq!(game.frame.state["at"], serde_json::json!([10., 20.]));
    Ok(())
}

#[test]
fn cameras_reject_invalid_settings_and_poses() -> Result<()> {
    let scene = |cameras: &str| {
        format!(r#"{{"id":"grid","version":1,"script":"grid.rhai","cameras":[{cameras}]}}"#)
    };
    for invalid in [
        r#"{"id":"a"},{"id":"a"}"#,
        r#"{"id":"a","main":true},{"id":"b","main":true}"#,
        r#"{"id":"a","area":[0.5,0,0.6,1]}"#,
        r#"{"id":"a","area":[0,0,0,1]}"#,
        r#"{"id":"a","pose":[0,0,0,0,0]}"#,
        r#"{"id":"a"},{"id":"b","pose":[0,0,0,0,90]}"#,
        r#"{"id":"a"},{"id":"b","world":false}"#,
        r#"{"id":"a","vertical_fov":0}"#,
        r#"{"id":"a","view_style":{"kind":"pixel","width":0,"height":1,"lock":"fit"}}"#,
        r#"{"id":"a","view_style":{"kind":"pixel","width":8}}"#,
        r#"{"id":"a","view_style":{"kind":"realistic","width":8}}"#,
    ] {
        assert!(styled(&scene(invalid), RECORD).is_err(), "{invalid}");
    }
    let nine: Vec<_> = (0..9).map(|n| format!(r#"{{"id":"c{n}"}}"#)).collect();
    assert!(styled(&scene(&nine.join(",")), RECORD).is_err());

    let two = scene(r#"{"id":"a"},{"id":"b"}"#);
    let enter = |poses: &str| {
        let script = format!(
            r#"fn update(s,e) {{
                if "swap" in e.input.actions {{ return #{{state:s, scene:"grid"}}; }}
                if e.phase == "step" && e.tick > 1 {{ return #{{state:s, cameras:#{{{poses}}}}}; }}
                #{{state:s}}
            }}"#
        );
        let mut game = styled(&two, &script)?;
        game.step(&Input {
            actions: vec!["swap".into()],
            ..Default::default()
        })?;
        game.step(&Input::default())?;
        Ok::<_, anyhow::Error>(game)
    };
    let game = enter("b:[1.0,2.0,3.0,0.0,0.0]")?;
    let views = &game.project.scenes["grid"].views;
    assert_eq!(game.frame.camera_view(&views[1]).0.to_array(), [1., 2., 3.]);
    assert_eq!(game.frame.camera_view(&views[0]), game.frame.view());
    for invalid in [
        "a:[0.0,0.0,0.0,0.0,0.0]",
        "c:[0.0,0.0,0.0,0.0,0.0]",
        "b:[0.0,0.0,0.0,0.0,90.0]",
    ] {
        assert!(enter(invalid).is_err(), "{invalid}");
    }
    Ok(())
}

#[test]
fn highlight_lists_and_outline_settings_are_checked() -> Result<()> {
    let start = |outline: &str, list: &str| {
        let scene = format!(
            r#"{{"id":"grid","version":1,"script":"grid.rhai",{outline}"entities":[
                {{"id":"box","position":[0,0,0],"components":{{"bounds":[1,1,1],"color":[9,9,9]}}}},
                {{"id":"group","position":[0,0,0]}}]}}"#
        );
        let script = format!(
            r#"fn update(s,e) {{
                if "swap" in e.input.actions {{ return #{{state:#{{grid:true}}, scene:"grid"}}; }}
                if "grid" in s {{ #{{state:s, highlight:{list}}} }} else {{ #{{state:s}} }}
            }}"#
        );
        let mut game = styled(&scene, &script)?;
        act(&mut game, "swap")?;
        Ok::<_, anyhow::Error>(game.frame.highlight.clone())
    };
    // The scene needs no settings for the default look.
    assert_eq!(start("", r#"["box"]"#)?, ["box"]);
    assert!(start("", "[]")?.is_empty());
    assert_eq!(start(r#""outline":{"width":4},"#, r#"["box"]"#)?, ["box"]);
    let long = format!("[{}]", vec![r#""box""#; 65].join(","));
    for (outline, list, message) in [
        ("", r#"["door"]"#, "unknown entity door"),
        ("", r#"["group"]"#, "group has neither"),
        ("", &long, "at most 64"),
        (r#""outline":{"width":33},"#, "[]", "width in [0,32]"),
        (r#""outline":{"color":[2,0,0]},"#, "[]", "in [0,1]"),
    ] {
        let error = start(outline, list).expect_err(message);
        assert!(format!("{error:#}").contains(message), "{error:#}");
    }
    Ok(())
}

#[test]
fn invalid_draw_commands_cannot_mutate_the_scene() -> Result<()> {
    let mut game = Session::start(fixture()?, 5)?;
    let before = game.snapshot();
    for invalid in [
        "camera:[0.0,1.0,2.0,0.0,90.0]",
        "poses:#{cat:[0.0,0.0,0.0,90.0]}",
        "sprites:[[0,0,1,1,0,0]]",
    ] {
        let candidate = Project::read(|name| {
            if name == "board.rhai" {
                return Ok(
                    format!("fn update(s,e) {{ #{{state:#{{changed:true}}, {invalid}}} }}")
                        .into_bytes(),
                );
            }
            Ok(game.project.sources[name].to_vec())
        })?;
        assert!(game.reload(candidate).is_err());
        assert_eq!(game.snapshot(), before);
    }
    Ok(())
}

fn lease_fixture(budget: u64) -> Result<Project> {
    Project::read(|path| {
        Ok(match path {
        "game.toml"=>format!(r#"version=1
name="Lease checks"
description="Hold a shared dependency across scene changes"
entry="a"
actions=["load","drop","next","clear","keep","broken","bad","both"]
asset_budget_bytes={budget}
[scenes]
a="a.json"
b="b.json"
[assets]
base={{path="base.bin"}}
optional={{path="optional.bin",dependencies=["shared"]}}
shared={{path="shared.bin"}}
destination={{path="destination.bin"}}
broken={{path="broken.png"}}
"#).into_bytes(),
        "a.json"=>br#"{"id":"a","version":1,"script":"a.rhai","required":["base"],"streamed":["optional","broken","shared"]}"#.to_vec(),
        "b.json"=>br#"{"id":"b","version":1,"script":"b.rhai","required":["destination"]}"#.to_vec(),
        "a.rhai"=>br#"
            fn update(s,e) {
                let a=e.input.actions;
                if "load" in a { return #{state:s,stream:["optional"]}; }
                if "drop" in a { return #{state:s,stream:[]}; }
                if "keep" in a { return #{state:s,retain:#{music:"optional",extra:"shared"}}; }
                if "broken" in a { return #{state:s,release:["music"],stream:["broken"]}; }
                if "both" in a { return #{state:s,release:["music"],retain:#{music:"base"}}; }
                if "bad" in a { return #{state:s,retain:#{leak:"destination"}}; }
                if "next" in a { return #{state:s,scene:"b"}; }
                #{state:s}
            }
        "#.to_vec(),
        "b.rhai"=>br#"
            fn update(s,e) {
                if "clear" in e.input.actions { return #{state:s, release:["music","extra"]}; }
                if "next" in e.input.actions { return #{state:s,scene:"a"}; }
                #{state:s}
            }
        "#.to_vec(),
        "base.bin"=>vec![0;10],
        "optional.bin"=>vec![1;20],
        "shared.bin"=>vec![2;30],
        "destination.bin"=>vec![3;40],
        "broken.png"=>vec![0;8],
        _=>bail!("unexpected source {path}"),
    })
    })
}

fn act(game: &mut Session, action: &str) -> Result<()> {
    game.step(&Input {
        actions: vec![action.into()],
        ..Default::default()
    })
}

#[test]
fn clip_selection_survives_reload_and_rejected_ticks() -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/animation");
    let load = |from: &str, to: &str| {
        Project::read(|path| {
            let bytes = fs::read(root.join(path))?;
            Ok(if path.ends_with(".rgm") {
                bytes
            } else {
                String::from_utf8(bytes)?.replace(from, to).into_bytes()
            })
        })
    };
    let mut game = Session::start(load("", "")?, 1)?;
    act(&mut game, "lean")?;
    for _ in 0..5 {
        game.step(&Input::default())?;
    }
    let before = game.snapshot();
    assert_eq!(before["animations"]["flag"]["weight"], 0.5);
    let mut other = Session::start(load("", "")?, 1)?;
    for _ in 0..6 {
        other.step(&Input::default())?;
    }
    assert_ne!(game.shared_state(), other.shared_state());

    // The pose that an interrupted blend starts from survives a reload.
    act(&mut game, "wave")?;
    let before = game.snapshot();
    let (_, palette) = game.entity_skin_palette(0).unwrap();
    let palette = palette.to_vec();
    game.reload(load("\"seed\"", "\"seed\"")?)?;
    assert_eq!(before["animations"], game.snapshot()["animations"]);
    assert_eq!(game.entity_skin_palette(0).unwrap().1, palette);

    act(&mut game, "lean")?;
    let before = game.snapshot();
    let invalid = load("clip:\"default\"", "clip:\"missing\"")?;
    game.reload(invalid)?;
    assert!(act(&mut game, "wave").is_err());
    assert_eq!(before["animations"], game.snapshot()["animations"]);

    // Without the selected clip, the entity returns to the default one.
    game.reload(load("\"lean\": {", "\"tilt\": {")?)?;
    let after = game.snapshot();
    assert_eq!(after["animations"]["flag"]["clip"], "default");
    assert_eq!(
        after["animations"]["flag"]["tick"],
        after["skeletons"]["flag"]["tick"]
    );
    // Adding a clip keeps the selection.
    game.reload(load(
        "\"clips\": {",
        "\"clips\": {\"extra\": {\"duration_ticks\": 1},",
    )?)?;
    game.step(&Input::default())
}

#[test]
fn script_ownership_is_atomic_and_bounded_across_transitions() -> Result<()> {
    let mut game = Session::start(lease_fixture(100)?, 1)?;
    for cycle in 0..100 {
        act(&mut game, "load")?;
        assert_eq!(game.assets.resident_bytes(), 60);
        act(&mut game, "drop")?;
        assert_eq!(game.assets.resident_bytes(), 10);
        act(&mut game, "load")?;
        act(&mut game, "keep")?;
        if cycle == 0 {
            game.reload(lease_fixture(100)?)?;
            for action in ["broken", "bad", "both"] {
                let before = game.snapshot();
                assert!(act(&mut game, action).is_err());
                assert_eq!(before, game.snapshot());
            }
        }
        assert_eq!(game.assets.report()["retainedBytes"], 50);
        let fence = game.assets.submitted();
        act(&mut game, "next")?;
        let report = game.assets.report();
        assert_eq!(report["residentBytes"], 90);
        assert_eq!(report["owners"]["stream"], serde_json::Value::Null);
        assert_eq!(report["pendingBytes"], 10);
        assert_eq!(report["peakBytes"], 100);
        act(&mut game, "clear")?;
        assert_eq!(game.assets.report()["pendingBytes"], 60);
        assert_eq!(game.assets.resident_bytes(), 40);
        game.assets.complete(fence);
        act(&mut game, "next")?;
        assert_eq!(game.assets.report()["pendingBytes"], 0);
        assert_eq!(game.assets.resident_bytes(), 10);
    }
    Ok(())
}

#[test]
fn asset_budget_includes_transition_overlap_and_rejects_atomically() -> Result<()> {
    let mut game = Session::start(lease_fixture(99)?, 1)?;
    act(&mut game, "load")?;
    let before = game.snapshot();
    let failure = act(&mut game, "next").unwrap_err();
    assert!(
        failure
            .to_string()
            .contains("asset budget exceeded loading destination")
    );
    assert_eq!(before, game.snapshot());
    act(&mut game, "drop")?;
    act(&mut game, "next")?;
    assert_eq!(game.frame.scene, "b");
    assert_eq!(game.assets.resident_bytes(), 40);
    Ok(())
}

#[test]
fn every_target_has_memory_limits() -> Result<()> {
    use rgine_runtime::{CookTarget, MemoryLimits};
    let mut project = lease_fixture(100)?;
    let manifest = &mut project.manifest;
    manifest.asset_budget_bytes = None;
    for target in [CookTarget::Web, CookTarget::Ios, CookTarget::Linux] {
        let limits = manifest.memory_limits(target);
        assert_eq!(limits, MemoryLimits::default_for(target));
        assert!(limits.cpu > 0 && limits.gpu > 0 && limits.audio > 0);
    }
    manifest.gpu_budget_bytes = Some(500);
    let own = rgine_runtime::BuildBudget {
        asset_budget_bytes: Some(300),
        gpu_budget_bytes: Some(400),
        ..Default::default()
    };
    manifest.budgets.insert(CookTarget::Web, own);
    let web = manifest.memory_limits(CookTarget::Web);
    let audio = MemoryLimits::default_for(CookTarget::Web).audio;
    assert_eq!([web.cpu, web.gpu, web.audio], [300, 400, audio]);
    assert_eq!(manifest.memory_limits(CookTarget::Linux).gpu, 500);
    // A build carries the limits of its target, wherever it is replayed.
    let (cooked, _) = project.cook(CookTarget::Web)?;
    assert!(cooked.budgets.is_empty());
    assert_eq!(cooked.memory_limits(CookTarget::current()), web);

    let game = Session::start(lease_fixture(100)?, 1)?;
    assert_eq!(game.memory()["cpu"]["limitBytes"], 100);
    let text = |path: &str| -> Result<Vec<u8>> {
        let source = lease_fixture(100)?.sources[path].to_vec();
        Ok(if path == "game.toml" {
            [b"audio_budget_bytes=0\n", source.as_slice()].concat()
        } else {
            source
        })
    };
    let error = Project::read(text).err().expect("a zero budget");
    assert!(format!("{error:#}").contains("memory budgets must be positive"));
    Ok(())
}

#[test]
fn gpu_and_audio_budgets_reject_a_scene_before_it_activates() -> Result<()> {
    let mut wav = b"RIFF\x2c\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    wav.extend(8000u32.to_le_bytes());
    wav.extend(16000u32.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data\x08\0\0\0\0\0\0\0\0\0\0\0");
    let project = |gpu: u64, audio: u64| {
        Project::read(|path| {
            Ok(match path {
                "game.toml" => format!(
                    r#"version=1
name="Limits"
description="Leave one room for a larger one"
entry="hall"
actions=["go"]
gpu_budget_bytes={gpu}
audio_budget_bytes={audio}
[scenes]
hall="hall.json"
room="room.json"
[assets]
tile={{path="tile.png"}}
song={{path="song.wav"}}
"#
                )
                .into_bytes(),
                "hall.json" => br#"{"id":"hall","version":1,"script":"hall.rhai"}"#.to_vec(),
                "room.json" => br#"{"id":"room","version":1,"script":"hall.rhai","material_atlas":"tile",
                    "music":{"asset":"song"},
                    "entities":[{"id":"crate","position":[0,0,0],"components":{"bounds":[1,1,1],"color":[9,9,9]}}]}"#
                    .to_vec(),
                "hall.rhai" => br#"fn update(s,e) {
                    if e.phase == "step" && "go" in e.input.actions { return #{state:s,scene:"room"}; }
                    #{state:s}
                }"#
                .to_vec(),
                "tile.png" => media_project(1)?.sources["tile.png"].to_vec(),
                "song.wav" => wav.clone(),
                _ => bail!("unexpected source {path}"),
            })
        })
    };
    // Two pixels, a box and one instance. Four frames of stereo samples.
    let (gpu, audio) = (8 + 36 * 36 + 20, 32);
    for (limits, message) in [
        (
            (gpu - 1, audio),
            "GPU budget exceeded: scene room needs 1324 bytes",
        ),
        ((gpu, audio - 1), "audio budget exceeded: music song"),
    ] {
        let mut game = Session::start(project(limits.0, limits.1)?, 1)?;
        let before = game.snapshot();
        let error = act(&mut game, "go").unwrap_err().to_string();
        assert!(error.contains(message), "{error}");
        assert_eq!(game.snapshot(), before);
    }
    let mut game = Session::start(project(gpu, audio)?, 1)?;
    act(&mut game, "go")?;
    assert_eq!(game.frame.scene, "room");
    Ok(())
}

fn stream_index(project: &Project) -> Result<rgine_runtime::StreamIndex> {
    use rgine_runtime::StreamIndex;
    let plan = project.stream_plan()?;
    let index = StreamIndex {
        portable_files: Default::default(),
        files: project
            .sources
            .keys()
            .map(|path| (path.clone(), project.source_hash(path).to_hex().to_string()))
            .collect(),
        grids: serde_json::from_value(plan["grids"].clone())?,
        material_grids: serde_json::from_value(plan["materialGrids"].clone())?,
    };
    Ok(index)
}

fn indexed(project: &Project) -> Result<Project> {
    let plan = project.stream_plan()?;
    let index = stream_index(project)?;
    let mut runtime = Project::read_indexed(None, Some(&index), |path| {
        assert!(plan["documents"].as_array().unwrap().contains(&json!(path)));
        Ok(project.sources[path].clone())
    })?;
    assert_eq!(project.revision, runtime.revision);
    let entry = project
        .sources
        .keys()
        .filter(|path| runtime.is_deferred(path))
        .filter(|path| plan["bootstrap"].as_array().unwrap().contains(&json!(path)))
        .map(|path| (path.clone(), project.sources[path].clone()))
        .collect();
    runtime.supply(entry)?;
    Ok(runtime)
}

fn media_project(red: u8) -> Result<Project> {
    Project::read(|path| {
        Ok(match path {
            "game.toml" => br#"version=1
name="Media checks"
description="One texture and two triangle layouts"
entry="a"
actions=["load","drop"]
[scenes]
a="a.json"
[assets]
tile={path="tile.png"}
legacy={path="legacy.rgm"}
uv={path="uv.rgm"}
"#
            .to_vec(),
            "a.json" => {
                br#"{"version":1,"id":"a","script":"a.rhai","streamed":["tile","legacy","uv"]}"#
                    .to_vec()
            }
            "a.rhai" => br#"fn update(s,e) {
                if "load" in e.input.actions { return #{state:s,stream:["tile","legacy","uv"]}; }
                if "drop" in e.input.actions { return #{state:s,stream:[]}; }
                #{state:s}
            }"#
            .to_vec(),
            "tile.png" => {
                let mut bytes = Vec::new();
                let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
                encoder.set_color(png::ColorType::Rgb);
                encoder
                    .write_header()?
                    .write_image_data(&[red, 2, 3, 4, 5, 6])?;
                bytes
            }
            "legacy.rgm" => [b"RGM1".as_slice(), &[0; 72]].concat(),
            "uv.rgm" => [b"RGM2".as_slice(), &[0; 96]].concat(),
            _ => bail!("unexpected source {path}"),
        })
    })
}

#[test]
fn background_media_admission_cancellation_and_reload() -> Result<()> {
    use rgine_runtime::{AssetRequest, DecodeRequest, DecodedMedia, Sources};
    let original = media_project(1)?;
    let media = ["legacy.rgm", "tile.png", "uv.rgm"];
    let sources = || {
        media
            .iter()
            .map(|&p| (p.to_owned(), original.sources[p].clone()))
            .collect::<Sources>()
    };
    let mut game = Session::start(indexed(&original)?, 7)?;
    let mut eager = Session::start(media_project(1)?, 7)?;
    game.project.defer_decoding();
    let before = game.snapshot();
    assert_eq!(
        act(&mut game, "load")
            .unwrap_err()
            .downcast::<AssetRequest>()?
            .0,
        media
    );
    game.project.supply(sources())?;
    game.project.manifest.asset_budget_bytes = Some(199);
    assert!(
        act(&mut game, "load")
            .unwrap_err()
            .to_string()
            .contains("asset budget exceeded")
    );
    game.project.manifest.asset_budget_bytes = Some(200);
    assert_eq!(
        act(&mut game, "load")
            .unwrap_err()
            .downcast::<DecodeRequest>()?
            .0,
        media
    );
    let decode = |p: &str| DecodedMedia::decode(p, &original.sources[p]);
    let (hash, tile) = decode("tile.png")?;
    assert!(
        game.project
            .supply_decoded("tile.png", "stale", tile)
            .is_err()
    );
    assert!(
        game.project
            .supply_decoded("tile.png", &hash, DecodedMedia::Pixels(vec![0; 4]))
            .is_err()
    );
    let (uv_hash, _) = decode("uv.rgm")?;
    let mut invalid_source = original.sources["uv.rgm"].to_vec();
    invalid_source[16..20].copy_from_slice(&(-0.25f32).to_le_bytes());
    assert!(rgine_runtime::Mesh::decode(&invalid_source).is_err());
    invalid_source[16..20].copy_from_slice(&1.25f32.to_le_bytes());
    assert!(rgine_runtime::Mesh::decode(&invalid_source).is_ok());
    for (component, value) in [(0, f32::NAN), (3, -0.25), (4, f32::INFINITY), (6, 1.25)] {
        let mut vertices = vec![[0.; 8]; 3];
        vertices[0][component] = value;
        assert!(
            game.project
                .supply_decoded("uv.rgm", &uv_hash, DecodedMedia::Vertices(vertices))
                .unwrap_err()
                .to_string()
                .contains("invalid mesh vertex")
        );
    }
    let (hash, legacy) = decode("legacy.rgm")?;
    let mut legacy_uv = vec![[0.; 8]; 3];
    legacy_uv[0][6] = 0.5;
    assert!(
        game.project
            .supply_decoded("legacy.rgm", &hash, DecodedMedia::Vertices(legacy_uv))
            .is_err()
    );
    game.project.supply_decoded("legacy.rgm", &hash, legacy)?;
    assert_eq!(
        game.project.transfer_bytes(),
        sources().values().map(|s| s.len()).sum::<usize>() + 96
    );
    game.project.discard_transfers();
    assert_eq!(game.project.transfer_bytes(), 0);
    assert_eq!(game.snapshot(), before);
    assert!(
        game.project
            .supply_decoded("legacy.rgm", &hash, decode("legacy.rgm")?.1)
            .is_err()
    );
    game.project.supply(sources())?;
    for path in media {
        let (hash, payload) = decode(path)?;
        game.project.supply_decoded(path, &hash, payload)?;
    }
    act(&mut game, "load")?;
    act(&mut eager, "load")?;
    assert_eq!(game.snapshot(), eager.snapshot());
    assert_eq!(game.assets.resident_bytes(), 200);
    assert_eq!(game.project.transfer_bytes(), 0);
    assert!(!game.assets.mesh("legacy").unwrap().has_uv);
    assert!(game.assets.mesh("uv").unwrap().has_uv);
    assert_eq!(
        game.assets.image("tile").unwrap().rgba,
        [1, 2, 3, 255, 4, 5, 6, 255]
    );
    let changed = media_project(42)?;
    let candidate = || -> Result<Project> {
        let mut project = indexed(&changed)?;
        project.defer_decoding();
        project.supply([("tile.png".to_owned(), changed.sources["tile.png"].clone())].into())?;
        Ok(project)
    };
    assert_eq!(
        game.reload(candidate()?)
            .unwrap_err()
            .downcast::<DecodeRequest>()?
            .0,
        ["tile.png"]
    );
    assert_eq!(game.snapshot(), eager.snapshot());
    let mut next = candidate()?;
    let (digest, pixels) = DecodedMedia::decode("tile.png", &changed.sources["tile.png"])?;
    next.supply_decoded("tile.png", &digest, pixels)?;
    game.reload(next)?;
    assert_eq!(game.assets.image("tile").unwrap().rgba[0], 42);
    assert_eq!(game.project.transfer_bytes(), 0);
    act(&mut game, "drop")?;
    assert_eq!(game.assets.resident_bytes(), 0);
    Ok(())
}

#[test]
fn deferred_assets_validate_evict_and_resume_exactly_once() -> Result<()> {
    use rgine_runtime::{AssetRequest, Sources};
    let disk = lease_fixture(100)?;
    let mut game = Session::start(indexed(&disk)?, 42)?;
    let mut eager = Session::start(lease_fixture(100)?, 42)?;
    assert_eq!(game.snapshot(), eager.snapshot());
    assert_eq!(game.project.transfer_bytes(), 0);
    assert_eq!(game.assets.payload("base"), Some([0; 10].as_slice()));
    let mut requests = 0;
    for _ in 0..100 {
        for action in ["load", "keep", "next", "clear", "next"] {
            let before = game.snapshot();
            if let Err(err) = act(&mut game, action) {
                let paths = err.downcast::<AssetRequest>()?.0;
                requests += 1;
                assert_eq!(game.snapshot(), before);
                let mut batch = paths
                    .iter()
                    .map(|p| (p.clone(), disk.sources[p].clone()))
                    .collect::<Sources>();
                if action == "load" {
                    assert_eq!(paths, ["optional.bin", "shared.bin"]);
                    batch.insert("shared.bin".to_owned(), vec![99; 30].into());
                    assert!(game.project.supply(batch.clone()).is_err());
                    assert_eq!(game.project.transfer_bytes(), 0);
                    batch.insert("shared.bin".to_owned(), disk.sources["shared.bin"].clone());
                    game.project.supply(batch.clone())?;
                    assert_eq!(game.project.transfer_bytes(), 50);
                    game.project.discard_transfers();
                    assert_eq!(game.snapshot(), before);
                    assert!(act(&mut game, action).unwrap_err().is::<AssetRequest>());
                }
                game.project.supply(batch)?;
                act(&mut game, action)?;
            }
            act(&mut eager, action)?;
            assert_eq!(game.project.transfer_bytes(), 0);
            assert_eq!(game.snapshot(), eager.snapshot());
            if action == "clear" {
                assert!(game.assets.payload("shared").is_none());
                assert!(game.assets.payload("optional").is_none());
            }
        }
    }
    assert_eq!(requests, 300);
    Ok(())
}

#[test]
fn deferred_reload_reuses_the_live_asset_and_rejects_stale_bytes() -> Result<()> {
    use rgine_runtime::AssetRequest;
    let disk = lease_fixture(200)?;
    let mut game = Session::start(indexed(&disk)?, 17)?;
    let mut unchanged = indexed(&disk)?;
    unchanged.discard_transfers();
    game.reload(unchanged)?;
    let before = game.snapshot();
    let changed = Project::read(|p| {
        if p == "base.bin" {
            Ok(vec![5; 12])
        } else {
            Ok(disk.sources[p].to_vec())
        }
    })?;
    let mut candidate = indexed(&changed)?;
    candidate.discard_transfers();
    assert!(
        candidate
            .supply([("base.bin".to_owned(), disk.sources["base.bin"].clone())].into())
            .is_err()
    );
    assert!(game.reload(candidate).unwrap_err().is::<AssetRequest>());
    assert_eq!(before, game.snapshot());
    game.reload(indexed(&changed)?)?;
    assert_eq!(game.assets.payload("base"), Some([5; 12].as_slice()));
    assert_eq!(game.project.transfer_bytes(), 0);
    Ok(())
}

#[test]
fn nested_scene_transforms_reach_targeting_and_collision_after_reload() -> Result<()> {
    let base = fixture()?;
    let scene = |root_x: i32| -> Result<Project> {
        let mut document: serde_json::Value = serde_json::from_slice(&base.sources["board.json"])?;
        document["entities"] = json!([
            {"id":"box","position":[-3,0,0],"parent":"group","prefab":"piece","components":{"solid":true}},
            {"id":"group","position":[1,0,-1],"parent":"root"},
            {"id":"other","position":[0,0,1],"parent":"group"},
            {"id":"root","position":[root_x,0,0]}
        ]);
        Project::read_cached(Some(&base), |name| {
            if name == "board.json" {
                return Ok(serde_json::to_vec(&document)?.into());
            }
            Ok(base.sources[name].clone())
        })
    };
    let mut session = Session::start(scene(2)?, 1)?;
    let resolved = &session.project.scenes["board"].entities;
    assert_eq!(resolved[0].position, [0., 0., -1.]);
    assert_eq!(resolved[2].position, [3., 0., 0.]);
    assert_eq!(session.frame.target.as_deref(), Some("box"));
    let forward = Input {
        movement: [0., 1.],
        ..Input::default()
    };
    for _ in 0..18 {
        session.step(&forward)?;
    }
    assert!(session.frame.blocked && session.frame.position[2] >= -0.61);
    session.reload(scene(5)?)?;
    assert!(session.frame.target.is_none());
    for _ in 0..18 {
        session.step(&forward)?;
    }
    assert!(!session.frame.blocked && session.frame.position[2] < -1.);
    Ok(())
}

fn finish_native(player: &mut rgine_runtime::BundlePlayer) -> Result<()> {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while player.poll()?.is_pending() {
        assert!(std::time::Instant::now() < until, "native load stalled");
        std::thread::yield_now();
    }
    Ok(())
}

#[test]
fn native_worker_cancellation_retry_and_repeated_release() -> Result<()> {
    use rgine_runtime::BundlePlayer;
    use std::{
        sync::{
            Mutex,
            atomic::{AtomicUsize, Ordering},
            mpsc,
        },
        thread,
        time::Duration,
    };
    let project = media_project(1)?;
    let index = stream_index(&project)?;
    let blobs: std::collections::HashMap<_, _> = project
        .sources
        .iter()
        .map(|(path, data)| (project.source_hash(path), data.clone()))
        .collect();
    let first = project.source_hash("legacy.rgm");
    let (blocked, started) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let caller = thread::current().id();
    let attempts = AtomicUsize::new(0);
    let gate = Mutex::new(gate);
    let mut player = BundlePlayer::open(&index, 7, move |hash| {
        if hash == first {
            assert_ne!(thread::current().id(), caller);
            assert!(
                thread::current()
                    .name()
                    .unwrap_or("")
                    .starts_with("rgine-assets")
            );
            let attempt = attempts.fetch_add(1, Ordering::Relaxed) + 1;
            if attempt == 1 {
                blocked.send(())?;
                gate.lock().unwrap().recv_timeout(Duration::from_secs(5))?;
            } else if attempt == 2 {
                return Ok(vec![0; 76].into());
            }
        }
        Ok(blobs[&hash].clone())
    })?;
    assert!(player.session().is_none());
    assert!(player.poll()?.is_ready());
    let mut eager = Session::start(project, 7)?;
    let load = Input {
        actions: vec!["load".into()],
        calendar: Some(777),
        ..Default::default()
    };
    let drop_assets = Input {
        actions: vec!["drop".into()],
        ..Default::default()
    };
    assert!(player.step(&load)?.is_pending());
    started.recv_timeout(Duration::from_secs(5))?;
    assert!(player.poll()?.is_pending());
    assert!(player.step(&drop_assets).is_err());
    assert_eq!(player.session().unwrap().snapshot(), eager.snapshot());
    // Exercise backpressure while a cancelled read still owns the worker.
    for _ in 0..8 {
        player.cancel();
        assert!(player.step(&load)?.is_pending());
    }
    release.send(())?;
    let error = finish_native(&mut player).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("content hash mismatch for legacy.rgm")
    );
    assert_eq!(player.report()["stagingBytes"], 0);
    assert_eq!(player.session().unwrap().snapshot(), eager.snapshot());
    // Stop after source verification and budget admission, before committing the decode.
    assert!(player.step(&load)?.is_pending());
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while player.report()["readBatches"] == 0 {
        assert!(player.poll()?.is_pending());
        assert!(std::time::Instant::now() < until);
        thread::yield_now();
    }
    assert!(player.report()["stagingBytes"].as_u64().unwrap() > 0);
    player.cancel();
    assert_eq!(player.report()["stagingBytes"], 0);
    assert_eq!(player.session().unwrap().snapshot(), eager.snapshot());
    for _ in 0..100 {
        assert!(player.step(&load)?.is_pending());
        finish_native(&mut player)?;
        eager.step(&load)?;
        let session = player.session().unwrap();
        assert_eq!(session.snapshot(), eager.snapshot());
        assert_eq!(
            session.assets.image("tile").unwrap().rgba,
            [1, 2, 3, 255, 4, 5, 6, 255]
        );
        assert!(session.assets.mesh("uv").unwrap().has_uv);
        assert_eq!(session.project.transfer_bytes(), 0);
        assert!(player.step(&drop_assets)?.is_ready());
        eager.step(&drop_assets)?;
        assert_eq!(player.session().unwrap().snapshot(), eager.snapshot());
        assert_eq!(player.session().unwrap().assets.resident_bytes(), 0);
    }
    let stats = player.report();
    assert_eq!(stats["decodeBatches"], 100);
    assert_eq!(stats["decodedFiles"], 300);
    assert_eq!(stats["decodedBytes"], 20000);
    assert_eq!(stats["pending"], false);
    Ok(())
}

#[test]
fn native_worker_budget_and_invalid_vertex_preserve_the_session() -> Result<()> {
    use rgine_runtime::BundlePlayer;
    for limited in [true, false] {
        let project = media_project(1)?;
        let mut index = stream_index(&project)?;
        let mut files = project.sources.clone();
        if limited {
            let mut text = String::from_utf8(files["game.toml"].to_vec())?;
            text.insert_str(0, "asset_budget_bytes=199\n");
            files.insert("game.toml".into(), text.into_bytes().into());
        } else {
            let mut data = files["uv.rgm"].to_vec();
            data[4..8].copy_from_slice(&f32::NAN.to_le_bytes());
            files.insert("uv.rgm".into(), data.into());
        }
        let mut blobs = std::collections::HashMap::new();
        for (path, data) in files {
            let hash = blake3::hash(&data);
            index.files.insert(path, hash.to_hex().to_string());
            blobs.insert(hash, data);
        }
        let mut player = BundlePlayer::open(&index, 7, move |hash| Ok(blobs[&hash].clone()))?;
        finish_native(&mut player)?;
        let before = player.session().unwrap().snapshot();
        assert!(
            player
                .step(&Input {
                    actions: vec!["load".into()],
                    ..Default::default()
                })?
                .is_pending()
        );
        let failure = format!("{:#}", finish_native(&mut player).unwrap_err());
        if limited {
            assert!(failure.contains("asset budget exceeded"), "{failure}");
        } else {
            assert!(
                failure.contains("decoding uv.rgm") && failure.contains("invalid mesh vertex"),
                "{failure}"
            );
        }
        assert_eq!(player.report()["stagingBytes"], 0);
        assert_eq!(player.report()["decodeBatches"], 0);
        assert_eq!(player.session().unwrap().snapshot(), before);
        assert!(player.step(&Input::default())?.is_ready());
    }
    Ok(())
}

#[test]
fn native_replay_cancellation_does_not_wait_for_stalled_startup() -> Result<()> {
    use rgine_runtime::BundlePlayer;
    use std::{sync::mpsc, time::Duration};
    let project = lease_fixture(100)?;
    let index = stream_index(&project)?;
    let base = project.source_hash("base.bin");
    let blobs: std::collections::HashMap<_, _> = project
        .sources
        .iter()
        .map(|(path, data)| (project.source_hash(path), data.clone()))
        .collect();
    let (block, started) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let (finished, done) = mpsc::channel();
    let gate = std::sync::Mutex::new(gate);
    let player = BundlePlayer::open(&index, 7, move |hash| {
        if hash == base {
            block.send(())?;
            gate.lock().unwrap().recv_timeout(Duration::from_secs(5))?;
            finished.send(())?;
        }
        Ok(blobs[&hash].clone())
    })?;
    let scenario = serde_json::from_value(json!({"seed":7,"steps":[{"ticks":20}]}))?;
    let error = player
        .replay(
            "cancel",
            &scenario,
            |ticks, total| {
                assert_eq!((ticks, total), (0, 20));
                if started.try_recv().is_ok() {
                    bail!("job cancelled");
                }
                Ok(())
            },
            |_| Ok(()),
        )
        .unwrap_err();
    assert_eq!(error.to_string(), "job cancelled");
    release.send(())?;
    done.recv_timeout(Duration::from_secs(5))?;
    Ok(())
}

#[cfg(all(feature = "physics-2d", feature = "physics-3d"))]
#[test]
fn physics_checkpoint_replays_pending_sensor_events_and_rejects_invalid_history() -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/physics");
    let load = || Project::read(|path| Ok(fs::read(root.join(path))?));
    let mut uninterrupted = Session::start(load()?, 12)?;
    for _ in 0..10 {
        act(&mut uninterrupted, "save")?;
        if uninterrupted.snapshot()["physics"]["events"][0]["kind"] == "sensor_entered" {
            break;
        }
    }
    let original = uninterrupted.snapshot();
    assert_eq!(original["physics"]["events"][0]["kind"], "sensor_entered");
    assert_eq!(original["state"]["entries"], 0);
    let saved = original["checkpoint"].clone();
    assert_eq!(saved["physics"]["tick"], original["physics"]["tick"]);
    let mut fresh = Session::start(load()?, 12)?;
    let entry = fresh.snapshot();

    for (field, value, diagnostic) in [
        ("layout", json!("another-world"), "layout does not match"),
        (
            "version",
            json!(3),
            "unsupported physics checkpoint version",
        ),
        ("tick", json!(50000), "exceeds the replay budget"),
        (
            "journal",
            json!([{"tick":0,"commands":{}}]),
            "invalid physics checkpoint journal order",
        ),
        (
            "journal",
            json!([{"tick":1,"commands":{"foreign":{"op":"move","vector":[1,0]}}}]),
            "unknown physics body foreign",
        ),
    ] {
        let mut tampered = saved.clone();
        tampered["physics"][field] = value;
        let error = fresh
            .step(&Input {
                saved: Some(tampered),
                ..Default::default()
            })
            .unwrap_err();
        assert!(format!("{error:#}").contains(diagnostic), "{error:#}");
        assert_eq!(fresh.snapshot(), entry);
    }

    let restore = Input {
        saved: Some(saved),
        ..Default::default()
    };
    fresh.step(&restore)?;
    let restored = fresh.snapshot();
    assert_eq!(restored["physics"], original["physics"]);
    assert!(fresh.step(&restore).is_err());
    assert_eq!(fresh.snapshot(), restored);

    for tick in 0..90 {
        fresh.step(&Input::default())?;
        uninterrupted.step(&Input::default())?;
        assert_eq!(
            fresh.snapshot()["physics"],
            uninterrupted.snapshot()["physics"],
            "tick {tick}"
        );
        assert_eq!(fresh.frame.state["entries"], 1);
    }
    assert_eq!(fresh.frame.scene, "drop");
    assert_eq!(fresh.frame.state["landed"], true);
    Ok(())
}

#[test]
fn spatial_sound_validates_streamed_bytes_before_committing() -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/contracts");
    let invalid = Project::read(|path| {
        if path == "spatial.wav" {
            return Ok(b"invalid WAV".to_vec());
        }
        Ok(fs::read(root.join(path))?)
    })?;
    let mut session = Session::start(invalid, 1)?;
    let before = session.snapshot();
    let p = Input {
        actions: vec!["p".into()],
        ..Default::default()
    };
    assert!(format!("{:#}", session.step(&p).unwrap_err()).contains("expected RIFF/WAVE"));
    assert_eq!(session.snapshot(), before);

    session.reload(fixture()?)?;
    session.step(&p)?;
    let voice = &session.frame.spatial_voices()[0];
    assert!(voice.right_gain > voice.left_gain);
    assert!(session.assets.payload("spatial-tone").is_some());
    session.step(&Input::default())?;
    assert!(session.assets.payload("spatial-tone").is_none());
    assert_eq!(session.frame.spatial_voices().len(), 1);
    Ok(())
}

#[test]
fn reward_confirmation_rolls_back_if_the_tick_fails() -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../samples/gallery");
    let project = Project::read(|path| {
        let source = fs::read(root.join(path))?;
        if path == "game.toml" {
            let source = String::from_utf8(source)?
                .replace("\nentry = \"menu\"\n", "\nentry = \"orchard\"\n");
            return Ok(source.into_bytes());
        }
        if path == "game/pocket-orchard/scripts/orchard.rhai" {
            let source = String::from_utf8(source)?.replace(
                "    result\n}",
                "    if \"upgrade\" in event.input.actions { result.sound = \"missing\"; }\n    result\n}",
            );
            return Ok(source.into_bytes());
        }
        Ok(source)
    })?;
    let mut session = Session::start(project, 73)?;
    act(&mut session, "service_request")?;
    let callback = |status| rgine_runtime::ServiceResult {
        capability: rgine_runtime::Capability::RewardedAds,
        attempt: "reward-1".into(),
        status,
    };
    session.step(&Input {
        services: vec![callback(rgine_runtime::RewardStatus::Accepted)],
        ..Default::default()
    })?;
    let before = session.snapshot();
    assert_eq!(before["services"]["rewardedAds"]["accepted"], true);
    let confirm = callback(rgine_runtime::RewardStatus::Confirmed);
    let error = session
        .step(&Input {
            actions: vec!["upgrade".into()],
            services: vec![confirm.clone()],
            ..Default::default()
        })
        .unwrap_err();
    assert!(format!("{error:#}").contains("undeclared audio asset missing"));
    assert_eq!(session.snapshot(), before);
    session.step(&Input {
        services: vec![confirm.clone(), confirm],
        ..Default::default()
    })?;
    assert_eq!(session.frame.state["credits"], 40);
    assert_eq!(session.frame.state["adClaims"], 1);
    assert_eq!(
        session.snapshot()["services"]["rewardedAds"],
        serde_json::Value::Null
    );
    assert_eq!(
        session.frame.checkpoint.as_ref().unwrap()["games"]["orchard"]["credits"],
        40
    );
    Ok(())
}

#[test]
fn one_service_request_is_pending_across_capabilities() -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../samples/gallery");
    let project = Project::read(|path| {
        let source = fs::read(root.join(path))?;
        let (from, to) = match path {
            "game.toml" => ("\nentry = \"menu\"\n", "\nentry = \"orchard\"\n"),
            // Drop the sample's own guard, so the engine must reject the request.
            "game/pocket-orchard/scripts/orchard.rhai" => {
                ("!state.reviewPending && !state.adPending", "true")
            }
            _ => return Ok(source),
        };
        let source = String::from_utf8(source)?;
        assert!(source.contains(from));
        Ok(source.replace(from, to).into_bytes())
    })?;
    let mut session = Session::start(project, 73)?;
    act(&mut session, "service_request")?;
    let before = session.snapshot();
    let error = act(&mut session, "review_request").unwrap_err();
    assert!(format!("{error:#}").contains("a service request is already in progress"));
    assert_eq!(session.snapshot(), before);

    let review = |status| Input {
        services: vec![rgine_runtime::ServiceResult {
            capability: rgine_runtime::Capability::ReviewPrompts,
            attempt: "reward-1".into(),
            status,
        }],
        ..Default::default()
    };
    let error = session
        .step(&review(rgine_runtime::RewardStatus::Confirmed))
        .unwrap_err();
    assert!(format!("{error:#}").contains("review prompts cannot confirm a reward"));
    assert_eq!(session.snapshot(), before);
    // The right attempt under the wrong capability leaves the reward pending.
    session.step(&review(rgine_runtime::RewardStatus::Closed))?;
    let services = &session.snapshot()["services"];
    assert_eq!(services["rewardedAds"], before["services"]["rewardedAds"]);
    assert_eq!(services["diagnostics"]["ignoredCallbacks"], 1);
    Ok(())
}

fn players_project(max_players: u8, script: &str) -> Result<Project> {
    let manifest = format!(
        "version = 1\nname = 'Players'\ndescription = 'Shared screen'\nentry = 'room'\n\
         actions = ['fire']\n[input]\nmax_players = {max_players}\n\
         [input.controls]\nsteer = {{ kind = 'axis' }}\n[scenes]\nroom = 'room.json'\n"
    );
    Project::read(|name| {
        Ok(match name {
            "game.toml" => manifest.clone().into_bytes(),
            "room.json" => br#"{"version":1,"id":"room","script":"room.rhai"}"#.to_vec(),
            "room.rhai" => script.as_bytes().to_vec(),
            _ => anyhow::bail!("unexpected file {name}"),
        })
    })
}

#[test]
fn scripts_read_controls_by_player_and_for_all_players() -> Result<()> {
    let script = "fn update(state, event) {
        let input = event.input;
        #{state:#{all:input.actions, held:input.held, released:input.released, move:input.movement,
            steer:input.axes.steer, sources:input.sources, players:input.players, pointers:input.pointers}}
    }";
    let mut game = Session::start(players_project(2, script)?, 1)?;
    let step = |game: &mut Session, input: Value| -> Result<Value> {
        game.step(&serde_json::from_value(input)?)?;
        Ok(json!(game.frame.state))
    };
    let state = step(
        &mut game,
        json!({"players":{"1":{"held":["fire"],"movement":[-1,0]},
            "2":{"movement":[0,0.5],"axes":{"steer":0.25}}},
            "sources":[{"action":"fire","device":"gamepad-4","player":1}],
            "pointers":[{"id":1,"phase":"down","x":1,"y":2},{"id":2,"phase":"down","x":3,"y":4},
                {"id":1,"phase":"up","x":1,"y":2}]}),
    )?;
    assert_eq!(
        (&state["all"], &state["held"]),
        (&json!(["fire"]), &json!(["fire"]))
    );
    assert_eq!(state["move"], json!([-1., 0.]));
    assert_eq!(state["steer"], 0.25);
    assert_eq!(state["sources"].as_array().unwrap().len(), 1);
    assert_eq!(state["players"][0]["actions"], json!(["fire"]));
    assert_eq!(state["players"][1]["actions"], json!([]));
    assert_eq!(state["players"][1]["movement"], json!([0., 0.5]));
    assert_eq!(state["players"][1]["status"], "connected");
    let order: Vec<_> = state["pointers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pointer| (pointer["id"].as_i64(), pointer["phase"].as_str()))
        .collect();
    assert_eq!(
        order,
        [
            (Some(1), Some("down")),
            (Some(2), Some("down")),
            (Some(1), Some("up"))
        ]
    );
    // Holding is not another press. Losing the device releases the button.
    let state = step(&mut game, json!({"players":{"1":{"held":["fire"]}}}))?;
    assert_eq!(
        (&state["all"], &state["held"]),
        (&json!([]), &json!(["fire"]))
    );
    let state = step(
        &mut game,
        json!({"players":{"1":{"status":"disconnected"}}}),
    )?;
    assert_eq!(state["released"], json!(["fire"]));
    assert_eq!(state["players"][0]["released"], json!(["fire"]));
    assert_eq!(state["players"][0]["status"], "disconnected");
    let before = game.snapshot();
    for invalid in [
        json!({"players":{"3":{}}}),
        json!({"players":{"0":{}}}),
        json!({"players":{"1":{"actions":["absent"]}}}),
        json!({"players":{"2":{"axes":{"steer":2}}}}),
        json!({"axes":{"absent":0}}),
        json!({"sources":[{"action":"fire","player":4}]}),
        json!({"pointers":vec![json!({"id":1,"phase":"move","x":0,"y":0}); 257]}),
    ] {
        assert!(step(&mut game, invalid.clone()).is_err(), "{invalid}");
        assert_eq!(game.snapshot(), before);
    }
    // One player gets every device at both places.
    let mut game = Session::start(players_project(1, script)?, 1)?;
    let state = step(&mut game, json!({"actions":["fire"],"movement":[1,0]}))?;
    assert_eq!(state["players"][0]["actions"], state["all"]);
    assert_eq!(state["players"][0]["movement"], json!([1., 0.]));
    assert!(game.snapshot().get("players").is_none());
    Ok(())
}

fn view_step(value: Value) -> Result<Input> {
    Ok(serde_json::from_value(value)?)
}

#[test]
fn two_screens_of_one_match_reach_the_same_shared_state() -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/players");
    let start = || Session::start(Project::read(|name| Ok(fs::read(root.join(name))?))?, 7);
    let (mut wide, mut tall) = (start()?, start()?);
    // One screen is shared by both players. The other follows player 2.
    wide.step(&view_step(
        json!({"viewport":{"width":1920,"height":1080}, "calendar":1_000}),
    )?)?;
    tall.step(&view_step(
        json!({"viewport":{"width":390,"height":844,"insets":[40,0,20,0]}, "calendar":9_000_000,
            "locale":"pt", "local_player":2}),
    )?)?;
    for tick in 0..240_u32 {
        let mut input = json!({"players":{
            "1":{"movement":[if tick < 60 { 1. } else { -0.5 }, 0.], "held":if tick % 7 == 0 { vec!["fire"] } else { vec![] }},
            "2":{"movement":[-0.75, if tick % 40 < 20 { 0.5 } else { -0.5 }]}}});
        if tick == 0 {
            input["players"]["1"]["actions"] = json!(["match"]);
        }
        wide.step(&view_step(input.clone())?)?;
        // Taps, a rotated screen and another language reach one screen only.
        if tick % 10 == 0 {
            input["pointers"] = json!([{"id":1,"phase":"down","x":5,"y":tick}]);
            input["calendar"] = json!(9_000_000 + tick);
            input["touch"] = json!(true);
        }
        if tick == 100 {
            input["viewport"] = json!({"width":844,"height":390});
            input["locale"] = json!("en");
        }
        tall.step(&view_step(input)?)?;
        assert_eq!(wide.shared_state(), tall.shared_state(), "tick {tick}");
        assert_ne!(wide.frame.view_state, tall.frame.view_state, "tick {tick}");
    }
    assert_eq!(wide.frame.scene, "arena");
    assert!(wide.frame.state["tags"][0].as_u64() > Some(0));
    assert_ne!(wide.frame.camera, tall.frame.camera);
    let view = tall.frame.view_state.as_ref().unwrap();
    assert_eq!(view["title"], "Match");
    assert_eq!(view["taps"], 23);
    assert_eq!(wide.frame.view_state.as_ref().unwrap()["taps"], 0);
    // The HUD finds keys of both, and a changed match no longer compares equal.
    assert_eq!(tall.frame.hud_values().get("title"), Some(&json!("Match")));
    assert_eq!(
        tall.frame.hud_values().get("result"),
        tall.frame.state.get("result")
    );
    wide.step(&Input::default())?;
    assert_ne!(wide.shared_state(), tall.shared_state());
    Ok(())
}

#[test]
fn view_keeps_screen_values_out_of_shared_state() -> Result<()> {
    let start = |update: &str, view: &str| {
        let script = format!(
            "fn update(state, event) {{ {update} }}\nfn view(state, view, event) {{ {view} }}"
        );
        players_project(2, &script).and_then(|project| Session::start(project, 1))
    };
    let fails = |update: &str, view: &str| match start(update, view) {
        Ok(_) => panic!("accepted {update} {view}"),
        Err(error) => format!("{error:#}"),
    };
    let keep = "#{state:state}";
    let show = "#{view:view}";
    for field in [
        "event.viewport",
        "event.calendar",
        "event.target",
        "event.input.viewport",
        "event.input.calendar",
        "event.input.pointers",
        "event.input.touch",
    ] {
        let error = fails(&format!("let x = {field}; {keep}"), show);
        assert!(error.contains("only view can read"), "{error}");
        start(keep, &format!("let x = {field}; {show}"))?;
    }
    for field in ["locale", "local_player"] {
        let error = fails(&format!("let x = event.{field}; {keep}"), show);
        assert!(error.contains("only view can read"), "{error}");
    }
    let error = fails("#{state:state, camera:[0.0,0.0,0.0,0.0,0.0]}", show);
    assert!(error.contains("update returned camera"), "{error}");
    let error = fails(keep, "#{view:view, state:state}");
    assert!(error.contains("invalid view result"), "{error}");

    // A change to the copy of the shared state is dropped.
    let mut game = start(
        "state.n = event.tick; #{state:state}",
        "state.n = 99; view.seen = state.n; #{view:view}",
    )?;
    game.step(&Input::default())?;
    assert_eq!(game.frame.state["n"], 1);
    assert_eq!(game.frame.view_state.as_ref().unwrap()["seen"], 99);
    // A failed view leaves the whole tick uncommitted.
    let mut game = start(
        "state.n = event.tick; #{state:state}",
        "if event.tick == 2 { throw \"no\"; } #{view:view}",
    )?;
    game.step(&Input::default())?;
    let before = game.snapshot();
    assert!(game.step(&Input::default()).is_err());
    assert_eq!(game.snapshot(), before);
    for bad in [json!({"locale":"pt"}), json!({"local_player":3})] {
        assert!(game.step(&view_step(bad)?).is_err());
    }
    Ok(())
}
