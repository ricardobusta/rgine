fn update(state, event) {
    if "start" in event.input.actions || "restart" in event.input.actions {
        return #{state:#{}, scene:"title"};
    }
    #{state:state}
}
