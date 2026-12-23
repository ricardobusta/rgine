fn update(state, event) {
    if "Escape" in event.input.actions { return #{state:#{saves:state.saves}, scene:"menu"}; }
    let choices = ["jump","push","aim","command","drive","quest","leap","kart","grove"];
    let saves = if "saves" in state { state.saves } else { #{} };
    let completed = [];
    let checkpoint = ();
    let saved = saves.get("arcade");
    if saved != () {
        if !(saved.version in [1,2]) || type_of(saved.completed) != "array" {
            throw "Invalid Arcade progress";
        }
        for id in saved.completed {
            if !(id in choices) { throw "Invalid Arcade stage in progress"; }
            if !(id in completed) { completed.push(id); }
        }
        if saved.version == 1 || completed.len() != saved.completed.len() {
            saves.arcade = #{version:2, completed:completed};
            checkpoint = #{version:1, games:saves};
        }
    }
    state = #{saves:saves, completionCount:completed.len()};
    for i in 0..choices.len() {
        if (i+1).to_string() in event.input.actions {
            return #{state:state, scene:choices[i], checkpoint:checkpoint};
        }
    }
    let view = event.viewport;
    #{state:state, sprites:[[0,0,512,448,view.width/2-256,view.height/2-224]], checkpoint:checkpoint}
}
