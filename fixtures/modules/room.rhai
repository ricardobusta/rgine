// The HUD reads script state, so the script copies the module's count into it.
fn update(state, event) {
    if event.phase == "enter" { state = #{count:0, restored:false}; }
    if event.input.saved != () { state.restored = true; }
    let counter = event.modules.get("counter");
    if counter != () && "count" in counter { state.count = counter.count; }
    let result = #{state:state};
    if "travel" in event.input.actions { result.scene = "lab"; }
    result
}
