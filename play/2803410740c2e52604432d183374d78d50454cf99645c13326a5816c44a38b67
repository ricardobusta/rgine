// A shooting stall with three rails. Monsters step out from the sides, stop in
// the open for a moment and leave. Shots follow the view ray in event.aim.

fn monster(kind) {
    // half width, bottom, top, hits, points, speed, ticks in the open
    switch kind {
        "blob" => [0.55, -0.1, 1.4, 1, 10, 0.055, 110],
        "imp" => [0.52, -0.1, 1.5, 1, 20, 0.1, 80],
        "brute" => [0.9, -0.1, 2.2, 3, 50, 0.04, 170],
        "moth" => [0.8, -0.5, 0.5, 1, 30, 0.065, 90],
        _ => [0.42, 0.0, 0.95, 1, 0, 0.06, 90],
    }
}

fn obstacle_x(o, clock) {
    if o.speed == 0.0 { return o.x; }
    let x = (o.x + 14.0 + clock.to_float() * o.speed) % 28.0;
    x - 14.0
}

fn fresh(saves, best, level) {
    let slots = [];
    for m in level.monsters {
        slots.push(#{id:m.id, kind:m.kind, on:false, x:0.0, y:0.0, z:0.0, way:1, stop:0.0, wait:0, hp:0, hurt:0, gone:0, pace:0});
    }
    #{saves:saves, best:best, slots:slots, clock:0, wave:0, since:-90, sent:0, score:0, combo:1, streak:0,
      shots:0, hits:0, beaten:0, escaped:0, cooldown:0, paused:false, over:false, newBest:false, fallen:#{},
      notice:"", noticeEnd:0, stars:0}
}

fn send_out(s, level, line) {
    let kind = line[1];
    for i in 0..s.slots.len() {
        let m = s.slots[i];
        if m.on || m.kind != kind { continue; }
        // The side says where it starts, so it walks the other way.
        m.on = true; m.way = -line[3]; m.x = line[3].to_float() * (9.0 + line[2].to_float() * 2.5);
        m.y = if kind == "moth" { 2.5 + line[2].to_float() * 0.4 } else { 0.0 };
        m.z = level.rails[line[2]] - 1.2;
        m.stop = line[4]; m.wait = monster(kind)[6];
        m.hp = monster(kind)[3]; m.hurt = 0; m.gone = 0; m.pace = 0;
        s.slots[i] = m;
        break;
    }
    s
}

