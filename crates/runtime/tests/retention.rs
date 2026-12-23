//! Leases that outlive a scene, eviction under pressure and preloading.
use anyhow::{Result, bail};
use rgine_runtime::{BundlePlayer, Input, Project, Session, StreamIndex};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

const SCRIPT: &str = r##"
    fn update(s, e) {
        let a = e.input.actions;
        if "keep" in a { return #{state:s, retain:#{one:#{asset:"p", scenes:1}, two:#{asset:"q", scenes:2}}}; }
        if "cache-p" in a { return #{state:s, retain:#{p:#{asset:"p", evictable:true}}}; }
        if "cache-q" in a { return #{state:s, retain:#{q:#{asset:"q", evictable:true}}}; }
        if "hold" in a { return #{state:s, retain:#{r:"r"}}; }
        if "forget" in a { return #{state:s, release:["q"]}; }
        if "zero" in a { return #{state:s, retain:#{p:#{asset:"p", scenes:0}}}; }
        if "typo" in a { return #{state:s, retain:#{p:#{asset:"p", evictible:true}}}; }
        if "next" in a { return #{state:s, scene:e.data_next}; }
        if "big" in a { return #{state:s, scene:"big"}; }
        if "huge" in a { return #{state:s, scene:"huge"}; }
        #{state:s}
    }
"##;

/// Scenes `a` and `b` need 10 bytes each. `p`, `q` and `r` have 30 each,
/// `big` needs 60 and `huge` 200.
fn sources(budget: u64, preload: &[&str]) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut manifest = format!(
        "version=1\nname=\"Retention checks\"\ndescription=\"Hold assets across scenes\"\nentry=\"a\"\n\
         actions=[\"keep\",\"cache-p\",\"cache-q\",\"hold\",\"forget\",\"zero\",\"typo\",\"next\",\"big\",\"huge\"]\n\
         asset_budget_bytes={budget}\n[scenes]\n"
    );
    let scenes = [("a", "b"), ("b", "a"), ("big", "a"), ("huge", "a")];
    for (id, next) in scenes {
        manifest += &format!("{id}=\"{id}.json\"\n");
        let listed: &[&str] = if id == "a" { preload } else { &[] };
        let scene = json!({"id":id, "version":1, "script":format!("{id}.rhai"),
            "required":[format!("{id}-data")], "streamed":["p", "q", "r"], "preload":listed});
        files.insert(format!("{id}.json"), scene.to_string().into_bytes());
        let script = SCRIPT.replace("e.data_next", &format!("\"{next}\""));
        files.insert(format!("{id}.rhai"), script.into_bytes());
    }
    manifest += "[assets]\n";
    for (id, bytes) in [
        ("a-data", 10),
        ("b-data", 10),
        ("big-data", 60),
        ("huge-data", 200),
        ("p", 30),
        ("q", 30),
        ("r", 30),
    ] {
        manifest += &format!("{id}={{path=\"{id}.bin\"}}\n");
        files.insert(format!("{id}.bin"), vec![bytes; bytes.into()]);
    }
    manifest += "broken={path=\"broken.png\"}\n";
    files.insert("broken.png".into(), vec![0; 8]);
    files.insert("game.toml".into(), manifest.into_bytes());
    files
}

fn project(budget: u64, preload: &[&str]) -> Result<Project> {
    let files = sources(budget, preload);
    Project::read(|path| match files.get(path) {
        Some(bytes) => Ok(bytes.clone()),
        None => bail!("unexpected source {path}"),
    })
}

fn act(game: &mut Session, action: &str) -> Result<()> {
    game.step(&press(action))
}

fn press(action: &str) -> Input {
    Input {
        actions: vec![action.into()],
        ..Default::default()
    }
}

fn holds(game: &Session, id: &str) -> bool {
    game.assets.payload(id).is_some()
}

#[test]
fn a_scene_count_ends_a_retained_asset() -> Result<()> {
    let mut game = Session::start(project(500, &[])?, 1)?;
    act(&mut game, "keep")?;
    let report = |game: &Session| game.snapshot()["assets"]["retention"].clone();
    assert_eq!(
        report(&game),
        json!({"retain/one":{"scenes":1}, "retain/two":{"scenes":2}})
    );
    act(&mut game, "next")?;
    assert!(holds(&game, "p") && holds(&game, "q"));
    act(&mut game, "next")?;
    assert!(!holds(&game, "p") && holds(&game, "q"));
    assert_eq!(report(&game), json!({"retain/two":{"scenes":0}}));
    act(&mut game, "next")?;
    assert_eq!(report(&game), Value::Null);
    assert_eq!(game.assets.resident_bytes(), 10);

    for (action, message) in [("zero", "at least 1"), ("typo", "evictible")] {
        let error = act(&mut game, action).unwrap_err();
        assert!(format!("{error:#}").contains(message), "{error:#}");
    }
    Ok(())
}

#[test]
fn pressure_drops_the_least_recently_used_evictable_asset() -> Result<()> {
    // Leaving `a` for `big` needs 70 bytes. Each cached asset adds 30.
    let mut game = Session::start(project(110, &[])?, 1)?;
    act(&mut game, "cache-p")?;
    act(&mut game, "cache-q")?;
    assert_eq!(game.memory()["cpu"]["evictableBytes"], 60);
    act(&mut game, "big")?;
    assert!(!holds(&game, "p") && holds(&game, "q"));

    // Renewing the lease is a use, so now `q` is older than `p`.
    let mut game = Session::start(project(110, &[])?, 1)?;
    for action in ["cache-p", "cache-q", "cache-p"] {
        act(&mut game, action)?;
    }
    act(&mut game, "big")?;
    assert!(holds(&game, "p") && !holds(&game, "q"));
    Ok(())
}

#[test]
fn eviction_spares_other_leases_and_never_drops_in_vain() -> Result<()> {
    let mut game = Session::start(project(110, &[])?, 1)?;
    act(&mut game, "cache-p")?;
    act(&mut game, "hold")?;
    // Dropping `p` cannot make room for 200 bytes, so it stays.
    let before = game.snapshot();
    let error = act(&mut game, "huge").unwrap_err().to_string();
    assert!(error.contains("asset budget exceeded loading huge-data"));
    assert_eq!(before, game.snapshot());
    act(&mut game, "big")?;
    assert!(!holds(&game, "p") && holds(&game, "r"));
    Ok(())
}

#[test]
fn a_reload_drops_changed_evictable_assets() -> Result<()> {
    let mut game = Session::start(project(500, &[])?, 1)?;
    act(&mut game, "cache-p")?;
    act(&mut game, "cache-q")?;
    act(&mut game, "hold")?;
    let mut files = sources(500, &[]);
    files.insert("p.bin".into(), vec![1; 30]);
    files.insert("r.bin".into(), vec![2; 30]);
    game.reload(Project::read(|path| Ok(files[path].clone()))?)?;
    assert!(!holds(&game, "p") && holds(&game, "q"));
    assert_eq!(game.assets.payload("r"), Some([2; 30].as_slice()));
    Ok(())
}

#[test]
fn a_scene_preloads_without_changing_its_report() -> Result<()> {
    let mut game = Session::start(project(500, &["b-data", "broken", "q"])?, 1)?;
    let mut plain = Session::start(project(500, &[])?, 1)?;
    for _ in 0..3 {
        for game in [&mut game, &mut plain] {
            game.step(&Input::default())?;
        }
        assert_eq!(game.snapshot()["assets"], plain.snapshot()["assets"]);
    }
    assert!(holds(&game, "b-data") && holds(&game, "q"));
    assert_eq!(game.memory()["cpu"]["evictableBytes"], 40);
    let log = game.log().records().map(ToString::to_string);
    assert!(log.collect::<String>().contains("Skipped broken"));

    // The next scene keeps what it requires. The rest goes.
    act(&mut game, "next")?;
    act(&mut plain, "next")?;
    assert!(holds(&game, "b-data") && !holds(&game, "q"));
    assert_eq!(game.memory()["cpu"]["evictableBytes"], 0);
    assert_eq!(game.snapshot()["assets"], plain.snapshot()["assets"]);
    Ok(())
}

#[test]
fn preloads_give_way_before_assets_that_were_used() -> Result<()> {
    let mut game = Session::start(project(110, &["r", "big-data"])?, 1)?;
    act(&mut game, "cache-p")?;
    // `r` fits beside `p` and the scene. `big-data` does not, and stays out.
    game.step(&Input::default())?;
    assert!(holds(&game, "r") && !holds(&game, "big-data"));
    act(&mut game, "big")?;
    assert!(holds(&game, "p") && !holds(&game, "r"));
    Ok(())
}

#[test]
fn a_streamed_player_preloads_between_ticks() -> Result<()> {
    let project = project(500, &["b-data"])?;
    let paths = || project.sources.keys().cloned();
    let index = StreamIndex {
        files: paths()
            .map(|path| {
                let hash = project.source_hash(&path).to_hex().to_string();
                (path, hash)
            })
            .collect(),
        portable_files: BTreeMap::new(),
        grids: BTreeMap::new(),
        material_grids: BTreeMap::new(),
    };
    let blobs: BTreeMap<_, _> = paths()
        .map(|path| {
            let hash = *project.source_hash(&path).as_bytes();
            (hash, project.sources[&path].clone())
        })
        .collect();
    let mut player = BundlePlayer::open(&index, 1, move |hash| Ok(blobs[hash.as_bytes()].clone()))?;
    let until = Instant::now() + Duration::from_secs(5);
    while player.poll()?.is_pending() {
        assert!(Instant::now() < until, "the first scene did not load");
    }
    loop {
        assert!(player.step(&Input::default())?.is_ready());
        if holds(player.session().unwrap(), "b-data") {
            break;
        }
        assert!(Instant::now() < until, "the preload did not finish");
    }
    assert_eq!(player.report()["preloadBatches"], 1);
    assert_eq!(player.report()["stagingBytes"], 0);
    // Without the preload this tick waits for a read.
    assert!(player.step(&press("next"))?.is_ready());
    assert_eq!(player.session().unwrap().frame.scene, "b");
    assert!(player.step(&press("next"))?.is_pending());
    Ok(())
}
