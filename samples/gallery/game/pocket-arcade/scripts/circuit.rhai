// Pine Circuit: a race seen from above. The road is a closed line of points about 16
// pixels apart, drawn by source/circuit.py. Heading 0 points up and grows clockwise.

fn point(at) {
    let n = this.len();
    let i = at.floor().to_int(); let t = at - i;
    i = (i % n + n) % n;
    let a = this[i]; let b = this[(i + 1) % n];
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, b[0] - a[0], b[1] - a[1]]
}

// Position along the line near `i`, and the offset to the right of its middle.
fn along(x, y, i) {
    let n = this.len();
    let best = 1.0e9; let found = [i.to_float(), 0.0];
    for k in (i - 4)..(i + 5) {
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

fn dust(x, y) { this.puffs.push([x, y, this.clock]); if this.puffs.len() > 12 { this.puffs.shift(); } }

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
        s.press = false; s.drive = true; s.puffs = []; s.notice = l.name; s.noticeEnd = 60;
        // The grid starts behind the line. The player is last.
        let at = l.line.point(-7.0);
        s.x = at[0]; s.y = at[1]; s.along = -7.0; s.offset = 0.0; s.seg = -7;
        s.heading = atan(at[2], -at[3]); s.vx = 0.0; s.vy = 0.0; s.boost = 0; s.slip = 0; s.wait = 0; s.lap = 1; s.rank = 4;
        s.cars = [];
        for i in 0..3 { s.cars.push(#{along:-5.2 + i * 1.8, offset:[13.0, -13.0, 13.0][i], v:0.0, side:[13.0, -13.0, 4.0][i], x:0.0, y:0.0, heading:0.0, done:false}); }
        s.cx = s.x; s.cy = s.y;
    }
    if e.phase != "step" { s.title = e.data.title; s.goal = e.data.goal; s.help = e.data.help; s.car = e.data.car; }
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

    if step && race {
        if !s.done { s.time += 1; }
        let mx = e.input.movement[0]; let my = e.input.movement[1];
        let gas = s.holding || my > 0.35;
        let brake = my < -0.45;
        if s.done { gas = false; mx = 0.0; }
        let fx = sin(s.heading); let fy = -cos(s.heading);
        let ahead = s.vx * fx + s.vy * fy;
        let sideways = s.vy * fx - s.vx * fy;
        let off = s.offset.abs() > 32.0;
        s.boost = max(0, s.boost - 1); s.slip = max(0, s.slip - 1); s.wait = max(0, s.wait - 1);
        let top = if s.boost > 0 { 4.5 } else if off { 1.5 } else { 3.25 };
        if gas && ahead < top { ahead = min(top, ahead + if s.boost > 0 { 0.16 } else { 0.022 + 0.03 * (1.0 - ahead / 3.6) }); }
        else if brake { ahead = max(-0.9, ahead - 0.08); }
        else { ahead *= 0.987; }
        if ahead > top { ahead = max(top, ahead - if off { 0.1 } else { 0.03 }); }
        let speed = ahead.abs();
        s.heading += mx * 0.047 * min(1.0, speed / 1.3) * (if ahead < 0.0 { -1.0 } else { 1.0 }) * (if speed > 3.4 { 0.85 } else { 1.0 });
        sideways *= if s.slip > 0 { 0.985 } else { 0.87 };
        fx = sin(s.heading); fy = -cos(s.heading);
        s.vx = fx * ahead - fy * sideways; s.vy = fy * ahead + fx * sideways;
        s.x += s.vx; s.y += s.vy;
        if (off || sideways.abs() > 0.75) && speed > 1.0 && s.clock % 4 == 0 { s.dust(s.x - fx * 8.0, s.y - fy * 8.0); }

        // The trees are out of reach.
        let at = l.line.along(s.x, s.y, s.seg);
        if at[1].abs() > 50.0 {
            let p = l.line.point(at[0]);
            let size = (p[2] * p[2] + p[3] * p[3]).sqrt();
            let push = (at[1].abs() - 50.0) * if at[1] > 0.0 { 1.0 } else { -1.0 };
            s.x += p[3] / size * push; s.y -= p[2] / size * push;
            // Lose the speed towards the trees and turn along the road.
            let ux = p[2] / size; let uy = p[3] / size;
            let keep = s.vx * ux + s.vy * uy;
            s.vx = ux * keep; s.vy = uy * keep;
            let cross = sin(s.heading) * uy + cos(s.heading) * ux;
            s.heading += max(-0.03, min(0.03, cross * 0.2));
        }
        s.along = at[0]; s.offset = at[1]; s.seg = at[0].floor().to_int();
        for p in l.boosts { if (p[0] - s.x).abs() < 13.0 && (p[1] - s.y).abs() < 13.0 && s.boost < 30 { s.boost = 50; sound = "rev"; } }
        for p in l.puddles { if (p[0] - s.x).abs() < 12.0 && (p[1] - s.y).abs() < 9.0 && s.slip == 0 { s.slip = 45; sound = "splash"; } }

        // Rivals follow the road, brake for corners and swerve around other cars.
        for i in 0..3 {
            let r = s.cars[i];
            let k = ((r.along.floor().to_int()) % n + n) % n;
            let want = 3.2 * l.pace * (1.0 + 0.035 * i) * l.ease[k];
            // Stay close to the player, a little.
            let lead = r.along - s.along;
            want *= 1.0 - max(-0.05, min(0.08, lead * 0.0028));
            if r.along > l.laps * n { r.done = true; }
            if r.done { want = 0.8; }
            r.v += max(-0.09, min(0.036, want - r.v));
            r.along += r.v / 16.0;
            let side = sin(r.along * 0.09 + i * 2.1) * 15.0;
            let near = [[s.along, s.offset]];
            for j in 0..3 { if j != i { near.push([s.cars[j].along, s.cars[j].offset]); } }
            for o in near {
                let gap = o[0] - r.along;
                if gap > 0.0 && gap < 3.2 && (o[1] - r.offset).abs() < 15.0 { side = if o[1] > 0.0 { o[1] - 19.0 } else { o[1] + 19.0 }; }
            }
            r.offset += max(-0.55, min(0.55, (side - r.offset) * 0.06));
            s.cars[i] = r;
        }
    }
    for i in 0..3 {
        let r = s.cars[i];
        let p = l.line.point(r.along); let q = l.line.point(r.along + 1.0);
        let size = (p[2] * p[2] + p[3] * p[3]).sqrt();
        r.x = p[0] - p[3] / size * r.offset; r.y = p[1] + p[2] / size * r.offset;
        r.heading = atan(p[2] + q[2], -(p[3] + q[3]));
        // Two cars push each other apart.
        let dx = s.x - r.x; let dy = s.y - r.y;
        let far = max(0.1, (dx * dx + dy * dy).sqrt());
        if step && race && far < 15.0 {
            s.x += dx / far * (15.0 - far) * 0.6; s.y += dy / far * (15.0 - far) * 0.6;
            s.vx += dx / far * 0.35; s.vy += dy / far * 0.35;
            if s.along < r.along { s.vx *= 0.94; s.vy *= 0.94; } else { r.v *= 0.93; }
            if s.wait == 0 { s.wait = 25; sound = "skid"; }
        }
        s.cars[i] = r;
    }

    if !s.done {
        s.rank = 1;
        for r in s.cars { if r.along > s.along { s.rank += 1; } }
        let lap = max(1, min(l.laps, (s.along / n).floor().to_int() + 1));
        if lap > s.lap { s.lap = lap; s.say(if lap == l.laps { "Final lap!" } else { "Lap " + lap }); sound = "lap"; }
        if s.along >= (l.laps * n).to_float() {
            if s.rank == 1 { checkpoint = s.win(s.time); sound = "clear"; s.summary = "Time " + clock_text(s.time) + ", best " + clock_text(s.best); }
            else { s.lost = true; s.reason = "You came " + place(s.rank); s.summary = "Only the winner moves on. Use the arrows on the road."; sound = "oops"; }
        }
    }
    let best = s.best_score();
    s.counter = "Lap " + s.lap + " / " + l.laps + " · " + place(s.rank) + " · " + clock_text(s.time);
    s.goal = if best == () { "Finish first" } else { "Best " + clock_text(best) };

    let vw = e.viewport.width; let vh = e.viewport.height;
    s.cx += (s.x + s.vx * 16.0 - s.cx) * 0.12; s.cy += (s.y + s.vy * 16.0 - s.cy) * 0.12;
    let cx = max(0, min(1024 - vw, s.cx.to_int() - vw / 2));
    let cy = max(0, min(896 - vh, s.cy.to_int() - vh / 2 + if vh > 330 { 24 } else { 0 }));
    let draw = [[l.at[0] + cx, l.at[1] + cy, min(vw, 1024), min(vh, 896), 0, 0]];
    let ox = s.car[0]; let oy = s.car[1];
    for p in s.puffs { let age = s.clock - p[2]; if age < 24 { draw.push([ox + age / 8 * 16, oy + 96, 16, 16, p[0].to_int() - 8 - cx, p[1].to_int() - 8 - cy]); } }
    let all = [];
    for i in 0..3 { let r = s.cars[i]; all.push([r.x, r.y, r.heading, i + 1]); }
    all.push([s.x, s.y, s.heading, 0]);
    for c in all {
        let turn = ((c[2] * 5.09296 + 0.5).floor().to_int() % 32 + 32) % 32;
        draw.push([ox + turn * 24, oy + c[3] * 24, 24, 24, c[0].to_int() - 12 - cx, c[1].to_int() - 12 - cy]);
    }
    // A small map with one dot for each car.
    if vw > 210 {
        let mx = 6; let my = 44;
        draw.push([ox + s.at * 72, oy + 128, 72, 64, mx, my]);
        for c in all { draw.push([ox + 48 + c[3] * 8, oy + 96, 8, 8, mx + 4 + c[0].to_int() / 16 - 3, my + 4 + c[1].to_int() / 16 - 3]); }
    }
    if s.clock > 49 && s.clock < 250 {
        draw.push([ox + 96 + min(3, (s.clock - 50) / 50) * 64, oy + 96, 64, 24, vw / 2 - 32, vh / 4]);
    }
    s.texts();
    #{state:s, sprites:draw, sound:sound, checkpoint:checkpoint}
}
