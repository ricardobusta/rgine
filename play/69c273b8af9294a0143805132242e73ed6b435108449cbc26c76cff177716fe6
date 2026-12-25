// A platform game on simple boxes. The scene's data lists the ground as
// [x, top, z, half width, half depth]. Y is up and forward is -Z.

fn near(a, x, y, z, reach) {
    (a.x - x) * (a.x - x) + (a.y - y) * (a.y - y) + (a.z - z) * (a.z - z) < reach * reach
}

// Whether a point is above a box, with a small margin for the feet.
fn over(b, x, z) {
    let dx = x - b[0]; let dz = z - b[2];
    dx.abs() <= b[3] + 0.15 && dz.abs() <= b[4] + 0.15
}

// Turn towards an angle by the shorter way.
fn turn(from, to, most) {
    let left = (to - from) % 360.0;
    if left > 180.0 { left -= 360.0; }
    if left < -180.0 { left += 360.0; }
    from + max(-most, min(most, left))
}

fn respawn(s) {
    s.x = s.home[0]; s.y = s.home[1]; s.z = s.home[2];
    s.vx = 0.0; s.vy = 0.0; s.vz = 0.0;
    s.ground = -1; s.hurt = 50;
    s
}

fn update(s, event) {
    const GRAVITY = 0.0105;
    const JUMP = 0.215;
    const WALK = 0.105;
    let actions = event.input.actions;
    if "Escape" in actions { return #{state:#{saves:s.saves}, scene:"menu"}; }
    if "restart" in actions { return #{state:#{saves:s.saves}, scene:"isles"}; }
    if event.phase == "enter" {
        let saves = if "saves" in s { s.saves } else { #{} };
        let record = saves.get("lantern_isles");
        s = #{saves:saves, clock:0, time:0, best:if record == () { 0 } else { record.best },
              home:[0.0, 0.0, 3.0], yaw:0.0, frame:0, air:0, buffer:0, landed:0, stride:0.0,
              hidden:#{}, coins:0, lit:[false, false, false], lights:0, won:false, notice:"", noticeEnd:0,
              beetles:[true, true, true], focus:[0.0, 0.0, 3.0]};
        s = respawn(s);
        s.hurt = 0;
    }
    if event.phase != "step" { s.level = event.data; }
    let level = s.level;
    let sound = ();
    let checkpoint = ();
    let run = event.phase == "step" && event.input.lifecycle != "suspend";
    let old = #{x:s.x, y:s.y, z:s.z};
    let poses = #{};
    let frames = #{};

    // Moving platforms slide between two points and carry the hero.
    let blocks = level.ground;
    let slides = [];
    let ahead = if run { 1 } else { 0 };
    for lift in level.lifts {
        let before = 0.5 - 0.5 * cos(s.clock.to_float() * lift.rate);
        let after = 0.5 - 0.5 * cos((s.clock + ahead).to_float() * lift.rate);
        let at = [lift.from[0] + (lift.to[0] - lift.from[0]) * after,
                  lift.from[1] + (lift.to[1] - lift.from[1]) * after,
                  lift.from[2] + (lift.to[2] - lift.from[2]) * after];
        slides.push([(lift.to[0] - lift.from[0]) * (after - before), (lift.to[2] - lift.from[2]) * (after - before)]);
        poses[lift.id] = [at[0], at[1], at[2], 0.0];
        blocks.push([at[0], at[1], at[2], 1.25, 1.25]);
    }

    if run {
        s.clock += 1;
        if !s.won { s.time += 1; }
        s.hurt = max(0, s.hurt - 1);
        s.landed = max(0, s.landed - 1);
        let mx = if s.won { 0.0 } else { event.input.movement[0] };
        let mz = if s.won { 0.0 } else { -event.input.movement[1] };
        let length = (mx * mx + mz * mz).sqrt();
        if length > 1.0 { mx /= length; mz /= length; length = 1.0; }
        let grip = if s.ground >= 0 { 0.22 } else { 0.09 };
        s.vx += (mx * WALK - s.vx) * grip;
        s.vz += (mz * WALK - s.vz) * grip;
        if length > 0.1 { s.yaw = turn(s.yaw, atan(mx, -mz).to_degrees(), 14.0); }

        // Jumps count just before landing and just after leaving an edge.
        s.buffer = if "jump" in actions && !s.won { 7 } else { max(0, s.buffer - 1) };
        s.air = if s.ground >= 0 { 0 } else { s.air + 1 };
        if s.buffer > 0 && s.air < 7 && s.vy <= 0.0 {
            s.vy = JUMP; s.buffer = 0; s.air = 7; s.ground = -1; sound = "hop";
        }
        let first = level.ground.len();
        if s.ground >= first {
            s.x += slides[s.ground - first][0];
            s.z += slides[s.ground - first][1];
            s.y = blocks[s.ground][1];
        }
        s.vy -= GRAVITY;
        s.x += s.vx; s.y += s.vy; s.z += s.vz;

        // The lighthouse is a round wall.
        let wall = level.goal;
        let dx = s.x - wall[0]; let dz = s.z - wall[2];
        let away = (dx * dx + dz * dz).sqrt();
        if away < 2.1 && away > 0.01 { s.x = wall[0] + dx / away * 2.1; s.z = wall[2] + dz / away * 2.1; }

        let was = s.ground;
        s.ground = -1;
        for i in 0..blocks.len() {
            let b = blocks[i];
            if over(b, s.x, s.z) && s.vy <= 0.0 && s.y <= b[1] && old.y >= b[1] - 0.12 {
                s.y = b[1]; s.ground = i;
            }
        }
        if s.ground >= 0 {
            if was < 0 && s.vy < -0.12 { s.landed = 8; sound = "grass-step"; }
            s.vy = 0.0;
        }
        if s.y < -9.0 { s = respawn(s); sound = "oops"; }

        for i in 0..level.coins.len() {
            let c = level.coins[i];
            let id = "coin-" + i;
            if s.hidden.get(id) != true && near(s, c[0], c[1] - 0.45, c[2], 0.95) {
                s.hidden[id] = true; s.coins += 1; sound = "coin-sound";
            }
        }
        for spring in level.springs {
            if s.vy <= 0.0 && near(s, spring[0], spring[1] + 0.3, spring[2], 0.75) {
                s.vy = 0.36; s.ground = -1; s.air = 7; sound = "boing";
            }
        }
        for i in 0..3 {
            let l = level.lanterns[i];
            if !s.lit[i] && near(s, l[0], l[1], l[2], 1.5) {
                s.lit[i] = true; s.lights += 1; s.home = [l[0], l[1], l[2] + 1.0];
                s.notice = if s.lights == 3 { "The lighthouse is open" } else { "Lantern lit" };
                s.noticeEnd = s.clock + 150;
                sound = ["wick-one", "wick-two", "wick-three"][s.lights - 1];
            }
        }
        if !s.won && s.lights == 3 && near(s, wall[0], wall[1], wall[2] + 2.2, 1.3) {
            s.won = true; s.yaw = 180.0; sound = "awaken";
            s.newBest = s.best == 0 || s.time < s.best;
            if s.newBest { s.best = s.time; }
            s.saves.lantern_isles = #{version:1, best:s.best};
            checkpoint = #{version:1, games:s.saves};
        }
    }

    // Beetles walk back and forth. Jump on one to flip it away.
    for i in 0..level.beetles.len() {
        let b = level.beetles[i];
        let id = "beetle-" + i;
        let t = s.clock.to_float() * 0.02 + i.to_float();
        let x = b[0] + sin(t) * b[3];
        poses[id] = [x, b[1], b[2], if cos(t) > 0.0 { 90.0 } else { -90.0 }];
        frames[id] = s.clock / 4 % 8;
        if run && s.beetles[i] && s.hurt == 0 && near(s, x, b[1] + 0.1, b[2], 0.72) {
            if s.vy < -0.02 || old.y > b[1] + 0.3 {
                s.beetles[i] = false; s.hidden[id] = true; s.vy = 0.17; s.ground = -1; s.air = 7; sound = "wood";
            } else {
                s.hurt = 60; s.vy = 0.13; s.ground = -1; s.air = 7; sound = "oops";
                s.vx = if s.x > x { 0.2 } else { -0.2 };
            }
        }
    }

    // Mesh numbers of the hero: idle 0-3, run 4-11, jump 12, fall 13, land 14-15, cheer 16-19.
    let speed = (s.vx * s.vx + s.vz * s.vz).sqrt();
    if run { s.stride += speed * 5.2; }
    frames.hero = if s.won { 16 + s.clock / 8 % 4 }
        else if s.ground < 0 { if s.vy > 0.0 { 12 } else { 13 } }
        else if speed > 0.02 { 4 + s.stride.to_int() % 8 }
        else if s.landed > 0 { if s.landed > 4 { 14 } else { 15 } }
        else { s.clock / 14 % 4 };
    poses.hero = [s.x, s.y, s.z, s.yaw];
    s.hidden.hero = s.hurt > 0 && s.hurt / 4 % 2 == 1;

    // A soft spot shows where the hero will land.
    let floor = -100.0;
    for b in blocks {
        if over(b, s.x, s.z) && b[1] <= s.y + 0.05 { floor = max(floor, b[1]); }
    }
    s.hidden.shade = floor < -50.0 || s.ground >= 0;
    poses.shade = [s.x, max(floor, -9.0) + 0.06, s.z, 0.0];
    for i in 0..level.coins.len() {
        let c = level.coins[i];
        poses["coin-" + i] = [c[0], c[1] + sin((s.clock + i * 9).to_float() * 0.06) * 0.08, c[2], ((s.clock * 3 + i * 20) % 360).to_float()];
    }
    for i in 0..3 {
        s.hidden["unlit-" + i] = s.lit[i];
        s.hidden["lit-" + i] = !s.lit[i];
    }
    s.hidden.tower = s.lights == 3;
    s.hidden.beacon = s.lights < 3;

    // The camera follows softly and keeps the height steady during jumps.
    if event.phase != "step" { s.focus = [s.x, s.y, s.z]; }
    let rest = if floor > -50.0 { floor } else { s.focus[1] };
    s.focus[0] += (s.x - s.focus[0]) * 0.1;
    s.focus[1] += (max(rest, s.y - 2.4) - s.focus[1]) * 0.05;
    s.focus[2] += (s.z - s.focus[2]) * 0.1;
    let f = s.focus;
    let camera = [f[0] * 0.92, f[1] + 5.2, f[2] + 9.0, 0.0, -24.0];
    if s.won { camera = [f[0] + 3.0, f[1] + 2.4, f[2] + 8.5, -16.0, 6.0]; }

    s.message = s.clock < s.noticeEnd;
    s.lanternText = s.lights + " / 3";
    s.coinText = s.coins + " / " + level.coins.len();
    let seconds = s.time / 60;
    let two = if seconds % 60 < 10 { "0" } else { "" };
    s.clockText = (seconds / 60) + ":" + two + (seconds % 60);
    let record = s.best / 60;
    let pad = if record % 60 < 10 { "0" } else { "" };
    s.bestText = "Best time " + (record / 60) + ":" + pad + (record % 60);
    #{state:s, poses:poses, frames:frames, camera:camera, sound:sound, checkpoint:checkpoint,
      cameras:#{map:[f[0], f[1] + 40.0, f[2] - 4.0, 0.0, -89.9]}}
}
