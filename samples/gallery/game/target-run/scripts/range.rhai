fn fresh(saves, bestScore) {
    #{saves:saves, ids:["target-a", "target-b", "target-c"],
      active:[true, true, true], generation:[0, 0, 0],
      respawnAt:[0, 0, 0], scheduledGeneration:[0, 0, 0], hidden:#{},
      clock:0, cooldown:0, score:0, bestScore:bestScore, shots:0, reused:0,
      paused:false, complete:false, playing:true, cooling:false, available:true,
      status:"Aim and fire at the targets"}
}

fn slot_for(id) {
    if id == "target-a" { 0 }
    else if id == "target-b" { 1 }
    else if id == "target-c" { 2 }
    else { -1 }
}

fn update(state, event) {
    if !("saves" in state) { state.saves = #{}; }
    if event.phase == "enter" {
        state = fresh(state.saves, 0);
        let saved = state.saves.get("target_run");
        if saved != () {
            if saved.version != 1 { throw "Unsupported Target Run save version"; }
            state.bestScore = saved.bestScore;
            state.status = "Best score restored";
        }
    }

    if "Escape" in event.input.actions {
        return #{state:#{saves:state.saves}, scene:"menu"};
    }

    if "restart" in event.input.actions {
        state = fresh(state.saves, state.bestScore);
        state.saves.target_run = #{version:1, bestScore:state.bestScore};
        return #{state:state, checkpoint:#{version:1, games:state.saves}};
    }

    if "pause" in event.input.actions && !state.complete {
        state.paused = !state.paused;
        state.status = if state.paused { "Paused" } else { "Round resumed" };
    }

    let checkpoint = ();
    let running = event.phase == "step" && !state.paused && !state.complete;
    if running {
        state.clock += 1;
        state.cooldown = max(0, state.cooldown - 1);

        for i in 0..state.ids.len() {
            if !state.active[i] && state.respawnAt[i] > 0 && state.clock >= state.respawnAt[i] && state.scheduledGeneration[i] == state.generation[i] {
                state.active[i] = true;
                state.hidden[state.ids[i]] = false;
                state.respawnAt[i] = 0;
                state.generation[i] += 1;
                state.reused += 1;
            }
        }

        if "jump" in event.input.actions && state.cooldown == 0 {
            state.shots += 1;
            state.cooldown = 5;
            let target = event.target;
            if target != () {
                let index = slot_for(target.id);
                if index >= 0 && state.active[index] {
                    state.active[index] = false;
                    state.hidden[state.ids[index]] = true;
                    state.scheduledGeneration[index] = state.generation[index];
                    state.respawnAt[index] = state.clock + 10;
                    state.score += 1;
                    state.status = "Target hit";
                    if state.score > state.bestScore {
                        state.bestScore = state.score;
                        state.saves.target_run = #{version:1, bestScore:state.bestScore};
                        checkpoint = #{version:1, games:state.saves};
                    }
                    if state.score >= 5 {
                        state.complete = true;
                        state.status = "Range clear";
                    }
                } else {
                    state.status = "Shot missed or target is cycling";
                }
            } else {
                state.status = "Shot missed";
            }
        }
    }

    state.playing = !state.paused && !state.complete;
    state.cooling = state.cooldown > 0;
    state.available = state.active[0] || state.active[1] || state.active[2];
    #{state:state, checkpoint:checkpoint}
}
