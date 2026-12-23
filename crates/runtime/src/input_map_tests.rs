use super::*;

const ONE: &str = "
[input]
menu = ['confirm']
[input.controls]
steer = { kind = 'axis' }
aim = { kind = 'axis2d' }
[input.bindings.fire]
keyboard = ['KeyF']
mouse = [0]
gamepad = [{ mapping = 'standard', button = 7 }]
[input.bindings.confirm]
keyboard = ['Enter']
gamepad = [{ mapping = 'standard', button = 1 }]
[input.bindings.'steer.negative']
keyboard = ['KeyJ']
[input.bindings.'steer.positive']
keyboard = ['KeyL']
";

fn mapper(actions: &str, input: &str) -> Result<InputMapper> {
    let manifest = toml::from_str(&format!(
        "version = 1\nname = 'Map'\ndescription = 'Input'\nentry = 'room'\nactions = {actions}\n\
         {input}\n[scenes]\nroom = 'room.json'\n"
    ))?;
    InputMapper::new(&manifest, None)
}

fn one() -> Result<InputMapper> {
    mapper("['jump','fire','confirm']", ONE)
}

fn two(extra: &str) -> Result<InputMapper> {
    mapper(
        "['jump','fire']",
        &format!(
            "[input]\nmax_players = 2\n{extra}
[input.bindings.fire]
keyboard = ['KeyF']
gamepad = [{{ mapping = 'standard', button = 1 }}]
[input.players.2.bindings.fire]
keyboard = ['KeyP']
"
        ),
    )
}

fn pad(id: u32, down: &[u16], axes: [f32; 4]) -> Gamepad {
    Gamepad {
        id,
        name: "Pad".into(),
        standard: true,
        buttons: down.iter().map(|button| (*button, 1.)).collect(),
        axes: (0..).zip(axes).collect(),
    }
}

const REST: [f32; 4] = [0.; 4];

fn status(mapper: &InputMapper) -> Vec<PlayerStatus> {
    let report = mapper.report();
    report.players.iter().map(|player| player.status).collect()
}

fn row(mapper: &InputMapper, player: usize, id: &str) -> ControlRow {
    let report = mapper.report();
    let mut rows = report.players[player - 1].controls.iter();
    rows.find(|row| row.id == id)
        .expect("known control")
        .clone()
}

#[test]
fn keys_and_mouse_buttons_press_once_and_stay_held() -> Result<()> {
    let mut map = one()?;
    assert!(map.key("KeyF", "f", true, false));
    map.key("KeyF", "f", false, false);
    // A press and release between two ticks still reaches the game.
    let input = map.take();
    assert_eq!((input.actions, input.held), (vec!["fire".into()], vec![]));
    map.mouse(0, true);
    map.key("KeyJ", "j", true, false);
    map.key("KeyW", "w", true, false);
    let input = map.take();
    assert_eq!(input.actions, ["fire"]);
    assert_eq!(input.held, ["fire"]);
    assert_eq!(input.movement, [0., 1.]);
    assert_eq!(input.axes["steer"], AxisValue::Axis(-1.));
    assert_eq!(input.axes["aim"], AxisValue::Stick([0.; 2]));
    let input = map.take();
    assert_eq!((input.actions.len(), input.held.len()), (0, 1));
    assert!(!map.key("KeyZ", "z", true, false));
    // After a loss of focus a repeat moves, but presses nothing.
    map.clear();
    map.key("KeyF", "f", true, true);
    map.key("KeyW", "w", true, true);
    let input = map.take();
    assert!(input.actions.is_empty() && input.held.is_empty());
    assert_eq!(input.movement, [0., 1.]);
    Ok(())
}

#[test]
fn projects_without_an_input_table_type_their_actions() -> Result<()> {
    let mut map = mapper("['ArrowLeft','p','retry','jump']", "")?;
    assert!(!map.configurable());
    for (code, text) in [
        ("ArrowLeft", "ArrowLeft"),
        ("KeyP", "p"),
        ("KeyR", "r"),
        ("Space", " "),
    ] {
        assert!(map.key(code, text, true, false));
    }
    let input = map.take();
    assert_eq!(input.actions, ["ArrowLeft", "p", "retry", "jump"]);
    assert_eq!(input.movement, [-1., 0.]);
    Ok(())
}

