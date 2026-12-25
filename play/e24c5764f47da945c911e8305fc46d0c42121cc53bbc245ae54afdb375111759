// Tend nine trees on a small island and fill the orders of the guests.
// Trees grow with the calendar, so they also grow while the game is closed.
// A tree holds at most three fruits, which caps what an absence can earn.

fn names() { ["apples", "pears", "oranges", "cherries"] }

// The part of the orchard that is kept between visits.
fn checkpoint(state) {
    #{version:3, last:state.last, credits:state.credits, claims:state.claims, adClaims:state.adClaims,
      done:state.done, next:state.next, hives:state.hives, plots:state.plots, basket:state.basket,
      orders:state.guests.map(|g| g.order), party:state.party}
}

// A new orchard has three apple trees. Kind -2 is a wild plot and -1 is bare soil.
// `age` counts hundredths of a second. The tree grows up in one fruit time.
fn begin(saves, data) {
    #{saves:saves, last:0, credits:0, claims:0, adClaims:0, adPending:false, reviewPending:false,
      status:"Harvest is growing", noticeEnd:0, loaded:false, rules:data, done:0, next:3, hives:0, party:false,
      plots:[[0, 2500], [0, 1700], [0, 900], [-2, 0], [-2, 0], [-2, 0], [-2, 0], [-2, 0], [-2, 0]],
      basket:[0, 0, 0, 0], water:5, refill:0, clock:0,
      guests:[guest(0, 11.0), guest(1, 15.0), guest(2, 19.0)],
      gardener:[2.2, 6.4, 0.0], goal:[2.2, 6.4], pace:0, cheer:0, flying:[],
      crow:#{on:false, plot:0, time:0, away:0}, rain:#{plot:0, time:0},
      cursor:0, keys:false, wait:0, picker:-1, digging:false, gift:false}
}

