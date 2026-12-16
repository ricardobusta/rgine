fn progress(state, complete) {
    #{version:1, dawn:state.hidden.dawn == true, tide:state.hidden.tide == true, complete:complete}
}

fn update(state, event) {
    if "restart" in event.input.actions {
        let fresh = #{hidden:#{},count:0};
        return #{state:fresh, scene:"court", checkpoint:progress(fresh,false)};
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
        let kind = target.components.properties.kind;
        if kind == "prism" {
            let name = if target.id == "dawn" { "Dawn" } else { "Tide" };
            state.prompt = "Take " + name + " prism";
            if useItem && state.hidden[target.id] != true {
                state.hidden[target.id] = true;
                state.count += 1;
                state.notice = name + " recovered";
                state.untilTick = event.tick + 85;
                state.prompt = "";
                sound = "chime";
                save = progress(state,false);
            }
        }
        if kind == "beacon" {
            state.prompt = if state.count == 2 { "Light the beacon" } else { "Two prisms needed" };
            if useItem && state.count == 2 {
                return #{state:state, scene:"sunrise", checkpoint:progress(state,true)};
            }
        }
    }
    state.focus = state.prompt != "";
    state.message = event.tick < state.untilTick && !state.focus;
    state.objective = if state.count == 2 { "Light the beacon" } else { "Collect the prisms" };
    state.hasDawn = state.hidden.dawn == true;
    state.hasTide = state.hidden.tide == true;
    #{state:state, sound:sound, checkpoint:save}
}
