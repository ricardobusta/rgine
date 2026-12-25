// Twin Posts: islands joined by roads. Pick a post and send half of its soldiers along a
// road. Hold both gold posts for ten seconds to win. The foe needs thirty.
//
// A post is [x, y, kind, side, soldiers, clock]. Kinds: 0 camp, 1 fort, 2 tower, 3 gold.
// A squad is [from, to, side, soldiers, distance]. Side 0 is nobody, 1 the player, 2 the foe.

fn joined(a, b) { [a, b] in this || [b, a] in this }

fn far(a, b) { let x = (this[a][0] - this[b][0]).to_float(); let y = (this[a][1] - this[b][1]).to_float(); (x * x + y * y).sqrt() }

fn send(from, to) {
    let p = this.posts[from];
    let men = p[4] / 2;
    if men < 1 { return false; }
    this.posts[from][4] -= men;
    this.squads.push([from, to, p[3], men, 6.0]);
    true
}

// The nearest post in the direction of the stick.
fn toward(from, dx, dy) {
    let best = 1.0e9; let found = from;
    for i in 0..this.len() {
        if i == from { continue; }
        let x = (this[i][0] - this[from][0]).to_float(); let y = (this[i][1] - this[from][1]).to_float();
        let along = x * dx + y * dy; let across = (x * dy - y * dx).abs();
        if along > 4.0 && across < along * 1.7 && along + across * 1.6 < best { best = along + across * 1.6; found = i; }
    }
    found
}

fn count(side) { let n = 0; for p in this { if p[3] == side { n += 1; } } n }

// Rooms and pace of each kind: most soldiers, ticks for one more.
fn most(kind) { [22, 45, 16, 20][kind] }
fn pace(kind) { [80, 48, 150, 110][kind] }

