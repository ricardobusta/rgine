fn checkpoint(state) {
    #{version:2, last:state.last, pending:state.pending, credits:state.credits,
      level:state.level, claims:state.claims, adClaims:state.adClaims}
}

fn update(state, event) {
    if !("saves" in state) { state.saves = #{}; }
    if event.phase == "enter" {
        let data = event.data;
        state = #{saves:state.saves, last:event.calendar, pending:0, credits:0, level:0, claims:0,
                  adClaims:0, adPending:false, reviewPending:false, status:"Harvest is growing",
                  loaded:false,
                  baseRate:data.baseRate, ratePerLevel:data.ratePerLevel,
                  baseCapacity:data.baseCapacitySeconds,
                  capacityPerLevel:data.capacityPerLevelSeconds,
                  upgradeBaseCost:data.upgradeBaseCost, fakeReward:data.fakeReward};
        let saved = state.saves.get("orchard");
        if saved != () {
            if saved.version == 1 {
                state.last = saved.last;
                state.pending = saved.pending;
                state.credits = saved.credits;
                state.level = saved.level;
                state.status = "Older progress restored";
            } else if saved.version == 2 {
                state.last = saved.last;
                state.pending = saved.pending;
                state.credits = saved.credits;
                state.level = saved.level;
                state.claims = saved.claims;
                state.adClaims = saved.adClaims;
                state.status = "Progress restored";
            } else {
                throw "Unsupported orchard save version";
            }
            state.loaded = true;
        }
    }
    if event.phase == "reload" {
        let data = event.data;
        state.baseRate = data.baseRate;
        state.ratePerLevel = data.ratePerLevel;
        state.baseCapacity = data.baseCapacitySeconds;
        state.capacityPerLevel = data.capacityPerLevelSeconds;
        state.upgradeBaseCost = data.upgradeBaseCost;
        state.fakeReward = data.fakeReward;
    }

    if !state.loaded && event.phase != "enter" {
        state.last = event.calendar;
        state.loaded = true;
    }

    state.rate = state.baseRate + state.level * state.ratePerLevel;
    state.capacity = state.baseCapacity + state.level * state.capacityPerLevel;
    state.upgradeCost = state.upgradeBaseCost * (state.level + 1);

    let elapsed = max(0, event.calendar - state.last);
    state.pending = min(state.capacity, state.pending + elapsed);
    state.last = max(state.last, event.calendar);

    let save = false;
    if event.input.lifecycle == "suspend" {
        state.status = "Progress saved for your return";
        save = true;
    }
    if event.input.lifecycle == "resume" {
        state.status = "Welcome back";
        save = true;
    }

    if "claim" in event.input.actions {
        if state.pending > 0 {
            state.credits += state.pending * state.rate;
            state.pending = 0;
            state.claims += 1;
            state.status = "Harvest claimed";
            save = true;
        } else {
            state.status = "Nothing ready to claim";
        }
    }
    if "upgrade" in event.input.actions {
        if state.credits >= state.upgradeCost {
            state.credits -= state.upgradeCost;
            state.level += 1;
            state.rate = state.baseRate + state.level * state.ratePerLevel;
            state.capacity = state.baseCapacity + state.level * state.capacityPerLevel;
            state.upgradeCost = state.upgradeBaseCost * (state.level + 1);
            state.status = "Orchard upgraded";
            save = true;
        } else {
            state.status = "More credits needed";
        }
    }

    for event_result in event.services {
        let status = event_result.status;
        if event_result.capability == "review_prompts" {
            if status != "accepted" { state.reviewPending = false; }
            state.status = "Fake review prompt: " + status;
            continue;
        }
        if status == "accepted" {
            state.status = "Fake provider accepted the request";
        } else {
            state.adPending = false;
            if status == "confirmed" {
                state.credits += state.fakeReward;
                state.adClaims += 1;
                state.status = "Fake provider confirmed the reward";
                save = true;
            } else {
                state.status = "Fake provider: " + status;
            }
        }
    }
    let requests = [];
    if "service_request" in event.input.actions && !state.adPending && !state.reviewPending {
        state.adPending = true;
        state.status = "Waiting for the fake reward provider";
        requests.push(#{capability:"rewarded_ads", attempt:"reward-" + event.tick.to_string()});
    }
    if "review_request" in event.input.actions && !state.reviewPending && !state.adPending {
        state.reviewPending = true;
        state.status = "Waiting for the fake review provider";
        requests.push(#{capability:"review_prompts", attempt:"review-" + event.tick.to_string()});
    }
    let leave = "Escape" in event.input.actions;
    let result = #{};
    if save || leave {
        state.saves.orchard = checkpoint(state);
        result.checkpoint = #{version:1, games:state.saves};
    }
    if leave {
        result.state = #{saves:state.saves};
        result.scene = "menu";
        return result;
    }
    result.state = state;
    result.services = requests;
    result
}
