// Ridge Rush: a race over hills. The road is a closed line of points [x, z, height]
// about 4 units apart, built by source/ridge.py. Heading 0 looks to -Z and grows clockwise.

fn point(at) {
    let n = this.len();
    let i = at.floor().to_int(); let t = at - i;
    i = (i % n + n) % n;
    let a = this[i]; let b = this[(i + 1) % n];
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, b[0] - a[0], b[1] - a[1], a[2] + (b[2] - a[2]) * t, b[2] - a[2]]
}

// Position along the line near `i`, and the offset to the right of its middle.
fn along(x, y, i) {
    let n = this.len();
    let best = 1.0e9; let found = [i.to_float(), 0.0];
    for k in (i - 3)..(i + 4) {
        let j = (k % n + n) % n;
        let a = this[j]; let b = this[(j + 1) % n];
        let wx = b[0] - a[0]; let wy = b[1] - a[1];
        let size = wx * wx + wy * wy;
        let dx = x - a[0]; let dy = y - a[1];
        let t = max(0.0, min(1.0, (dx * wx + dy * wy) / size));
        let ex = dx - t * wx; let ey = dy - t * wy;
        let far = ex * ex + ey * ey;
        if far < best { best = far; found = [k + t, (wx * dy - wy * dx) / size.sqrt()]; }
    }
    found
}

fn place(at) { switch at { 1 => "1st", 2 => "2nd", 3 => "3rd", _ => "4th" } }

fn dust(x, y, z) { this.puffs.push([x, y, z, this.clock]); if this.puffs.len() > 8 { this.puffs.shift(); } }

// The model that leans like the road.
fn lean(rise) { max(0, min(4, (rise * 8.2 + 2.5).floor().to_int())) }

// ---- Shared by all Retro games: levels, saves and the texts of the HUD ----

