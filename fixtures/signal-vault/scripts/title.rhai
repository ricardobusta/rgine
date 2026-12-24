fn update(state, event) {
    if "start" in event.input.actions {
        return #{state:#{}, scene:"vault"};
    }
    #{state:state}
}
