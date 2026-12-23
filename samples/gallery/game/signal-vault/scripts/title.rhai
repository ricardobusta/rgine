fn update(state, event) {
    if "Escape" in event.input.actions {
        return #{state:#{saves:state.saves}, scene:"menu"};
    }
    if "start" in event.input.actions {
        return #{state:#{saves:state.saves}, scene:"vault"};
    }
    #{state:state}
}