// Start the level in `s.at`, or the furthest one that the save has opened.
fn open(s, e) {
    let saves = if "saves" in s { s.saves } else { #{} };
    if !("arcade" in saves) { saves.arcade = #{version:2, completed:[]}; }
    let d = e.data;
    let levels = saves.arcade.get("levels");
    let reached = if levels == () { () } else { levels.get(d.mode) };
    reached = if reached == () { 0 } else { min(d.levels.len() - 1, reached) };
    let at = if "at" in s { max(0, min(s.at, reached)) } else { reached };
    #{saves:saves, at:at, reached:reached, count:d.levels.len(), mode:d.mode, title:d.title, goal:d.goal, help:d.help,
      level:d.levels[at], clock:0, time:0, hidden:#{}, scenes:d.get("scenes"), won:false, lost:false, done:false, over:0, reason:"Try again", summary:"",
      notice:d.levels[at].name, noticeEnd:150, counter:"", life:0, tapped:true, pressed:false, holding:false,
      key1:false, key2:false, key3:false, aim:false, fixed:true, press:true, drive:false}
}

// The scene to go to, or (). The games start over by entering their scene again.
// Also reads the one button of all games. A held touch button repeats its action
// every tick, so it has a name of its own and `s.pressed` keeps only the first.
fn leave(input) {
    let actions = input.actions;
    let touch = "touch_jump" in actions;
    this.pressed = "jump" in actions || touch && !this.tapped;
    this.holding = "jump" in input.held || this.pressed || touch;
    this.tapped = touch;
    if "Escape" in actions { return #{state:#{saves:this.saves}, scene:"menu"}; }
    let accept = "start" in actions || this.over > 30 && this.pressed;
    let at = this.at;
    if "level_prev" in actions && at > 0 { at -= 1; }
    else if "level_next" in actions && at < this.reached || this.won && accept && at + 1 < this.count { at += 1; }
    else if this.won && accept { return #{state:#{saves:this.saves}, scene:"menu"}; }
    else if !("restart" in actions || this.lost && accept) { return (); }
    #{state:#{saves:this.saves, at:at}, scene:if this.scenes == () { this.mode } else { this.scenes[at] }}
}

fn say(text) { this.notice = text; this.noticeEnd = this.clock + 130; }

// Open the next level and save. The last level completes the game in the menu.
// A lower score is better, and the best one of each level is kept.
fn win(score) {
    this.won = true;
    let record = this.saves.arcade;
    if !("levels" in record) { record.levels = #{}; }
    let reached = min(this.count - 1, this.at + 1);
    if this.reached < reached { this.reached = reached; }
    record.levels[this.mode] = this.reached;
    if this.at == this.count - 1 && !(this.mode in record.completed) { record.completed.push(this.mode); }
    if !("best" in record) { record.best = #{}; }
    let id = this.mode + "-" + this.at;
    let old = record.best.get(id);
    this.best = if old == () { score } else { min(old, score) };
    record.best[id] = this.best;
    this.saves.arcade = record;
    #{version:1, games:this.saves}
}

fn best_score() {
    let best = this.saves.arcade.get("best");
    if best == () { () } else { best.get(this.mode + "-" + this.at) }
}

fn clock_text(ticks) {
    let seconds = ticks / 60;
    let two = if seconds % 60 < 10 { ":0" } else { ":" };
    (seconds / 60).to_string() + two + (seconds % 60)
}

fn texts() {
    this.done = this.won || this.lost;
    this.playing = !this.done;
    if this.done { this.over += 1; }
    this.result = if this.won { "Stage clear!" } else { this.reason };
    this.more = this.won && this.at + 1 < this.count;
    this.levelText = if this.count == 1 { "" } else { (this.at + 1).to_string() + " / " + this.count };
    this.canPrev = this.at > 0;
    this.canNext = this.at < this.reached;
    this.message = this.clock < this.noticeEnd && !this.done;
    for i in 1..7 { this["life" + i] = i <= this.life; }
}

// ---- The game ----

fn update(s, e) {
    if e.phase == "enter" {
        s = open(s, e);
        let l = s.level;
        s.press = false; s.drive = true; s.puffs = []; s.noticeEnd = 60;
        // The grid starts behind the line. The player is last.
        let at = l.line.point(-3.6);
        s.x = at[0]; s.z = at[1]; s.y = at[4]; s.vy = 0.0; s.air = false; s.rise = at[5] / 4.0;
        s.along = -3.6; s.offset = 0.0; s.seg = -4; s.coins = 0; s.taken = #{};
        s.heading = atan(at[2], -at[3]); s.vx = 0.0; s.vz = 0.0; s.boost = 0; s.wait = 0; s.lap = 1; s.rank = 4; s.speed = 0.0;
        s.cars = [];
        for i in 0..3 { s.cars.push(#{along:-2.7 + i * 0.9, offset:[2.0, -2.0, 2.0][i], v:0.0, x:0.0, z:0.0}); }
        s.view = s.heading; s.cy = s.y;
    }
    if e.phase != "step" { s.title = e.data.title; s.goal = e.data.goal; s.help = e.data.help; }
    let away = s.leave(e.input);
    if away != () { return away; }
    let l = s.level;
    let n = l.line.len();
    let sound = ();
    let checkpoint = ();
    let step = e.phase == "step";
    if step { s.clock += 1; }
    let race = s.clock > 200;
    if step && s.clock in [50, 100, 150] { sound = "count-in"; }
    if step && s.clock == 201 { sound = "race-start"; }
    let poses = #{}; let frames = #{track:s.at};

    if step && race {
        if !s.done { s.time += 1; }
        let mx = e.input.movement[0]; let my = e.input.movement[1];
        let gas = s.holding || my > 0.35;
        let brake = my < -0.45;
        if s.done { gas = false; mx = 0.0; }
        let fx = sin(s.heading); let fz = -cos(s.heading);
        let ahead = s.vx * fx + s.vz * fz;
        let sideways = s.vz * fx - s.vx * fz;
        let off = s.offset.abs() > 4.5 && !s.air;
        s.boost = max(0, s.boost - 1); s.wait = max(0, s.wait - 1);
        // Every coin adds a little speed.
        let top = if s.boost > 0 { 0.8 } else if off { 0.26 } else { 0.54 + s.coins * 0.006 };
        if !s.air {
            if gas && ahead < top { ahead = min(top, ahead + if s.boost > 0 { 0.03 } else { 0.0075 * (1.15 - ahead / 0.62) }); }
            else if brake { ahead = max(-0.16, ahead - 0.014); }
            else { ahead *= 0.988; }
            if ahead > top { ahead = max(top, ahead - if off { 0.018 } else { 0.005 }); }
        }
        let speed = ahead.abs();
        s.heading += mx * 0.0335 * min(1.0, speed / 0.22) * (if ahead < 0.0 { -1.0 } else { 1.0 }) * (if s.air { 0.35 } else { 1.0 });
        if !s.air { sideways *= 0.86; }
        fx = sin(s.heading); fz = -cos(s.heading);
        s.vx = fx * ahead - fz * sideways; s.vz = fz * ahead + fx * sideways;
        s.x += s.vx; s.z += s.vz; s.speed = ahead;

        let at = l.line.along(s.x, s.z, s.seg);
        let p = l.line.point(at[0]);
        let size = (p[2] * p[2] + p[3] * p[3]).sqrt();
        if at[1].abs() > 8.4 {
            // The banks turn the car back along the road.
            let push = (at[1].abs() - 8.4) * if at[1] > 0.0 { 1.0 } else { -1.0 };
            let ux = p[2] / size; let uz = p[3] / size;
            s.x += uz * push; s.z -= ux * push;
            let keep = s.vx * ux + s.vz * uz;
            s.vx = ux * keep; s.vz = uz * keep;
            let cross = sin(s.heading) * uz + cos(s.heading) * ux;
            s.heading += max(-0.03, min(0.03, cross * 0.2));
        }
        s.along = at[0]; s.offset = at[1]; s.seg = at[0].floor().to_int();
        // Follow the ground, or fly where it drops away faster than gravity pulls.
        let ground = p[4] - max(0.0, s.offset.abs() - 4.2) * 0.2;
        if s.air {
            s.vy -= 0.012; s.y += s.vy;
            if s.y <= ground { s.air = false; if s.vy < -0.16 { sound = "suspension"; for k in 0..3 { s.dust(s.x + (k - 1) * 0.7, ground, s.z); } } s.y = ground; s.vy = 0.0; }
        } else {
            let climb = ground - s.y;
            if climb < s.vy - 0.02 && speed > 0.3 && s.vy > 0.02 { s.air = true; s.vy = s.vy * 1.25 + 0.03; s.y += s.vy; }
            else { s.vy = climb; s.y = ground; }
        }
        let road = p[5] / size;
        s.rise += ((if s.air { max(-0.25, min(0.25, s.vy * 1.6)) } else { road }) - s.rise) * 0.2;
        if (off || sideways.abs() > 0.13) && speed > 0.12 && !s.air && s.clock % 5 == 0 { s.dust(s.x - fx, s.y, s.z - fz); }
        let part = ((s.along % n) + n) % n;
        for b in l.boosts { if (part - b[0]).abs() < 0.6 && (s.offset - b[1]).abs() < 2.1 && !s.air && s.boost < 40 { s.boost = 60; sound = "rev"; } }
        for i in 0..l.coins.len() {
            let c = l.coins[i];
            if (part - c[0]).abs() < 0.4 && (s.offset - c[1]).abs() < 1.3 && s.taken.get(i.to_string()) != s.lap {
                s.taken[i.to_string()] = s.lap; s.coins = min(10, s.coins + 1); sound = "coin-sound";
            }
        }

        // Rivals follow the road, brake for corners and swerve around other cars.
        for i in 0..3 {
            let r = s.cars[i];
            let k = ((r.along.floor().to_int()) % n + n) % n;
            let want = 0.55 * l.pace * (1.0 + 0.035 * i) * l.ease[k];
            let lead = r.along - s.along;
            want *= 1.0 - max(-0.05, min(0.08, lead * 0.003));
            if r.along > l.laps * n { want = 0.14; }
            r.v += max(-0.015, min(0.0062, want - r.v));
            r.along += r.v / 4.0;
            let side = sin(r.along * 0.09 + i * 2.1) * 2.3;
            let near = [[s.along, s.offset]];
            for j in 0..3 { if j != i { near.push([s.cars[j].along, s.cars[j].offset]); } }
            for o in near {
                let gap = o[0] - r.along;
                if gap > 0.0 && gap < 2.2 && (o[1] - r.offset).abs() < 2.0 { side = if o[1] > 0.0 { o[1] - 2.7 } else { o[1] + 2.7 }; }
            }
            r.offset += max(-0.08, min(0.08, (side - r.offset) * 0.05));
            s.cars[i] = r;
        }
    }
    for i in 0..3 {
        let r = s.cars[i];
        let p = l.line.point(r.along); let q = l.line.point(r.along + 1.0);
        let size = (p[2] * p[2] + p[3] * p[3]).sqrt();
        r.x = p[0] - p[3] / size * r.offset; r.z = p[1] + p[2] / size * r.offset;
        let dx = s.x - r.x; let dz = s.z - r.z;
        let far = max(0.05, (dx * dx + dz * dz).sqrt());
        if step && race && far < 1.75 && (s.y - p[4]).abs() < 1.2 {
            s.x += dx / far * (1.75 - far) * 0.6; s.z += dz / far * (1.75 - far) * 0.6;
            s.vx += dx / far * 0.05; s.vz += dz / far * 0.05;
            if s.along < r.along { s.vx *= 0.94; s.vz *= 0.94; } else { r.v *= 0.93; }
            if s.wait == 0 { s.wait = 25; sound = "skid"; }
        }
        s.cars[i] = r;
        poses["rival-" + i] = [r.x, p[4], r.z, atan(p[2] + q[2], -(p[3] + q[3])) * 57.29578];
        frames["rival-" + i] = lean(p[5] / size);
        poses["shade-" + (i + 1)] = [r.x, p[4] + 0.05, r.z, 0.0];
    }

    if !s.done {
        s.rank = 1;
        for r in s.cars { if r.along > s.along { s.rank += 1; } }
        let lap = max(1, min(l.laps, (s.along / n).floor().to_int() + 1));
        if lap > s.lap { s.lap = lap; s.say(if lap == l.laps { "Final lap!" } else { "Lap " + lap }); sound = "lap"; }
        if s.along >= (l.laps * n).to_float() {
            if s.rank == 1 { checkpoint = s.win(s.time); sound = "clear"; s.summary = "Time " + clock_text(s.time) + ", best " + clock_text(s.best); }
            else { s.lost = true; s.reason = "You came " + place(s.rank); s.summary = "Only the winner moves on. Coins make your car faster."; sound = "oops"; }
        }
    }
    let best = s.best_score();
    s.counter = "Lap " + s.lap + " / " + l.laps + " · " + place(s.rank) + " · Coins " + s.coins + " · " + clock_text(s.time);
    s.goal = if best == () { "Finish first" } else { "Best " + clock_text(best) };

    // The camera follows behind and looks around when the race is over.
    let turn = s.heading - s.view;
    s.view += turn * 0.11 + if s.done { 0.012 } else { 0.0 };
    s.cy += (s.y - s.cy) * 0.16;
    let back = 5.6 + s.speed * 2.2;
    let camera = [s.x - sin(s.view) * back, s.cy + 2.7, s.z + cos(s.view) * back, s.view * 57.29578, -12.0 + s.rise * 14.0];

    poses.hero = [s.x, s.y, s.z, s.heading * 57.29578]; frames.hero = lean(s.rise);
    let below = l.line.point(s.along)[4];
    poses["shade-0"] = [s.x, below + 0.06, s.z, 0.0];
    let part = ((s.along % n) + n) % n;
    let slot = 0;
    for i in 0..l.coins.len() {
        let c = l.coins[i];
        let ahead = c[0] - part; if ahead < -4.0 { ahead += n; }
        if slot < 10 && ahead > -2.0 && ahead < 26.0 && s.taken.get(i.to_string()) != s.lap {
            let p = l.line.point(c[0]); let size = (p[2] * p[2] + p[3] * p[3]).sqrt();
            poses["coin-" + slot] = [p[0] - p[3] / size * c[1], p[4] + 0.1, p[1] + p[2] / size * c[1], (s.clock * 4 + i * 20 + 0.0) % 360.0];
            s.hidden["coin-" + slot] = false; slot += 1;
        }
    }
    for i in slot..10 { s.hidden["coin-" + i] = true; }
    for i in 0..8 {
        let show = i < s.puffs.len() && s.clock - s.puffs[i][3] < 21;
        s.hidden["dust-" + i] = !show;
        if show { let p = s.puffs[i]; let age = s.clock - p[3]; poses["dust-" + i] = [p[0], p[1] + age * 0.025, p[2], 0.0]; frames["dust-" + i] = age / 7; }
    }

    let vw = e.viewport.width; let vh = e.viewport.height;
    let draw = [];
    if vw > 210 {
        let mx = 6; let my = 44;
        draw.push([s.at * 72, 32, 72, 64, mx, my]);
        let all = [];
        for i in 0..3 { all.push([s.cars[i].x, s.cars[i].z, i + 1]); }
        all.push([s.x, s.z, 0]);
        for c in all { draw.push([48 + c[2] * 8, 0, 8, 8, mx + 5 + ((c[0] + 144.0) / 4.6).to_int() - 3, my + 5 + ((c[1] + 144.0) / 5.2).to_int() - 3]); }
    }
    if s.clock > 49 && s.clock < 250 { draw.push([96 + min(3, (s.clock - 50) / 50) * 64, 0, 64, 24, vw / 2 - 32, vh / 4]); }
    s.texts();
    #{state:s, poses:poses, frames:frames, camera:camera, sprites:draw, sound:sound, checkpoint:checkpoint}
}
