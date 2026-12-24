// The engine keeps one checkpoint per project and delivers it to the entry scene.
// The menu checks it and passes it to every sample as state.saves. Each sample
// reads and writes only its own record there.
fn update(state, event) {
    if !("saves" in state) { state.saves = #{}; }
    let samples = [
        #{scene:"sunwake-title", save:"sunwake", version:1},
        #{scene:"vault-title"},
        #{scene:"range", save:"target_run", version:1},
        #{scene:"orchard", save:"orchard", version:2},
        #{scene:"meadow"},
        #{scene:"field"},
        #{scene:"arcade", save:"arcade", version:2},
        #{scene:"two-views"},
    ];
    // Drop the state of the sample that was open and keep the saved records.
    let saves = state.saves;
    let saved = event.input.saved;
    if saved != () {
        if saved.version != 1 || type_of(saved.games) != "map" {
            throw "Unsupported Gallery save version";
        }
        // Reject the whole checkpoint, so that no sample can overwrite a newer record.
        for sample in samples {
            if !("save" in sample) { continue; }
            let record = saved.games.get(sample.save);
            if record != () && (type_of(record.get("version")) != "i64" || record.version > sample.version) {
                throw "Unsupported save version for " + sample.save;
            }
        }
        saves = saved.games;
    }
    state = #{saves:saves};
    for i in 0..samples.len() {
        if (i + 1).to_string() in event.input.actions {
            return #{state:state, scene:samples[i].scene};
        }
    }
    #{state:state}
}
