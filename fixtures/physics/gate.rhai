fn update(state, event) {
    let sim = event.physics;
    if event.phase == "enter" { state = #{ entries: 0, restored: () }; }
    let saved = event.input.saved;
    if saved != () {
        if saved.version != 1 || saved.physics == () { throw "Invalid physics fixture save"; }
        state.entries = saved.entries;
        state.restored = saved.physics.tick;
        return #{state:state, restore_physics:saved.physics};
    }
    if !sim.active { return #{ state: state }; }
    for hit in sim.events {
        if hit.kind == "sensor_entered" && "zone" in hit.bodies {
            state.entries += 1;
        }
        if hit.kind == "sensor_exited" && state.entries == 1 {
            return #{ state: state, scene: "drop" };
        }
    }
    let commands = #{ actor: #{ op: "move", vector: [0.25, 0.0] } };
    if "invalid" in event.input.actions {
        commands.zone = #{ op: "impulse", vector: [1.0, 0.0] };
    }
    if "save" in event.input.actions {
        return #{state:state, physics:commands, save_physics:true,
                 checkpoint:#{version:1, entries:state.entries}};
    }
    #{ state: state, physics: commands }
}
