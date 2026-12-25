// Cloudstep: a platform game. Positions and speeds are whole numbers in 1/256 of
// a pixel, so replays never drift. The level comes from source/cloudstep.py. Bit r
// of level.solid[c] is set where row r of column c is ground.

fn solid(c, r) {
    if c < 0 || c >= this.wide { return true; }
    r >= 0 && r < this.tall && ((this.solid[c] >> r) & 1) == 1
}

fn thin(c, r) { c >= 0 && c < this.wide && r >= 0 && r < this.tall && ((this.thin[c] >> r) & 1) == 1 }

fn near(a, b, x, y, w, h) { (a - x).abs() < w && (b - y).abs() < h }

// Slide between two points and back at a steady speed.
fn slide(way, clock) {
    let far = max((way[2] - way[0]).abs(), (way[3] - way[1]).abs());
    let step = far - (clock % (2 * far) - far).abs();
    [way[0] + (way[2] - way[0]) * step / far, way[1] + (way[3] - way[1]) * step / far]
}

fn spark(x, y) {
    this.sparks.push([x, y, this.clock]);
    if this.sparks.len() > 8 { this.sparks.shift(); }
}

fn hurt(push) {
    if this.safe > 0 || this.won { return false; }
    this.life -= 1; this.safe = 90;
    this.vx = push; this.vy = -900; this.ground = false; this.jumping = false;
    if this.life <= 0 { this.lost = true; this.reason = "Out of hearts"; }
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
        let l = s.level;
        s.x = l.start[0] * 256; s.y = l.start[1] * 256; s.vx = 0; s.vy = 0;
        s.home = l.start; s.life = 3; s.safe = 0; s.ground = true; s.jumping = false; s.left = false;
        s.air = 0; s.buffer = 0; s.stride = 0; s.ride = -1; s.look = 0;
        s.coins = l.coins; s.stars = l.stars; s.hearts = l.hearts; s.flag = -1; s.got = 0;
        s.slimes = l.slimes; s.bats = l.bats; s.falls = #{}; s.sparks = []; s.bounce = -99; s.sprung = -1;
        s.cy = s.y; s.cx = s.x;
    }
    if e.phase != "step" { s.title = e.data.title; s.goal = e.data.goal; s.help = e.data.help; }
    let away = s.leave(e.input);
    if away != () { return away; }
    let l = s.level;
    let sound = ();
    let checkpoint = ();

    // Moving and crumbling platforms: [x, top, half width] in pixels.
    let plates = [];
    let movers = l.movers.len();
    for way in l.movers { let at = slide(way, s.clock + 1); plates.push([at[0], at[1], 18]); }
    for i in 0..l.crumbles.len() {
        let since = s.falls.get(i.to_string());
        if since != () && s.clock - since > 240 { s.falls.remove(i.to_string()); since = (); }
        plates.push([l.crumbles[i][0], if since != () && s.clock - since > 26 { 9999 } else { l.crumbles[i][1] }, 10]);
    }

    if e.phase == "step" && !s.won && !s.lost {
        s.clock += 1; s.time += 1;
        s.safe = max(0, s.safe - 1);
        let mx = e.input.movement[0];
        let want = if mx > 0.3 { 540 } else if mx < -0.3 { -540 } else { 0 };
        if want != 0 { s.left = want < 0; }
        let grip = if !s.ground { 34 } else if want == 0 || want > 0 != s.vx > 0 { 72 } else { 44 };
        s.vx = if s.vx < want { min(want, s.vx + grip) } else { max(want, s.vx - grip) };
        // A jump counts just before landing and just after an edge. Holding it goes higher.
        s.buffer = if s.pressed { 8 } else { max(0, s.buffer - 1) };
        s.air = if s.ground { 0 } else { s.air + 1 };
        if s.buffer > 0 && s.air < 7 && !s.jumping {
            s.vy = -1640; s.buffer = 0; s.ground = false; s.jumping = true; s.ride = -1; sound = "hop";
        }
        if s.jumping && s.vy < -500 && !s.holding { s.vy = -500; }
        if s.ride >= 0 && s.ride < movers {
            s.x += (plates[s.ride][0] - slide(l.movers[s.ride], s.clock - 1)[0]) * 256;
            s.y = plates[s.ride][1] * 256;
        }

        // Sideways, then up and down, against the cells at the edges of the body.
        s.x += s.vx;
        let head = (s.y / 256 - 13) / 16; let foot = (s.y / 256 - 1) / 16;
        let px = s.x / 256;
        let side = if s.vx > 0 { px + 5 } else { px - 5 };
        let c = if side < 0 { -1 } else { side / 16 };
        if s.vx != 0 && (l.solid(c, foot) || l.solid(c, head)) {
            s.x = if s.vx > 0 { (c * 16 - 6) * 256 } else { (c * 16 + 21) * 256 + 255 };
            s.vx = 0;
        }
        px = s.x / 256;
        let was = s.y / 256;
        s.vy = min(1500, s.vy + 88);
        s.y += s.vy;
        let py = s.y / 256;
        let a = (px - 4) / 16; let b = (px + 4) / 16;
        s.ground = false; s.ride = -1;
        if s.vy >= 0 {
            let r = py / 16;
            let top = r * 16;
            if py >= 0 && (l.solid(a, r) || l.solid(b, r) || was <= top && (l.thin(a, r) || l.thin(b, r))) {
                s.y = top * 256; s.ground = true;
            }
            for i in 0..plates.len() {
                let p = plates[i];
                if (px - p[0]).abs() <= p[2] + 3 && py >= p[1] && was <= p[1] + 3 && (!s.ground || p[1] * 256 < s.y) {
                    s.y = p[1] * 256; s.ground = true; s.ride = i;
                    if i >= movers {
                        let id = (i - movers).to_string();
                        if s.falls.get(id) == () { s.falls[id] = s.clock; }
                    }
                }
            }
            if s.ground { s.vy = 0; s.jumping = false; }
        } else if py > 14 && (l.solid(a, (py - 14) / 16) || l.solid(b, (py - 14) / 16)) {
            s.y = ((py - 14) / 16 * 16 + 30) * 256; s.vy = 0;
        }
        py = s.y / 256;

        for i in 0..l.springs.len() {
            let t = l.springs[i];
            if s.vy >= 0 && near(px, py, t[0], t[1] - 4, 11, 8) {
                s.vy = -2150; s.ground = false; s.jumping = false; s.air = 9; s.bounce = s.clock; s.sprung = i; sound = "boing";
            }
        }
        for i in 0..s.coins.len() {
            let t = s.coins[i];
            if near(px, py, t[0], t[1], 12, 15) { s.coins.remove(i); s.got += 1; s.spark(t[0], t[1] - 8); sound = "coin-sound"; break; }
        }
        for i in 0..s.stars.len() {
            let t = s.stars[i];
            if near(px, py, t[0], t[1], 13, 16) {
                s.stars.remove(i); s.spark(t[0], t[1] - 8); sound = "light-sound";
                s.say(if s.stars.len() == 0 { "All three stars!" } else { "Star found" });
                break;
            }
        }
        for i in 0..s.hearts.len() {
            let t = s.hearts[i];
            if s.life < 3 && near(px, py, t[0], t[1], 12, 15) { s.hearts.remove(i); s.life += 1; sound = "light-sound"; break; }
        }
        for i in 0..l.flags.len() {
            let t = l.flags[i];
            if i > s.flag && near(px, py, t[0], t[1], 12, 40) { s.flag = i; s.home = t; s.say("Checkpoint"); sound = "pop"; }
        }

        // Stomp a slime or a bat from above. Any other touch costs a heart.
        let foes = [];
        for w in s.slimes { foes.push([w[0] + ((s.clock / 2) % (2 * max(1, w[1] - w[0])) - (w[1] - w[0])).abs(), w[2], 12]); }
        for t in s.bats { foes.push([t[0] + (sin(s.clock.to_float() * 0.035 + t[0]) * 30.0).to_int(), t[1] - 4 + (sin(s.clock.to_float() * 0.07 + t[0]) * 12.0).to_int(), 12]); }
        for i in 0..foes.len() {
            let t = foes[i];
            if near(px, py - 6, t[0], t[1] - 6, 12, 12) {
                if s.vy > 0 && was <= t[1] - 5 {
                    if i < s.slimes.len() { s.slimes.remove(i); } else { s.bats.remove(i - s.slimes.len()); }
                    s.vy = if s.holding { -1640 } else { -1100 };
                    s.air = 9; s.spark(t[0], t[1] - 6); sound = "splat";
                } else if s.hurt(if px < t[0] { -500 } else { 500 }) { sound = "oops"; }
                break;
            }
        }
        // Spikes and pits.
        let r = py / 16;
        let sharp = px >= 0 && px / 16 < l.wide && r >= 0 && r < l.tall && ((l.spikes[px / 16] >> r) & 1) == 1 && py % 16 > 7;
        if sharp || py > l.tall * 16 + 60 {
            s.safe = 0; s.hurt(0); sound = "oops";
            if !s.lost { s.x = s.home[0] * 256; s.y = s.home[1] * 256; s.vx = 0; s.vy = 0; s.cx = s.x; s.cy = s.y; }
        }
        if s.ground && near(px, py, l.goal[0], l.goal[1], 10, 8) {
            checkpoint = s.win(s.time); sound = "clear";
            s.summary = "Stars " + (3 - s.stars.len()) + " / 3 · Coins " + s.got + " / " + l.coins.len() + " · Time " + clock_text(s.time) + ", best " + clock_text(s.best);
        }
    } else if s.won { s.clock += 1; }

    // The camera looks ahead and follows up and down only when it has to.
    let vw = e.viewport.width; let vh = e.viewport.height;
    s.look += ((if s.left { -26 } else { 26 }) * 256 - s.look) / 40;
    s.cx += (s.x + s.look - s.cx) / 7;
    if s.y > s.cy { s.cy += (s.y - s.cy) / 6; }
    else if s.ground || s.y < s.cy - 70 * 256 { s.cy += (s.y - s.cy) / 14; }
    let wide = l.wide * 16; let tall = l.tall * 16;
    let cx = if wide < vw { (wide - vw) / 2 } else { max(0, min(wide - vw, s.cx / 256 - vw / 2)) };
    let below = max(16, min(180, (vh - tall) / 2));
    let cy = if tall + below < vh { tall + below - vh } else { max(0, min(tall + below - vh, s.cy / 256 - vh * 5 / 9)) };

    let draw = [];
    let sky = 192 + l.theme * 352;
    let ground = tall - 48 - cy;
    let far = (ground + 2 * vh) / 3 - 212;
    let close = (ground + vh) / 2 - 86;
    for x in 0..(vw / 512 + 2) {
        let a = x * 512 - cx / 6 % 512; let b = x * 512 - cx / 3 % 512;
        let y = far - 40;
        while y > -40 { draw.push([0, sky, 512, 40, a, y]); y -= 40; }
        draw.push([0, sky, 512, 240, a, far]);
        draw.push([0, sky + 240, 512, 112, b, close]);
        y = close + 112;
        while y < vh { draw.push([0, sky + 340, 512, 12, b, y]); y += 12; }
    }
    let seen = |x| x > cx - 40 && x < cx + vw + 40;
    for t in l.trees { if seen.call(t[0]) { draw.push([32 + l.theme * 32, 112, 32, 48, t[0] - 16 - cx, t[1] - 48 - cy]); } }
    draw.push([128, 112, 48, 64, l.goal[0] - 24 - cx, l.goal[1] - 64 - cy]);
    for i in 0..l.flags.len() { let t = l.flags[i]; if seen.call(t[0]) { draw.push([if i <= s.flag { 16 } else { 0 }, 112, 16, 32, t[0] - 8 - cx, t[1] - 32 - cy]); } }
    let put = |cell, x, y| draw.push([cell * 16, 96, 16, 16, x - 8 - cx, y - 16 - cy]);
    for i in 0..l.springs.len() { let t = l.springs[i]; put.call(if i == s.sprung && s.clock - s.bounce < 10 { 19 } else { 18 }, t[0], t[1]); }
    let spin = [8, 9, 10, 11][s.clock / 8 % 4];
    for t in s.coins { if seen.call(t[0]) { put.call(spin, t[0], t[1]); } }
    for t in s.stars { if seen.call(t[0]) { put.call(12 + s.clock / 16 % 2, t[0], t[1] + [0, 1, 2, 1][s.clock / 10 % 4]); } }
    for t in s.hearts { if seen.call(t[0]) { put.call(20, t[0], t[1]); } }
    for i in 0..plates.len() {
        let p = plates[i];
        if i < movers { draw.push([416, 96, 32, 16, p[0] - 16 - cx, p[1] - cy]); }
        else {
            let since = s.falls.get((i - movers).to_string());
            draw.push([384, 96, 16, 16, p[0] - 8 - cx + if since == () { 0 } else { s.clock / 2 % 3 - 1 }, p[1] - cy]);
        }
    }
    for w in s.slimes {
        let x = w[0] + ((s.clock / 2) % (2 * max(1, w[1] - w[0])) - (w[1] - w[0])).abs();
        if seen.call(x) { put.call(14 + s.clock / 12 % 2, x, w[2]); }
    }
    for t in s.bats { if seen.call(t[0]) { put.call(16 + s.clock / 7 % 2, t[0] + (sin(s.clock.to_float() * 0.035 + t[0]) * 30.0).to_int(), t[1] - 4 + (sin(s.clock.to_float() * 0.07 + t[0]) * 12.0).to_int()); } }
    if s.vx.abs() > 60 && s.ground { s.stride += 1; }
    let pose = if !s.ground && !s.won { if s.vy < 0 { 2 } else { 3 } } else { s.stride / 6 % 2 };
    let lift = if s.won && s.clock / 10 % 2 == 0 { 3 } else { 0 };
    if s.safe / 4 % 2 == 0 { put.call(pose + if s.left { 4 } else { 0 }, s.x / 256, s.y / 256 - lift); }
    for t in s.sparks { let age = s.clock - t[2]; if age < 18 { put.call(21 + age / 6, t[0], t[1] + 8); } }

    s.counter = "Stars " + (3 - s.stars.len()) + "/3   Coins " + s.got;
    s.texts();
    #{state:s, sprites:draw, tilemap_offset:[-cx, -cy - l.row * 16], sound:sound, checkpoint:checkpoint}
}
