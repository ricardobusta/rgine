// You run the lights of one crossing. Two streets and the people take turns.
// Whoever waits too long complains, and three complaints end the shift.
// The engine moves the crowds. This script moves the cars, the lights and the view.

// Lanes keep right. Each car drives along one axis with a fixed offset.
// Lanes 0 and 1 are Harbor Street, lanes 2 and 3 are Garden Avenue.
fn lanes() {
    [#{axis:2, side: 3.0, way:-1.0, yaw:0.0}, #{axis:2, side:-3.0, way:1.0, yaw:180.0},
     #{axis:0, side:-3.0, way:-1.0, yaw:-90.0}, #{axis:0, side: 3.0, way:1.0, yaw:90.0}]
}

// Half the length of a vehicle and the people inside.
fn half(kind) { if kind == "bus" { 5.0 } else if kind == "ambulance" { 2.6 } else { 2.1 } }
fn seats(kind) { if kind == "bus" { 30 } else { 2 } }

fn place(lane, at, y) {
    let along = at * lane.way;
    if lane.axis == 2 { [lane.side, y, along, lane.yaw] } else { [along, y, lane.side, lane.yaw] }
}

fn thousands(n) {
    if n < 1000 { return n.to_string(); }
    let rest = (n % 1000).to_string();
    while rest.len() < 3 { rest = "0" + rest; }
    (n / 1000).to_string() + "," + rest
}

fn fresh(saves, record, level) {
    #{saves:saves, record:record, level:level, ready:true, paused:false, over:false, won:false,
      turn:0.0, zoom:0.0, drag:(), clock:0, since:0, roads:[[], [], [], []], sent:[0, 0, 0, 0], busy:[],
      open:0, want:0, walk:0, crossings:0, walked:0.0, waiting:20.0, mood:[0.0, 0.0, 0.0], complaints:0,
      moved:0, notice:"", noticeEnd:0, stars:0, newBest:false}
}

fn notify(text) { this.notice = text; this.noticeEnd = this.clock + 150; }

