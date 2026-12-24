fn update(state, event) {
    if event.phase == "enter" { state = #{count:0, ticks:0}; }
    state.ticks += 1;
    let counter = event.modules.get("counter");
    if counter != () { state.count = counter.count; }
    let result = #{state:state};
    if "travel" in event.input.actions { result.scene = "room"; }
    result
}
