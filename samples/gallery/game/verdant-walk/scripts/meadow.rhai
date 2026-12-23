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
    let target = event.target;
    state.atOverlook = target != () && target.id == "overlook";
    state.prompt = if state.atOverlook { "E · Listen to the falls" } else { "" };
    if state.atOverlook && "interact" in event.input.actions {
        state.visited = true;
        state.notice = "Water moves through the whole valley";
        return #{state:state, sound:"falls"};
    }
    #{state:state}
}
