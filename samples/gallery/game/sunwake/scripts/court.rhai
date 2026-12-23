fn progress(state, complete) {
    #{version:1, dawn:state.hidden.get("dawn") == true, tide:state.hidden.get("tide") == true, complete:complete}
}

fn update(state, event) {
    if !("saves" in state) { state.saves = #{}; }
    if "Escape" in event.input.actions {
        return #{state:#{saves:state.saves}, scene:"menu"};
    }
    if "restart" in event.input.actions {
        let fresh = #{saves:state.saves, hidden:#{}, count:0};
        fresh.saves.sunwake = progress(fresh, false);
        return #{state:fresh, scene:"court", checkpoint:#{version:1, games:fresh.saves}};
    }
    if event.phase == "enter" {
        state.notice = "";
        state.untilTick = 0;
    }
    let sound = ();
    let save = ();
    let target = event.target;
    let useItem = "interact" in event.input.actions;
    state.prompt = "";
    if target != () {
        let kind = target.components.properties.get("kind");
        if kind == "prism" {
            let name = if target.id == "dawn" { "Dawn" } else { "Tide" };
            state.prompt = "Take " + name + " prism";
            if useItem && state.hidden.get(target.id) != true {
                state.hidden[target.id] = true;
                state.count += 1;
                state.notice = name + " recovered";
                state.untilTick = event.tick + 85;
                state.prompt = "";
                sound = "chime";
                state.saves.sunwake = progress(state, false);
                save = #{version:1, games:state.saves};
            }
        }
        if kind == "beacon" {
            state.prompt = if state.count == 2 { "Light the beacon" } else { "Two prisms needed" };
            if useItem && state.count == 2 {
                state.saves.sunwake = progress(state, true);
                return #{state:state, scene:"sunrise", checkpoint:#{version:1, games:state.saves}};
            }
        }
    }
    state.focus = state.prompt != "";
    state.message = event.tick < state.untilTick && !state.focus;
    state.objective = if state.count == 2 { "Light the beacon" } else { "Collect the prisms" };
    state.hasDawn = state.hidden.get("dawn") == true;
    state.hasTide = state.hidden.get("tide") == true;
    #{state:state, sound:sound, checkpoint:save}
}