// Drive one step along a lane. The first car in the list is the farthest ahead.
// Returns whether a car is still between the stop line and the far crossing.
fn drive(n, green) {
    let cars = this.roads[n];
    let next = this.sent[n];
    // A car enters when it is due and there is room behind the last one.
    if next < this.arrivals[n].len() && this.since >= this.arrivals[n][next][0] {
        let kind = this.arrivals[n][next][1];
        let room = if cars.is_empty() { 99.0 } else { let last = cars[cars.len() - 1]; last.at + 66.0 - half(last.kind) - half(kind) - 1.6 };
        if room > 0.0 {
            let pool = this.pool;
            let busy = this.busy;
            let slot = pool.index_of(|item| item.kind == kind && !(item.id in busy));
            if slot < 0 { slot = pool.index_of(|item| item.kind.starts_with("car") && !(item.id in busy)); }
            if slot >= 0 {
                let chosen = pool[slot];
                this.busy.push(chosen.id);
                cars.push(#{id:chosen.id, kind:chosen.kind, at:-66.0, speed:min(0.17, room * 0.035), held:0});
                this.sent[n] = next + 1;
            }
        }
    }
    let inside = false;
    let ahead = 999.0;
    let held = 0;
    for i in 0..cars.len() {
        let car = cars[i];
        let size = half(car.kind);
        let free = ahead - size - 1.6 - car.at;
        let line = -10.8 - size - car.at;
        if !green && line > -0.6 { free = min(free, line); }
        let goal = max(0.0, min(if car.kind == "ambulance" { 0.24 } else { 0.17 }, free * 0.035));
        car.speed += max(-0.014, min(0.004, goal - car.speed));
        if free < 0.05 { car.speed = 0.0; }
        let before = car.at;
        car.at += car.speed;
        if before < 0.0 && car.at >= 0.0 { this.moved += seats(car.kind); if car.kind == "ambulance" { this.notify("The ambulance is through"); this.moved += 50; this.sound = "coin-sound"; } }
        if line <= -0.6 && car.at - size < 10.0 { inside = true; }
        if line > -0.6 && car.speed < 0.03 {
            car.held += 1;
            held += if car.kind == "bus" { 2 } else { 1 };
            // Nobody may hold an ambulance for long.
            if car.kind == "ambulance" && car.held == 480 { this.complain("The ambulance is stuck!"); }
        }
        ahead = car.at - size;
        cars[i] = car;
    }
    if !cars.is_empty() && cars[0].at > 66.0 {
        let gone = cars.remove(0).id;
        this.busy.retain(|id| id != gone);
    }
    this.roads[n] = cars;
    let road = n / 2;
    this.mood[road] += held.to_float() * 0.0118;
    inside
}

fn complain(text) {
    this.complaints += 1;
    this.notify(text);
    this.sound = "oops";
}

fn finish(won) {
    this.over = true;
    this.won = won;
    this.sound = if won { "awaken" } else { "oops" };
    if !won { return; }
    let shift = this.level.shift;
    this.stars = 3 - this.complaints;
    this.newBest = this.moved > this.record.best[shift];
    this.record.best[shift] = max(this.record.best[shift], this.moved);
    this.record.stars[shift] = max(this.record.stars[shift], this.stars);
    this.saves.rush_hour = this.record;
}

fn step() {
    this.clock += 1;
    this.since += 1;
    let level = this.level;
    // A crossing always ends before the next light turns green. Then all wait for a choice.
    if this.walk > 0 {
        this.walk -= 1;
        this.walked = (this.crossings * 600).to_float() + (375 - this.walk).to_float() * 1.6;
        if this.walk == 0 { this.crossings += 1; this.moved += this.waiting.to_int(); this.waiting = 0.0; this.open = -1; if this.want == 2 { this.want = -1; } }
    }
    let inside = false;
    for n in 0..4 { if this.drive(n, this.open == n / 2) { inside = true; } }
    if this.open != this.want && this.walk == 0 {
        if this.open >= 0 && this.open < 2 { this.open = -1; }
        else if !inside {
            this.open = this.want;
            if this.open == 2 { this.walk = 375; }
            this.sound = "whistle";
        }
    }
    // The people keep arriving. A green light calms a street down.
    let share = this.since.to_float() / level.length.to_float();
    if this.walk == 0 {
        this.waiting = min(192.0, this.waiting + level.people * (0.055 + 0.04 * share));
        this.mood[2] += this.waiting * 0.00062;
    } else { this.mood[2] = max(0.0, this.mood[2] - 0.4); }
    if this.open == 0 || this.open == 1 { this.mood[this.open] = max(0.0, this.mood[this.open] - 0.3); }
    for k in 0..3 {
        if this.mood[k] < 100.0 { continue; }
        this.mood[k] = 45.0;
        this.complain(["Harbor Street waited too long", "Garden Avenue waited too long", "The people waited too long"][k]);
    }
    for n in 0..4 {
        for car in this.roads[n] {
            if car.kind == "ambulance" && car.at < 0.0 {
                if car.at < -65.0 && this.sound == () { this.sound = "siren"; }
                if this.clock > this.noticeEnd { this.notify("Ambulance on " + ["Harbor Street", "Garden Avenue"][n / 2]); this.sound = "siren"; }
            }
        }
    }
    let tense = max(this.mood[0], this.mood[1]);
    if this.sound == () && tense > 60.0 && this.clock % 210 == 0 { this.sound = "horn"; }
    if this.complaints >= 3 { this.finish(false); }
    else if this.since >= level.length { this.finish(true); }
}

fn update(s, event) {
    let actions = event.input.actions;
    if "Escape" in actions { return #{state:#{saves:s.saves}, scene:"menu"}; }
    if event.phase == "enter" {
        let saves = if "saves" in s { s.saves } else { #{} };
        let record = saves.get("rush_hour");
        if record == () { record = #{version:1, best:[0, 0, 0], stars:[0, 0, 0]}; }
        else if record.version != 1 { throw "Unsupported Rush Hour save version"; }
        let turn = if "turn" in s { s.turn } else { 0.0 };
        let zoom = if "zoom" in s { s.zoom } else { 0.0 };
        s = fresh(saves, record, event.data);
        s.turn = turn; s.zoom = zoom;
    }
    // The long lists stay out of `level`, because every read of it makes a copy.
    if event.phase != "step" {
        s.level = event.data;
        s.arrivals = s.level.remove("arrivals");
        s.pool = s.level.remove("pool");
    }
    let level = s.level;
    s.sound = ();
    let checkpoint = ();
    // The panels choose a shift. A shift opens when the one before is complete.
    if s.ready || s.over {
        for i in 0..3 {
            if ("shift_" + (i + 1)) in actions && (i == 0 || s.record.stars[i - 1] > 0) && i != level.shift {
                return #{state:#{saves:s.saves, turn:s.turn, zoom:s.zoom}, scene:level.scenes[i]};
            }
        }
        if s.ready && "start" in actions { s.ready = false; s.sound = "whistle"; }
        else if s.over && s.won && level.shift < 2 && ("next" in actions || "start" in actions) {
            return #{state:#{saves:s.saves, turn:s.turn, zoom:s.zoom}, scene:level.scenes[level.shift + 1]};
        }
        else if s.over && ("restart" in actions || "start" in actions) { s.restart(); }
    } else {
        if "p" in actions { s.paused = !s.paused; }
        if "restart" in actions && s.paused { s.restart(); }
        for i in 0..3 { if !s.paused && (i + 1).to_string() in actions { s.want = i; } }
    }
    if event.phase == "step" && !s.ready && !s.paused && !s.over && event.input.lifecycle != "suspend" {
        s.step();
        if s.over && s.won { checkpoint = #{version:1, games:s.saves}; }
    }
    // A drag on the street turns the view and zooms.
    let drag = [event.input.look[0], event.input.look[1]];
    for p in event.input.pointers {
        if p.phase == "down" { s.drag = #{id:p.id, x:p.x, y:p.y}; }
        else if s.drag != () && s.drag.id == p.id {
            if p.phase == "move" || p.phase == "up" {
                drag[0] += (p.x - s.drag.x).to_float() * 0.25;
                drag[1] -= (p.y - s.drag.y).to_float() * 0.25;
                s.drag.x = p.x; s.drag.y = p.y;
            }
            if p.phase != "move" { s.drag = (); }
        }
    }
    s.turn = max(-60.0, min(60.0, s.turn + event.input.movement[0] * 0.8 - drag[0]));
    s.zoom = max(-1.0, min(1.0, s.zoom - event.input.movement[1] * 0.02 - drag[1] * 0.01));

    let poses = #{};
    let lanes = lanes();
    let angle = (45.0 + s.turn).to_radians();
    s.hidden = #{};
    for item in s.pool { s.hidden[item.id] = true; }
    let bob = sin(s.clock.to_float() * 0.12) * 0.35;
    for n in 0..4 {
        let lane = lanes[n];
        for car in s.roads[n] { poses[car.id] = place(lane, car.at, 0.0); s.hidden[car.id] = false; }
        let green = s.open == n / 2;
        s.hidden["stop-" + n] = green;
        s.hidden["go-" + n] = !green;
        poses["stop-" + n] = place(lane, -10.3, 0.0);
        poses["go-" + n] = poses["stop-" + n];
        poses["arrow-" + n] = place(lane, -14.5, 0.0);
        s.hidden["alert-" + n] = s.mood[n / 2] < 66.0;
        let spot = place(lane, -13.5, 5.2 + bob);
        spot[3] = angle.to_degrees();
        poses["alert-" + n] = spot;
    }
    s.hidden["walk-on"] = s.walk == 0;
    poses["walk-on"] = [0.0, 0.0, 0.0, 0.0];
    s.hidden["alert-people"] = s.mood[2] < 66.0;
    poses["alert-people"] = [8.2, 4.6 + bob, 8.2, angle.to_degrees()];

    // Everything the panels and buttons show.
    let minutes = level.start * 60 + s.since * 120 / level.length;
    let rest = minutes % 60;
    s.time = (minutes / 60).to_string() + ":" + (if rest < 10 { "0" } else { "" }) + rest;
    s.shiftText = "Shift " + (level.shift + 1);
    s.title = level.title;
    s.text = level.text;
    s.playing = !s.ready && !s.paused && !s.over;
    s.message = s.playing && s.clock < s.noticeEnd;
    s.movedText = thousands(s.moved);
    for k in 0..3 {
        let pips = if s.mood[k] < 6.0 { 0 } else { min(5, 1 + (s.mood[k] / 20.0).to_int()) };
        for i in 0..5 { s["m" + k + i] = i < pips; }
        s["on" + k] = s.open == k;
        s["next" + k] = s.want == k && s.open != k;
        s["mark" + k] = k < s.complaints;
        s["star" + k] = k < s.stars;
        s["free" + k] = k == 0 || s.record.stars[k - 1] > 0;
        s["locked" + k] = !s["free" + k];
        s["here" + k] = level.shift == k;
        s["best" + k] = if s.record.stars[k] == 0 { "Not finished" } else { s.record.stars[k] + " of 3 stars" };
    }
    s.panel = s.ready || s.over;
    s.lost = s.over && !s.won;
    s.success = s.over && s.won;
    s.canNext = s.success && level.shift < 2;
    s.result = if s.complaints == 0 { "Not a single complaint!" } else if s.complaints == 1 { "Only one complaint." } else { "Two complaints. That was close." };
    s.bestText = if s.newBest { "Your best shift so far!" } else { "Best " + thousands(s.record.best[level.shift]) };

    let reach = 34.0 + s.zoom * 14.0;
    let high = 35.0 + s.zoom * 13.0;
    let camera = [sin(angle) * reach, high, cos(angle) * reach, -angle.to_degrees(), -atan(high / reach).to_degrees() + 1.0];
    let clock = s.clock.to_float();
    let crowds = #{strollers:#{count:level.strollers, tick:clock}, plaza:#{tick:clock},
                   crossers:#{tick:s.walked}, diagonal:#{tick:s.walked}};
    #{state:s, poses:poses, crowds:crowds, camera:camera, sound:s.sound, checkpoint:checkpoint}
}

// Start the same shift again. The view stays where the player left it.
fn restart() {
    let turn = this.turn;
    let zoom = this.zoom;
    let arrivals = this.arrivals;
    let pool = this.pool;
    this = fresh(this.saves, this.record, this.level);
    this.arrivals = arrivals; this.pool = pool;
    this.turn = turn; this.zoom = zoom; this.ready = false; this.sound = "whistle";
}
