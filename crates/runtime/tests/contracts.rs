use anyhow::{Result, bail};
use rgine_runtime::{Input, Project, Session, replay, saves::Saves};
use serde_json::json;
use std::{fs, path::PathBuf};

fn fixture() -> Result<Project> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/contracts");
    Project::read(|path| Ok(fs::read(root.join(path))?))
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
    assert!(project.cook().is_err());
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

#[test]
fn claim_migration_retry_and_relaunch() -> Result<()> {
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
                    pointer: Some(Pointer {
                        id: 1,
                        phase,
                        x: 400.,
                        y: 40.,
                    }),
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

fn indexed(project: &Project) -> Result<Project> {
    use rgine_runtime::StreamIndex;
    let plan = project.stream_plan()?;
    let index = StreamIndex {
        files: project
            .sources
            .keys()
            .map(|path| (path.clone(), project.source_hash(path).to_hex().to_string()))
            .collect(),
        grids: serde_json::from_value(plan["grids"].clone())?,
        material_grids: serde_json::from_value(plan["materialGrids"].clone())?,
    };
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