fn guest(order, x) { #{order:order, x:x, leaving:0, pace:0} }

// Bring an older record to the current shape. Levels become cleared plots.
fn restore(saved) {
    let state = this;
    if !(saved.version in [1, 2, 3]) { throw "Unsupported orchard save version"; }
    state.last = saved.last;
    state.credits = saved.credits;
    if saved.version < 3 {
        state.credits += saved.pending * (2 + saved.level);
        for i in 3..min(9, 3 + saved.level) { state.plots[i] = [-1, 0]; }
        if saved.version == 2 { state.claims = saved.claims; state.adClaims = saved.adClaims; }
        state.status = "Older progress restored";
    } else {
        for key in ["claims", "adClaims", "done", "next", "hives", "plots", "basket", "party"] { state[key] = saved[key]; }
        for i in 0..3 { state.guests[i] = guest(saved.orders[i], (i - 1).to_float() * 3.5); }
        state.status = "Progress restored";
    }
    state.loaded = true;
    this = state;
}

fn say(text) { this.status = text; this.noticeEnd = this.clock + 170; }

fn ripe(plot, fruits) {
    if plot[0] < 0 { return 0; }
    max(0, min(3, plot[1] / (fruits[plot[0]].time * 100) - 1))
}

fn order_of(state, index) {
    let all = state.rules.orders;
    all[if index < all.len() { index } else { 8 + (index - 8) % 12 }]
}

fn known(state, kind) { state.done >= state.rules.fruits[kind].orders }

fn throw_fruit(kind, from, to, late) {
    if this.flying.len() < 9 { this.flying.push(#{kind:kind, from:from, to:to, time:-late}); }
}

fn pick(i) {
    let plot = this.plots[i];
    let count = ripe(plot, this.rules.fruits);
    if count == 0 { return 0; }
    this.basket[plot[0]] += count;
    // The tree stays grown and starts its next fruits.
    this.plots[i][1] = this.rules.fruits[plot[0]].time * 100;
    let at = this.rules.plots[i];
    for n in 0..count { this.throw_fruit(plot[0], [at[0] + (n - 1).to_float() * 0.6, 1.9, at[1] + 0.8], [this.goal[0], 0.9, this.goal[1]], n * 6); }
    this.claims += 1;
    count
}

// A tap on a plot does what the plot needs. Returns whether to save.
fn tend(i) {
    let plot = this.plots[i];
    let at = this.rules.plots[i];
    this.cursor = i;
    this.goal = [at[0] + 0.5, at[1] + 1.45];
    if this.crow.on && this.crow.plot == i && this.crow.away == 0 && this.crow.time > 40 {
        this.crow.away = 1;
        this.credits += 3;
        this.throw_fruit(4, [at[0], 2.6, at[1]], [at[0], 4.2, at[1]], 0);
        this.say("Shoo! It dropped 3 coins");
        this.sound = "caw";
        return true;
    }
    if plot[0] < 0 || this.digging { this.picker = i; this.sound = "turn"; return false; }
    if this.pick(i) > 0 { this.sound = "orchard-pick"; return true; }
    if this.water == 0 { this.say("The can is empty. It refills soon"); this.sound = "oops"; return false; }
    this.water -= 1;
    this.plots[i][1] += this.rules.fruits[plot[0]].time * 45;
    this.rain = #{plot:i, time:50};
    this.sound = "water-plot";
    true
}

fn plant(kind) {
    let i = this.picker;
    let seed = this.rules.fruits[kind].seed;
    if this.plots[i][0] == -2 || !known(this, kind) { return false; }
    if this.credits < seed { this.say("You need " + seed + " coins"); this.sound = "oops"; return false; }
    this.credits -= seed;
    this.plots[i] = [kind, 0];
    this.picker = -1;
    this.digging = false;
    this.sound = "plant-seed";
    this.say("Planted. It bears " + names()[kind] + " soon");
    true
}

fn clear_plot() {
    let i = this.picker;
    if i < 0 || this.plots[i][0] != -2 { return false; }
    let cost = this.rules.clear[i];
    if this.credits < cost { this.say("You need " + cost + " coins"); this.sound = "oops"; return false; }
    this.credits -= cost;
    this.plots[i] = [-1, 0];
    this.sound = "light-sound";
    this.say("The plot is clear. Choose a tree");
    true
}

fn can_sell(state, slot) {
    let g = state.guests[slot];
    if g.leaving > 0 || (g.x - (slot - 1).to_float() * 3.5).abs() > 0.1 { return false; }
    for want in order_of(state, g.order).wants { if state.basket[want[0]] < want[1] { return false; } }
    true
}

fn sell(slot) {
    if !can_sell(this, slot) {
        if this.guests[slot].leaving == 0 { this.say("Not enough fruit yet"); this.sound = "oops"; }
        return false;
    }
    let order = order_of(this, this.guests[slot].order);
    for want in order.wants { this.basket[want[0]] -= want[1]; }
    this.credits += order.coins;
    this.done += 1;
    this.guests[slot].leaving = 1;
    let x = this.guests[slot].x;
    for n in 0..4 { this.throw_fruit(4, [x, 1.6, -6.2], [x + (n - 1).to_float() * 0.7 - 0.35, 3.8, -5.4], n * 4); }
    this.cheer = 70;
    this.sound = "sale";
    this.say("Sold for " + order.coins + " coins");
    for kind in 1..4 {
        if this.rules.fruits[kind].orders == this.done { this.say("New tree: " + names()[kind] + "!"); this.sound = "light-sound"; }
    }
    if this.done == this.rules.orders.len() { this.party = true; this.sound = "awaken"; }
    true
}

// The plot or guest under a point of the screen, or -1. Guests follow the nine plots.
// Trees overlap on the screen, so the one whose middle is closest wins.
fn under(state, p, view, eye, slope) {
    let aspect = view.width.to_float() / view.height.to_float();
    let half = max((17.0).to_radians().tan(), (16.0).to_radians().tan() / aspect);
    let x = (p.x.to_float() / view.width.to_float() * 2.0 - 1.0) * half * aspect;
    let y = (1.0 - p.y.to_float() / view.height.to_float() * 2.0) * half;
    let ray = [x, slope.sin() + y * slope.cos(), -slope.cos() + y * slope.sin()];
    let found = -1;
    let best = 1.0;
    for i in 0..12 {
        let at = if i < 9 { state.rules.plots[i] } else { [(i - 10).to_float() * 3.5, -6.5] };
        // A grown tree and a guest are tall. A sprout, soil and a wild plot are low.
        let tall = i > 8 || state.plots[i][0] >= 0 && state.plots[i][1] >= state.rules.fruits[state.plots[i][0]].time * 50;
        let middle = if tall { 1.2 } else { 0.3 };
        let reach = (at[1] - eye[2]) / ray[2];
        let side = (eye[0] + ray[0] * reach - at[0]) / 1.5;
        let high = (eye[1] + ray[1] * reach - middle) / (if tall { 1.9 } else { 1.5 });
        let away = side * side + high * high;
        if away < best { best = away; found = i; }
    }
    found
}

// Move the animals, the crow and everything that flies.
fn animate() {
    this.clock += 1;
    this.refill = if this.water < 5 { this.refill + 1 } else { 0 };
    if this.refill >= 300 { this.water += 1; this.refill = 0; }
    this.rain.time = max(0, this.rain.time - 1);
    this.cheer = max(0, this.cheer - 1);
    // The gardener walks between the rows, never through a tree.
    let me = this.gardener;
    let goal = this.goal;
    let dx = 0.0; let dz = 0.0;
    if (goal[1] - me[1]).abs() > 0.1 {
        let lane = if me[0] < 0.0 { -2.2 } else { 2.2 };
        if (lane - me[0]).abs() > 0.1 { dx = lane - me[0]; } else { dz = goal[1] - me[1]; }
    } else if (goal[0] - me[0]).abs() > 0.1 { dx = goal[0] - me[0]; }
    if dx != 0.0 || dz != 0.0 {
        me[0] += max(-0.13, min(0.13, dx)); me[1] += max(-0.13, min(0.13, dz));
        me[2] = atan(dx, -dz).to_degrees();
        this.pace += 1;
    } else { me[2] = if this.cheer > 0 { 180.0 } else { 0.0 }; this.pace = 0; }
    this.gardener = me;
    for i in 0..3 {
        let g = this.guests[i];
        let stand = (i - 1).to_float() * 3.5;
        if g.leaving > 0 {
            g.leaving += 1;
            if g.leaving > 50 { g.x -= 0.09; g.pace += 1; }
            if g.x < -19.0 { g = guest(this.next, 19.0); this.next += 1; }
        } else if g.x > stand { g.x = max(stand, g.x - 0.09); g.pace += 1; }
        else { g.pace = 0; }
        this.guests[i] = g;
    }
    let flying = [];
    for f in this.flying { f.time += 1; if f.time < 34 { flying.push(f); } }
    this.flying = flying;
    // Now and then a crow comes for a ripe tree. It steals a fruit unless you chase it.
    let crow = this.crow;
    if crow.on {
        crow.time += 1;
        if crow.away > 0 { crow.away += 1; if crow.away > 70 { crow.on = false; } }
        else if crow.time > 420 || ripe(this.plots[crow.plot], this.rules.fruits) == 0 {
            if ripe(this.plots[crow.plot], this.rules.fruits) > 0 {
                this.plots[crow.plot][1] -= this.rules.fruits[this.plots[crow.plot][0]].time * 100;
                this.say("The crow stole a fruit!");
            }
            crow.away = 1;
        }
    } else if this.done >= 2 && this.clock % 1500 == 0 {
        for n in 0..9 {
            let i = (n + this.clock / 1500 * 4) % 9;
            if ripe(this.plots[i], this.rules.fruits) > 0 { crow = #{on:true, plot:i, time:0, away:0}; this.sound = "caw"; break; }
        }
    }
    this.crow = crow;
}

// Everything the HUD shows, and which objects are hidden.
fn show() {
    let fruits = this.rules.fruits;
    let goal = this.rules.orders.len();
    this.fair = this.done >= goal;
    this.doneText = min(this.done, goal) + " / " + goal;
    this.message = this.clock < this.noticeEnd && !this.party;
    this.playing = !this.party;
    let total = 0;
    for k in 0..4 {
        this["basket" + k] = this.basket[k];
        this["known" + k] = known(this, k);
        this["seed" + k] = fruits[k].seed;
        total += this.basket[k];
    }
    for k in 0..5 { this["water" + k] = k < this.water; }
    let ready = false;
    for i in 0..3 {
        let g = this.guests[i];
        let order = order_of(this, g.order);
        let here = g.leaving == 0 && g.x <= (i - 1).to_float() * 3.5 + 0.1;
        let id = "order" + i;
        this[id] = here;
        this[id + "Text"] = order.text;
        this[id + "Coins"] = order.coins;
        this[id + "Ready"] = can_sell(this, i);
        ready = ready || this[id + "Ready"];
        for j in 0..2 {
            let wanted = j < order.wants.len();
            this[id + "want" + j] = wanted;
            this[id + "count" + j] = if wanted { min(this.basket[order.wants[j][0]], order.wants[j][1]) + "/" + order.wants[j][1] } else { "" };
            for k in 0..4 { this[id + "want" + j + "fruit" + k] = wanted && order.wants[j][0] == k; }
        }
    }
    this.choosing = this.picker >= 0;
    this.wild = this.choosing && this.plots[this.picker][0] == -2;
    this.sowing = this.choosing && !this.wild;
    this.clearCost = if this.wild { this.rules.clear[this.picker] } else { 0 };
    this.moreBees = this.hives < 3;
    this.beesCost = if this.moreBees { this.rules.hives[this.hives] } else { 0 };
    let any = false;
    this.hidden = #{};
    for i in 0..9 {
        let kind = this.plots[i][0];
        any = any || ripe(this.plots[i], fruits) > 0;
        this.hidden["tree-" + i] = kind < 0;
        this.hidden["soil-" + i] = kind != -1;
        this.hidden["wild-" + i] = kind != -2;
        this.hidden["fly-" + i] = i >= this.flying.len() || this.flying[i].time < 0;
    }
    for i in 0..3 { this.hidden["hive-" + i] = i >= this.hives; this.hidden["bee-" + i] = i >= this.hives; }
    this.hidden.crow = !this.crow.on;
    this.hidden.drops = this.rain.time == 0;
    this.hidden.ring = !(this.keys || this.choosing);
    this.hidden.flags = this.done < 10;
    this.hidden.fair = !this.fair;
    this.hidden.balloon = !this.fair;
    // One line of help until the first orders are done.
    this.hint = if this.done > 2 { "" } else if ready { "The basket is full enough. Tap the guest to sell" }
        else if any { "Tap a tree with fruit to pick it" } else { "Tap a growing tree to water it" };
    this.helping = this.hint != "" && this.playing && !this.message && !this.choosing && !this.digging;
    this.replacing = this.digging && !this.choosing;
}

fn poses(state) {
    let clock = state.clock.to_float();
    let poses = #{};
    let plots = state.rules.plots;
    for i in 0..9 {
        // A tree shakes a little while it is watered.
        let shake = if state.rain.time > 0 && state.rain.plot == i { sin(clock * 0.8) * 5.0 } else { 0.0 };
        poses["tree-" + i] = [plots[i][0], 0.0, plots[i][1], shake];
    }
    for i in 0..3 {
        let g = state.guests[i];
        let walking = g.pace > 0;
        poses["guest-" + i] = [g.x, 0.0, -6.5, if walking { -90.0 } else { 180.0 }];
        let turn = clock * 0.05 + i.to_float() * 2.0;
        poses["bee-" + i] = [8.8 + sin(turn) * 1.1, 1.2 + sin(turn * 2.3) * 0.3, -3.4 + i.to_float() * 1.7 + cos(turn) * 0.8, turn.to_degrees() % 360.0];
    }
    let me = state.gardener;
    poses.gardener = [me[0], 0.0, me[1], me[2]];
    let spot = if state.cursor < 9 { plots[state.cursor] } else { [(state.cursor - 10).to_float() * 3.5, -6.5] };
    poses.ring = [spot[0], 0.05 + sin(clock * 0.1).abs() * 0.08, spot[1], clock % 360.0];
    let rain = state.rain;
    poses.drops = [plots[rain.plot][0], 1.0 + rain.time.to_float() * 0.03, plots[rain.plot][1] + 0.5, 0.0];
    let crow = state.crow;
    let seat = plots[crow.plot];
    let far = if crow.away > 0 { crow.away.to_float() / 70.0 } else { max(0.0, 1.0 - crow.time.to_float() / 70.0) };
    poses.crow = [seat[0] + far * 13.0, 2.75 + far * 6.0, seat[1] + 0.2 - far * 5.0, if crow.away > 0 { 70.0 } else if far > 0.0 { -110.0 } else { 160.0 }];
    for i in 0..state.flying.len() {
        let f = state.flying[i];
        let part = max(0, f.time).to_float() / 34.0;
        poses["fly-" + i] = [f.from[0] + (f.to[0] - f.from[0]) * part, f.from[1] + (f.to[1] - f.from[1]) * part + sin(part * 3.14159) * 1.3,
                             f.from[2] + (f.to[2] - f.from[2]) * part, clock * 9.0 % 360.0];
    }
    poses.balloon = [11.5, sin(clock * 0.012) * 0.7 - 3.5, -15.0, clock * 0.2 % 360.0];
    poses
}

fn frames(state) {
    let frames = #{};
    let fruits = state.rules.fruits;
    for i in 0..9 {
        let plot = state.plots[i];
        if plot[0] < 0 { continue; }
        let full = fruits[plot[0]].time * 100;
        let stage = if plot[1] < full / 2 { 0 } else if plot[1] < full { 1 } else { 2 + ripe(plot, fruits) };
        frames["tree-" + i] = plot[0] * 6 + stage;
    }
    for i in 0..3 {
        let g = state.guests[i];
        let step = if g.leaving > 0 && g.leaving < 50 { 5 } else if g.pace > 0 { 1 + g.pace / 6 % 4 } else { 0 };
        frames["guest-" + i] = order_of(state, g.order).who * 6 + step;
    }
    frames.gardener = if state.pace > 0 { 1 + state.pace / 5 % 4 } else if state.cheer > 0 { state.cheer / 10 % 2 * 5 } else { 0 };
    frames.crow = if state.crow.away > 0 || state.crow.time < 70 { 1 + state.clock / 5 % 4 } else { 0 };
    for i in 0..state.flying.len() { frames["fly-" + i] = state.flying[i].kind; }
    frames
}

fn update(state, event) {
    if event.phase == "enter" {
        state = begin(if "saves" in state { state.saves } else { #{} }, event.data);
        state.last = event.calendar;
        let saved = state.saves.get("orchard");
        if saved != () { state.restore(saved); state.noticeEnd = 170; }
    }
    if event.phase == "reload" { state.rules = event.data; }
    if !state.loaded && event.phase != "enter" {
        state.last = event.calendar;
        state.loaded = true;
    }
    state.sound = ();
    let actions = event.input.actions;
    let fruits = state.rules.fruits;

    // Growth follows the calendar. A clock that runs backwards adds nothing.
    let elapsed = max(0, event.calendar - state.last);
    if elapsed > 0 {
        for i in 0..9 {
            let plot = state.plots[i];
            if plot[0] >= 0 { state.plots[i][1] = min(fruits[plot[0]].time * 400, plot[1] + min(elapsed, 100000) * (100 + 25 * state.hives)); }
        }
        if elapsed > 60 { state.water = 5; }
    }
    state.last = max(state.last, event.calendar);

    let save = false;
    if event.input.lifecycle == "suspend" {
        state.say("Progress saved for your return");
        save = true;
    }
    if event.input.lifecycle == "resume" {
        state.say(if elapsed > 60 { "Welcome back! Your trees kept growing" } else { "Welcome back" });
        save = true;
    }
    if event.phase == "step" && event.input.lifecycle != "suspend" { state.animate(); }

    // Buttons and keys.
    let eye = [0.0, 17.2, 18.4];
    let slope = -0.735;
    if state.party && ("next" in actions || "start" in actions) { state.party = false; save = true; }
    else if !state.party {
        if "claim" in actions {
            let count = 0;
            for i in 0..9 { count += state.pick(i); }
            if count > 0 { state.sound = "orchard-pick"; state.say("Picked " + count + " fruits"); save = true; }
            else { state.say("Nothing is ripe yet"); state.sound = "oops"; }
        }
        if "upgrade" in actions && state.clear_plot() { save = true; }
        if "bees" in actions && state.hives < 3 {
            let cost = state.rules.hives[state.hives];
            if state.credits >= cost { state.credits -= cost; state.hives += 1; state.sound = "light-sound"; state.say("The bees help every tree grow faster"); save = true; }
            else { state.say("You need " + cost + " coins"); state.sound = "oops"; }
        }
        if "dig" in actions { state.digging = !state.digging; state.picker = -1; }
        if "gift" in actions { state.gift = !state.gift; state.picker = -1; }
        if "close" in actions { state.picker = -1; state.digging = false; }
        for i in 0..3 { if ("sell_" + (i + 1)) in actions && state.sell(i) { save = true; } }
        for i in 0..4 { if state.picker >= 0 && (i + 1).to_string() in actions && state.plant(i) { save = true; } }
        for p in event.input.pointers {
            if p.phase != "down" || state.gift { continue; }
            state.keys = false;
            let found = under(state, p, event.viewport, eye, slope);
            if found < 0 { state.picker = -1; }
            else if found < 9 { state.picker = -1; if state.tend(found) { save = true; } }
            else if state.sell(found - 9) { save = true; }
        }
        // Arrow keys or a stick move a ring over the plots and the guests.
        let x = event.input.movement[0];
        let y = event.input.movement[1];
        if x.abs() < 0.5 && y.abs() < 0.5 { state.wait = 0; }
        else if state.wait > 0 { state.wait -= 1; }
        else {
            state.wait = 14; state.keys = true; state.picker = -1;
            // Plots are listed from the middle column of the front row.
            let column = [1, 0, 2][state.cursor % 3];
            let row = state.cursor / 3;
            if state.cursor > 8 { column = state.cursor - 9; row = 3; }
            if x.abs() >= y.abs() { column = max(0, min(2, column + if x > 0.0 { 1 } else { -1 })); }
            else { row = max(0, min(3, row + if y > 0.0 { 1 } else { -1 })); }
            state.cursor = if row == 3 { 9 + column } else { row * 3 + [1, 0, 2][column] };
        }
        if ("start" in actions || "jump" in actions) && !state.gift {
            state.keys = true;
            if state.cursor > 8 { if state.sell(state.cursor - 9) { save = true; } }
            else if state.tend(state.cursor) { save = true; }
        }
    }

    for event_result in event.services {
        let status = event_result.status;
        if event_result.capability == "review_prompts" {
            if status != "accepted" { state.reviewPending = false; }
            state.say("Fake review prompt: " + status);
            continue;
        }
        if status == "accepted" {
            state.say("Fake provider accepted the request");
        } else {
            state.adPending = false;
            if status == "confirmed" {
                state.credits += state.rules.fakeReward;
                state.adClaims += 1;
                state.say("Fake provider confirmed the reward");
                save = true;
            } else {
                state.say("Fake provider: " + status);
            }
        }
    }
    let requests = [];
    if "service_request" in event.input.actions && !state.adPending && !state.reviewPending {
        state.adPending = true;
        state.say("Waiting for the fake reward provider");
        requests.push(#{capability:"rewarded_ads", attempt:"reward-" + event.tick.to_string()});
    }
    if "review_request" in event.input.actions && !state.reviewPending && !state.adPending {
        state.reviewPending = true;
        state.say("Waiting for the fake review provider");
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

    state.show();
    result.state = state;
    result.poses = poses(state);
    result.frames = frames(state);
    result.sound = state.sound;
    result.camera = [eye[0], eye[1], eye[2], 0.0, slope.to_degrees()];
    result.services = requests;
    result
}
