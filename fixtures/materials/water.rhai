fn update(s, e) {
    if "dive" in e.input.actions { return #{state: s, scene: "inside"}; }
    if "rise" in e.input.actions { return #{state: s, scene: "outside"}; }
    #{state: s}
}