// The foe takes weak neighbours, gold first, and moves idle soldiers to the front.
fn plan(roads, clock) {
    let best = 0.0; let move = ();
    let posts = this.posts;
    for r in roads {
        for way in [[r[0], r[1]], [r[1], r[0]]] {
            let a = posts[way[0]]; let b = posts[way[1]];
            if a[3] != 2 || a[4] < 6 { continue; }
            let men = a[4] / 2;
            let coming = 0;
            for q in this.squads { if q[1] == way[1] { coming += if q[2] == 2 { q[3] } else { -q[3] }; } }
            let far = posts.far(way[0], way[1]);
            let score = 0.0;
            if b[3] != 2 {
                let need = b[4] + (if b[3] == 1 { (far * 2.0).to_int() / pace(b[2]) } else { 0 }) + (if b[2] == 2 { 3 } else { 0 }) - coming;
                if need < 0 { continue; }
                if men > need { score = ([20.0, 28.0, 22.0, 42.0][b[2]] + if b[3] == 1 { 8.0 } else { 0.0 }) / (6.0 + need + far * 0.06); }
                else if a[4] >= most(a[2]) - 1 { score = 0.5; }
            } else {
                let front = false;
                for q in roads { if q[0] == way[1] && posts[q[1]][3] != 2 || q[1] == way[1] && posts[q[0]][3] != 2 { front = true; } }
                let edge = false;
                for q in roads { if q[0] == way[0] && posts[q[1]][3] != 2 || q[1] == way[0] && posts[q[0]][3] != 2 { edge = true; } }
                if b[4] + coming + men < most(b[2]) { score = if front && !edge { 0.9 } else if !edge && a[4] > 14 { 0.3 + 0.1 * ((clock / 60 + way[1]) % 3) } else { 0.0 }; }
            }
            if score > best { best = score; move = way; }
        }
    }
    move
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
        s.posts = [];
        for p in s.level.posts { s.posts.push([p[0], p[1], p[2], p[3], p[4], 0]); }
        s.squads = []; s.pick = -1; s.at_ = 0; s.stick = 0; s.think = s.level.delay; s.hold = 0; s.holder = 0; s.shots = []; s.puffs = []; s.touch = false; s.shown = false;
    }
    if e.phase != "step" { s.title = e.data.title; s.goal = e.data.goal; s.help = e.data.help; s.art = e.data.art; }
    let away = s.leave(e.input);
    if away != () { return away; }
    let l = s.level;
    let sound = ();
    let checkpoint = ();
    let vw = e.viewport.width; let vh = e.viewport.height;
    let ox = (vw - 256) / 2; let oy = max(30, (vh - 180) / 2 + if vh < 260 { 10 } else { 0 });

    if e.phase == "step" { s.clock += 1; }
    if e.phase == "step" && !s.done {
        s.time += 1;
        let act = -1;
        for p in e.input.pointers {
            if p.phase == "down" || p.phase == "up" {
                let near = 24.0; let hit = -1;
                for i in 0..s.posts.len() {
                    let x = p.x - ox - s.posts[i][0]; let y = p.y - oy - s.posts[i][1] + 4;
                    let d = (x * x + y * y).to_float().sqrt();
                    if d < near { near = d; hit = i; }
                }
                if p.phase == "down" { act = if hit < 0 { -2 } else { hit }; s.touch = true; s.from = hit; }
                // A finger can also drag from one post to the next.
                else if hit >= 0 && s.pick >= 0 && hit != s.pick && "from" in s && s.from == s.pick { act = hit; }
            }
        }
        let mx = e.input.movement[0]; let my = -e.input.movement[1];
        if (mx * mx + my * my) < 0.2 { s.stick = 0; }
        else {
            s.touch = false;
            if s.stick == 0 { s.at_ = s.posts.toward(s.at_, mx, my); s.stick = 16; sound = "turn"; } else { s.stick -= 1; }
        }
        if s.pressed { act = s.at_; s.touch = false; }
        if act == -2 { s.pick = -1; }
        else if act >= 0 {
            s.at_ = act;
            if s.pick >= 0 && s.posts[s.pick][3] != 1 { s.pick = -1; }
            if s.pick == act { s.pick = -1; }
            else if s.pick >= 0 && l.roads.joined(s.pick, act) {
                if s.send(s.pick, act) { sound = "march"; } else { sound = "oops"; s.pick = -1; }
            }
            else if s.posts[act][3] == 1 { s.pick = act; sound = "pop"; }
            else if s.pick >= 0 { s.say("No road leads there"); s.pick = -1; }
            else { s.say("Pick one of your orange posts"); }
        }
        s.think -= 1;
        if s.think <= 0 {
            s.think = l.wait;
            let way = s.plan(l.roads, s.clock);
            if way != () { s.send(way[0], way[1]); }
        }

        // New soldiers, and arrows from the towers.
        for i in 0..s.posts.len() {
            let p = s.posts[i];
            p[5] += 1;
            if p[2] == 2 && p[3] > 0 && p[5] % 34 == 0 {
                for k in 0..s.squads.len() {
                    let q = s.squads[k];
                    if q[2] == p[3] { continue; }
                    let a = s.posts[q[0]]; let b = s.posts[q[1]]; let t = q[4] / s.posts.far(q[0], q[1]);
                    let x = a[0] + ((b[0] - a[0]) * t).to_int(); let y = a[1] + ((b[1] - a[1]) * t).to_int();
                    if (x - p[0]) * (x - p[0]) + (y - p[1]) * (y - p[1]) < 2900 {
                        s.shots.push([p[0], p[1] - 22, x, y, s.clock]); s.squads[k][3] -= 1; sound = "shot";
                        break;
                    }
                }
            }
            if p[3] > 0 && p[5] % pace(p[2]) == 0 && p[4] < most(p[2]) { p[4] += 1; }
            s.posts[i] = p;
        }
        for i in 0..s.squads.len() { s.squads[i][4] += 0.42; }
        // Squads that meet on a road fight.
        for i in 0..s.squads.len() {
            for j in (i + 1)..s.squads.len() {
                let a = s.squads[i]; let b = s.squads[j];
                if a[2] != b[2] && a[0] == b[1] && a[1] == b[0] && a[3] > 0 && b[3] > 0 && a[4] + b[4] >= s.posts.far(a[0], a[1]) {
                    let lost = min(a[3], b[3]);
                    s.squads[i][3] -= lost; s.squads[j][3] -= lost; sound = "splat";
                    let p = s.posts[a[0]]; let o = s.posts[a[1]]; let t = a[4] / s.posts.far(a[0], a[1]);
                    s.puffs.push([p[0] + ((o[0] - p[0]) * t).to_int(), p[1] + ((o[1] - p[1]) * t).to_int(), s.clock]);
                }
            }
        }
        let left = [];
        for q in s.squads {
            if q[3] <= 0 { continue; }
            if q[4] < s.posts.far(q[0], q[1]) - 5.0 { left.push(q); continue; }
            let p = s.posts[q[1]];
            if p[3] == q[2] { p[4] = min(most(p[2]) + 20, p[4] + q[3]); }
            else {
                // Towers cost more to storm.
                let men = if p[2] == 2 { q[3] * 4 / 5 } else { q[3] };
                p[4] -= men; s.puffs.push([p[0], p[1] - 6, s.clock]); sound = "splat";
                if p[4] < 0 {
                    if p[3] == 1 && s.pick == q[1] { s.pick = -1; }
                    p[4] = -p[4]; p[3] = q[2]; p[5] = 0;
                    sound = if q[2] == 1 { "light-sound" } else { "oops" };
                }
            }
            s.posts[q[1]] = p;
        }
        s.squads = left;
        let now = s.clock;
        s.shots = s.shots.filter(|q| now - q[4] < 14);
        s.puffs = s.puffs.filter(|q| now - q[2] < 18);

        let owner = -1;
        for p in s.posts { if p[2] == 3 { owner = if owner == -1 || owner == p[3] { p[3] } else { 0 }; } }
        if owner != s.holder { s.holder = owner; s.hold = 0; if owner > 0 { s.say(if owner == 1 { "Hold both gold posts!" } else { "Take back a gold post!" }); } }
        if owner > 0 { s.hold += 1; if s.hold % 60 == 0 { sound = "turn"; } }
        let foes = s.posts.count(2); let ours = s.posts.count(1);
        for q in s.squads { if q[2] == 2 { foes += 1; } else { ours += 1; } }
        if owner == 1 && s.hold >= 600 || foes == 0 {
            checkpoint = s.win(s.time); sound = "clear";
            s.summary = "Time " + clock_text(s.time) + ", best " + clock_text(s.best);
        } else if owner == 2 && s.hold >= 1800 || ours == 0 {
            s.lost = true; s.reason = "The islands are lost"; s.summary = "Take the camps nearby first, then both gold posts."; sound = "oops";
        }
        if s.clock == 170 && s.at == 0 { s.say("Pick your fort, then a post beside it"); }
    }
    s.counter = "Posts " + s.posts.count(1) + " : " + s.posts.count(2);

    let draw = [];
    let kx = s.art[0]; let ky = s.art[1];
    let left = ox - 72; let top = oy - 60;
    if left > 0 || top > 0 || top + 300 < vh {
        for x in 0..(vw / 64 + 1) { for y in 0..(vh / 66 + 1) { if x * 64 < left || x * 64 + 64 > left + 400 || y * 66 < top || y * 66 + 66 > top + 300 { draw.push([kx + 480, ky, 64, 66, x * 64, y * 66]); } } }
    }
    draw.push([l.at[0], l.at[1], 400, 300, left, top]);
    let pulse = s.clock / 14 % 2;
    if s.pick >= 0 {
        // Dots show where the soldiers can go.
        let a = s.posts[s.pick];
        for r in l.roads {
            let other = if r[0] == s.pick { r[1] } else if r[1] == s.pick { r[0] } else { continue; };
            let b = s.posts[other]; let far = s.posts.far(s.pick, other);
            let d = 18.0 + (s.clock % 24) * 0.33;
            while d < far - 14.0 { draw.push([kx + 264, ky + 40, 8, 4, ox + a[0] - 3 + ((b[0] - a[0]) * d / far).to_int(), oy + a[1] - 2 + ((b[1] - a[1]) * d / far).to_int()]); d += 8.0; }
        }
        draw.push([kx + 80 + pulse * 40, ky + 66, 40, 40, ox + a[0] - 20, oy + a[1] - 19]);
    }
    if !s.touch && !s.done { let a = s.posts[s.at_]; draw.push([kx + pulse * 40, ky + 66, 40, 40, ox + a[0] - 20, oy + a[1] - 19]); }
    let order = [];
    for i in 0..s.posts.len() { order.push([s.posts[i][1], i]); }
    order.sort(|a, b| a[0] - b[0]);
    for o in order { let p = s.posts[o[1]]; draw.push([kx + (p[2] * 3 + p[3]) * 36, ky, 36, 36, ox + p[0] - 18, oy + p[1] - 27]); }
    for q in s.squads {
        let a = s.posts[q[0]]; let b = s.posts[q[1]]; let far = s.posts.far(q[0], q[1]);
        let show = min(7, (q[3] + 1) / 2);
        for k in 0..show {
            let d = q[4] - k * 5.0;
            if d < 4.0 { continue; }
            draw.push([kx + (q[2] - 1) * 20 + (s.clock / 8 + k) % 2 * 10, ky + 40, 10, 11, ox + a[0] - 5 + ((b[0] - a[0]) * d / far).to_int() + (k % 2) * 3 - 1, oy + a[1] - 9 + ((b[1] - a[1]) * d / far).to_int() + (k % 2) * 2]);
        }
        let t = q[4] / far;
        let x = ox + a[0] + ((b[0] - a[0]) * t).to_int(); let y = oy + a[1] + ((b[1] - a[1]) * t).to_int() - 19;
        if q[3] > 9 { draw.push([kx + q[3] / 10 % 10 * 6 + q[2] * 64, ky + 54, 6, 9, x - 6, y]); draw.push([kx + q[3] % 10 * 6 + q[2] * 64, ky + 54, 6, 9, x - 1, y]); }
        else { draw.push([kx + q[3] * 6 + q[2] * 64, ky + 54, 6, 9, x - 3, y]); }
    }
    for p in s.posts {
        let x = ox + p[0]; let y = oy + p[1] + 6;
        if p[4] > 9 { draw.push([kx + p[4] / 10 % 10 * 6 + p[3] * 64, ky + 54, 6, 9, x - 6, y]); draw.push([kx + p[4] % 10 * 6 + p[3] * 64, ky + 54, 6, 9, x - 1, y]); }
        else { draw.push([kx + p[4] * 6 + p[3] * 64, ky + 54, 6, 9, x - 3, y]); }
    }
    for q in s.shots { let age = s.clock - q[4]; draw.push([kx + 250, ky + 40, 6, 6, ox + q[0] + (q[2] - q[0]) * age / 14 - 3, oy + q[1] + (q[3] - 4 - q[1]) * age / 14 - 3]); }
    for q in s.puffs { draw.push([kx + 200 + min(2, (s.clock - q[2]) / 6) * 16, ky + 40, 16, 16, ox + q[0] - 8, oy + q[1] - 10]); }
    if s.holder > 0 && !s.done {
        draw.push([kx + 280, ky + 66, 100, 8, vw / 2 - 50, oy - 14]);
        draw.push([kx + 280 + (s.holder - 1) * 100, ky + 54, max(1, min(100, s.hold / if s.holder == 1 { 6 } else { 18 })), 8, vw / 2 - 50, oy - 14]);
    }
    s.texts();
    #{state:s, sprites:draw, sound:sound, checkpoint:checkpoint}
}
