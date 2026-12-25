// Grove Quest: a sword adventure in three chapters. source/grove.py builds each one from a
// text map. A cell is two metres wide, and bit c of rows[r] is set where nobody can walk.
// `high` marks the cells that stop spores too.

fn blocked(x, z) {
    let c = (x / 2.0).floor().to_int(); let r = (z / 2.0).floor().to_int();
    c < 0 || r < 0 || r >= this.len() || ((this[r] >> c) & 1) == 1
}

fn fits(x, z, w) { !(this.blocked(x - w, z - w) || this.blocked(x + w, z - w) || this.blocked(x - w, z + w) || this.blocked(x + w, z + w)) }

fn near(x, z, a, b, reach) { (x - a) * (x - a) + (z - b) * (z - b) < reach * reach }

fn roll(most) {
    this.dice = (this.dice * 1103515245 + 12345) % 2147483648;
    this.dice / 65536 % most
}

// health, speed, sight, radius, damage, experience
fn foe_kind(kind) {
    switch kind {
        "slime" => [40, 0.062, 8.5, 0.55, 11, 10],
        "red" => [80, 0.085, 10.0, 0.6, 15, 18],
        "thrower" => [45, 0.0, 11.0, 0.6, 13, 16],
        "guard" => [230, 0.08, 10.0, 0.95, 20, 45],
        _ => [900, 0.09, 16.0, 1.75, 26, 0],
    }
}

fn dust(x, y, z) { this.puffs.push([x, y, z, this.clock]); if this.puffs.len() > 6 { this.puffs.shift(); } }

fn seed(x, z, dx, dz) { if this.seeds.len() < 10 { this.seeds.push([x, z, dx, dz, 0]); } }

fn hurt(amount, x, z) {
    if this.safe > 0 || this.done { return false; }
    this.health -= max(3, amount - this.rank);
    this.safe = 50;
    let far = max(0.1, ((this.x - x) * (this.x - x) + (this.z - z) * (this.z - z)).sqrt());
    this.push = [(this.x - x) / far * 0.2, (this.z - z) / far * 0.2];
    true
}

