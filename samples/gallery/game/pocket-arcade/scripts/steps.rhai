// Sky Steps: climb a tower on pads that circle it. The game runs in tower space: `p` is
// the place along a circle of radius 5, `r` the distance from the axis and `y` the height.
// Each tower is a scene from source/steps.py. A pad is [p, height, half length, kind, swing].
// Kinds: 0 stone, 1 moving, 2 crumbling, 3 spring, 4 checkpoint, 5 the door, 6 blinking.

fn spot(p, r, y) { [sin(p / 5.0) * r, y, cos(p / 5.0) * r, -(p) * 11.459156] }

fn pad_place(pad, i, clock) { if pad[3] == 1 { pad[0] + sin(clock * 0.03 + i) * pad[4] } else { pad[0] } }

// Blinking pads are solid for two of three beats.
fn there(pad, i, clock, since) {
    if pad[3] == 6 { return (clock + i * 47) % 210 < 140; }
    since == () || clock - since < 28
}

fn dust(p, r, y) { this.puffs.push([p, r, y, this.clock]); if this.puffs.len() > 4 { this.puffs.shift(); } }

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
        // The menu always opens the first tower. The next step goes on to the furthest one.
        s.elsewhere = s.at != e.data.index;
        let l = e.data.tower;
        s.level = l;
        s.p = 0.0; s.r = 5.0; s.y = 0.0; s.vp = 0.0; s.vr = 0.0; s.vy = 0.0; s.ground = true; s.on = 0;
        s.air = 0; s.buffer = 0; s.jumping = false; s.face = 90.0; s.stride = 0; s.life = 3; s.safe = 0; s.home = 0;
        s.falls = #{}; s.flags = #{}; s.gems = l.gems; s.got = 0; s.puffs = []; s.view = 0.0; s.cy = 0.0; s.bounce = -99;
        s.notice = l.name; s.noticeEnd = 110;
    }
    if e.phase != "step" { s.title = e.data.title; s.goal = e.data.goal; s.help = e.data.help; }
    if e.phase == "step" && s.elsewhere { return #{state:#{saves:s.saves, at:s.at}, scene:s.scenes[s.at]}; }
    let away = s.leave(e.input);
    if away != () { return away; }
    let l = s.level;
    let sound = ();
    let checkpoint = ();
    if e.phase == "step" { s.clock += 1; }
    if e.phase == "step" && !s.done {
        s.time += 1;
        s.safe = max(0, s.safe - 1);
        let mx = e.input.movement[0]; let my = e.input.movement[1];
        let size = (mx * mx + my * my).sqrt();
        if size > 1.0 { mx /= size; my /= size; }
        let grip = if s.ground { 0.22 } else { 0.1 };
        s.vp += (mx * 0.085 - s.vp) * grip; s.vr += (-my * 0.07 - s.vr) * grip;
        if size > 0.2 { s.face = atan(mx, my) * 57.29578; if s.ground { s.stride += 1; } }
        // A jump counts just before landing and just after an edge. Holding it goes higher.
        s.buffer = if s.pressed { 8 } else { max(0, s.buffer - 1) };
        s.air = if s.ground { 0 } else { s.air + 1 };
        if s.buffer > 0 && s.air < 8 && !s.jumping {
            s.vy = 0.245; s.buffer = 0; s.jumping = true; s.ground = false; sound = "hop"; s.dust(s.p, s.r, s.y);
        }
        if s.jumping && s.vy > 0.09 && !s.holding { s.vy = 0.09; }
        if s.ground && s.on >= 0 && l.pads[s.on][3] == 1 { s.p += pad_place(l.pads[s.on], s.on, s.clock) - pad_place(l.pads[s.on], s.on, s.clock - 1); }
        s.p += s.vp * 5.0 / max(3.9, s.r); s.r = max(3.7, min(6.6, s.r + s.vr));
        let was = s.y;
        s.vy = max(-0.42, s.vy - 0.0125); s.y += s.vy;
        let landed = -1;
        if s.vy <= 0.0 && s.r > 3.7 && s.r < 6.3 {
            for i in 0..l.pads.len() {
                let pad = l.pads[i];
                if s.y > pad[1] || was < pad[1] - 0.02 { continue; }
                if (s.p - pad_place(pad, i, s.clock)).abs() < pad[2] + 0.18 && there(pad, i, s.clock, s.falls.get(i.to_string())) { landed = i; }
            }
        }
        if landed >= 0 {
            let pad = l.pads[landed]; let id = landed.to_string();
            if !s.ground && s.vy < -0.2 { s.dust(s.p, s.r, pad[1]); sound = "wood"; }
            s.y = pad[1]; s.vy = 0.0; s.ground = true; s.jumping = false; s.on = landed;
            if pad[3] == 3 && (s.p - pad[0]).abs() < 0.75 { s.vy = 0.385; s.ground = false; s.air = 9; s.bounce = s.clock; sound = "boing"; }
            if pad[3] == 2 && s.falls.get(id) == () { s.falls[id] = s.clock; sound = "crumble"; }
            if pad[3] == 4 && landed > s.home { s.home = landed; s.flags[id] = true; s.life = min(3, s.life + 1); s.say("Checkpoint"); sound = "light-sound"; }
            if pad[3] == 5 {
                checkpoint = s.win(s.time); sound = "clear";
                s.summary = "Time " + clock_text(s.time) + ", best " + clock_text(s.best) + " · Gems " + s.got + " / " + (s.got + s.gems.len());
            }
        } else { s.ground = false; }
        // Crumbled pads grow back.
        for id in s.falls.keys() { if s.clock - s.falls[id] > 200 { s.falls.remove(id); } }
        for i in 0..s.gems.len() {
            let g = s.gems[i];
            if (g[0] - s.p).abs() < 0.8 && (g[1] - s.y - 0.5).abs() < 0.95 { s.gems.remove(i); s.got += 1; sound = "coin-sound"; break; }
        }
        for b in l.birds {
            let p = b[0] + sin(s.clock * b[3]) * b[2];
            if s.safe == 0 && (p - s.p).abs() < 0.62 && (s.y + 0.55 - b[1]).abs() < 0.75 && (s.r - 5.0).abs() < 0.9 {
                s.life -= 1; s.safe = 80; s.vp = if s.p < p { -0.13 } else { 0.13 }; s.vy = 0.14; s.ground = false; s.jumping = true; sound = "oops";
            }
        }
        if s.y < l.pads[s.home][1] - 7.0 || s.y < l.pads[max(0, s.on)][1] - 9.0 {
            s.life -= 1; s.safe = 60; sound = "oops";
            if s.life > 0 { s.p = l.pads[s.home][0]; s.r = 5.0; s.y = l.pads[s.home][1]; s.vy = 0.0; s.vp = 0.0; s.vr = 0.0; s.on = s.home; s.ground = true; s.jumping = false; }
        }
        if s.life <= 0 { s.lost = true; s.reason = "Out of hearts"; s.summary = "You reached " + max(0, (s.y * 100.0 / l.pads[l.pads.len() - 1][1]).to_int()) + "% of the way."; }
    }

    let poses = #{}; let frames = #{};
    for i in 0..l.pads.len() {
        let pad = l.pads[i];
        if pad[3] == 4 {
            let at = spot(pad[0] + pad[2] - 0.35, 4.2, pad[1]);
            poses["flag-" + i] = at; frames["flag-" + i] = if i <= s.home { 1 } else { 0 };
        }
        if !(pad[3] in [1, 2, 6]) { continue; }
        let since = s.falls.get(i.to_string());
        let age = if since == () { 0 } else { s.clock - since };
        let drop = if age > 28 { (age - 28) * (age - 28) * 0.006 } else if age > 0 { sin(age * 1.5) * 0.04 } else { 0.0 };
        let show = if pad[3] == 6 { let t = (s.clock + i * 47) % 210; t < 110 || t < 140 && t / 4 % 2 == 0 } else { age < 90 };
        s.hidden["pad-" + i] = !show;
        poses["pad-" + i] = [0.0, pad[1] - drop, 0.0, -(pad_place(pad, i, s.clock)) * 11.459156];
    }
    for i in 0..l.gems.len() {
        s.hidden["gem-" + i] = i >= s.gems.len();
        if i < s.gems.len() { let g = s.gems[i]; let at = spot(g[0], 5.0, g[1] + sin(s.clock * 0.06 + i) * 0.1); at[3] = (s.clock * 3 % 360).to_float(); poses["gem-" + i] = at; }
    }
    for i in 0..l.birds.len() {
        let b = l.birds[i];
        let at = spot(b[0] + sin(s.clock * b[3]) * b[2], 5.0, b[1]);
        at[3] += if cos(s.clock * b[3]) > 0.0 { 90.0 } else { -90.0 };
        poses["bird-" + i] = at; frames["bird-" + i] = s.clock / 9 % 2;
    }
    let at = spot(s.p, s.r, s.y);
    let base = at[3];
    at[3] = base + s.face;
    poses.hero = at;
    s.hidden.hero = s.safe / 4 % 2 == 1 && !s.done;
    let moves = s.vp.abs() + s.vr.abs() > 0.02;
    frames.hero = if s.won { if s.clock / 12 % 2 == 0 { 5 } else { 0 } } else if !s.ground { if s.vy > 0.0 { 5 } else { 6 } } else if moves { 1 + s.stride / 5 % 4 } else { 0 };
    // The shadow shows where the fox would land.
    let below = -1000.0;
    if s.r < 6.2 { for i in 0..l.pads.len() { let pad = l.pads[i]; if pad[1] <= s.y + 0.01 && pad[1] > below && (s.p - pad_place(pad, i, s.clock)).abs() < pad[2] + 0.1 && there(pad, i, s.clock, s.falls.get(i.to_string())) { below = pad[1]; } } }
    s.hidden.shade = below < -900.0;
    let under = spot(s.p, s.r, below + 0.03); poses.shade = under;
    for i in 0..4 {
        let show = i < s.puffs.len() && s.clock - s.puffs[i][3] < 18;
        s.hidden["dust-" + i] = !show;
        if show { let q = s.puffs[i]; poses["dust-" + i] = spot(q[0], q[1], q[2]); frames["dust-" + i] = (s.clock - q[3]) / 6; }
    }

    s.view += (s.p + 1.3 + s.vp * 14.0 - s.view) * 0.09;
    s.cy += (s.y - s.cy) * if s.y < s.cy { 0.16 } else { 0.07 };
    let eye = spot(s.view, 13.4, s.cy + 3.8);
    let camera = [eye[0], eye[1], eye[2], -(s.view) * 11.459156, -13.0];
    s.counter = "Gems " + s.got + " · " + max(0, (s.y * 100.0 / l.pads[l.pads.len() - 1][1]).to_int()) + "% · " + clock_text(s.time);
    s.texts();
    #{state:s, poses:poses, frames:frames, camera:camera, sound:sound, checkpoint:checkpoint}
}
