// The hall and the court share these rules. The scene's data places a light
// source, mirrors and targets on a grid of two metres. A mirror has four
// positions, and its normal points diagonally between two of the axes.

fn normal(turn) {
    [if turn < 2 { 1 } else { -1 }, if turn == 0 || turn == 3 { -1 } else { 1 }]
}

fn heading(x, z) {
    if z < 0 { 0.0 } else if x > 0 { 90.0 } else if z > 0 { 180.0 } else { 270.0 }
}

// Follow the light. Returns its segments as [x, z, yaw] and the target it reaches.
// A taken part leaves the way free once its stand is in the floor.
fn trace(level, turns, sunk) {
    let at = level.source.at;
    let way = level.source.way;
    let path = [];
    for i in 0..level.beams {
        path.push([at[0] + way[0].to_float(), at[1] + way[1].to_float(), heading(way[0], way[1])]);
        at = [at[0] + way[0].to_float() * 2.0, at[1] + way[1].to_float() * 2.0];
        if at[0].abs() > level.limit[0] || at[1].abs() > level.limit[1] { break; }
        for t in 0..level.targets.len() {
            if level.targets[t].at == at && !(sunk && "sinks" in level.targets[t]) { return #{path:path, reached:t}; }
        }
        let blocked = "walls" in level && at in level.walls;
        for m in 0..level.mirrors.len() {
            if level.mirrors[m].at != at { continue; }
            let n = normal(turns[m]);
            if way[0] * n[0] + way[1] * n[1] < 0 { way = [way[0] + n[0], way[1] + n[1]]; }
            else { blocked = true; }
        }
        if blocked { break; }
    }
    #{path:path, reached:-1}
}

fn record(s, complete) {
    #{version:2, hall:s.hall, parts:s.taken, complete:complete}
}

fn update(s, event) {
    let actions = event.input.actions;
    if "Escape" in actions { return #{state:#{saves:s.saves}, scene:"menu"}; }
    if "restart" in actions {
        let saves = s.saves;
        saves.sunwake = #{version:2, hall:false, parts:[false, false, false], complete:false};
        return #{state:#{saves:saves}, scene:"hall", checkpoint:#{version:1, games:saves}};
    }
    if event.phase == "enter" {
        let saves = if "saves" in s { s.saves } else { #{} };
        s = #{saves:saves, hall:false, taken:[false, false, false], freed:[false, false, false], turns:[], turning:[],
              hidden:#{}, count:0, opened:0, joining:0, since:0, sunk:0, notice:"", noticeEnd:0, prompt:"", solved:false};
        let saved = saves.get("sunwake");
        if saved != () && saved.version == 2 && !saved.complete { s.hall = saved.hall; s.taken = saved.parts; }
        for mirror in event.data.mirrors { s.turns.push(mirror.turn); s.turning.push(0); }
        for i in 0..3 { if s.taken[i] { s.freed[i] = true; s.count += 1; } }
        if "door" in event.data && s.hall { s.solved = true; s.opened = 90; }
    }
    if event.phase != "step" { s.level = event.data; }
    let level = s.level;
    let court = "altar" in level;
    let run = event.phase == "step" && event.input.lifecycle != "suspend";
    let active = #{};
    let sound = ();
    let checkpoint = ();
    let clock = event.tick;
    if event.phase == "enter" && court {
        for i in 0..3 { if s.taken[i] { active["part-" + i] = false; } }
    }

    s.prompt = "";
    let target = event.target;
    if run && target != () && s.joining == 0 {
        let kind = target.components.properties.get("kind");
        let index = target.components.properties.get("index");
        let use_item = "interact" in actions;
        if kind == "mirror" {
            s.prompt = "Turn the mirror";
            if use_item && s.turning[index] == 0 { s.turning[index] = 12; s.since = 0; sound = "turn"; }
        } else if kind == "part" && !s.taken[index] {
            let name = level.targets[index].name;
            s.prompt = if s.freed[index] { "Take the " + name } else { "Sealed. Bring the light here" };
            if use_item && s.freed[index] {
                s.taken[index] = true; s.count += 1; s.since = 0;
                active[target.id] = false;
                s.notice = if "sinks" in level.targets[index] { "The stand sinks. Light can pass here now" } else { "You have the " + name }; s.noticeEnd = clock + 110; s.prompt = "";
                sound = "chime";
                s.saves.sunwake = record(s, false);
                checkpoint = #{version:1, games:s.saves};
            }
        } else if kind == "altar" {
            s.prompt = if s.count == 3 { "Join the three parts" } else { (3 - s.count) + " parts are missing" };
            if use_item && s.count == 3 { s.joining = 1; s.prompt = ""; sound = "chime"; }
        }
    }

    if court && s.taken[0] && s.sunk < 40 && (run || event.phase == "enter") {
        // A saved crossing starts with the stand already down.
        s.sunk = if event.phase == "enter" { 40 } else { s.sunk + 1 };
        if s.sunk == 40 { s.since = 0; active["part-base-0"] = false; }
    }

    // Turn the mirrors, then let the light run along its path.
    let poses = #{source:[level.source.at[0], 0.0, level.source.at[1], level.source.yaw]};
    let still = true;
    for i in 0..level.mirrors.len() {
        if run && s.turning[i] > 0 {
            s.turning[i] -= 1;
            if s.turning[i] == 0 { s.turns[i] = (s.turns[i] + 1) % 4; }
        }
        let done = if s.turning[i] > 0 { 12 - s.turning[i] } else { 0 };
        if done > 0 { still = false; }
        let at = level.mirrors[i].at;
        poses["mirror-" + i] = [at[0], 0.0, at[1], s.turns[i].to_float() * 90.0 + done.to_float() * 7.5];
    }
    if still {
        if s.since == 0 { s.light = trace(level, s.turns, s.sunk == 40); }
        if run { s.since += 1; }
    }
    let shown = if still { min(s.light.path.len(), s.since / 2) } else { 0 };
    for i in 0..level.beams {
        let id = "beam-" + i;
        s.hidden[id] = i >= shown;
        if i < shown {
            let part = s.light.path[i];
            poses[id] = [part[0], 1.2, part[1], part[2]];
        }
    }
    if run && still && shown == s.light.path.len() && s.light.reached >= 0 {
        let reached = s.light.reached;
        if !court && !s.solved {
            s.solved = true; s.hall = true; sound = "light-sound";
            s.notice = "The door opens"; s.noticeEnd = clock + 150;
            s.saves.sunwake = record(s, false);
            checkpoint = #{version:1, games:s.saves};
        } else if court && !s.freed[reached] {
            s.freed[reached] = true; sound = "light-sound";
            s.notice = "The " + level.targets[reached].name + " is free"; s.noticeEnd = clock + 110;
        }
    }

    if court {
        for i in 0..3 {
            let id = "part-" + i;
            let at = level.targets[i].at;
            let t = clock.to_float();
            s.hidden["seal-" + i] = s.freed[i];
            s.hidden["shape-" + i] = s.taken[i] && s.joining == 0 || s.joining > 80;
            let down = if "sinks" in level.targets[i] { s.sunk.to_float() * 0.0185 } else { 0.0 };
            poses["stand-" + i] = [at[0], -down, at[1], 0.0];
            poses["shape-" + i] = [at[0], level.targets[i].y + if s.freed[i] { sin(t * 0.05) * 0.08 } else { 0.0 }, at[1], if s.freed[i] { t * 1.5 % 360.0 } else { 0.0 }];
            if s.joining > 0 {
                // The parts circle the altar and close in.
                let near = max(0.0, 1.0 - s.joining.to_float() / 80.0);
                let a = (i * 120 + s.joining * 5).to_float().to_radians();
                poses["shape-" + i] = [sin(a) * near * 1.7, 2.1 + near * 0.3, level.altar[1] + cos(a) * near * 0.8, (s.joining * 6 % 360).to_float()];
            }
        }
        s.hidden.whole = s.joining <= 80;
        poses.whole = [0.0, 2.1 + max(0, s.joining - 80).to_float() * 0.004, level.altar[1], (s.joining * 3 % 360).to_float()];
        if run && s.joining > 0 {
            s.joining += 1;
            if s.joining > 150 {
                s.saves.sunwake = record(s, true);
                return #{state:#{saves:s.saves}, scene:"sunrise", checkpoint:#{version:1, games:s.saves}};
            }
        }
    } else {
        if run && s.solved && s.opened < 90 { s.opened += 1; }
        if s.opened == 90 { active.door = false; }
        let open = s.opened.to_float();
        poses["door-left"] = [-2.0, 0.0, level.door[1], open];
        poses["door-right"] = [2.0, 0.0, level.door[1], -open];
        s.hidden.lit = !s.solved; s.hidden.unlit = s.solved;
        if run && s.opened == 90 && event.aim.origin[2] < level.door[1] {
            return #{state:#{saves:s.saves}, scene:"court"};
        }
    }
    s.focus = s.prompt != "";
    s.message = clock < s.noticeEnd && !s.focus;
    s.objective = if !court { if s.solved { "Walk through the door" } else { "Turn the mirrors to light the crystal" } }
        else if s.count == 3 { "Join the parts at the altar" } else { "Free the three parts with light" };
    for i in 0..3 { s["has" + i] = s.taken[i]; }
    #{state:s, poses:poses, active:active, sound:sound, checkpoint:checkpoint}
}