fn need(level) {
    for i in 0..level.gates.len() {
        if !this.gates[i] { continue; }
        for k in level.gates[i].needs { if !this["key" + k] { return if level.gates[i].needs.len() > 1 { "Two blue guardians hold the keys of the great gate" } else { "Find the blue guardian and take its key" }; } }
        return "Open the gate";
    }
    if this.king { "Defeat the Slime King" } else { "Go through the golden arch" }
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
        // The menu always opens the first chapter. The next step goes on to the furthest one.
        s.elsewhere = s.at != e.data.index;
        let l = e.data.land;
        s.level = l; s.rows = l.rows; s.high = l.high; s.level.remove("rows"); s.level.remove("high");
        s.x = l.start[0]; s.z = l.start[1]; s.face = 0.0; s.push = [0.0, 0.0]; s.home = l.start; s.stride = 0;
        // A later chapter starts with the strength of the ones before.
        s.rank = 1 + s.at * 2; s.most = 60 + s.rank * 14; s.health = s.most; s.xp = 0; s.goalXp = 40 + s.rank * 16;
        s.safe = 0; s.swing = 0; s.hit = []; s.combo = 0; s.rest = 0; s.glow = 0;
        s.gates = []; for g in l.gates { s.gates.push(true); }
        s.chests = []; for g in l.chests { s.chests.push(false); }
        s.gems = []; for g in l.gems { s.gems.push(true); }
        s.hearts = []; for g in l.hearts { s.hearts.push(true); }
        s.foes = []; s.king = false; s.awake = false; s.got = 0; s.shrine = -1;
        for f in l.foes {
            if f.kind == "king" { s.king = true; }
            s.foes.push(#{kind:f.kind, x:f.at[0], z:f.at[1], home:f.at, hp:foe_kind(f.kind)[0], key:f.key, wait:30, stun:0, dx:0.0, dz:0.0, yaw:180.0, y:0.0, dead:false});
        }
        s.seeds = []; s.puffs = []; s.drops = []; s.keyAt = []; s.dice = 91;
        s.cx = s.x; s.cz = s.z; s.notice = l.name; s.noticeEnd = 110;
    }
    if e.phase != "step" { s.title = e.data.title; s.help = e.data.help; }
    if e.phase == "step" && s.elsewhere { return #{state:#{saves:s.saves, at:s.at}, scene:s.scenes[s.at]}; }
    let away = s.leave(e.input);
    if away != () { return away; }
    let l = s.level;
    let sound = ();
    let checkpoint = ();
    if e.phase == "step" { s.clock += 1; }
    if e.phase == "step" && !s.done {
        s.time += 1;
        s.safe = max(0, s.safe - 1); s.swing = max(0, s.swing - 1); s.rest = max(0, s.rest - 1); s.glow = max(0, s.glow - 1);
        let mx = e.input.movement[0]; let mz = -e.input.movement[1];
        let size = (mx * mx + mz * mz).to_float().sqrt();
        if size > 1.0 { mx /= size; mz /= size; }
        if size > 0.2 && s.swing < 6 { s.face = atan(mx, -mz); s.stride += 1; }
        let pace = if s.swing > 5 { 0.03 } else { 0.1 };
        let vx = mx * pace + s.push[0]; let vz = mz * pace + s.push[1];
        s.push = [s.push[0] * 0.82, s.push[1] * 0.82];
        if s.rows.fits(s.x + vx, s.z, 0.34) { s.x += vx; }
        if s.rows.fits(s.x, s.z + vz, 0.34) { s.z += vz; }

        // Three strokes in a row end with a spin that reaches all around.
        if s.pressed && s.swing < 5 {
            s.combo = if s.rest > 0 { (s.combo + 1) % 3 } else { 0 };
            s.swing = if s.combo == 2 { 22 } else { 15 }; s.rest = 34; s.hit = []; sound = if s.combo == 2 { "spin" } else { "swing" };
            // Turn to the closest foe in front.
            let best = 2.6; let turn = ();
            for f in s.foes {
                if f.dead { continue; }
                let dx = f.x - s.x; let dz = f.z - s.z; let far = (dx * dx + dz * dz).sqrt();
                if far < best && dx * sin(s.face) - dz * cos(s.face) > -0.3 * far { best = far; turn = atan(dx, -dz); }
            }
            if turn != () { s.face = turn; }
            s.push = [sin(s.face) * 0.1, -cos(s.face) * 0.1];
        }
        let strength = 13 + s.rank * 3;
        let left = 0;
        let calls = [];
        for i in 0..s.foes.len() {
            let f = s.foes[i];
            if f.dead { continue; }
            let kind = foe_kind(f.kind);
            let dx = s.x - f.x; let dz = s.z - f.z;
            let far = max(0.05, (dx * dx + dz * dz).sqrt());
            let boss = f.kind == "king";
            if far > 22.0 && !boss { continue; }
            f.stun = max(0, f.stun - 1); f.wait -= 1;
            let sees = far < kind[2] && (boss || near(f.x, f.z, f.home[0], f.home[1], 9.0));
            if f.stun > 0 { }
            else if boss {
                if !s.awake { if far < 9.0 && !(true in s.gates) { s.awake = true; s.say("The Slime King!"); sound = "boom"; f.wait = 70; } }
                else {
                    // It rests, leaps at the fox and throws spores where it lands.
                    if f.wait == 0 { f.dx = dx / 42.0; f.dz = dz / 42.0; }
                    if f.wait < 0 { f.y = -f.wait * (42 + f.wait) / 130.0; }
                    if f.wait <= -42 {
                        f.y = 0.0; f.dx = 0.0; f.dz = 0.0; f.wait = if f.hp < 350 { 32 } else { 58 }; sound = "boom";
                        for k in 0..4 { s.dust(f.x + sin(k * 1.57) * 1.5, 0.1, f.z + cos(k * 1.57) * 1.5); }
                        let rays = if f.hp < 600 { 8 } else { 6 };
                        for k in 0..rays { let a = k * 6.2832 / rays + s.clock * 0.01; s.seed(f.x + sin(a), f.z + cos(a), sin(a) * 0.09, cos(a) * 0.09); }
                    }
                }
                f.yaw = atan(dx, -dz) * 57.29578;
            } else if f.kind == "thrower" {
                if sees { f.yaw = atan(dx, -dz) * 57.29578; if f.wait <= 0 { f.wait = 90; s.seed(f.x + dx / far * 0.6, f.z + dz / far * 0.6, dx / far * 0.105, dz / far * 0.105); sound = "shot"; } }
            } else if sees {
                // Hop towards the fox, and rest between two hops.
                if f.wait <= 0 { f.wait = if f.kind == "guard" { 46 } else { 38 }; f.dx = dx / far * kind[1]; f.dz = dz / far * kind[1]; if f.kind == "guard" { f.dx *= 1.3; f.dz *= 1.3; } f.yaw = atan(dx, -dz) * 57.29578; }
            } else if f.wait <= 0 {
                f.wait = 60 + s.roll(60);
                let a = s.roll(63) / 10.0;
                if near(f.x, f.z, f.home[0], f.home[1], 2.0) { f.dx = sin(a) * 0.03; f.dz = cos(a) * 0.03; } else { f.dx = (f.home[0] - f.x) * 0.012; f.dz = (f.home[1] - f.z) * 0.012; }
                f.yaw = atan(f.dx, -f.dz) * 57.29578;
            }
            let flies = false;
            if !boss {
                let t = if f.kind == "guard" { f.wait - 20 } else { f.wait - 12 };
                if t < 0 || f.kind == "thrower" { f.y = 0.0; if f.stun == 0 { f.dx = 0.0; f.dz = 0.0; } } else { f.y = max(0.0, sin(min(26.0, t.to_float()) / 26.0 * 3.14) * 0.42); }
            } else { flies = f.y > 1.3; }
            let half = if boss { 0.9 } else { 0.4 };
            if s.rows.fits(f.x + f.dx, f.z, half) { f.x += f.dx; }
            if s.rows.fits(f.x, f.z + f.dz, half) { f.z += f.dz; }

            let reach = kind[3] + if s.combo == 2 { 1.55 } else { 1.35 };
            let ahead = (-dx * sin(s.face) + dz * cos(s.face)) / far;
            if s.swing > 4 && s.swing < 14 + s.combo * 4 && !(i in s.hit) && !flies && far < reach && (s.combo == 2 || ahead > 0.25) {
                s.hit.push(i);
                f.hp -= strength * if s.combo == 2 { 2 } else { 1 };
                sound = "splat"; s.dust(f.x + dx / far * kind[3], 0.6, f.z + dz / far * kind[3]);
                if !boss { f.stun = if f.kind == "guard" { 8 } else { 18 }; f.dx = -dx / far * 0.09; f.dz = -dz / far * 0.09; f.wait = max(f.wait, 18); }
                else if !s.awake { s.awake = true; }
                else if f.hp < 600 && f.hp + strength * 2 >= 600 || f.hp < 300 && f.hp + strength * 2 >= 300 { calls.push([f.x, f.z]); }
                if f.hp <= 0 {
                    f.dead = true; sound = "boom";
                    for k in 0..3 { s.dust(f.x + sin(k * 2.1) * 0.5, 0.3, f.z + cos(k * 2.1) * 0.5); }
                    if boss { s.king = false; s.seeds = []; s.say("The arch is open"); }
                    if f.key > 0 { s.keyAt = [f.x, f.z, f.key]; }
                    s.xp += kind[5];
                    if s.drops.len() < 8 && !boss { s.drops.push([f.x, f.z, if s.roll(4) == 0 { 1 } else { 0 }, s.clock]); }
                }
            } else if !flies && f.stun == 0 && far < kind[3] + 0.28 && s.hurt(kind[4], f.x, f.z) { sound = "oops"; }
            s.foes[i] = f;
        }
        for at in calls {
            // The king calls two helpers at a time. The scene keeps room for four.
            if s.foes.len() < l.foes.len() + 4 {
                for k in [-1.6, 1.6] { let kind = if s.foes.len() < l.foes.len() + 2 { "red" } else { "slime" }; s.foes.push(#{kind:kind, x:at[0] + k, z:at[1] + 1.2, home:at, hp:foe_kind(kind)[0], key:0, wait:30, stun:0, dx:0.0, dz:0.0, yaw:0.0, y:0.0, dead:false}); }
            }
        }
        if s.xp >= s.goalXp {
            s.xp -= s.goalXp; s.rank += 1; s.goalXp += 18; s.most += 14; s.health = s.most; s.glow = 50; s.say("Level " + s.rank + "!"); sound = "light-sound";
        }

        let seeds = [];
        for d in s.seeds {
            d[0] += d[2]; d[1] += d[3]; d[4] += 1;
            if s.swing > 5 && near(d[0], d[1], s.x + sin(s.face) * 0.8, s.z - cos(s.face) * 0.8, 0.95) { s.dust(d[0], 0.6, d[1]); continue; }
            if near(d[0], d[1], s.x, s.z, 0.5) { if s.hurt(14, d[0] - d[2], d[1] - d[3]) { sound = "oops"; } continue; }
            if d[4] < 130 && !s.high.blocked(d[0], d[1]) { seeds.push(d); }
        }
        s.seeds = seeds;
        let drops = [];
        for d in s.drops {
            if s.clock - d[3] > 14 && near(d[0], d[1], s.x, s.z, 0.9) { if d[2] == 1 { s.health = min(s.most, s.health + 20); sound = "light-sound"; } else { s.got += 1; s.xp += 3; sound = "coin-sound"; } }
            else if s.clock - d[3] < 800 { drops.push(d); }
        }
        s.drops = drops;
        for i in 0..l.gems.len() { if s.gems[i] && near(l.gems[i][0], l.gems[i][1], s.x, s.z, 0.9) { s.gems[i] = false; s.got += 5; s.xp += 8; sound = "coin-sound"; } }
        for i in 0..l.hearts.len() { if s.hearts[i] && s.health < s.most && near(l.hearts[i][0], l.hearts[i][1], s.x, s.z, 0.9) { s.hearts[i] = false; s.health = min(s.most, s.health + 45); sound = "light-sound"; } }
        for i in 0..l.chests.len() { if !s.chests[i] && near(l.chests[i][0], l.chests[i][1], s.x, s.z, 1.35) { s.chests[i] = true; s.most += 25; s.health = s.most; s.got += 20; s.glow = 50; s.say("Stronger heart!"); sound = "light-sound"; } }
        for i in 0..l.shrines.len() {
            if near(l.shrines[i][0], l.shrines[i][1], s.x, s.z, 1.5) && (s.shrine != i || s.health < s.most) { s.shrine = i; s.home = [l.shrines[i][0], l.shrines[i][1] + 1.3]; s.health = s.most; s.say("The shrine heals you"); sound = "light-sound"; }
        }
        if s.keyAt.len() > 0 && near(s.keyAt[0], s.keyAt[1], s.x, s.z, 1.1) { s["key" + s.keyAt[2]] = true; s.keyAt = []; s.say("You have the key"); sound = "key-ring"; }
        for i in 0..l.gates.len() {
            let g = l.gates[i];
            if !s.gates[i] || !near(g.at[0], g.at[1], s.x, s.z, 2.6) { continue; }
            let ready = true;
            for k in g.needs { if !s["key" + k] { ready = false; } }
            if ready {
                s.gates[i] = false; sound = "door"; s.say("The gate opens");
                for c in g.cells { s.rows[c[1]] = s.rows[c[1]] - (1 << c[0]); s.high[c[1]] = s.high[c[1]] - (1 << c[0]); }
            } else if s.clock > s.noticeEnd { s.say("The gate is locked"); }
        }
        if s.health <= 0 { s.health = 0; s.lost = true; s.reason = "The fox needs a rest"; s.summary = "Three quick strokes end with a spin. Shrines heal you."; }
        if near(l.exit[0], l.exit[1], s.x, s.z, 1.1) {
            if s.king { if s.clock > s.noticeEnd { s.say("The Slime King holds the arch"); } }
            else {
                checkpoint = s.win(s.time); sound = if s.at + 1 == s.count { "awaken" } else { "clear" };
                s.summary = "Time " + clock_text(s.time) + ", best " + clock_text(s.best) + " · Level " + s.rank + " · Gold " + s.got;
            }
        }
    }

    let poses = #{}; let frames = #{};
    let turn = (s.clock * 3 % 360).to_float();
    let moves = e.input.movement[0].abs() + e.input.movement[1].abs() > 0.2;
    let spin = if s.swing > 0 && s.combo == 2 { (22 - s.swing) * 24.0 } else { 0.0 };
    let hop = if s.won { sin(s.clock * 0.25).abs() * 0.4 } else { 0.0 };
    poses.hero = [s.x, hop, s.z, s.face * 57.29578 + spin];
    s.hidden.hero = s.safe / 4 % 2 == 1 && !s.done;
    frames.hero = if s.swing > 8 { 3 } else if s.swing > 0 { 4 } else if moves && !s.done { 1 + s.stride / 6 % 2 } else { 0 };
    s.hidden.arc = s.swing < 5;
    poses.arc = [s.x, 0.0, s.z, s.face * 57.29578 + spin]; frames.arc = max(0, min(2, (14 - s.swing) / 3));
    s.hidden.glow = s.glow == 0; poses.glow = [s.x, (50 - s.glow) * 0.03, s.z, turn * 2.0];
    let shades = [[s.x, s.z]];
    for i in 0..s.foes.len() {
        let f = s.foes[i];
        s.hidden["foe-" + i] = f.dead || f.stun / 3 % 2 == 1;
        let low = if f.kind == "thrower" { if f.wait > 85 { 1 } else { 0 } } else if f.y > 0.05 { 0 } else { if f.wait / 10 % 2 == 0 { 1 } else { 0 } };
        poses["foe-" + i] = [f.x, f.y, f.z, f.yaw]; frames["foe-" + i] = low;
        if !f.dead && f.y > 0.02 && shades.len() < 5 && near(f.x, f.z, s.x, s.z, 14.0) { shades.push([f.x, f.z]); }
    }
    for i in s.foes.len()..(l.foes.len() + if s.at + 1 == s.count { 4 } else { 0 }) { s.hidden["foe-" + i] = true; }
    for i in 0..5 { s.hidden["shade-" + i] = i >= shades.len(); if i < shades.len() { poses["shade-" + i] = [shades[i][0], 0.03, shades[i][1], 0.0]; } }
    for i in 0..l.gates.len() {
        let g = l.gates[i];
        for k in 0..g.cells.len() { s.hidden["gate-" + i + "-" + k] = !s.gates[i]; poses["gate-" + i + "-" + k] = [g.cells[k][0] * 2.0 + 1.0, 0.0, g.cells[k][1] * 2.0 + 1.0, g.yaw]; }
    }
    for i in 0..l.chests.len() { poses["chest-" + i] = [l.chests[i][0], 0.0, l.chests[i][1], 180.0]; frames["chest-" + i] = if s.chests[i] { 1 } else { 0 }; }
    for i in 0..l.shrines.len() { poses["shrine-" + i] = [l.shrines[i][0], 0.0, l.shrines[i][1], 0.0]; frames["shrine-" + i] = if s.shrine == i { 1 } else { 0 }; }
    for i in 0..l.gems.len() { s.hidden["gem-" + i] = !s.gems[i]; poses["gem-" + i] = [l.gems[i][0], 0.6, l.gems[i][1], turn]; }
    for i in 0..l.hearts.len() { s.hidden["heart-" + i] = !s.hearts[i]; poses["heart-" + i] = [l.hearts[i][0], 0.65, l.hearts[i][1], turn]; }
    s.hidden.key = s.keyAt.len() == 0;
    if s.keyAt.len() > 0 { poses.key = [s.keyAt[0], 0.35 + sin(s.clock * 0.1) * 0.1, s.keyAt[1], turn]; }
    for i in 0..10 { s.hidden["seed-" + i] = i >= s.seeds.len(); if i < s.seeds.len() { let d = s.seeds[i]; poses["seed-" + i] = [d[0], 0.6, d[1], turn]; } }
    let stars = 0; let hearts = 6;
    for d in s.drops {
        let blink = s.clock - d[3] > 680 && s.clock / 5 % 2 == 0;
        if d[2] == 0 && stars < 6 { poses["drop-" + stars] = [d[0], 0.4, d[1], turn]; s.hidden["drop-" + stars] = blink; stars += 1; }
        if d[2] == 1 && hearts < 8 { poses["drop-" + hearts] = [d[0], 0.5, d[1], turn]; s.hidden["drop-" + hearts] = blink; hearts += 1; }
    }
    for i in stars..6 { s.hidden["drop-" + i] = true; }
    for i in hearts..8 { s.hidden["drop-" + i] = true; }
    for i in 0..6 {
        let show = i < s.puffs.len() && s.clock - s.puffs[i][3] < 18;
        s.hidden["dust-" + i] = !show;
        if show { let q = s.puffs[i]; poses["dust-" + i] = [q[0], q[1], q[2], 0.0]; frames["dust-" + i] = (s.clock - q[3]) / 6; }
    }

    s.cx += (s.x + sin(s.face) * 0.7 - s.cx) * 0.09; s.cz += (s.z - cos(s.face) * 0.5 - s.cz) * 0.09;
    let camera = [s.cx, 9.6, s.cz + 7.4, 0.0, -52.0];
    s.life = if s.health <= 0 { 0 } else { 1 + (s.health - 1) * 6 / s.most };
    s.goal = s.need(l);
    s.counter = "Level " + s.rank + " · " + (s.xp * 100 / s.goalXp) + "% · HP " + s.health + " / " + s.most;
    s.texts();
    #{state:s, poses:poses, frames:frames, camera:camera, sound:sound, checkpoint:checkpoint}
}
