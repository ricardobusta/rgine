// A match that several screens can show. `update` holds what is true for every
// player. `view` holds what one screen shows, and it cannot change the match.

fn update(state, event) {
    if event.phase == "enter" {
        state = #{ boxes: [[-1.5, 1.0], [1.5, 1.0]], tags: [0, 0], left: 600, result: "" };
    }
    if event.phase == "step" && state.left > 0 {
        state.left -= 1;
        for player in event.input.players {
            let at = player.player - 1;
            state.boxes[at][0] = max(-3.0, min(3.0, state.boxes[at][0] + player.movement[0] / 32.0));
            state.boxes[at][1] = max(0.0, min(3.0, state.boxes[at][1] + player.movement[1] / 32.0));
        }
        let gap = [abs(state.boxes[0][0] - state.boxes[1][0]), abs(state.boxes[0][1] - state.boxes[1][1])];
        for player in event.input.players {
            if "fire" in player.actions && gap[0] < 1.0 && gap[1] < 1.0 { state.tags[player.player - 1] += 1; }
        }
    }
    state.result = `${state.tags[0]} : ${state.tags[1]}`;
    let poses = #{};
    for at in 0..2 { poses[["first", "second"][at]] = [state.boxes[at][0], state.boxes[at][1], 0.0, 0.0]; }
    #{ state: state, poses: poses }
}

fn view(state, view, event) {
    if event.phase == "enter" { view = #{ taps: 0, tags: 0, flash: 0, title: "", screen: "" }; }
    for pointer in event.input.pointers {
        if pointer.phase == "down" { view.taps += 1; }
    }
    // Presentation reacts to the match by comparing it with what it last showed.
    let tags = state.tags[0] + state.tags[1];
    view.flash = if tags > view.tags { 20 } else { max(0, view.flash - 1) };
    view.tags = tags;
    view.title = if event.locale == "pt" { "Partida" } else { "Match" };
    let size = event.viewport;
    view.screen = `${size.width}x${size.height}, player ${event.local_player}`;
    // A screen of one player follows that player. A shared one shows both.
    let center = if event.local_player > 0 { state.boxes[event.local_player - 1][0] } else { 0.0 };
    let distance = if size.height > size.width { 10.0 } else { 6.0 };
    #{ view: view, camera: [center, 1.6, distance, 0.0, 0.0] }
}
