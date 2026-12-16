fn update(state, event) {
    if event.phase == "enter" {
        state = #{hidden: #{}, count: 0, label: "Begin crossing"};
    }
    let saved = event.input.saved;
    if saved != () && saved.version == 1 && !saved.complete {
        if saved.dawn { state.hidden.dawn = true; state.count += 1; }
        if saved.tide { state.hidden.tide = true; state.count += 1; }
        if state.count > 0 { state.label = "Continue crossing"; }
    }
    if "start" in event.input.actions {
        return #{state:state, scene:"court"};
    }
    #{state:state}
}