#[test]
fn sticks_triggers_and_buttons_wait_for_rest() -> Result<()> {
    let mut map = one()?;
    map.gamepads(vec![pad(0, &[7], [1., 0., 0., 0.])]);
    let input = map.take();
    assert!(input.actions.is_empty() && input.held.is_empty());
    assert_eq!(input.movement, [0.; 2]);
    map.gamepads(vec![pad(0, &[], REST)]);
    map.gamepads(vec![pad(0, &[7], [1., 0., 0., -1.])]);
    let input = map.take();
    assert_eq!(input.actions, ["fire"]);
    assert_eq!(input.movement, [1., 0.]);
    assert_eq!(input.look, [0., LOOK_SPEED]);
    assert_eq!(input.sources[0].device, "gamepad-0");
    // Another controller under the same number starts over.
    let mut other = pad(0, &[7], REST);
    other.name = "Other".into();
    map.gamepads(vec![other]);
    assert!(map.take().held.is_empty());
    Ok(())
}

#[test]
fn raw_joysticks_use_only_their_own_bindings() -> Result<()> {
    let mut map = mapper(
        "['fire']",
        "[input]
[input.controls]
throttle = { kind = 'axis' }
[input.bindings.fire]
gamepad = [{ mapping = 'raw', device = 'Stick 9', button = 40 }]
[input.bindings.'throttle.axis']
gamepad = [{ mapping = 'raw', device = 'Stick 9', axis = 6 }]
",
    )?;
    let raw = |name: &str, down: bool, axis: f32| Gamepad {
        id: 4,
        name: name.into(),
        standard: false,
        buttons: [(40, f32::from(down))].into(),
        axes: [(6, axis)].into(),
    };
    map.gamepads(vec![raw("Stick 9", false, 0.)]);
    map.gamepads(vec![raw("Stick 9", true, -1.)]);
    let input = map.take();
    assert_eq!(input.actions, ["fire"]);
    assert_eq!(input.axes["throttle"], AxisValue::Axis(-1.));
    map.gamepads(vec![raw("Another", false, 0.)]);
    map.gamepads(vec![raw("Another", true, -1.)]);
    assert!(map.take().actions.is_empty());
    Ok(())
}

#[test]
fn two_controllers_move_separate_players() -> Result<()> {
    let mut map = two("")?;
    // Player 2 has keys, so both places start connected.
    assert_eq!(status(&map), [PlayerStatus::Connected; 2]);
    map.gamepads(vec![pad(3, &[], REST), pad(5, &[], REST)]);
    map.gamepads(vec![
        pad(3, &[0], [1., 0., 0., 0.]),
        pad(5, &[1], [0., 1., 0., 0.]),
    ]);
    map.key("KeyP", "p", true, false);
    map.key("KeyD", "d", true, false);
    let input = map.take();
    assert!(input.actions.is_empty() && input.movement == [0.; 2]);
    let (first, second) = (&input.players[&1], &input.players[&2]);
    assert_eq!((&first.actions[0][..], first.movement), ("jump", [1., 0.]));
    assert_eq!(
        (&second.actions[0][..], second.movement),
        ("fire", [0., -1.])
    );
    let devices: Vec<_> = input
        .sources
        .iter()
        .map(|source| (source.device.as_str(), source.player))
        .collect();
    assert_eq!(
        devices,
        [("gamepad-3", 1), ("gamepad-5", 2), ("keyboard-2", 2)]
    );
    Ok(())
}

#[test]
fn a_lost_controller_keeps_its_place() -> Result<()> {
    let mut map = two("")?;
    let named = |id, name: &str, down: &[u16]| Gamepad {
        name: name.into(),
        ..pad(id, down, REST)
    };
    map.gamepads(vec![named(0, "Red", &[]), named(1, "Blue", &[])]);
    map.gamepads(vec![named(0, "Red", &[0]), named(1, "Blue", &[0])]);
    map.take();
    map.gamepads(vec![]);
    assert_eq!(status(&map), [PlayerStatus::Disconnected; 2]);
    // The controllers return in the other order.
    map.gamepads(vec![named(2, "Blue", &[])]);
    assert_eq!(
        status(&map),
        [PlayerStatus::Disconnected, PlayerStatus::Connected]
    );
    // The first player continues on the keyboard.
    map.key("KeyF", "f", true, false);
    let input = map.take();
    assert_eq!(input.players[&1].actions, ["fire"]);
    assert_eq!(input.players[&1].status, Some(PlayerStatus::Connected));
    Ok(())
}

