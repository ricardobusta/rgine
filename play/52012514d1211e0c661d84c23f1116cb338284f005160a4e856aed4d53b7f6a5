// Prism Rush: a run through three temples in first person. The engine moves the player
// and stops them at the walls. Everything else uses the cell map: bit c of rows[r] is set
// for a wall or a closed gate, and a cell is three metres wide. Each temple is a scene.

fn solid(x, z) {
    let c = (x / 3.0).floor().to_int(); let r = (z / 3.0).floor().to_int();
    c < 0 || r < 0 || r >= this.len() || ((this[r] >> c) & 1) == 1
}

// Distance along a flat ray to the first wall, or `most`.
fn wall_distance(x, z, dx, dz, most) {
    let c = (x / 3.0).floor().to_int(); let r = (z / 3.0).floor().to_int();
    let cs = 1; let rs = 1;
    let cn = 1e9; let rn = 1e9; let cd = 1e9; let rd = 1e9;
    if dx > 0.00001 { cd = 3.0 / dx; cn = ((c + 1).to_float() * 3.0 - x) / dx; }
    else if dx < -0.00001 { cs = -1; cd = -3.0 / dx; cn = (c.to_float() * 3.0 - x) / dx; }
    if dz > 0.00001 { rd = 3.0 / dz; rn = ((r + 1).to_float() * 3.0 - z) / dz; }
    else if dz < -0.00001 { rs = -1; rd = -3.0 / dz; rn = (r.to_float() * 3.0 - z) / dz; }
    loop {
        let at = 0.0;
        if cn < rn { at = cn; cn += cd; c += cs; } else { at = rn; rn += rd; r += rs; }
        if at > most { return most; }
        if c < 0 || r < 0 || r >= this.len() || ((this[r] >> c) & 1) == 1 { return at; }
    }
}

fn sees(x, z, a, b) {
    let dx = a - x; let dz = b - z;
    let far = max(0.01, (dx * dx + dz * dz).sqrt());
    this.wall_distance(x, z, dx / far, dz / far, far) >= far - 0.01
}

// Where a ray passes a ball: the distance, or -1.
fn hits(from, ray, x, y, z, size) {
    let a = x - from[0]; let b = y - from[1]; let c = z - from[2];
    let along = a * ray[0] + b * ray[1] + c * ray[2];
    if along < 0.0 || a * a + b * b + c * c - along * along > size * size { -1.0 } else { along }
}

fn prism_at(p, i, clock) {
    let t = clock.to_float() * 0.022 + i * 1.7;
    switch p[2] {
        1 => [p[0] + cos(t) * 1.15, 1.7, p[1] + sin(t) * 1.15],
        2 => [p[0], 1.9 + sin(t * 1.3) * 1.15, p[1]],
        _ => [p[0], 1.55 + sin(t * 2.0) * 0.08, p[1]],
    }
}

fn burst(at) { this.bursts.push([at[0], at[1], at[2], this.clock]); if this.bursts.len() > 6 { this.bursts.shift(); } }

fn throw_orb(x, y, z, dx, dy, dz) { if this.orbs.len() < 20 { this.orbs.push([x, y, z, dx, dy, dz]); } }