// What the shot meets first: #{slot} for a monster, #{bullseye}, #{block:true} for wood or #{}.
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
            if away.abs() < o.half && y > o.low && y < o.high {
                let up = y - 1.02;
                if "bullseye" in o && !(o.bullseye in s.fallen) && away * away + up * up < 0.17 { result.bullseye = o.bullseye; }
                else { result.block = true; }
                return result;
            }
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
        s.since += 1;
        s.cooldown = max(0, s.cooldown - 1);
        let wave = level.waves[s.wave].monsters;
        if s.sent < wave.len() && s.since >= wave[s.sent][0] {
            s = send_out(s, level, wave[s.sent]);
            s.sent += 1;
        }
        for id in s.fallen.keys() { s.fallen[id] += 1; }
        let busy = false;
        for i in 0..s.slots.len() {
            let m = s.slots[i];
            if !m.on { continue; }
            busy = true;
            if m.gone > 0 {
                m.gone += 1;
                if m.kind == "owl" { m.y += 0.07; m.x += 0.05 * m.way.to_float(); if m.gone > 90 { m.on = false; } }
                else {
                    // A beaten moth drops until it lies on the ground.
                    if m.kind == "moth" { m.y = max(0.3, m.y - m.gone.to_float() * 0.0075); }
                    if m.gone > 44 { m.on = false; }
                }
            } else if m.hurt > 0 {
                m.hurt -= 1;
            } else {
                let way = m.way.to_float();
                if (m.stop - m.x) * way <= 0.0 && m.wait > 0 { m.wait -= 1; }
                else {
                    m.x += monster(m.kind)[5] * way; m.pace += 1;
                    if m.x * way > 9.0 + (level.rails[0] - 1.2 - m.z) / 6.0 * 2.5 {
                        m.on = false;
                        if m.kind != "owl" { s.escaped += 1; }
                    }
                }
            }
            s.slots[i] = m;
        }

        if ("interact" in actions || "jump" in actions) && s.cooldown == 0 {
            s.shots += 1;
            s.cooldown = 14;
            sound = "range-miss";
            let found = trace(s, level, from, ray);
            let slot = found.get("slot");
            if slot != () {
                let m = s.slots[slot];
                sound = "range-hit";
                m.hp -= 1; m.hurt = 12;
                if m.kind == "owl" {
                    sound = "range-owl"; m.gone = 1; s.score = max(0, s.score - 30); s.streak = 0; s.notice = "Not the owl!  -30";
                } else {
                    s.hits += 1; s.streak += 1;
                    if m.hp > 0 { s.notice = if m.hp == 1 { "One more!" } else { "Two more!" }; }
                    else {
                        let points = monster(m.kind)[4] * s.combo;
                        m.gone = 1; s.score += points; s.beaten += 1; s.notice = "+" + points;
                    }
                }
                s.slots[slot] = m;
            } else if "bullseye" in found {
                // Each one pays once a wave.
                let points = 25 * s.combo;
                s.fallen[found.bullseye] = 0;
                s.hits += 1; s.streak += 1; s.score += points; s.notice = "Bullseye!  +" + points;
                sound = "range-bell";
            } else {
                s.streak = 0;
                s.notice = if "block" in found { sound = "range-board"; "Blocked" } else { "Miss" };
            }
            s.combo = min(5, 1 + s.streak / 4);
            s.noticeEnd = s.clock + 45;
        }

        // The next wave starts when the range is empty.
        if s.sent == wave.len() && !busy {
            if s.wave + 1 < level.waves.len() { s.wave += 1; s.sent = 0; s.since = -120; s.fallen = #{}; }
            else {
                s.over = true; sound = "awaken";
                s.stars = if s.escaped <= 2 && s.hits * 100 >= s.shots * 75 { 3 } else if s.escaped <= 10 { 2 } else if s.beaten > 0 { 1 } else { 0 };
                s.newBest = s.score > s.best;
                if s.newBest {
                    s.best = s.score;
                    s.saves.target_run = #{version:1, bestScore:s.best};
                    checkpoint = #{version:1, games:s.saves};
                }
            }
        }
    }

    let poses = #{};
    let frames = #{};
    s.hidden = #{};
    for m in s.slots {
        s.hidden[m.id] = !m.on;
        let waiting = m.wait > 0 && (m.stop - m.x) * m.way.to_float() <= 0.0;
        let y = m.y;
        if m.kind == "moth" && m.gone == 0 { y += sin(s.clock.to_float() * 0.07) * 0.2; }
        // They look where they walk, and at the player while they stand or fall.
        poses[m.id] = [m.x, y, m.z, if m.gone > 0 || m.hurt > 0 || waiting { 180.0 } else { 180.0 - 60.0 * m.way.to_float() }];
        frames[m.id] = if m.kind == "owl" && m.gone > 0 { 8 + m.gone / 2 % 8 }
            else if m.gone > 0 { 8 + [0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 6, 7][min(11, m.gone * 12 / 45)] }
            else if m.hurt > 0 { 8 }
            else if m.kind == "moth" { s.clock / 3 % 8 }
            else if waiting { s.clock / (if m.kind == "blob" { 6 } else { 12 }) % 8 * (if m.kind == "blob" { 1 } else { 0 }) }
            else { m.pace / (if m.kind == "brute" { 7 } else { 4 }) % 8 };
    }
    for o in level.obstacles {
        let x = obstacle_x(o, s.clock);
        poses[o.id] = [x, o.y, o.z, 180.0];
        if "bullseye" in o {
            // A hit knocks it off the plank and into the grass.
            let fall = s.fallen.get(o.bullseye);
            let t = if fall == () { 0.0 } else { min(fall, 24).to_float() };
            s.hidden[o.bullseye] = fall != () && fall > 60;
            poses[o.bullseye] = [x, max(0.12, 1.02 + t * 0.03 - t * t * 0.0033), o.z + 0.1 + t * 0.025, 180.0];
            frames[o.bullseye] = min(3, t.to_int() / 6);
        }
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

    s.waveText = (s.wave + 1) + " / " + level.waves.len();
    s.comboText = "x" + s.combo;
    s.playing = !s.paused && !s.over;
    s.message = s.playing && s.clock < s.noticeEnd;
    s.banner = s.playing && s.since < 0;
    s.waveTitle = level.waves[s.wave].title;
    s.star1 = s.stars > 0; s.star2 = s.stars > 1; s.star3 = s.stars > 2;
    s.accuracy = if s.shots == 0 { "No shots fired" } else { (s.hits * 100 / s.shots) + "% of the shots hit" };
    s.beatenText = s.beaten + " beaten, " + s.escaped + " got away";
    s.bestText = if s.newBest { "New best score!" } else { "Best score " + s.best };
    #{state:s, poses:poses, frames:frames, sound:sound, checkpoint:checkpoint}
}
