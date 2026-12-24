fn update(state, event) {
    if !("saves" in state) { state.saves = #{}; }
    if event.phase == "enter" {
        state = #{saves:state.saves, keys:[], inventory:"0 / 2", gateTicks:0, opening:false,
                  focus:"", status:"Find the pilot key, then the relay key."};
    }
    if event.phase != "step" { state.gate = event.data.gate; }
    let gate = state.gate;
    let active = #{};
    if event.phase == "step" && event.input.lifecycle != "suspend" {
        if "Escape" in event.input.actions { return #{state:#{saves:state.saves}, scene:"menu"}; }
        if "restart" in event.input.actions { return #{state:#{saves:state.saves}, scene:"vault-title"}; }

        if state.opening && state.gateTicks < gate.ticks {
            state.gateTicks += 1;
            if state.gateTicks == gate.ticks {
                active[gate.id] = false;
                state.status = "Gate clear. Reach the relay.";
            }
        }

        let target = event.target;
        state.focus = "";
        if target != () && "label" in target.components.properties && active.get(target.id) != false {
            state.focus = target.components.properties.label;
            if "interact" in event.input.actions {
                switch target.id {
                    "pilot-key" => {
                        state.keys.push(target.id);
                        active[target.id] = false;
                        state.focus = "";
                        state.status = "Pilot key taken. Find the relay key.";
                    }
                    "relay-key" => {
                        if "pilot-key" in state.keys {
                            state.keys.push(target.id);
                            active[target.id] = false;
                            state.focus = "";
                            state.status = "Both keys ready. Unlock the gate.";
                        } else {
                            state.status = "Take the pilot key first.";
                        }
                    }
                    "relay" => {
                        if state.gateTicks == gate.ticks {
                            return #{state:state, scene:"vault-complete"};
                        }
                    }
                    _ => {
                        if target.id == gate.id && !state.opening {
                            if state.keys.len() == 2 {
                                state.opening = true;
                                state.status = "Gate lifting.";
                            } else {
                                state.status = "The gate requires both keys.";
                            }
                        }
                    }
                }
                state.inventory = state.keys.len().to_string() + " / 2";
            }
        }
    }
    let center = gate.center;
    let lift = gate.travel * state.gateTicks.to_float() / gate.ticks.to_float();
    let poses = #{};
    poses[gate.visual_id] = [center[0], center[1] + lift, center[2], 0.0];
    #{state:state, active:active, poses:poses}
}
