// The engine moves the people. This script runs the traffic lights, the cars
// and the camera, and chooses how many people show.

// Lanes keep right. Each car drives along one axis with a fixed offset.
fn lanes() {
    [#{axis:2, side: 3.0, way:-1.0, yaw:0.0}, #{axis:2, side:-3.0, way:1.0, yaw:180.0},
     #{axis:0, side:-3.0, way:-1.0, yaw:-90.0}, #{axis:0, side: 3.0, way:1.0, yaw:90.0}]
}

// Lights: 0 lets streets pass, 1 lets avenues pass, 2 stops all cars.
fn light(clock, plan) {
    let t = clock % (2 * (plan.green + plan.clear) + plan.walk + plan.clear);
    if t < plan.green { 0 }
    else if t < plan.green + plan.clear { 2 }
    else if t < 2 * plan.green + plan.clear { 1 }
    else { 2 }
}

// The light that lets this lane pass.
fn axis_signal(lane) { if lane.axis == 2 { 0 } else { 1 } }

// Ticks of the crossing clock. It runs only while every car waits.
fn crossing(clock, plan) {
    let wait = 2 * (plan.green + plan.clear);
    let cycle = wait + plan.walk + plan.clear;
    clock / cycle * plan.walk + max(0, min(plan.walk, clock % cycle - wait))
}

fn update(state, event) {
    if "Escape" in event.input.actions { return #{state:#{saves:state.saves}, scene:"menu"}; }
    if event.phase == "enter" {
        let saves = if "saves" in state { state.saves } else { #{} };
        state = #{saves:saves, clock:0, level:2, turn:0.0, zoom:0.0, paused:false, cars:[], speed:[]};
        for i in 0..16 {
            state.cars.push([-60.0, -32.0, -20.0, 28.0][i / 4] + (i % 4).to_float());
            state.speed.push(0.0);
        }
    }
    if event.phase != "step" {
        state.counts = event.data.counts;
        state.plan = #{green:event.data.green, clear:event.data.clear, walk:event.data.walk};
    }
    let actions = event.input.actions;
    if "more" in actions { state.level = min(state.counts.len() - 1, state.level + 1); }
    if "fewer" in actions { state.level = max(0, state.level - 1); }
    if "p" in actions { state.paused = !state.paused; }
    state.turn = (state.turn + event.input.movement[0] * 0.8 - event.input.look[0]) % 360.0;
    state.zoom = max(-1.0, min(1.0, state.zoom - event.input.movement[1] * 0.02 - event.input.look[1] * 0.01));

    let plan = state.plan;
    let poses = #{};
    let lanes = lanes();
    let run = event.phase == "step" && !state.paused && event.input.lifecycle != "suspend";
    if run { state.clock += 1; }
    let signal = light(state.clock, plan);
    for i in 0..16 {
        let lane = lanes[i % 4];
        let half = if i == 3 || i == 10 { 5.0 } else { 2.1 };
        if run {
            // Stop at the line or behind the next car of the lane.
            let place = state.cars[i];
            let free = 40.0;
            for j in 0..4 {
                let other = j * 4 + i % 4;
                if other == i { continue; }
                let gap = (state.cars[other] - place + 132.0) % 132.0;
                let room = gap - half - (if other == 3 || other == 10 { 5.0 } else { 2.1 }) - 1.6;
                free = min(free, room);
            }
            if signal != axis_signal(lane) {
                for cross in [-44.0, 0.0, 44.0] {
                    let line = cross - 10.4 - half - place;
                    if line > -0.6 { free = min(free, line); }
                }
            }
            let goal = max(0.0, min(0.17, free * 0.035));
            state.speed[i] += max(-0.012, min(0.003, goal - state.speed[i]));
            if free < 0.05 { state.speed[i] = 0.0; }
            state.cars[i] = place + state.speed[i];
            if state.cars[i] > 66.0 { state.cars[i] -= 132.0; }
        }
        let along = state.cars[i] * lane.way;
        poses["car-" + i] = if lane.axis == 2 { [lane.side, 0.0, along, lane.yaw] } else { [along, 0.0, lane.side, lane.yaw] };
    }

    let count = state.counts[state.level];
    state.people = count;
    state.crowd = if count >= 1000 { (count / 1000).to_string() + ",000" } else { count.to_string() };
    state.canAdd = state.level < state.counts.len() - 1;
    state.canRemove = state.level > 0;
    state.pauseLabel = if state.paused { "Resume" } else { "Pause" };

    let clock = state.clock.to_float();
    let crossed = crossing(state.clock, plan).to_float();
    let angle = (state.turn + state.clock.to_float() * 0.02).to_radians();
    let reach = 38.0 + state.zoom * 16.0;
    let high = 27.0 + state.zoom * 13.0;
    let camera = [sin(angle) * reach, high, cos(angle) * reach, -angle.to_degrees(), -atan(high / reach).to_degrees() + 2.0];
    let crowds = #{strollers:#{count:count, tick:clock}, plaza:#{tick:clock},
                   crossers:#{tick:crossed}, diagonal:#{tick:crossed}};
    #{state:state, poses:poses, crowds:crowds, camera:camera}
}
