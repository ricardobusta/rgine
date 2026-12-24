// One script for both scenes. The first draws a realistic main camera with a
// pixel-perfect map. The second draws pixel sprites over a realistic backdrop.
fn update(state, event) {
    let actions = event.input.actions;
    if "Escape" in actions { return #{state:#{saves:state.saves}, scene:"menu"}; }
    if !("saves" in state) { state.saves = #{}; }
    if !("x" in state) { state.x = 0.0; state.z = 2.0; state.yaw = 0.0; state.walk = 0; }
    if event.phase != "step" { state.title = event.data.title; state.other = event.data.other; }
    if "jump" in actions { return #{state:state, scene:state.other}; }
    let dx = event.input.movement[0];
    let dz = -event.input.movement[1];
    if dx != 0.0 || dz != 0.0 {
        state.x = max(-3.8, min(3.8, state.x + dx * 0.0625));
        state.z = max(-3.8, min(3.8, state.z + dz * 0.0625));
        state.yaw = if dx.abs() > dz.abs() { if dx > 0.0 { 90.0 } else { -90.0 } } else if dz > 0.0 { 180.0 } else { 0.0 };
        state.walk += 1;
    }
    let eye = [state.x * 0.5, 4.2, 7.5 + state.z * 0.4, 0.0, -26.0];
    if state.other != "two-views" {
        return #{state:state, camera:eye, poses:#{hero:[state.x, 0.03, state.z, state.yaw]}};
    }
    // The hero is a sprite here. Project its feet with the backdrop camera, which
    // looks down 26 degrees with a vertical field of view of 45 degrees.
    let view = event.viewport;
    let up = -eye[1];
    let back = state.z - eye[2];
    let depth = -0.4384 * up - 0.8988 * back;
    let scale = 1.2071 * view.height / depth;
    let x = (view.width / 2 + (state.x - eye[0]) * scale).round().to_int();
    let y = (view.height / 2 - (0.8988 * up - 0.4384 * back) * scale).round().to_int();
    // Icons are 16 by 16 texels in the last row of the sheet.
    #{state:state, cameras:#{backdrop:eye}, sprites:[[state.walk / 9 % 2 * 16, 448, 16, 16, x - 8, y - 15]]}
}
