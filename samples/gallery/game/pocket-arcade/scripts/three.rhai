// Y is up, forward is -Z. Poses use world coordinates and yaw in degrees.
fn near(x,z,a,b,r) { (x-a)*(x-a)+(z-b)*(z-b) <= r*r }
fn update(s,e) {
    let actions=e.input.actions;
    if "Escape" in actions { return #{state:#{saves:s.saves},scene:"menu"}; }
    if "restart" in actions { return #{state:s,scene:s.mode}; }
    if e.phase=="enter" {
        let saves=if "saves" in s { s.saves } else { #{} };
        if !("arcade" in saves) { saves.arcade=#{version:2, completed:[]}; }
        s=#{mode:e.data.mode,saves:saves,x:0.0,y:0.0,z:3.0,yaw:0.0,vy:0.0,ground:true,
            tick:0,score:0,lost:false,won:false,hidden:#{},aim:false,reason:"Try again",
            hp:3,foe:2,key:false,ex:0.0,ez:0.0,cooldown:0,hurt:0};
        if s.mode=="leap" { s.x= -1.5; }
        if s.mode=="kart" { s.z=0.0; }
    }
    if e.phase!="step" { s.title=e.data.title; s.goal=e.data.goal; s.help=e.data.help; }
    s.drive=s.mode=="kart"; s.press=!s.drive; s.fixed=true;

    let dx=e.input.movement[0];
    let dz= -e.input.movement[1];
    let act="jump" in actions;
    // Start encounters on the first input so players can read the goal.
    let ready=s.mode!="grove" || s.tick>0 || dx!=0.0 || dz!=0.0 || act;
    let run=ready && e.phase=="step" && !s.won && !s.lost;
    let camera=[0.0,7.6,7.3,0.0,-46.0];
    let poses=#{};
    let sound=();
    if run && !s.drive {
        s.tick+=1;
        if dx.abs()>dz.abs() { s.yaw=if dx>0.0 {90.0} else {-90.0}; }
        else if dz!=0.0 { s.yaw=if dz>0.0 {180.0} else {0.0}; }
    }
    if s.mode=="leap" {
        // Test the downward crossing of each landing pad, including edge walk-offs.
        if run {
            if act && s.ground { s.vy=0.23; sound="pop"; }
            s.x+=dx*0.075; s.z+=dz*0.075;
            s.ground=false;
            s.vy-=0.012; s.y+=s.vy;
        }
        s.hidden.shade=true;
        let pads=[[-1.5,3.0],[-1.5,0.0],[1.5,0.0],[1.5,-3.0]];
        for i in 0..4 {
            let top=i*0.6;
            if (pads[i][0]-s.x).abs()<=1.2 && (pads[i][1]-s.z).abs()<=1.2 && s.y-s.vy>=top-0.001 {
                if run && s.y<=top && s.vy<=0.0 {
                    s.ground=true; s.y=top; s.vy=0.0; s.score=i;
                    s.won=i==3;
                }
                s.hidden.shade=false;
                poses.shade=[s.x,top+0.012,s.z,0.0];
            }
        }
        s.lost=s.y< -3.0;
        s.counter=s.score.to_string()+" / 3";
        camera=[s.x*0.45,6.5+s.score*0.3,6.1+s.z*0.54,0.0,-43.0];
    }
    if s.mode=="kart" {
        let gates=[-2.0,2.0,0.0];
        if run {
            let gas=act || dz< -0.25;
            if gas || s.tick>0 { s.tick+=1; }
            s.yaw=dx*18.0;
            if gas {
                s.x=max(-3.6,min(3.6,s.x+dx*0.05));
                s.z-=0.1;
            }
            if -s.z>=10.0*(s.score+1)-0.001 {
                if (s.x-gates[s.score]).abs()<=1.3 {
                    s.score+=1; sound="pop"; s.won=s.score==3;
                } else { s.lost=true; s.reason="Gate missed"; }
            }
            if !s.won && s.tick>=480 { s.lost=true; s.reason="Time up"; }
        }
        s.counter=s.score.to_string()+" / 3   "+((539-s.tick)/60).to_string()+"s";
        camera=[s.x*0.75,2.45,s.z+3.9,0.0,-19.0];
    }
    if s.mode=="grove" {
        if run {
            s.x=min(4.0,max(-4.0,s.x+dx*0.08));
            s.z=min(4.0,max(-4.0,s.z+dz*0.08));
            s.cooldown=max(0,s.cooldown-1); s.hurt=max(0,s.hurt-1);
            if s.foe>0 {
                if !near(s.x,s.z,s.ex,s.ez,0.65) {
                    s.ex+=max(-0.021,min(0.021,s.x-s.ex));
                    s.ez+=max(-0.021,min(0.021,s.z-s.ez));
                }
                if act && s.cooldown==0 {
                    sound="pop"; s.cooldown=14;
                    if near(s.x,s.z,s.ex,s.ez,1.38) { s.foe-=1; }
                }
                if s.foe>0 && s.hurt==0 && near(s.x,s.z,s.ex,s.ez,0.75) {
                    s.hp-=1; s.hurt=75; s.lost=s.hp==0;
                }
            } else if !s.key && near(s.x,s.z,s.ex,s.ez,0.88) {
                s.key=true; sound="pop";
            }
            s.won=s.key && near(s.x,s.z,2.0,-3.25,0.85);
        }
        if s.foe==0 { s.goal=if s.key {"Enter the gold arch"} else {"Collect the key"}; }
        s.hidden.slime=s.foe==0; s.hidden.key=s.key || s.foe>0;
        s.hidden.pulse=s.cooldown<6;
        poses.pulse=[s.x,0.04,s.z,0.0];
        poses.slime=[s.ex,0.08+0.06*(s.tick*0.18).sin(),s.ez,0.0];
        poses.key=[s.ex,0.1,s.ez,(s.tick*3.0)%360.0];
        s.y=if s.hurt>64 {0.17} else {0.03};
        s.counter="HP "+s.hp.to_string()+"  Slime "+s.foe.to_string();
    }
    poses.hero=[s.x,s.y,s.z,s.yaw];
    let checkpoint=();
    if run && s.won {
        sound="clear";
        if !(s.mode in s.saves.arcade.completed) {
            s.saves.arcade.completed.push(s.mode);
            checkpoint=#{version:1, games:s.saves};
        }
    }
    s.done=s.won || s.lost;
    s.playing=!s.done;
    s.result=if s.won {"Stage clear!"} else {s.reason};
    #{state:s, poses:poses, camera:camera, sound:sound, checkpoint:checkpoint}
}
