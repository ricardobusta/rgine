// Two boxes on one screen. Every player reads only its own controls in play.
// The menu reads the controls of all players together.

fn start() {
    #{ boxes: [[-1.5, 1.0], [1.5, 1.0]], turns: [0.0, 0.0], shots: [0, 0], held: [0, 0],
        menu: false, index: 0, choice: "", moved: false, opened: 0, contacts: [], score: "", devices: "" }
}

fn update(state, event) {
    if event.phase == "enter" { state = start(); }
    let input = event.input;
    if "pause" in input.actions {
        state.menu = !state.menu;
        state.index = 0;
        for source in input.sources {
            if source.action == "pause" { state.opened = source.player; }
        }
    } else if state.menu {
        let step = -input.movement[1];
        // One step for each push of a stick or key.
        if abs(step) > 0.5 && !state.moved { state.index = if step > 0.0 { 1 } else { 0 }; }
        state.moved = abs(step) > 0.5;
        if "confirm" in input.actions {
            if state.index == 1 { state = start(); }
            state.menu = false;
        }
    } else if "match" in input.actions {
        return #{ state: state, scene: "arena" };
    } else {
        for player in input.players {
            let at = player.player - 1;
            state.boxes[at][0] = max(-3.0, min(3.0, state.boxes[at][0] + player.movement[0] / 32.0));
            state.boxes[at][1] = max(0.0, min(3.0, state.boxes[at][1] + player.movement[1] / 32.0));
            state.turns[at] += player.axes.turn;
            if "fire" in player.actions { state.shots[at] += 1; }
            if "fire" in player.held { state.held[at] += 1; }
        }
    }
    for pointer in input.pointers {
        state.contacts.push(`${pointer.phase} ${pointer.id}`);
        if state.contacts.len() > 8 { state.contacts.remove(0); }
    }
    state.choice = ["Continue", "Restart"][state.index];
    state.score = `Player 1: ${state.shots[0]}. Player 2: ${state.shots[1]}.`;
    state.devices = `${input.players[0].status}, ${input.players[1].status}`;
    let poses = #{};
    for at in 0..2 {
        poses[["first", "second"][at]] = [state.boxes[at][0], state.boxes[at][1], 0.0, state.turns[at]];
    }
    #{ state: state, poses: poses }
}
