// A small standalone pointer-placement scenario for input and reflow contracts.
fn update(state, event) {
    if event.phase == "enter" {
        state = #{ captured: -1, column: -1, seed: event.seed };
    }
    if event.phase == "enter" || event.phase == "reload" {
        state.board = event.data;
        if state.board.columns <= 0 || state.board.rows <= 0 { throw "Invalid board size"; }
        state.column = min(state.column, state.board.columns - 1);
    }
    let input = event.input;
    let sound = ();
    if "ArrowLeft" in input.actions {
        state.column = max(0, state.column - 1);
        sound = "click";
    }
    if "bank" in input.actions {
        return #{ state: state, scene: "bank" };
    }
    if "bad_transition" in input.actions {
        return #{ state: state, scene: "absent" };
    }
    let view = event.viewport;
    let left = view.insets[3];
    let top = view.insets[0];
    let width = view.width - left - view.insets[1];
    let height = view.height - top - view.insets[2];
    let size = min(width / state.board.columns, height / state.board.rows);
    if size <= 0 { throw "Board cannot fit"; }
    let p = input.pointer;
    if p != () {
        if p.phase == "down" && state.captured == -1 {
            state.captured = p.id;
        } else if p.id == state.captured {
            if p.phase == "up" {
                let x = floor((p.x - left) / size).to_int();
                let y = floor((p.y - top) / size).to_int();
                if x >= 0 && x < state.board.columns && y >= 0 && y + state.board.length <= state.board.rows {
                    state.column = x;
                    sound = "click";
                }
                state.captured = -1;
            } else if p.phase == "cancel" {
                state.captured = -1;
            }
        }
    }
    state.centerX = left + state.column * size + size / 2;
    if "p" in input.actions && sound == () {
        return #{state:state, spatial_sound:#{asset:"spatial-tone", position:[2, 0, -1]}};
    }
    #{ state: state, sound: sound }
}
