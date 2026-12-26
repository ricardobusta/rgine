// One grid shows every game. A tag narrows it; arrow keys or a stick move
// through the visible covers and Enter plays the choice. Keys 1 to 7 still
// open the larger games at once.
//
// The engine keeps one checkpoint per project and delivers it to the entry scene.
// The menu checks it and passes it to every game as state.saves. Each game
// reads and writes only its own record there.
fn update(state, event) {
    let actions = event.input.actions;
    let games = ["sunwake-title", "range", "isles", "city", "meadow", "orchard", "depths"];
    let retro = ["jump", "push", "aim", "command", "drive", "quest", "leap", "kart", "grove"];
    // Keep the card order, tags and scene actions together. A camera or genre
    // tag describes the game; pixel-grid rendering is independent of 2D/3D.
    let tags = [
        ["3d", "puzzle", "first_person"], ["3d"], ["3d", "platformer", "third_person"],
        ["3d", "strategy"], ["3d"], ["3d"], ["3d", "fps", "first_person"],
        ["2d", "platformer"], ["2d", "puzzle"], ["3d", "fps", "first_person"],
        ["2d", "strategy"], ["2d", "racing"], ["2d", "rpg"],
        ["3d", "platformer", "third_person"], ["3d", "racing", "third_person"],
        ["3d", "rpg", "third_person"]
    ];
    let filters = ["all", "2d", "3d", "fps", "platformer", "puzzle", "racing", "first_person", "third_person", "rpg", "strategy"];
    let versions = #{sunwake:2, target_run:1, lantern_isles:1, ember_depths:1, rush_hour:1, orchard:3, arcade:2};
    let saves = if "saves" in state { state.saves } else { #{} };
    let checkpoint = ();
    let saved = event.input.saved;
    if saved != () {
        if saved.version != 1 || type_of(saved.games) != "map" {
            throw "Unsupported Gallery save version";
        }
        // Reject the whole checkpoint, so that no game can overwrite a newer record.
        for name in versions.keys() {
            let record = saved.games.get(name);
            if record != () && (type_of(record.get("version")) != "i64" || record.version > versions[name]) {
                throw "Unsupported save version for " + name;
            }
        }
        saves = saved.games;
    }

    // Keep each cleared Retro stage once. Version 1 could repeat them.
    let completed = [];
    let record = saves.get("arcade");
    if record != () {
        if !(record.version in [1, 2]) || type_of(record.completed) != "array" { throw "Invalid Arcade progress"; }
        for id in record.completed {
            if !(id in retro) { throw "Invalid Arcade stage in progress"; }
            if !(id in completed) { completed.push(id); }
        }
        if record.version == 1 || completed.len() != record.completed.len() {
            saves.arcade = #{version:2, completed:completed};
            checkpoint = #{version:1, games:saves};
        }
    }

    let pick = if "pick" in state { state.pick } else { 0 };
    let filter = if "filter" in state { state.filter } else { "all" };
    for tag in filters {
        if "filter_" + tag in actions {
            filter = if tag != "all" && filter == tag { "all" } else { tag };
        }
    }
    let visible = [];
    for i in 0..16 {
        if filter == "all" || filter in tags[i] { visible.push(i); }
    }
    if !(pick in visible) { pick = visible[0]; }
    let returned = event.phase == "enter" && "saves" in state;
    let previous = pick;
    let wait = if "wait" in state { max(0, state.wait - 1) } else { 0 };
    let x = event.input.movement[0];
    let y = event.input.movement[1];
    if x.abs() < 0.5 && y.abs() < 0.5 { wait = 0; }
    else if wait == 0 {
        wait = 14;
        let at = 0;
        for i in 0..visible.len() { if visible[i] == pick { at = i; } }
        let columns = if event.viewport.width <= event.viewport.height { 4 } else { 8 };
        if x.abs() >= y.abs() { at = (at + if x > 0.0 { 1 } else { visible.len() - 1 }) % visible.len(); }
        else if y < 0.0 { at = min(at + columns, visible.len() - 1); }
        else { at = max(0, at - columns); }
        pick = visible[at];
    }
    state = #{saves:saves, pick:pick, filter:filter, wait:wait, completionCount:completed.len()};
    for tag in filters { state["active_" + tag] = filter == tag; }
    let open = ();
    for i in 0..16 {
        state["show" + i] = i in visible;
        state["pick" + i] = i == pick;
        let action = if i < 7 { (i + 1).to_string() } else { "retro_" + (i - 6) };
        if action in actions || i == pick && "start" in actions {
            open = if i < 7 { games[i] } else { retro[i - 7] };
        }
    }
    for i in 0..9 { state["done" + (i + 1)] = retro[i] in completed; }
    // The settings return to the same choice.
    if "settings" in actions { return #{state:#{saves:saves, pick:pick, filter:filter}, scene:"settings", checkpoint:checkpoint}; }
    if open != () { return #{state:#{saves:saves}, scene:open, checkpoint:checkpoint}; }
    #{state:state, checkpoint:checkpoint, sound:if returned { "menu-back" } else if pick != previous { "menu-tick" } else { () }}
}
