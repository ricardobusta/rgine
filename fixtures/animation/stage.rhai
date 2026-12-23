fn update(state, event) {
    let animations = #{};
    if "lean" in event.input.actions {
        animations.flag = #{clip:"lean", blend_ticks:10};
    }
    if "wave" in event.input.actions {
        animations.flag = #{clip:"default", blend_ticks:10};
    }
    #{state:state, animations:animations}
}
