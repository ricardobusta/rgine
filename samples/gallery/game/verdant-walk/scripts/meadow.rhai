fn update(state, event) {
    if !("saves" in state) { state.saves = #{}; }
    if "Escape" in event.input.actions {
        return #{state:#{saves:state.saves}, scene:"menu"};
    }
    if event.phase == "enter" {
        state.visited = false;
        state.notice = "Follow the meadow path to the waterfall overlook";
    }
    if event.phase == "reload" {
        state.notice = "The afternoon light settles over the water";
    }
    // Accumulate actual horizontal travel so pushing against a wall stays quiet.
    let here = event.aim.origin;
    let step = ();
    if event.phase != "step" || !("last" in state) { state.distance = 0.0; }
    else {
        let dx = here[0] - state.last[0]; let dz = here[2] - state.last[2];
        state.distance += (dx * dx + dz * dz).sqrt();
        if state.distance >= 1.12 { state.distance -= 1.12; step = "grass-step"; }
    }
    state.last = here;
    let target = event.target;
    state.atOverlook = target != () && target.id == "overlook";
    state.prompt = if state.atOverlook { "E · Listen to the falls" } else { "" };
    if state.atOverlook && "interact" in event.input.actions {
        state.visited = true;
        state.notice = "Water moves through the whole valley";
        return #{state:state, sound:"falls"};
    }
    #{state:state, sound:step}
}
