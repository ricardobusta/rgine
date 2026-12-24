// A shooting stall with three rails. Painted obstacles slide along the rails
// and monsters cross behind them. Shots follow the view ray in event.aim.

fn monster(kind) {
    // half width, bottom, top, hits, points, speed
    switch kind {
        "blob" => [0.5, 0.0, 1.35, 1, 10, 0.034],
        "imp" => [0.48, 0.0, 1.45, 1, 20, 0.062],
        "brute" => [0.85, 0.0, 2.15, 3, 50, 0.022],
        "moth" => [0.75, -0.42, 0.42, 1, 30, 0.05],
        _ => [0.42, 0.0, 0.95, 1, 0, 0.04],
    }
}

// The next pseudo-random number of the round, from 0 up to `most`.
fn roll(most) {
    this.dice = (this.dice * 1103515245 + 12345) % 2147483648;
    this.dice / 65536 % most
}

fn obstacle_x(o, clock) {
    let x = (o.x + clock.to_float() * o.speed) % 28.0;
    if x < 0.0 { x += 28.0; }
    x - 14.0
}

fn fresh(saves, best, level) {
    let slots = [];
    for m in level.monsters {
        slots.push(#{id:m.id, kind:m.kind, on:false, x:0.0, y:0.0, z:0.0, way:1, hp:0, hurt:0, gone:0});
    }
    #{saves:saves, best:best, slots:slots, clock:0, dice:2024, next:50, score:0, combo:1, streak:0,
      shots:0, hits:0, cooldown:0, paused:false, over:false, newBest:false, notice:"", noticeEnd:0,
      timeText:"60", comboText:"", bestText:"", accuracy:"", playing:true, message:false, hidden:#{}}
}

fn send_out(s, level) {
    // Later waves are faster and bring harder monsters.
    let wave = s.clock * 4 / 3600;
    let pick = s.roll(100);
    let kind = if pick < 14 { "owl" }
        else if pick < 26 + wave * 6 { "moth" }
        else if wave > 0 && pick < 40 + wave * 6 { "brute" }
        else if pick < 72 { "imp" }
        else { "blob" };
    let rail = s.roll(3);
    let way = if s.roll(2) == 0 { 1 } else { -1 };
    for i in 0..s.slots.len() {
        let m = s.slots[i];
        if m.on || m.kind != kind { continue; }
        m.on = true; m.way = way; m.x = -11.5 * way.to_float();
        m.y = if kind == "moth" { 2.6 + rail.to_float() * 0.5 } else { 0.0 };
        m.z = level.rails[rail] - 1.2;
        m.hp = monster(kind)[3]; m.hurt = 0; m.gone = 0;
        s.slots[i] = m;
        break;
    }
    s.next = s.clock + 62 - wave * 9 + s.roll(20);
    s
}

// What the shot meets first: #{slot} for a monster, #{block:true} for wood or #{}.
fn trace(s, level, from, ray) {
    let result = #{};
    if ray[2] > -0.05 { return result; }
    let clock = s.clock;
    for rail in level.rails {
        let reach = (rail - from[2]) / ray[2];
        let x = from[0] + ray[0] * reach;
        let y = from[1] + ray[1] * reach;
        for o in level.obstacles {
            if o.z != rail { continue; }
            let away = x - obstacle_x(o, clock);
            if away.abs() < o.half && y > o.low && y < o.high { result.block = true; return result; }
        }
        reach = (rail - 1.2 - from[2]) / ray[2];
        x = from[0] + ray[0] * reach;
        y = from[1] + ray[1] * reach;
        for i in 0..s.slots.len() {
            let m = s.slots[i];
            if !m.on || m.gone > 0 || m.z != rail - 1.2 { continue; }
            let size = monster(m.kind);
            let away = x - m.x;
            if away.abs() < size[0] && y > m.y + size[1] && y < m.y + size[2] { result.slot = i; return result; }
        }
    }
    result
}

fn update(s, event) {
    const ROUND = 3600;
    let actions = event.input.actions;
    if "Escape" in actions { return #{state:#{saves:s.saves}, scene:"menu"}; }
    if event.phase == "enter" {
        let saves = if "saves" in s { s.saves } else { #{} };
        let saved = saves.get("target_run");
        if saved != () && saved.version != 1 { throw "Unsupported Target Run save version"; }
        s = fresh(saves, if saved == () { 0 } else { saved.bestScore }, event.data);
    }
    if event.phase != "step" { s.level = event.data; }
    let level = s.level;
    if "restart" in actions { s = fresh(s.saves, s.best, level); s.level = level; }
    if "p" in actions && !s.over { s.paused = !s.paused; }
    let sound = ();
    let checkpoint = ();
    let from = event.aim.origin;
    let ray = event.aim.direction;

    if event.phase == "step" && !s.paused && !s.over {
        s.clock += 1;
        s.cooldown = max(0, s.cooldown - 1);
        if s.clock >= s.next && s.clock < 3500 { s = send_out(s, level); }
        for i in 0..s.slots.len() {
            let m = s.slots[i];
            if !m.on { continue; }
            if m.gone > 0 {
                m.gone += 1;
                if m.gone > 24 { m.on = false; }
            } else {
                m.hurt = max(0, m.hurt - 1);
                let pace = monster(m.kind)[5] * (1.0 + s.clock.to_float() / 5400.0);
                if m.hurt == 0 { m.x += pace * m.way.to_float(); }
                if m.x.abs() > 11.6 { m.on = false; }
            }
            s.slots[i] = m;
        }

        if ("interact" in actions || "jump" in actions) && s.cooldown == 0 {
            s.shots += 1;
            s.cooldown = 14;
            sound = "shot";
            let found = trace(s, level, from, ray);
            let slot = found.get("slot");
            if slot != () {
                let m = s.slots[slot];
                sound = "splat";
                m.hp -= 1; m.hurt = 10;
                if m.kind == "owl" {
                    m.gone = 1; s.score = max(0, s.score - 30); s.streak = 0; s.notice = "Not the owl!  -30";
                } else {
                    s.hits += 1; s.streak += 1;
                    if m.hp > 0 { s.notice = "One more time!"; }
                    else {
                        let points = monster(m.kind)[4] * s.combo;
                        m.gone = 1; s.score += points; s.notice = "+" + points;
                    }
                }
                s.slots[slot] = m;
            } else {
                s.streak = 0;
                s.notice = if "block" in found { sound = "wood"; "Blocked" } else { "Miss" };
            }
            s.combo = min(5, 1 + s.streak / 4);
            s.noticeEnd = s.clock + 45;
        }

        if s.clock >= ROUND {
            s.over = true; sound = "awaken";
            s.newBest = s.score > s.best;
            if s.newBest {
                s.best = s.score;
                s.saves.target_run = #{version:1, bestScore:s.best};
                checkpoint = #{version:1, games:s.saves};
            }
        }
    }

    let poses = #{};
    let frames = #{};
    for m in s.slots {
        s.hidden[m.id] = !m.on;
        let y = m.y;
        if m.kind == "moth" && m.gone == 0 { y += sin(s.clock.to_float() * 0.09) * 0.3; }
        // The figures look a little towards the player while they walk.
        poses[m.id] = [m.x, y, m.z, if m.gone > 0 { 180.0 } else { 180.0 - 50.0 * m.way.to_float() }];
        frames[m.id] = if m.gone > 0 { 8 + min(3, m.gone / 6) }
            else if m.hurt > 5 { 8 }
            else { s.clock / (if m.kind == "brute" { 7 } else { 4 }) % 8 };
    }
    for o in level.obstacles {
        poses[o.id] = [obstacle_x(o, s.clock), o.y, o.z, 180.0];
    }
    // Hold the crossbow in front of the view. It kicks back after a shot.
    let flat = max(0.01, (ray[0] * ray[0] + ray[2] * ray[2]).sqrt());
    let right = [-ray[2] / flat, ray[0] / flat];
    let up = [-ray[0] * ray[1] / flat, flat, -ray[2] * ray[1] / flat];
    let ahead = 0.8 - max(0, s.cooldown - 6).to_float() * 0.018;
    poses.crossbow = [from[0] + ray[0] * ahead + right[0] * 0.2 - up[0] * 0.24,
                      from[1] + ray[1] * ahead - up[1] * 0.24,
                      from[2] + ray[2] * ahead + right[1] * 0.2 - up[2] * 0.24,
                      atan(ray[0], -ray[2]).to_degrees()];

    let left = (ROUND - s.clock + 59) / 60;
    s.timeText = left.to_string();
    s.comboText = "x" + s.combo;
    s.playing = !s.paused && !s.over;
    s.message = s.playing && s.clock < s.noticeEnd;
    s.accuracy = if s.shots == 0 { "No shots fired" } else { (s.hits * 100 / s.shots) + "% of the shots hit" };
    s.bestText = if s.newBest { "New best score!" } else { "Best score " + s.best };
    #{state:s, poses:poses, frames:frames, sound:sound, checkpoint:checkpoint}
}