fn hurt() {
    if this.safe > 0 || this.done { return false; }
    this.life -= 1; this.safe = 60;
    if this.life <= 0 { this.lost = true; this.reason = "Out of hearts"; this.summary = "Step aside when a sentry glows red."; }
    true
}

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
        // The menu always opens the first temple. The next step goes on to the furthest one.
        s.elsewhere = s.at != e.data.index;
        let l = e.data.temple;
        s.aim = true; s.fixed = false;
        s.rows = l.rows; s.life = 5; s.safe = 0; s.wait = 0; s.kick = 0; s.stage = 0; s.open = 0;
        s.prisms = []; s.broken = 0;
        for p in l.prisms { s.prisms.push(true); }
        s.sentries = [];
        for p in l.sentries { s.sentries.push([2, 60, 0]); }
        s.hearts = [];
        for p in l.hearts { s.hearts.push(true); }
        s.orbs = []; s.bursts = []; s.great = 24; s.guards = [true, true, true]; s.fight = 0; s.flash = 0; s.shown = [];
        s.notice = l.name; s.noticeEnd = 120;
    }
    if e.phase != "step" { s.title = e.data.title; s.help = e.data.help; s.level = e.data.temple; }
    if e.phase == "step" && s.elsewhere { return #{state:#{saves:s.saves, at:s.at}, scene:s.scenes[s.at]}; }
    let away = s.leave(e.input);
    if away != () { return away; }
    let l = s.level;
    let from = e.aim.origin; let ray = e.aim.direction;
    let sound = ();
    let checkpoint = ();
    let active = #{};
    let now = s.clock.to_float();
    let boss = s.stage >= l.gates.len();
    let gx = l.great[0]; let gz = l.great[1];
    let gy = 1.95 + sin(now * 0.03) * 0.15;

    if e.phase == "step" { s.clock += 1; }
    if e.phase == "step" && !s.done {
        s.time += 1;
        s.safe = max(0, s.safe - 1); s.wait = max(0, s.wait - 1); s.kick = max(0, s.kick - 1); s.flash = max(0, s.flash - 1);
        let x = from[0]; let z = from[2];
        let fire = s.holding || "interact" in e.input.held || "interact" in e.input.actions;
        if fire && s.wait == 0 {
            s.wait = 11; s.kick = 8; sound = "zap";
            let flat = max(0.001, (ray[0] * ray[0] + ray[2] * ray[2]).sqrt());
            let reach = s.rows.wall_distance(x, z, ray[0] / flat, ray[2] / flat, 45.0) / flat;
            let what = ""; let which = 0; let at = [];
            for i in 0..l.prisms.len() {
                if !s.prisms[i] || l.prisms[i][3] > s.stage { continue; }
                let p = prism_at(l.prisms[i], i, s.clock);
                let far = hits(from, ray, p[0], p[1], p[2], 0.68);
                if far >= 0.0 && far < reach { reach = far; what = "prism"; which = i; at = p; }
            }
            for i in 0..l.sentries.len() {
                if s.sentries[i][0] <= 0 { continue; }
                let p = l.sentries[i];
                let far = hits(from, ray, p[0], 1.9, p[1], 0.85);
                if far >= 0.0 && far < reach { reach = far; what = "sentry"; which = i; at = [p[0], 1.9, p[1]]; }
            }
            if boss {
                let far = hits(from, ray, gx, gy, gz, 1.15);
                if far >= 0.0 && far < reach + 0.9 { reach = far; what = "great"; at = [from[0] + ray[0] * far, from[1] + ray[1] * far, from[2] + ray[2] * far]; }
                for i in 0..3 {
                    if !s.guards[i] { continue; }
                    let t = now * 0.024 + i * 2.0944;
                    let far = hits(from, ray, gx + cos(t) * 1.9, gy, gz + sin(t) * 1.9, 0.6);
                    if far >= 0.0 && far < reach + 0.9 { reach = far; what = "guard"; which = i; at = [gx + cos(t) * 1.9, gy, gz + sin(t) * 1.9]; }
                }
            }
            if what == "prism" { s.prisms[which] = false; s.broken += 1; s.burst(at); sound = "shatter"; }
            if what == "sentry" { s.sentries[which][0] -= 1; s.sentries[which][2] = 8; s.burst(at); sound = "splat"; if s.sentries[which][0] == 0 { sound = "boom"; } }
            if what == "guard" { s.guards[which] = false; s.burst(at); sound = "splat"; }
            if what == "great" {
                s.burst(at);
                if true in s.guards { if s.clock > s.noticeEnd { s.say("Break its three guards first"); } }
                else {
                    s.great -= 1; s.flash = 6; sound = "splat";
                    if s.great in [8, 16] { s.guards = [true, true, true]; s.say("The guards return"); }
                    if s.great == 0 {
                        for k in 0..5 { s.burst([gx + cos(k * 1.26) * 0.9, gy + sin(k * 2.0) * 0.9, gz + sin(k * 1.26) * 0.9]); }
                        s.orbs = []; checkpoint = s.win(s.time); sound = "awaken";
                        s.summary = "Time " + clock_text(s.time) + ", best " + clock_text(s.best);
                    }
                }
            }
        }

        // The gate opens when no prism is left in the rooms before it.
        if s.open > 0 {
            s.open += 1;
            if s.open == 28 {
                let g = l.gates[s.stage];
                active["lock-" + s.stage] = false;
                for cell in g.cells { s.rows[cell[1]] = s.rows[cell[1]] - (1 << cell[0]); }
                s.stage += 1; s.open = 0;
            }
        } else if s.stage < l.gates.len() {
            let left = 0;
            for i in 0..l.prisms.len() { if s.prisms[i] && l.prisms[i][3] <= s.stage { left += 1; } }
            if left == 0 { s.open = 1; sound = "door"; s.say("The gate opens"); }
        }

        for i in 0..l.sentries.len() {
            let foe = s.sentries[i];
            if foe[0] <= 0 || l.sentries[i][2] > s.stage { continue; }
            foe[2] = max(0, foe[2] - 1);
            let p = l.sentries[i];
            let dx = x - p[0]; let dz = z - p[1];
            let far = max(0.1, (dx * dx + dz * dz).sqrt());
            if foe[1] > 24 || far < 20.0 && s.rows.sees(p[0], p[1], x, z) { foe[1] -= 1; } else { foe[1] = max(foe[1], 25); }
            if foe[1] <= 0 {
                foe[1] = 105; sound = "shot";
                s.throw_orb(p[0] + dx / far * 0.7, 1.9, p[1] + dz / far * 0.7, dx / far * 0.12, (from[1] - 0.25 - 1.9) / far * 0.12, dz / far * 0.12);
            }
            s.sentries[i] = foe;
        }
        if boss && !s.won {
            let dx = x - gx; let dz = z - gz;
            let far = max(0.1, (dx * dx + dz * dz).sqrt());
            if s.fight > 0 || far < 9.0 && s.rows.sees(gx, gz, x, z) {
                if s.fight == 0 { s.say("The Great Prism wakes"); sound = "boom"; }
                s.fight += 1;
                let beat = if s.great <= 8 { 75 } else { 95 };
                if s.fight % beat == beat - 1 {
                    sound = "shot";
                    if s.fight / beat % 2 == 0 {
                        // Three at the player, with gaps to step into.
                        for k in [-0.32, 0.0, 0.32] {
                            let a = dx / far * cos(k) - dz / far * sin(k); let b = dx / far * sin(k) + dz / far * cos(k);
                            s.throw_orb(gx + a, gy, gz + b, a * 0.13, (from[1] - 0.25 - gy) / far * 0.13, b * 0.13);
                        }
                    } else {
                        for k in 0..8 { let a = k * 0.7854 + s.fight * 0.01; s.throw_orb(gx + cos(a), gy - 0.3, gz + sin(a), cos(a) * 0.09, -0.004, sin(a) * 0.09); }
                    }
                }
            }
        }

        let flying = [];
        for p in s.orbs {
            p[0] += p[3]; p[1] += p[4]; p[2] += p[5];
            let a = p[0] - x; let b = p[2] - z; let c = p[1] - from[1] + 0.35;
            if a * a + b * b < 0.3 && c.abs() < 0.95 { if s.hurt() { sound = "oops"; } }
            else if p[1] > 0.1 && !s.rows.solid(p[0], p[2]) { flying.push(p); }
        }
        s.orbs = flying;
        for i in 0..l.hearts.len() {
            let a = l.hearts[i][0] - x; let b = l.hearts[i][1] - z;
            if s.hearts[i] && s.life < 5 && a * a + b * b < 1.4 { s.hearts[i] = false; s.life += 1; sound = "light-sound"; }
        }
    }

    let poses = #{};
    let frames = #{};
    let turn = (s.clock * 2 % 360).to_float();
    for i in 0..l.prisms.len() {
        s.hidden["prism-" + i] = !s.prisms[i];
        if s.prisms[i] { let p = prism_at(l.prisms[i], i, s.clock); poses["prism-" + i] = [p[0], p[1], p[2], turn]; }
    }
    for i in 0..l.sentries.len() {
        let foe = s.sentries[i]; let p = l.sentries[i];
        s.hidden["sentry-" + i] = foe[0] <= 0 || foe[2] / 2 % 2 == 1;
        poses["sentry-" + i] = [p[0], 1.9 + sin(now * 0.05 + i) * 0.08, p[1], atan(from[0] - p[0], p[1] - from[2]).to_degrees()];
        frames["sentry-" + i] = if foe[1] < 24 { 1 } else { 0 };
    }
    for i in 0..l.gates.len() {
        let g = l.gates[i];
        let up = if i < s.stage { 1.0 } else if i == s.stage { s.open / 28.0 } else { 0.0 };
        poses["gate-" + i] = [g.at[0], -up * 4.3, g.at[1], g.yaw];
    }
    for i in 0..l.hearts.len() { s.hidden["heart-" + i] = !s.hearts[i]; poses["heart-" + i] = [l.hearts[i][0], 0.9 + sin(now * 0.05) * 0.08, l.hearts[i][1], turn]; }
    s.hidden.great = s.won || s.flash % 4 > 1;
    poses.great = [gx, gy, gz, turn * 0.5]; frames.great = if s.great > 16 { 0 } else if s.great > 8 { 1 } else { 2 };
    for i in 0..3 {
        let t = now * 0.024 + i * 2.0944;
        s.hidden["guard-" + i] = !s.guards[i] || s.won;
        poses["guard-" + i] = [gx + cos(t) * 1.9, gy, gz + sin(t) * 1.9, turn];
    }
    for i in 0..20 { s.hidden["orb-" + i] = i >= s.orbs.len(); if i < s.orbs.len() { let p = s.orbs[i]; poses["orb-" + i] = [p[0], p[1], p[2], turn * 5.0]; } }
    for i in 0..6 {
        let show = i < s.bursts.len() && s.clock - s.bursts[i][3] < 18;
        s.hidden["burst-" + i] = !show;
        if show { let p = s.bursts[i]; poses["burst-" + i] = [p[0], p[1], p[2], 0.0]; frames["burst-" + i] = (s.clock - p[3]) / 6; }
    }

    // Hold the wand in front of the view. It kicks back after a shot and sways in motion.
    let flat = max(0.01, (ray[0] * ray[0] + ray[2] * ray[2]).sqrt());
    let right = [-ray[2] / flat, ray[0] / flat];
    let up = [-ray[0] * ray[1] / flat, flat, -ray[2] * ray[1] / flat];
    let yaw = atan(ray[0], -ray[2]).to_degrees();
    let moves = e.input.movement[0].abs() + e.input.movement[1].abs() > 0.1;
    let sway = if moves { sin(now * 0.2) * 0.007 } else { 0.0 };
    let ahead = 0.42 - s.kick.to_float() * 0.007;
    let side = 0.15 + sway; let down = 0.13 + sway.abs();
    s.hidden.wand = s.done; s.hidden.spark = s.kick < 6;
    poses.wand = [from[0] + ray[0] * ahead + right[0] * side - up[0] * down, from[1] + ray[1] * ahead - up[1] * down, from[2] + ray[2] * ahead + right[1] * side - up[2] * down, yaw];
    poses.spark = [from[0] + ray[0] * 0.8 + right[0] * 0.2 - up[0] * 0.13, from[1] + ray[1] * 0.8 - up[1] * 0.13, from[2] + ray[2] * 0.8 + right[1] * 0.2 - up[2] * 0.13, yaw];

    s.goal = if boss { "Shatter the Great Prism" } else { "Break every prism to open the gate" };
    let left = 0; let all = 0;
    for i in 0..l.prisms.len() { if l.prisms[i][3] == s.stage { all += 1; if !s.prisms[i] { left += 1; } } }
    s.counter = (if boss { "Great Prism " + s.great } else { "Prisms " + left + " / " + all }) + " · " + clock_text(s.time);
    s.texts();
    #{state:s, poses:poses, frames:frames, active:active, sound:sound, checkpoint:checkpoint}
}
