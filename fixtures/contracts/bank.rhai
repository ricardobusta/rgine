// Standalone controlled-time income and claim scenario for persistence contracts.
fn update(state, event) {
    if event.phase == "enter" {
        state = #{last: event.calendar, pending: 0, credits: 0, claims: 0};
    }
    if event.phase == "enter" || event.phase == "reload" {
        let data = event.data;
        state.capacity = (data.baseHours + data.level * data.hoursPerLevel) * 3600;
        state.rate = data.creditsPerSecond;
        return #{state: state};
    }
    if event.input.lifecycle == "suspend" {
        state.last = max(event.calendar, state.last);
    }
    if event.input.lifecycle == "resume" {
        let elapsed = max(0, event.calendar - state.last);
        state.pending = min(state.capacity, state.pending + elapsed);
        state.last = max(event.calendar, state.last);
    }
    if "claim" in event.input.actions && state.pending > 0 {
        state.credits += state.pending * state.rate;
        state.pending = 0;
        state.claims += 1;
    }
    #{state: state}
}
