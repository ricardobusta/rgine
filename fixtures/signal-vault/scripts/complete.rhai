fn update(state, event) {
    if "start" in event.input.actions || "restart" in event.input.actions {
        return #{state:#{}, scene:"vault-title"};
    }
    #{state:state}
}