#[test]
fn devices_join_with_a_press() -> Result<()> {
    let mut map = two("join = 'press'")?;
    assert_eq!(status(&map), [PlayerStatus::Open; 2]);
    map.gamepads(vec![pad(0, &[], REST), pad(1, &[], REST)]);
    // A device without a player still moves the menus.
    map.gamepads(vec![pad(0, &[], [0., -1., 0., 0.]), pad(1, &[], REST)]);
    assert_eq!(map.take().movement, [0., 1.]);
    map.gamepads(vec![pad(0, &[], REST), pad(1, &[0], REST)]);
    map.key("KeyF", "f", true, false);
    let input = map.take();
    assert_eq!(input.players[&1].actions, ["jump"]);
    assert_eq!(input.players[&2].actions, ["fire"]);
    // Both places are taken.
    map.gamepads(vec![pad(0, &[1], REST), pad(1, &[], REST)]);
    let input = map.take();
    assert_eq!(input.actions, ["fire"]);
    assert_eq!(input.sources[0].player, 0);
    map.touch_action("jump");
    assert!(map.take().actions.contains(&"jump".to_owned()));
    Ok(())
}

#[test]
fn free_remapping_accepts_any_input_once() -> Result<()> {
    let mut map = one()?;
    map.gamepads(vec![pad(0, &[], REST)]);
    map.set_menu_open(true);
    map.gamepads(vec![pad(0, &[], REST)]);
    map.begin_capture(1, "jump", DeviceClass::Gamepad)?;
    map.gamepads(vec![pad(0, &[], [0., 0., 0., 0.9])]);
    // The right stick belongs to look, so the menu keeps asking.
    assert!(map.is_capturing());
    assert_eq!(map.message(), "Axis 3 + is already bound to Look");
    map.gamepads(vec![pad(0, &[5], REST)]);
    assert!(!map.is_capturing());
    map.begin_capture(1, "jump", DeviceClass::Keyboard)?;
    map.key("KeyF", "f", true, false);
    assert!(map.message().contains("F is already bound to Fire"));
    map.mouse(4, true);
    let jump = row(&map, 1, "jump");
    assert_eq!(
        (&jump.keyboard[0][..], &jump.gamepad[0][..]),
        ("Mouse button 5", "RB")
    );
    // A menu control keeps its default beside the new input.
    map.begin_capture(1, "confirm", DeviceClass::Keyboard)?;
    map.key("KeyK", "k", true, false);
    assert_eq!(row(&map, 1, "confirm").keyboard, ["Enter", "K"]);
    map.unbind(1, "fire", DeviceClass::Keyboard)?;
    assert!(row(&map, 1, "fire").keyboard.is_empty());
    assert!(
        map.begin_capture(1, "steer.axis", DeviceClass::Keyboard)
            .is_err()
    );
    let input = map.take();
    assert!(input.actions.is_empty() && input.held.is_empty());
    map.set_menu_open(false);
    map.mouse(4, true);
    assert_eq!(map.take().actions, ["jump"]);

    assert!(map.take_changed() && !map.take_changed());

    let saved = map.preferences();
    let mut next = one()?;
    next.restore(PREFERENCES, &saved)?;
    assert_eq!(next.preferences(), saved);
    next.reset();
    assert_eq!(next.preferences(), json!({}));
    // Controls that the game dropped are skipped. Conflicts change nothing.
    next.restore(
        PREFERENCES,
        &json!({"1":{"gone":{"keyboard":["KeyZ"]}},"7":{}}),
    )?;
    let conflict = json!({"1":{"jump":{"keyboard":["KeyF"]}}});
    assert!(next.restore(PREFERENCES, &conflict).is_err());
    assert_eq!(next.preferences(), json!({}));
    // Version 1 held one player.
    next.restore(1, &json!({"jump":{"keyboard":["KeyB"]}}))?;
    assert_eq!(row(&next, 1, "jump").keyboard, ["B"]);
    assert!(next.restore(3, &json!({})).is_err());
    Ok(())
}

#[test]
fn players_cannot_share_a_key() -> Result<()> {
    let mut map = two("")?;
    map.set_menu_open(true);
    map.begin_capture(2, "jump", DeviceClass::Keyboard)?;
    map.key("Space", " ", true, false);
    assert!(map.message().contains("already bound to Jump of player 1"));
    Ok(())
}

