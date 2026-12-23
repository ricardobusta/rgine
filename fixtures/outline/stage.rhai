fn update(s, e) {
    let turns = [[], ["crate"], ["panel"], ["crate", "panel"]];
    #{state: #{turn: e.tick % 4}, camera: [0.0, 0.0, 0.0, 0.0, 0.0], highlight: turns[e.tick % 4]}
}
