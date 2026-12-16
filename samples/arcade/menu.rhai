fn update(state,event) {
    let choices = ["jump","push","aim","command","drive","quest","leap","kart","grove"];
    for i in 0..choices.len() {
        if (i+1).to_string() in event.input.actions { return #{state:#{},scene:choices[i]}; }
    }
    let view = event.viewport;
    #{state:state,sprites:[[0,0,512,448,view.width/2-256,view.height/2-224]]}
}
