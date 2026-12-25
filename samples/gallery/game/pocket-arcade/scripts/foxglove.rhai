// Foxglove: an adventure seen from above. source/foxglove.py paints the world. Bit r of
// solid[c] is set where nobody can walk, and bit r of level.high[c] where seeds stop too.
// Gates and bushes change `solid` while the game runs.

fn blocked(x, y) {
    let c = x / 16; let r = y / 16;
    x < 0 || y < 0 || c >= this.len() || r > 60 || ((this[c] >> r) & 1) == 1
}

// Whether a body of half width `w` fits. Its height is the same.
fn fits(x, y, w) { !(this.blocked(x - w, y - w) || this.blocked(x + w, y - w) || this.blocked(x - w, y + w) || this.blocked(x + w, y + w)) }

fn near(a, b, x, y, reach) { (a - x).abs() < reach && (b - y).abs() < reach }

fn puff(x, y) { this.puffs.push([x, y, this.clock]); if this.puffs.len() > 8 { this.puffs.shift(); } }

fn roll(most) {
    this.dice = (this.dice * 1103515245 + 12345) % 2147483648;
    this.dice / 65536 % most
}

// health, speed in 1/256 pixels, sight, reach of its body
fn foe_kind(kind) {
    switch kind {
        "slime" => [2, 130, 90, 11],
        "ember" => [3, 215, 120, 11],
        "bat" => [1, 260, 110, 10],
        "seeder" => [3, 0, 130, 11],
        "guard" => [5, 170, 110, 12],
        _ => [26, 260, 220, 20],
    }
}

fn hurt(x, y) {
    if this.safe > 0 || this.won { return false; }
    this.life -= 1; this.safe = 80;
    this.push = [if this.x / 256 < x { -700 } else { 700 }, if this.y / 256 < y { -700 } else { 700 }];
    true
}

fn seed(x, y, dx, dy) { if this.seeds.len() < 24 { this.seeds.push([x * 256, y * 256, dx, dy, 0]); } }

