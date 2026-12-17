fn update(s,e) {
    let z = [0.0, 8.0, 24.0][e.tick % 3];
    // Update the nearer actor through the same pose path used by game scripts.
    #{state:#{eyeZ:z}, camera:[0.0,0.0,z,0.0,0.0],
      poses:#{near:[-1.0,0.0,-4.0,0.0]}}
}