#[test]
fn a_fixed_layout_trades_places() -> Result<()> {
    let fixed = ONE.replace("[input]", "[input]\nremap = 'fixed-layout'");
    let fixed = format!(
        "{fixed}[input.bindings.'steer.axis']\ngamepad = []\n\
         [input.bindings.'aim.stick']\ngamepad = [{{ mapping = 'standard', stick = 'right' }}]\n\
         [input.bindings.'look.stick']\ngamepad = []\n\
         [input.bindings.'aim.up']\nkeyboard = ['KeyI']\n"
    );
    let fixed = fixed.replace(
        "keyboard = ['KeyL']",
        "keyboard = ['KeyL']\ngamepad = [{ mapping = 'standard', button = 5 }]",
    );
    let new = || mapper("['jump','fire','confirm']", &fixed);
    let mut map = new()?;
    let press = |map: &mut InputMapper, button| {
        map.gamepads(vec![pad(0, &[], REST)]);
        map.gamepads(vec![pad(0, &[button], REST)]);
    };
    map.set_menu_open(true);
    map.begin_capture(1, "jump", DeviceClass::Gamepad)?;
    press(&mut map, 7);
    assert_eq!(row(&map, 1, "jump").gamepad, ["RT"]);
    assert_eq!(row(&map, 1, "fire").gamepad, ["A"]);
    // A free position can be taken.
    map.begin_capture(1, "jump", DeviceClass::Gamepad)?;
    press(&mut map, 4);
    assert_eq!(row(&map, 1, "jump").gamepad, ["LB"]);
    // A control for the menus and another kind of control stay.
    for (button, reason) in [(1, "stays in place"), (5, "cannot trade places")] {
        map.begin_capture(1, "jump", DeviceClass::Gamepad)?;
        press(&mut map, button);
        assert!(map.message().contains(reason), "{}", map.message());
    }
    assert!(
        map.begin_capture(1, "confirm", DeviceClass::Gamepad)
            .is_err()
    );
    assert!(map.unbind(1, "jump", DeviceClass::Gamepad).is_err());
    // Sticks trade places as a whole.
    map.begin_capture(1, "aim.stick", DeviceClass::Gamepad)?;
    map.gamepads(vec![pad(0, &[], REST)]);
    map.gamepads(vec![pad(0, &[], [1., 0., 0., 0.])]);
    assert_eq!(row(&map, 1, "move.stick").gamepad, ["Right stick"]);
    // Only the keys of the layout take part. A key and a mouse button can trade.
    map.begin_capture(1, "jump", DeviceClass::Keyboard)?;
    map.key("KeyZ", "z", true, false);
    assert!(map.is_capturing());
    map.mouse(0, true);
    assert_eq!(row(&map, 1, "jump").keyboard, ["Left mouse button"]);
    assert_eq!(row(&map, 1, "fire").keyboard, ["F", "Space"]);

    let saved = map.preferences();
    let mut next = new()?;
    next.restore(PREFERENCES, &saved)?;
    assert_eq!(next.preferences(), saved);
    for broken in [
        json!({"1":{"jump":{"gamepad":[]}}}),
        json!({"1":{"jump":{"keyboard":["KeyZ"],"mouse":[]}}}),
        json!({"1":{"confirm":{"gamepad":[{"mapping":"standard","button":9}]}}}),
    ] {
        assert!(next.restore(PREFERENCES, &broken).is_err(), "{broken}");
    }
    assert_eq!(next.preferences(), saved);
    Ok(())
}

#[test]
fn prompts_follow_the_device_in_use() -> Result<()> {
    let mut map = one()?;
    assert_eq!(map.prompt(1, "jump").as_deref(), Some("Space"));
    assert_eq!(map.prompt(1, "move").as_deref(), Some("A D W S"));
    map.gamepads(vec![pad(0, &[], REST)]);
    map.gamepads(vec![pad(0, &[0], REST)]);
    assert_eq!(map.prompt(1, "jump").as_deref(), Some("A"));
    assert_eq!(map.prompt(1, "move").as_deref(), Some("Left stick"));
    assert_eq!(map.prompt(1, "steer").as_deref(), Some("J L"));
    assert_eq!(map.prompt(1, "absent"), None);
    assert_eq!(map.prompt(9, "jump"), None);
    Ok(())
}

#[test]
fn a_controller_alone_can_use_the_menu() -> Result<()> {
    let mut map = one()?;
    let press = |map: &mut InputMapper, button| {
        map.gamepads(vec![pad(0, &[], REST)]);
        map.gamepads(vec![pad(0, &[button], REST)]);
    };
    map.gamepads(vec![pad(0, &[0], REST)]);
    map.set_menu_open(true);
    // The press that opened the menu does nothing in it.
    map.gamepads(vec![pad(0, &[0], REST)]);
    assert!(map.take_steps().is_empty());
    press(&mut map, 13);
    press(&mut map, 0);
    map.key("Escape", "Escape", true, false);
    let steps = [MenuStep::Down, MenuStep::Accept, MenuStep::Back];
    assert_eq!(map.take_steps(), steps);
    for class in [DeviceClass::Keyboard, DeviceClass::Gamepad] {
        map.begin_capture(1, "jump", class)?;
        match class {
            DeviceClass::Keyboard => press(&mut map, 1),
            DeviceClass::Gamepad => assert!(map.key("Escape", "Escape", true, false)),
        }
        assert!(!map.is_capturing());
    }
    assert!(!map.take_changed() && map.take_steps().is_empty());
    Ok(())
}
