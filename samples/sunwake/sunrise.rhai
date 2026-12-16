fn update(state, event) {
    if "start" in event.input.actions || "restart" in event.input.actions {
        return #{state:#{}, scene:"title"};
    }
    if event.phase == "enter" { return #{state:state,sound:"awaken"}; }
    #{state:state}
}
