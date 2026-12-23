fn update(state,event) {
    let choices = ["jump","push","aim","command","drive","quest","leap","kart","grove"];
    if !("completed" in state) { state.completed = []; }
    let checkpoint = ();
    let saved = event.input.saved;
    if saved != () {
        if type_of(saved.version) == "i64" && saved.version > 2 {
            throw "Cannot load a newer Arcade progress version";
        }
        if !(saved.version in [1,2]) || type_of(saved.completed) != "array" {
            throw "Invalid Arcade progress";
        }
        let completed = [];
        for id in saved.completed {
            if !(id in choices) { throw "Invalid Arcade stage in progress"; }
            if !(id in completed) { completed.push(id); }
        }
        state.completed = completed;
        if saved.version == 1 || completed.len() != saved.completed.len() {
            checkpoint = #{version:2, completed:completed};
        }
    }
    state = #{completed:state.completed, completionCount:state.completed.len()};
    for i in 0..choices.len() {
        if (i+1).to_string() in event.input.actions {
            return #{state:state, scene:choices[i], checkpoint:checkpoint};
        }
    }
    let view = event.viewport;
    #{state:state,sprites:[[0,0,512,448,view.width/2-256,view.height/2-224]], checkpoint:checkpoint}
}
