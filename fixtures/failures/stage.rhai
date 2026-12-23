// Each action injects one failure. Play is expected to continue around it.
fn broken_rule() {
    throw "injected failure";
}

fn update(state, event) {
    let actions = event.input.actions;
    if event.phase == "enter" { state = #{ticks:0, saved:0, stuck:false}; }
    if event.input.saved != () { state.saved = event.input.saved.value; }
    if event.phase != "step" { return #{state:state}; }
    if "1" in actions { broken_rule(); }
    if state.stuck { throw "failure on every tick"; }
    if "2" in actions { state.stuck = true; }
    if "3" in actions { state.ticks = state.tikcs + 1; }
    if "4" in actions { return #{state:state, sound:"tone"}; }
    state.ticks += 1;
    if "5" in actions {
        return #{state:state, emit_particles:[#{emitter:"puff", position:[40, 24], count:6}]};
    }
    if "6" in actions {
        state.saved += 1;
        return #{state:state, checkpoint:#{value:state.saved}};
    }
    if "7" in actions { print("printed line"); }
    #{state:state}
}
