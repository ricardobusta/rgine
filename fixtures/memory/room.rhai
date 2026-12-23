// Each room plays for half a second and moves on by itself.
fn update(state, event) {
    if event.phase == "enter" {
        return #{state: #{next: event.data.next, left: 30, rooms: (state.get("rooms") ?? 0) + 1}};
    }
    if event.phase != "step" { return #{state: state}; }
    if "knot" in event.input.actions {
        // The engine rejects this cycle and frees its 64 KiB.
        let node = #{data: []};
        node.data.pad(4000, 0);
        node.next = || node;
    }
    state.left -= 1;
    let turn = state.left * 0.1;
    let result = #{state: state, poses: #{left: [-1.5, 0.0, -1.0, turn], right: [1.5, 0.0, -1.0, -turn]}};
    if state.left == 20 { result.sound = "chime"; }
    if state.left == 15 {
        if state.next == "south" {
            // The banner also hangs in the next room.
            result.retain = #{banner: #{asset: "banner", scenes: 1}};
        }
        if state.next == "vault" {
            // Keep the map for a later visit, unless the vault needs its space.
            result.retain = #{map: #{asset: "map", evictable: true}};
        }
    }
    if state.left == 0 { result.scene = state.next; }
    result
}
