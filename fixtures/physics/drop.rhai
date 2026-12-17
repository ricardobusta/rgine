fn update(state, event) {
    let sim = event.physics;
    if event.phase == "enter" { state.landed = false; }
    for hit in sim.events {
        if hit.kind == "contact_started" && "floor" in hit.bodies {
            state.landed = sim.bodies.ball.position[1] < 0.6;
        }
    }
    #{ state: state }
}
