fn update(state, event) {
    if !("saves" in state) { state.saves = #{}; }
    if event.phase == "enter" {
        state = #{saves: state.saves, next: "hall", label: "Begin crossing"};
        let saved = state.saves.get("sunwake");
        // Version 1 had two prisms and no hall. Its crossings continue in the court.
        if saved != () && saved.version == 1 {
            saved = #{version:2, hall:saved.dawn || saved.tide, parts:[false, false, false], complete:saved.complete};
            state.saves.sunwake = saved;
        }
        if saved != () && !saved.complete && saved.hall {
            state.label = "Continue crossing";
            state.next = "court";
        }
    }
    if "Escape" in event.input.actions {
        return #{state:#{saves:state.saves}, scene:"menu"};
    }
    if "start" in event.input.actions {
        return #{state:#{saves:state.saves}, scene:state.next};
    }
    #{state:state}
}
