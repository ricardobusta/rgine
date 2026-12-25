// A fast first-person shooter. The engine moves the player and stops them at
// the solid walls. Enemies, shots and doors use the level's cell map instead:
// bit c of level.rows[r] is set for a wall, and a cell is three metres wide.
//
// Functions called as a method change their object through `this`.

fn solid(x, z) {
    let c = (x / 3.0).floor().to_int();
    let r = (z / 3.0).floor().to_int();
    c < 0 || r < 0 || r >= this.len() || ((this[r] >> c) & 1) == 1
}

// Distance along a flat ray to the first wall, or `most`.
fn wall_distance(x, z, dx, dz, most) {
    let c = (x / 3.0).floor().to_int();
    let r = (z / 3.0).floor().to_int();
    let cs = 1; let rs = 1;
    let cn = 1e9; let rn = 1e9;
    let cd = 1e9; let rd = 1e9;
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

// Half width, height, health, speed, sight, reach, points of damage, ticks between attacks
fn foe_kind(kind) {
    switch kind {
        "gunner" => [0.5, 1.9, 40, 0.05, 26.0, 20.0, 9, 78],
        "hound" => [0.6, 1.1, 30, 0.115, 24.0, 1.7, 10, 42],
        _ => [0.95, 2.5, 170, 0.036, 30.0, 26.0, 13, 96],
    }
}

fn roll(most) {
    this.dice = (this.dice * 1103515245 + 12345) % 2147483648;
    this.dice / 65536 % most
}

fn say(text, ticks) { this.notice = text; this.noticeEnd = this.clock + ticks; }

// Armour takes two thirds of the damage while it lasts.
fn hurt(amount) {
    if this.dead || this.won { return; }
    let held = min(this.armor, amount * 2 / 3);
    this.armor -= held;
    this.health -= amount - held;
    this.pain = 14;
    if this.health <= 0 { this.health = 0; this.dead = true; }
}

fn wound(i, amount) {
    let foe = this.foes[i];
    if foe.health <= 0 { return; }
    foe.health -= amount;
    foe.awake = true;
    if foe.health <= 0 { foe.fall = 1; this.kills += 1; }
    // Heavy hits stagger. The brute shrugs off small ones.
    else if foe.kind != "brute" || amount > 40 { foe.stun = 12; foe.swing = 0; }
    this.foes[i] = foe;
}

// Shoot along a ray at once. Returns whether an enemy was hit.
fn strike(from, ray, damage) {
    let flat = max(0.001, (ray[0] * ray[0] + ray[2] * ray[2]).sqrt());
    let dx = ray[0] / flat; let dz = ray[2] / flat;
    let rise = ray[1] / flat;
    let reach = this.rows.wall_distance(from[0], from[2], dx, dz, 60.0);
    if rise < 0.0 { reach = min(reach, -from[1] / rise); }
    let best = -1;
    for i in 0..this.foes.len() {
        let foe = this.foes[i];
        if foe.health <= 0 { continue; }
        let x = foe.x - from[0]; let z = foe.z - from[2];
        let along = x * dx + z * dz;
        if along < 0.0 || along > reach { continue; }
        let size = foe_kind(foe.kind);
        let side = (x * dz - z * dx).abs();
        let height = from[1] + rise * along;
        if side < size[0] && height > -0.1 && height < size[1] { reach = along; best = i; }
    }
    if best >= 0 { this.wound(best, damage); }
    best >= 0
}

fn explode(x, y, z) {
    this.booms.push(#{x:x, y:y, z:z, age:0});
    if this.booms.len() > 5 { this.booms.shift(); }
    for i in 0..this.foes.len() {
        let foe = this.foes[i];
        if foe.health <= 0 { continue; }
        let a = foe.x - x; let b = foe.z - z;
        let away = (a * a + b * b).sqrt();
        if away < 3.2 { this.wound(i, (75.0 - away * 18.0).to_int()); }
    }
    let a = this.x - x; let b = this.z - z;
    let away = (a * a + b * b).sqrt();
    if away < 2.4 { this.hurt((24.0 - away * 8.0).to_int()); }
}

fn throw_fire(from, dx, dy, dz, damage) {
    if this.shots.len() < 20 {
        this.shots.push(#{x:from[0], y:from[1], z:from[2], dx:dx, dy:dy, dz:dz, damage:damage});
    }
}

// Count the steps to the player from every cell, a few cells in each tick.
fn spread(wide) {
    if this.head >= this.queue.len() {
        let here = (this.z / 3.0).floor().to_int() * wide + (this.x / 3.0).floor().to_int();
        this.field = this.fresh;
        if here == this.root { return; }
        this.root = here;
        let empty = [];
        empty.pad(wide * this.rows.len(), 9999);
        empty[here] = 0;
        this.fresh = empty;
        this.queue = [here];
        this.head = 0;
    }
    let most = min(this.queue.len(), this.head + 36);
    while this.head < most {
        let cell = this.queue[this.head];
        this.head += 1;
        let next = this.fresh[cell] + 1;
        for way in [1, -1, wide, -wide] {
            let other = cell + way;
            if this.fresh[other] > next && ((this.rows[other / wide] >> (other % wide)) & 1) == 0 {
                this.fresh[other] = next;
                this.queue.push(other);
            }
        }
    }
}

fn foe_step(i, level) {
    let foe = this.foes[i];
    let kind = foe_kind(foe.kind);
    foe.stun = max(0, foe.stun - 1);
    foe.wait = max(0, foe.wait - 1);
    let dx = this.x - foe.x; let dz = this.z - foe.z;
    let away = max(0.01, (dx * dx + dz * dz).sqrt());
    if (this.clock + i) % 8 == 0 {
        foe.sees = away < kind[4] && this.rows.wall_distance(foe.x, foe.z, dx / away, dz / away, away) >= away;
        // A sleeping enemy also hears shots that are close.
        if foe.sees || this.noise > 0 && away < 9.0 { foe.awake = true; }
    }
    if foe.awake && foe.stun == 0 {
        if foe.swing > 0 {
            foe.swing -= 1;
            foe.yaw = atan(dx, -dz).to_degrees();
            if foe.swing == 8 {
                if foe.kind == "hound" { if away < 2.1 { this.hurt(kind[6]); this.cue = "oops"; } }
                else {
                    let up = if foe.kind == "brute" { 1.5 } else { 1.25 };
                    let speed = if foe.kind == "brute" { 0.21 } else { 0.18 };
                    let dy = (1.2 - up) / away * speed;
                    let from = [foe.x + dx / away * 0.8, up, foe.z + dz / away * 0.8];
                    this.throw_fire(from, dx / away * speed, dy, dz / away * speed, kind[6]);
                    if foe.kind == "brute" {
                        for turn in [-0.16, 0.16] {
                            let c = cos(turn); let s = sin(turn);
                            this.throw_fire(from, (dx * c - dz * s) / away * speed, dy, (dx * s + dz * c) / away * speed, kind[6]);
                        }
                    }
                    if this.cue == "" { this.cue = "splat"; }
                }
            }
        } else if foe.sees && foe.wait == 0 && away < kind[5] {
            foe.swing = 22;
            foe.wait = kind[7] + this.roll(30);
        } else {
            // Run at the player in sight. Gunners stop to keep a distance and circle.
            let mx = dx / away; let mz = dz / away;
            if foe.sees && foe.kind == "gunner" && away < 8.0 {
                let way = if (this.clock / 90 + i) % 2 == 0 { 1.0 } else { -1.0 };
                let x = mx;
                mx = -mz * way; mz = x * way;
            } else if !foe.sees && this.field.len() > 0 {
                let c = (foe.x / 3.0).floor().to_int(); let r = (foe.z / 3.0).floor().to_int();
                let cell = r * level.wide + c;
                let best = this.field[cell]; let to = cell;
                for way in [1, -1, level.wide, -level.wide] {
                    if this.field[cell + way] < best { best = this.field[cell + way]; to = cell + way; }
                }
                mx = (to % level.wide).to_float() * 3.0 + 1.5 - foe.x;
                mz = (to / level.wide).to_float() * 3.0 + 1.5 - foe.z;
                let size = max(0.01, (mx * mx + mz * mz).sqrt());
                mx /= size; mz /= size;
                if best > 9000 { mx = 0.0; mz = 0.0; }
            }
            if foe.sees && away < 1.4 { mx = 0.0; mz = 0.0; }
            // Keep a little space between neighbours.
            for k in 1..4 {
                let other = this.foes[(i + k + this.clock) % this.foes.len()];
                let ox = foe.x - other.x; let oz = foe.z - other.z;
                let gap = ox * ox + oz * oz;
                if gap < 1.7 && gap > 0.0001 && other.health > 0 { mx += ox * 0.8; mz += oz * 0.8; }
            }
            let pace = kind[3];
            let edge = kind[0] * 0.9;
            let x = foe.x + mx * pace; let z = foe.z + mz * pace;
            let sx = if mx > 0.0 { edge } else { -edge };
            let sz = if mz > 0.0 { edge } else { -edge };
            if !this.rows.solid(x + sx, foe.z - edge * 0.8) && !this.rows.solid(x + sx, foe.z + edge * 0.8) { foe.x = x; }
            if !this.rows.solid(foe.x - edge * 0.8, z + sz) && !this.rows.solid(foe.x + edge * 0.8, z + sz) { foe.z = z; }
            if mx * mx + mz * mz > 0.01 { foe.yaw = atan(mx, -mz).to_degrees(); foe.stride += 1; }
        }
    }
    this.foes[i] = foe;
}

fn take(item) {
    switch item {
        "health" => { if this.health >= 100 { return ""; } this.health = min(100, this.health + 25); "+25 health" }
        "armor" => { if this.armor >= 100 { return ""; } this.armor = min(100, this.armor + 50); "+50 armour" }
        "bolts" => { this.ammo[0] = min(200, this.ammo[0] + 50); "+50 bolts" }
        "shells" => { this.ammo[1] = min(50, this.ammo[1] + 12); "+12 shells" }
        "cells" => { this.ammo[2] = min(60, this.ammo[2] + 12); "+12 cells" }
        "scatter" => { this.owned[1] = true; this.ammo[1] += 12; this.gun = 1; "Scatter gun! Press 2" }
        "plasma" => { this.owned[2] = true; this.ammo[2] += 16; this.gun = 2; "Plasma gun! Press 3" }
        _ => {
            let color = item.sub_string(4);
            this.keys.push(color);
            "You have the " + color + " key"
        }
    }
}

fn clock_text(ticks) {
    let seconds = ticks / 60;
    (seconds / 60) + ":" + (if seconds % 60 < 10 { "0" } else { "" }) + (seconds % 60)
}

fn update(s, event) {
    let actions = event.input.actions;
    if "Escape" in actions { return #{state:#{saves:s.saves}, scene:"menu"}; }
    if "restart" in actions || "start" in actions && (s.dead || s.won) { return #{state:#{saves:s.saves}, scene:"depths"}; }
    let from = event.aim.origin;
    let ray = event.aim.direction;
    if event.phase == "enter" {
        let saves = if "saves" in s { s.saves } else { #{} };
        let saved = saves.get("ember_depths");
        s = #{saves:saves, best:if saved == () { 0 } else { saved.best }, clock:0, dice:77, rows:event.data.rows,
              health:100, armor:0, ammo:[100, 0, 0], owned:[true, false, false], gun:0, cooldown:0, kick:0, keys:[], kills:0,
              foes:[], shots:[], bolts:[], booms:[], taken:[], opened:#{}, pain:0, noise:0, lift:0,
              field:[], fresh:[], queue:[], head:0, root:-1, notice:"Find three keys and reach the lift", noticeEnd:240,
              dead:false, won:false, paused:false, cue:"", hidden:#{}};
        for foe in event.data.foes {
            s.foes.push(#{kind:foe.kind, x:foe.at[0], z:foe.at[1], yaw:180.0, health:foe_kind(foe.kind)[2], awake:false, sees:false,
                          stun:0, wait:20, swing:0, fall:0, stride:0});
        }
        for item in event.data.items { s.taken.push(false); }
        for door in event.data.doors { s.opened[door.color] = 0; }
    }
    if event.phase != "step" { s.level = event.data; }
    let level = s.level;
    if "p" in actions && !s.dead && !s.won { s.paused = !s.paused; }
    let active = #{};
    let checkpoint = ();
    s.cue = "";
    if event.phase == "enter" { active["lift-lock"] = false; }

    if event.phase == "step" && !s.paused && !s.dead && !s.won {
        s.clock += 1;
        s.x = from[0]; s.z = from[2];
        s.cooldown = max(0, s.cooldown - 1);
        s.kick = max(0, s.kick - 1);
        s.pain = max(0, s.pain - 1);
        s.noise = max(0, s.noise - 1);

        for i in 0..3 {
            if (i + 1).to_string() in actions && s.owned[i] { s.gun = i; s.cooldown = max(s.cooldown, 10); }
        }
        let fire = "interact" in event.input.held || "interact" in actions || "jump" in event.input.held;
        if fire && s.cooldown == 0 {
            if s.ammo[s.gun] == 0 {
                // Change to the best gun that still has ammunition.
                for i in 0..3 { if s.owned[i] && s.ammo[i] > 0 { s.gun = i; } }
                if s.ammo[s.gun] == 0 { s.say("Out of ammunition", 60); }
                s.cooldown = 14;
            } else {
                s.ammo[s.gun] -= 1;
                s.kick = 8; s.noise = 20;
                if s.gun == 0 {
                    s.cooldown = 9; s.cue = "bolt-fire";
                    if s.strike(from, ray, 14) { s.cue = "bolt-hit"; }
                } else if s.gun == 1 {
                    s.cooldown = 42; s.cue = "blast";
                    for i in 0..8 {
                        let a = (s.roll(200) - 100).to_float() * 0.0009;
                        let b = (s.roll(200) - 100).to_float() * 0.0005;
                        s.strike(from, [ray[0] - ray[2] * a, ray[1] + b, ray[2] + ray[0] * a], 11);
                    }
                } else {
                    s.cooldown = 24; s.cue = "zap";
                    s.bolts.push(#{x:from[0] + ray[0] * 0.6, y:from[1] - 0.15 + ray[1] * 0.6, z:from[2] + ray[2] * 0.6, dx:ray[0] * 0.5, dy:ray[1] * 0.5, dz:ray[2] * 0.5});
                    if s.bolts.len() > 6 { s.bolts.shift(); }
                }
            }
        }

        s.spread(level.wide);
        for i in 0..s.foes.len() {
            if s.foes[i].health > 0 { s.foe_step(i, level); }
            else if s.foes[i].fall < 24 { s.foes[i].fall += 1; }
        }

        let flying = [];
        for shot in s.shots {
            shot.x += shot.dx; shot.y += shot.dy; shot.z += shot.dz;
            let a = shot.x - s.x; let b = shot.z - s.z;
            if a * a + b * b < 0.3 && shot.y > 0.0 && shot.y < 1.8 { s.hurt(shot.damage); s.cue = "oops"; }
            else if shot.y > 0.0 && shot.y < 4.0 && !s.rows.solid(shot.x, shot.z) { flying.push(shot); }
        }
        s.shots = flying;
        let sent = [];
        for bolt in s.bolts {
            bolt.x += bolt.dx; bolt.y += bolt.dy; bolt.z += bolt.dz;
            let burst = bolt.y < 0.1 || bolt.y > 3.9 || s.rows.solid(bolt.x, bolt.z);
            if burst { bolt.x -= bolt.dx; bolt.z -= bolt.dz; }
            for foe in s.foes {
                let size = foe_kind(foe.kind);
                let a = foe.x - bolt.x; let b = foe.z - bolt.z;
                if foe.health > 0 && a * a + b * b < (size[0] + 0.25) * (size[0] + 0.25) && bolt.y < size[1] { burst = true; }
            }
            if burst { s.explode(bolt.x, bolt.y, bolt.z); s.cue = "boom"; } else { sent.push(bolt); }
        }
        s.bolts = sent;

        for i in 0..level.items.len() {
            if s.taken[i] { continue; }
            let item = level.items[i];
            let a = item.at[0] - s.x; let b = item.at[1] - s.z;
            if a * a + b * b < 1.3 {
                let text = s.take(item.kind);
                if text != "" { s.taken[i] = true; s.say(text, 110); s.cue = if item.kind.starts_with("key") { "key-ring" } else { "coin-sound" }; }
            }
        }
        for door in level.doors {
            let open = s.opened[door.color];
            if open > 0 {
                if open < 40 { s.opened[door.color] = open + 1; }
                if open == 26 {
                    active["lock-" + door.color] = false;
                    for cell in door.cells { s.rows[cell[1]] = s.rows[cell[1]] - (1 << cell[0]); }
                    s.root = -1;
                }
                continue;
            }
            let a = door.at[0] - s.x; let b = door.at[1] - s.z;
            if a * a + b * b < 14.0 {
                if door.color in s.keys { s.opened[door.color] = 1; s.cue = "door"; s.say("The " + door.color + " door opens", 100); }
                else if s.clock > s.noticeEnd { s.say("You need the " + door.color + " key", 70); }
            }
        }

        // The gate closes behind the player and the lift leaves.
        if s.lift > 0 || s.x > 39.4 && s.x < 44.6 && s.z < 5.4 {
            if s.lift == 0 { s.cue = "lift"; active["lift-lock"] = true; s.say("Going up", 100); }
            s.lift += 1;
            if s.lift > 80 {
                s.won = true; s.cue = "awaken";
                s.newBest = s.best == 0 || s.clock < s.best;
                if s.newBest {
                    s.best = s.clock;
                    s.saves.ember_depths = #{version:1, best:s.best};
                    checkpoint = #{version:1, games:s.saves};
                }
            }
        }
    }

    let poses = #{};
    let frames = #{};
    for i in 0..s.foes.len() {
        let foe = s.foes[i];
        poses["foe-" + i] = [foe.x, 0.0, foe.z, foe.yaw];
        // Frames: walk 0-7, attack 8-9, hurt 10, die 11-14.
        frames["foe-" + i] = if foe.fall > 0 { 11 + min(3, foe.fall / 6) }
            else if foe.stun > 0 { 10 }
            else if foe.swing > 8 { 8 } else if foe.swing > 0 { 9 }
            else { foe.stride / (if foe.kind == "hound" { 3 } else { 6 }) % 8 };
    }
    let turn = (s.clock * 2 % 360).to_float();
    for i in 0..level.items.len() {
        let item = level.items[i];
        s.hidden["item-" + i] = s.taken[i];
        if !s.taken[i] { poses["item-" + i] = [item.at[0], 0.12 + sin(s.clock.to_float() * 0.06) * 0.08, item.at[1], turn]; }
    }
    for i in 0..20 {
        s.hidden["shot-" + i] = i >= s.shots.len();
        if i < s.shots.len() { let p = s.shots[i]; poses["shot-" + i] = [p.x, p.y, p.z, turn * 4.0]; }
    }
    for i in 0..6 {
        s.hidden["plasma-" + i] = i >= s.bolts.len();
        if i < s.bolts.len() { let p = s.bolts[i]; poses["plasma-" + i] = [p.x, p.y, p.z, atan(p.dx, -p.dz).to_degrees()]; }
    }
    if event.phase == "step" && !s.paused {
        for i in 0..s.booms.len() { s.booms[i].age += 1; }
        s.booms = s.booms.filter(|b| b.age < 16);
    }
    for i in 0..5 {
        s.hidden["boom-" + i] = i >= s.booms.len();
        if i < s.booms.len() { let p = s.booms[i]; poses["boom-" + i] = [p.x, p.y, p.z, 0.0]; frames["boom-" + i] = min(3, p.age / 4); }
    }
    for door in level.doors {
        let open = min(1.0, s.opened[door.color].to_float() / 34.0);
        poses["door-" + door.color] = [door.at[0], -open * 4.05, door.at[1], door.yaw];
    }
    poses["lift-gate"] = [42.0, max(0.0, 4.0 - s.lift.to_float() * 0.12) + 0.0, 6.2, 0.0];
    s.hidden["lift-gate"] = s.lift == 0;

    // Hold the gun in front of the view. It kicks back after a shot and sways in motion.
    let flat = max(0.01, (ray[0] * ray[0] + ray[2] * ray[2]).sqrt());
    let right = [-ray[2] / flat, ray[0] / flat];
    let up = [-ray[0] * ray[1] / flat, flat, -ray[2] * ray[1] / flat];
    let yaw = atan(ray[0], -ray[2]).to_degrees();
    let moves = event.input.movement[0].abs() + event.input.movement[1].abs() > 0.1;
    let sway = if moves { sin(s.clock.to_float() * 0.2) * 0.007 } else { 0.0 };
    let ahead = 0.37 - s.kick.to_float() * 0.007;
    let side = 0.13 + sway;
    let down = 0.14 + sway.abs();
    let guns = ["gun-bolt", "gun-scatter", "gun-plasma"];
    for i in 0..3 {
        s.hidden[guns[i]] = i != s.gun || s.dead;
        if i == s.gun {
            poses[guns[i]] = [from[0] + ray[0] * ahead + right[0] * side - up[0] * down, from[1] + ray[1] * ahead - up[1] * down,
                              from[2] + ray[2] * ahead + right[1] * side - up[2] * down, yaw];
        }
    }
    s.hidden.flash = s.kick < 6;
    if s.kick >= 6 {
        poses.flash = [from[0] + ray[0] * 0.8 + right[0] * side - up[0] * 0.135, from[1] + ray[1] * 0.8 - up[1] * 0.135,
                       from[2] + ray[2] * 0.8 + right[1] * side - up[2] * 0.135, yaw];
    }

    s.playing = !s.paused && !s.dead && !s.won;
    s.message = s.playing && s.clock < s.noticeEnd;
    s.red = s.pain > 0;
    s.armorText = s.armor.to_string();
    s.ammoText = s.ammo[s.gun].to_string();
    s.gunText = ["Bolt gun", "Scatter gun", "Plasma gun"][s.gun];
    s.keyBlue = "blue" in s.keys; s.keyGold = "gold" in s.keys; s.keyRed = "red" in s.keys;
    s.has2 = s.owned[1]; s.has3 = s.owned[2];
    s.killText = s.kills + " / " + s.foes.len();
    s.timeText = clock_text(s.clock);
    s.bestText = if s.won && s.newBest { "New best time!" } else if s.best > 0 { "Best time " + clock_text(s.best) } else { "" };
    #{state:s, poses:poses, frames:frames, active:active, sound:if s.cue == "" { () } else { s.cue }, checkpoint:checkpoint}
}
