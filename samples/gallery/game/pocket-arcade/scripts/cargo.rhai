// Cargo Cove: push crates onto the marks. source/cargo_rooms.py makes the puzzles and
// proves that each one can be solved. Bit c of level.floor[r] is set for floor.

fn floor(c, r) { r >= 0 && r < this.tall && c >= 0 && ((this.floor[r] >> c) & 1) == 1 }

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
        s.x = l.start[0]; s.y = l.start[1]; s.boxes = l.boxes; s.gaps = l.gaps;
        s.undo = []; s.moves = 0; s.wait = 0; s.way = [0, 0]; s.pushed = -1; s.left = false; s.last = [0, 0];
    }
    if e.phase != "step" { s.title = e.data.title; s.goal = e.data.goal; s.help = e.data.help; }
    let away = s.leave(e.input);
    if away != () { return away; }
    let l = s.level;
    let sound = ();
    let checkpoint = ();
    let tiles = [];
    let atX = l.at[0]; let atY = l.at[1];

    if e.phase == "step" { s.clock += 1; }
    if e.phase == "step" && !s.won {
        s.wait = max(0, s.wait - 1);
        let mx = e.input.movement[0]; let my = e.input.movement[1];
        let dx = 0; let dy = 0;
        if mx.abs() >= my.abs() { if mx.abs() > 0.4 { dx = if mx > 0.0 { 1 } else { -1 }; } }
        else if my.abs() > 0.4 { dy = if my > 0.0 { -1 } else { 1 }; }
        // A new direction counts at once, so quick taps are not lost.
        if [dx, dy] != s.last && s.wait < 5 { s.wait = 0; }
        s.last = [dx, dy];
        if s.pressed && s.undo.len() > 0 {
            let old = s.undo.pop();
            for n in 2..4 { old[n] = old[n].map(|b| [b / 32, b % 32]); }
            for g in old[3] { if !(g in s.gaps) { tiles.push(#{layer:"ground", cell:[atX + g[0], atY + g[1]], tile:l.fill - 1}); } }
            s.x = old[0]; s.y = old[1]; s.boxes = old[2]; s.gaps = old[3];
            s.moves -= 1; s.wait = 0; s.way = [0, 0]; s.pushed = -1; sound = "pop";
        } else if (dx != 0 || dy != 0) && s.wait == 0 {
            if dx != 0 { s.left = dx < 0; }
            let a = s.x + dx; let b = s.y + dy;
            let box = s.boxes.index_of([a, b]);
            let u = a + dx; let v = b + dy;
            let free = l.floor(a, b) && !([a, b] in s.gaps);
            if free && (box < 0 || l.floor(u, v) && !([u, v] in s.boxes)) {
                // One number for each cell keeps the list small.
                s.undo.push([s.x, s.y, s.boxes.map(|b| b[0] * 32 + b[1]), s.gaps.map(|b| b[0] * 32 + b[1])]);
                if s.undo.len() > 200 { s.undo.shift(); }
                s.x = a; s.y = b; s.way = [dx, dy]; s.wait = 9; s.moves += 1; s.pushed = box;
                if box >= 0 {
                    s.boxes[box] = [u, v]; sound = "crate-slide";
                    if [u, v] in s.gaps {
                        // The crate fills the gap and becomes part of the quay.
                        s.boxes.remove(box); s.pushed = -1;
                        s.gaps = s.gaps.filter(|g| g != [u, v]);
                        tiles.push(#{layer:"ground", cell:[atX + u, atY + v], tile:l.fill}); sound = "splash";
                    } else if [u, v] in l.pads { sound = "light-sound"; }
                }
            }
        }
        let set = 0;
        for p in l.pads { if p in s.boxes { set += 1; } }
        if set == l.pads.len() {
            checkpoint = s.win(s.moves); sound = "clear";
            s.summary = s.moves + " moves · Best " + s.best + " · Our best " + l.par;
        }
        s.counter = "Crates " + set + "/" + l.pads.len() + "   Moves " + s.moves;
    }

    // Centre the quay. Tall screens keep it above the touch controls.
    let vw = e.viewport.width; let vh = e.viewport.height;
    let ox = (vw - l.wide * 24) / 2; let oy = (vh - l.tall * 24) / 2 + if vh > 330 { -20 } else { 8 };
    let draw = [];
    let t = s.clock;
    let boat = s.at % 3;
    draw.push([144 + boat * 48, 144, 48, 48, (t / 5 + 40) % (vw + 160) - 60, oy - 62 + (t / 40) % 2]);
    draw.push([144 + (boat + 1) % 3 * 48, 144, 48, 48, vw + 60 - (t / 7 + 200) % (vw + 180), oy + l.tall * 24 + 14 + (t / 36) % 2]);
    draw.push([288, 144, 48, 48, ox + l.wide * 24 + 12, oy + 4]);
    // Things slide from their last cell during a move.
    let slide = if s.wait > 1 { (s.wait - 1) * 24 / 8 } else { 0 };
    for i in 0..s.boxes.len() {
        let b = s.boxes[i];
        let back = if i == s.pushed { slide } else { 0 };
        draw.push([if b in l.pads && back == 0 { 24 } else { 0 }, 144, 24, 24, ox + b[0] * 24 - s.way[0] * back, oy + b[1] * 24 - s.way[1] * back - 2]);
    }
    let step = if slide > 0 || s.won { t / 5 % 2 } else { 0 };
    draw.push([48 + (step + if s.left { 2 } else { 0 }) * 16, 144, 16, 16, ox + s.x * 24 + 4 - s.way[0] * slide,
        oy + s.y * 24 + 3 - s.way[1] * slide - if s.won { step * 3 } else { 0 }]);
    for i in 0..3 { draw.push([112 + (t / 14 + i) % 2 * 16, 144, 16, 16, (t / 2 + i * 170) % (vw + 60) - 30, 34 + i * 31 + (t / 30 + i) % 3]); }
    s.texts();
    #{state:s, sprites:draw, tiles:tiles, tilemap_offset:[ox - atX * 24, oy - atY * 24], sound:sound, checkpoint:checkpoint}
}