fn need() {
    let left = 0;
    if !this.key1 { return "Find the green key in the forest, west of the village"; }
    if !this.key2 { return "Find the blue key on the lake, east of the village"; }
    if !this.key3 { return "Find the red key in the ruin, north of the village"; }
    if this.king { return "Defeat the Slime King"; }
    "Enter the tower"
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
        let l = s.level;
        s.x = l.start[0] * 256; s.y = l.start[1] * 256; s.home = l.start;
        s.solid = l.solid; s.level.remove("solid"); s.level.remove("foes");
        s.life = 3; s.most = 3; s.safe = 0; s.push = [0, 0]; s.face = 0; s.swing = 0; s.stride = 0; s.hit = [];
        s.gems = l.gems; s.got = 0; s.power = 1; s.chests = [false, false, false, false]; s.found = 0;
        s.gates = [true, true, true]; s.falls = 0; s.king = true; s.awake = false; s.flash = 0;
        s.seeds = []; s.puffs = []; s.drops = []; s.shrine = -1; s.dice = 77;
        let foes = [];
        for f in l.foes { foes.push(#{kind:f.kind, x:f.x * 256, y:f.y * 256, home:[f.x, f.y], hp:foe_kind(f.kind)[0], wait:40, stun:0, dx:0, dy:0}); }
        s.foes = foes;
        s.cx = s.x; s.cy = s.y;
    }
    if e.phase != "step" { s.title = e.data.title; s.help = e.data.help; }
    let away = s.leave(e.input);
    if away != () { return away; }
    let l = s.level;
    let sound = ();
    let checkpoint = ();
    let tiles = [];

    if e.phase == "step" { s.clock += 1; }
    if e.phase == "step" && !s.won {
        s.time += 1;
        s.safe = max(0, s.safe - 1); s.swing = max(0, s.swing - 1); s.flash = max(0, s.flash - 1);
        let mx = e.input.movement[0]; let my = -e.input.movement[1];
        let length = (mx * mx + my * my).sqrt();
        if length > 1.0 { mx /= length; my /= length; }
        if length > 0.25 {
            s.face = if mx.abs() > my.abs() * 1.1 { if mx > 0.0 { 2 } else { 3 } } else { if my > 0.0 { 0 } else { 1 } };
            s.stride += 1;
        }
        let pace = if s.swing > 6 { 150.0 } else { 370.0 };
        let vx = (mx * pace).to_int() + s.push[0]; let vy = (my * pace).to_int() + s.push[1];
        s.push = [s.push[0] * 4 / 5, s.push[1] * 4 / 5];
        if s.solid.fits((s.x + vx) / 256, s.y / 256 + 3, 4) { s.x += vx; }
        if s.solid.fits(s.x / 256, (s.y + vy) / 256 + 3, 4) { s.y += vy; }
        // Slide around the corners of narrow passages.
        if vx != 0 && vy == 0 && !s.solid.fits((s.x + vx * 2) / 256, s.y / 256 + 3, 4) {
            if s.solid.fits((s.x + vx * 3) / 256, s.y / 256 - 4, 4) { s.y -= 200; } else if s.solid.fits((s.x + vx * 3) / 256, s.y / 256 + 10, 4) { s.y += 200; }
        } else if vy != 0 && vx == 0 && !s.solid.fits(s.x / 256, (s.y + vy * 2) / 256 + 3, 4) {
            if s.solid.fits(s.x / 256 - 7, (s.y + vy * 3) / 256 + 3, 4) { s.x -= 200; } else if s.solid.fits(s.x / 256 + 7, (s.y + vy * 3) / 256 + 3, 4) { s.x += 200; }
        }
        let x = s.x / 256; let y = s.y / 256;

        // A stroke reaches in front of the fox. It also cuts bushes.
        if s.pressed && s.swing == 0 { s.swing = 16; s.hit = []; sound = "hop"; }
        let ax = x + [0, 0, 13, -13][s.face]; let ay = y + [13, -13, 0, 0][s.face];
        if s.swing > 8 {
            let cells = [];
            for dx in [-8, 0, 8] { for dy in [-8, 0, 8] { let cell = [(ax + dx) / 16, (ay + dy) / 16]; if !(cell in cells) { cells.push(cell); } } }
            for cell in cells {
                let c = cell[0]; let r = cell[1];
                if ((l.bushes[c] >> r) & 1) == 1 {
                    s.level.bushes[c] ^= 1 << r; s.solid[c] ^= 1 << r;
                    tiles.push(#{layer:"ground", cell:[c + l.margin[0], r + l.margin[1]], tile:14});
                    s.puff(c * 16 + 8, r * 16 + 8); sound = "wood";
                    let luck = s.roll(5);
                    if luck < 2 { s.drops.push([c * 16 + 8, r * 16 + 8, luck, s.clock]); }
                }
            }
        }

        let mini = [];
        for i in 0..s.foes.len() {
            let f = s.foes[i];
            let fx = f.x / 256; let fy = f.y / 256;
            if !near(fx, fy, x, y, 300) { continue; }
            let kind = foe_kind(f.kind);
            let dx = x - fx; let dy = y - fy;
            let far = max(1, (dx * dx + dy * dy).to_float().sqrt().to_int());
            let boss = f.kind == "king";
            f.stun = max(0, f.stun - 1); f.wait -= 1;
            let sees = far < kind[2];
            if f.stun > 0 { }
            else if boss {
                if !s.awake && far < 130 { s.awake = true; s.say("The Slime King!"); f.wait = 60; sound = "boom"; }
                if s.awake {
                    // Rest, then leap towards the fox. A landing throws seeds around.
                    if f.wait == 0 { f.wait = -1; f.dx = dx * 256 / 34; f.dy = dy * 256 / 34; }
                    if f.wait < -34 {
                        f.wait = if f.hp < 10 { 34 } else { 60 }; f.dx = 0; f.dy = 0; sound = "boom";
                        let rays = if f.hp < 18 { 10 } else { 6 };
                        for k in 0..rays { let a = (k.to_float() + (s.clock % 7).to_float() / 7.0) * 6.2832 / rays; s.seed(fx, fy, (cos(a) * 330.0).to_int(), (sin(a) * 330.0).to_int()); }
                    }
                }
            } else if f.kind == "seeder" {
                if sees && f.wait <= 0 { f.wait = 95; s.seed(fx, fy, dx * 380 / far, dy * 380 / far); sound = "shot"; }
            } else if f.kind == "bat" {
                if sees { f.dx = dx * kind[1] / far + (sin(s.clock.to_float() * 0.09 + i) * 230.0).to_int(); f.dy = dy * kind[1] / far + (cos(s.clock.to_float() * 0.08 + i) * 230.0).to_int(); }
                else { f.dx = (f.home[0] - fx) * 4; f.dy = (f.home[1] - fy) * 4; }
            } else if sees && near(f.home[0], f.home[1], fx, fy, 130) {
                // Slimes hop and guards charge in a straight line.
                let phase = (s.clock + i * 13) % (if f.kind == "guard" { 90 } else { 50 });
                if phase == 0 { f.dx = dx * kind[1] / far; f.dy = dy * kind[1] / far; if f.kind == "guard" { f.dx = f.dx * 2; f.dy = f.dy * 2; } }
                if phase > (if f.kind == "guard" { 45 } else { 34 }) { f.dx = 0; f.dy = 0; }
            } else {
                let back = near(f.home[0], f.home[1], fx, fy, 24);
                if f.wait <= 0 {
                    f.wait = 60 + s.roll(70);
                    let way = s.roll(6);
                    f.dx = if back { [90, -90, 0, 0, 0, 0][way] } else { (f.home[0] - fx) * 3 };
                    f.dy = if back { [0, 0, 90, -90, 0, 0][way] } else { (f.home[1] - fy) * 3 };
                }
            }
            let half = if boss { 14 } else { 5 };
            if f.kind == "bat" { f.x += f.dx; f.y += f.dy; }
            else {
                if s.solid.fits((f.x + f.dx) / 256, fy + 2, half) { f.x += f.dx; }
                if s.solid.fits(f.x / 256, (f.y + f.dy) / 256 + 2, half) { f.y += f.dy; }
            }
            fx = f.x / 256; fy = f.y / 256;
            let airborne = boss && f.wait < -4 && f.wait > -30;
            if s.swing > 5 && !(i in s.hit) && !airborne && near(ax, ay, fx, fy, kind[3] + 11) {
                s.hit.push(i);
                f.hp -= s.power; sound = "splat"; s.puff(fx, fy);
                if !boss { f.stun = 14; f.dx = -dx * 500 / far; f.dy = -dy * 500 / far; }
                else { s.flash = 8; if f.hp == 17 || f.hp == 8 || f.hp == 16 && s.power > 1 { mini.push([fx, fy]); } }
                if f.stun > 0 && f.kind != "seeder" { let px = (f.x + f.dx * 8) / 256; let py = (f.y + f.dy * 8) / 256; if s.solid.fits(px, py + 2, half) { f.x += f.dx * 8; f.y += f.dy * 8; } f.dx = 0; f.dy = 0; }
                if f.hp <= 0 {
                    s.puff(fx, fy - 4);
                    if boss { s.king = false; s.seeds = []; s.say("The tower is open"); sound = "boom"; }
                    else { let luck = s.roll(5); if luck < 4 { s.drops.push([fx, fy, if luck == 0 { 0 } else { 1 }, s.clock]); } }
                }
            } else if f.hp > 0 && !airborne && near(x, y, fx, fy, kind[3]) && s.hurt(fx, fy) { sound = "oops"; }
            s.foes[i] = f;
        }
        s.foes = s.foes.filter(|f| f.hp > 0);
        for m in mini { for k in [-30, 30] { s.foes.push(#{kind:"ember", x:(m[0] + k) * 256, y:m[1] * 256, home:[m[0] + k, m[1]], hp:2, wait:20, stun:20, dx:0, dy:0}); } }

        let seeds = [];
        for d in s.seeds {
            d[0] += d[2]; d[1] += d[3]; d[4] += 1;
            let dx = d[0] / 256; let dy = d[1] / 256;
            // A stroke swats seeds away.
            if s.swing > 6 && near(ax, ay, dx, dy, 13) { s.puff(dx, dy); continue; }
            if near(x, y, dx, dy, 7) { if s.hurt(dx, dy) { sound = "oops"; } continue; }
            if d[4] < 150 && !l.high.blocked(dx, dy) { seeds.push(d); }
        }
        s.seeds = seeds;

        let drops = [];
        for d in s.drops {
            if near(x, y, d[0], d[1], 12) && s.clock - d[3] > 12 {
                if d[2] == 0 { s.life = min(s.most, s.life + 1); sound = "light-sound"; } else { s.got += 1; sound = "coin-sound"; }
            } else if s.clock - d[3] < 700 { drops.push(d); }
        }
        s.drops = drops;
        for i in 0..s.gems.len() { if near(x, y, s.gems[i][0], s.gems[i][1], 12) { s.gems.remove(i); s.got += 1; sound = "coin-sound"; break; } }
        let power = 1 + s.got / 15;
        if power > s.power && power < 4 { s.power = power; s.say("Your strike grows stronger"); sound = "light-sound"; }

        for i in 0..3 {
            let k = l.keys[i];
            if !s["key" + (i + 1)] && near(x, y, k[0], k[1], 13) { s["key" + (i + 1)] = true; s.say(["Green key", "Blue key", "Red key"][i]); sound = "light-sound"; }
            if s.gates[i] && s["key" + (i + 1)] {
                for g in l.gates[i] { if near(x, y, g[0] * 16 + 8, g[1] * 16 + 8, 22) { s.gates[i] = false; } }
                if !s.gates[i] {
                    for g in l.gates[i] {
                        s.solid[g[0]] ^= 1 << g[1]; s.level.high[g[0]] ^= 1 << g[1];
                        tiles.push(#{layer:"ground", cell:[g[0] + l.margin[0], g[1] + l.margin[1]], tile:15});
                    }
                    sound = "door"; s.say("The gate opens");
                }
            }
        }
        for i in 0..l.chests.len() {
            let k = l.chests[i];
            if !s.chests[i] && near(x, y, k[0], k[1], 15) { s.chests[i] = true; s.found += 1; s.most += 1; s.life = s.most; s.say("One more heart!"); sound = "light-sound"; }
        }
        for i in 0..l.shrines.len() {
            let k = l.shrines[i];
            if near(x, y, k[0], k[1], 18) && (s.shrine != i || s.life < s.most) { s.shrine = i; s.home = [k[0], k[1] + 14]; s.life = s.most; s.say("The shrine heals you"); sound = "light-sound"; }
        }
        if s.life <= 0 {
            // Wake up at the last shrine and keep everything found so far.
            s.life = s.most; s.falls += 1; s.x = s.home[0] * 256; s.y = s.home[1] * 256; s.push = [0, 0]; s.safe = 120; s.seeds = [];
            s.cx = s.x; s.cy = s.y; s.say("You wake up at the last shrine");
            for i in 0..s.foes.len() { if s.foes[i].kind == "king" { s.foes[i].hp = min(26, s.foes[i].hp + 6); s.foes[i].x = s.foes[i].home[0] * 256; s.foes[i].y = s.foes[i].home[1] * 256; s.foes[i].wait = 60; s.foes[i].dx = 0; s.foes[i].dy = 0; s.awake = false; } }
        }
        if !s.king && near(x, y, l.goal[0], l.goal[1], 14) {
            checkpoint = s.win(s.time); sound = "clear";
            s.summary = "Time " + clock_text(s.time) + ", best " + clock_text(s.best) + " · Gems " + s.got + " · Extra hearts " + s.found + " / " + l.chests.len();
        }
    }
    s.goal = s.need();
    s.counter = "Gems " + s.got + " · Strike " + s.power;

    let vw = e.viewport.width; let vh = e.viewport.height;
    s.cx += (s.x - s.cx) / 9; s.cy += (s.y - s.cy) / 9;
    let cx = max(-160, min(l.wide * 16 + 160 - vw, s.cx / 256 - vw / 2));
    let cy = s.cy / 256 - vh / 2 + if vh > 330 { 24 } else { 0 };
    let draw = [];
    let put = |cell, x, y| if x > cx - 16 && x < cx + vw + 16 && y > cy - 16 && y < cy + vh + 16 { draw.push([cell * 16, 96, 16, 16, x - 8 - cx, y - 8 - cy]); };
    for i in 0..l.houses.len() { let h = l.houses[i]; draw.push([192 + i * 48, 112, 48, 48, h[0] - cx, h[1] - 16 - cy]); }
    draw.push([288, 112, 48, 64, l.goal[0] - 24 - cx, l.goal[1] - 60 - cy]);
    for i in 0..l.shrines.len() { put.call(if s.shrine == i { 28 } else { 27 }, l.shrines[i][0], l.shrines[i][1]); }
    for i in 0..l.chests.len() { put.call(if s.chests[i] { 26 } else { 25 }, l.chests[i][0], l.chests[i][1]); }
    for g in s.gems { put.call(21 + s.clock / 20 % 2, g[0], g[1]); }
    for d in s.drops { if s.clock - d[3] < 580 || s.clock / 4 % 2 == 0 { put.call(if d[2] == 0 { 23 } else { 21 }, d[0], d[1]); } }
    for i in 0..3 { if !s["key" + (i + 1)] { put.call(18 + i, l.keys[i][0], l.keys[i][1] - [0, 1, 2, 1][s.clock / 10 % 4]); } }
    let front = [];
    for f in s.foes {
        let x = f.x / 256; let y = f.y / 256;
        if f.kind == "king" {
            let jump = if f.wait < 0 { -(f.wait) * (34 + f.wait) / 8 } else { 0 };
            if s.flash / 2 % 2 == 0 { front.push([96 + if jump == 0 && s.clock / 16 % 2 == 0 { 48 } else { 0 }, 112, 48, 40, x - 24 - cx, y - 26 - jump - cy]); }
            continue;
        }
        let cell = switch f.kind { "slime" => 8, "ember" => 10, "bat" => 12, "seeder" => 14, _ => 16 };
        let step = switch f.kind { "bat" => s.clock / 6 % 2, "seeder" => if f.wait > 70 { 1 } else { 0 }, _ => if f.dx != 0 || f.dy != 0 { s.clock / 8 % 2 } else { 0 } };
        if f.stun / 3 % 2 == 0 { put.call(cell + step, x, y - if step == 1 && cell < 12 { 2 } else { 0 }); }
    }
    let x = s.x / 256; let y = s.y / 256;
    let moving = s.stride / 7 % 2;
    if s.safe / 4 % 2 == 0 { put.call(s.face * 2 + moving, x, y - if s.won && s.clock / 10 % 2 == 0 { 4 } else { 0 }); }
    if s.swing > 5 { draw.push([s.face * 24, 112, 24, 24, x - 12 + [0, 0, 7, -7][s.face] - cx, y - 12 + [7, -7, 0, 0][s.face] - cy]); }
    for f in front { draw.push(f); }
    for d in s.seeds { put.call(24, d[0] / 256, d[1] / 256); }
    for p in s.puffs { let age = s.clock - p[2]; if age < 15 { put.call(29 + age / 5, p[0], p[1]); } }
    s.texts();
    #{state:s, sprites:draw, tiles:tiles, tilemap_offset:[-cx - l.margin[0] * 16, -cy - l.margin[1] * 16], sound:sound, checkpoint:checkpoint}
}
