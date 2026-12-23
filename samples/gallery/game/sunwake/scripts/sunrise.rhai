fn update(state, event) {
    if "Escape" in event.input.actions {
        return #{state:#{saves:state.saves}, scene:"menu"};
    }
    if "start" in event.input.actions || "restart" in event.input.actions {
        return #{state:#{saves:state.saves}, scene:"sunwake-title"};
    }
    if event.phase == "enter" { return #{state:state,sound:"awaken"}; }
    #{state:state}
}
