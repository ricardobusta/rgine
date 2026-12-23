fn update(state, event) {
    if !("saves" in state) { state.saves = #{}; }
    if "Escape" in event.input.actions {
        return #{state:#{saves:state.saves}, scene:"menu"};
    }
    let present = [];
    if event.phase == "enter" {
        state = #{saves:state.saves, tick:0, instanceCount:256, frozen:false, hideFirstRow:false, hidden:#{}};
    }
    if event.phase == "step" && event.input.lifecycle != "suspend" {
        if "freeze" in event.input.actions {
            state.frozen = !state.frozen;
        }
        if "hide_row" in event.input.actions {
            state.hideFirstRow = !state.hideFirstRow;
        }
        if !state.frozen {
            state.tick += 1;
            if state.tick % 15 == 1 {
                present.push(#{text:"Field pulse", ticks:30});
            }
        }
    }

    let poses = #{};
    for i in 0..state.instanceCount {
        let column = i % 16;
        let row = i / 16;
        let x = column.to_float() * 1.1 - 8.25;
        let z = -4.0 - row.to_float() * 1.1;
        let bob = sin(state.tick.to_float() * 0.035 + i.to_float() * 0.13) * 0.12;
        let yaw = (state.tick * 2 + i * 17) % 360;
        let id = "instance-" + i.to_string();
        if i < 16 { state.hidden[id] = state.hideFirstRow; }
        poses[id] = [x, bob, z, yaw.to_float()];
    }
    #{state:state, poses:poses, present:present}
}
