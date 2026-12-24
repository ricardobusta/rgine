// One compact game per branch. Each sprite is [source x,y,w,h, screen x,y].
fn icon(id,x,y) { [id*16,448,16,16,x.to_int()-8,y.to_int()-8] }
fn background() { [0,0,512,448,-128,-112] }
fn near(x,y,a,b,r) { (x-a).abs() <= r && (y-b).abs() <= r }
fn hero(s) { icon((s.clock/9)%2,s.x,s.y) }

fn update(s,e) {
    let input=e.input;
    if "Escape" in input.actions { return #{state:#{saves:s.saves}, scene:"menu"}; }
    if "restart" in input.actions { return #{state:s, scene:s.mode}; }
    if e.phase=="enter" {
        let saves=if "saves" in s { s.saves } else { #{} };
        if !("arcade" in saves) { saves.arcade=#{version:2, completed:[]}; }
        s=#{mode:e.data.mode, saves:saves, tick:0, clock:0, won:false, lost:false, hidden:#{}, score:0, counter:"",
            x:24, y:162, vy:0.0, ground:true, wait:0, boxes:[[3,2],[3,4]], undo:[], lastMove:[0,0],
            lanes:[0,0], lane:0, heading:8, cooldown:0, hp:3, foe:2, enemy:100, key:false};
        if s.mode=="push" { s.x=2; s.y=2; }
        if s.mode=="drive" { s.x=128.0; s.y=172.0; }
        if s.mode=="quest" { s.x=32; s.y=115; }
    }
    if e.phase!="step" {
        s.title=e.data.title; s.goal=e.data.goal; s.help=e.data.help;
    }
    s.aim=s.mode=="aim"; s.fixed=!s.aim;
    s.drive=s.mode=="drive";
    s.press=!s.drive;
    let run=e.phase=="step" && !s.won && !s.lost;
    if run { s.tick+=1; }
    let mx=input.movement[0];
    let my=input.movement[1];
    let dx=if mx>0.35 {1} else if mx< -0.35 {-1} else {0};
    let dy=if my>0.35 {-1} else if my< -0.35 {1} else {0};
    let act="jump" in input.actions;
    if run && (dx!=0 || dy!=0) { s.clock+=1; }
    let sound=();
    let draw=[];
    if s.mode=="jump" {
        if run {
            if act && s.ground { s.vy= -6.5; sound="pop"; }
            s.x=max(8,min(248,s.x+dx*2));
            let old=s.y;
            s.vy+=0.35;
            s.y=(s.y+s.vy).round().to_int();
            s.ground=false;
            for ledge in [[0,72,162],[92,156,130],[176,256,98]] {
                if s.x>=ledge[0] && s.x<ledge[1] && old<=ledge[2] && s.y>=ledge[2] {
                    s.y=ledge[2]; s.vy=0.0; s.ground=true;
                }
            }
            if s.y>224 { s.lost=true; }
            s.won=s.x>=220 && s.ground;
        }
        draw=[background(),hero(s)];
    }
    if s.mode=="push" {
        if run {
            if act && s.undo.len()>0 {
                let prev=s.undo.pop();
                s.x=prev[0]; s.y=prev[1]; s.boxes=prev[2];
            }
            if s.lastMove!=[dx,dy] { s.wait=0; }
            s.lastMove=[dx,dy];
            if dx==0 && dy==0 { s.wait=0; }
            else if s.wait>0 { s.wait-=1; }
            else {
                s.wait=9;
                let vert=if dx==0 {dy} else {0};
                let a=s.x+dx; let b=s.y+vert;
                let boxId=s.boxes.index_of([a,b]);
                let u=if boxId<0 {a} else {a+dx};
                let v=if boxId<0 {b} else {b+vert};
                if u>0 && u<8 && v>0 && v<6 && !(u==4 && v%2==1) && !( [u,v] in s.boxes ) {
                    if s.undo.len()>=40 { s.undo.shift(); }
                    s.undo.push([s.x,s.y,s.boxes]);
                    if boxId>=0 { s.boxes[boxId]=[u,v]; sound="pop"; }
                    s.x=a; s.y=b;
                }
            }
            s.won=[6,2] in s.boxes && [6,4] in s.boxes;
        }
        draw=[background(),icon(0,32+24*s.x,40+24*s.y)];
        for b in s.boxes { draw.push(icon(3,32+24*b[0],40+24*b[1])); }
    }
    if s.aim {
        if run && act && e.target!=() && e.target.id in ["left","middle","right"] {
            s.hidden[e.target.id]=true;
            s.score+=1; sound="pop";
            s.won=s.score==3;
        }
        s.counter=s.score.to_string()+" / 3";
    }
    if s.mode=="command" {
        if run {
            if dy!=0 { s.lane=if dy<0 {0} else {1}; }
            let place=act;
            for p in input.pointers {
                if p.phase=="down" {
                    s.lane=if p.y<e.viewport.height/2 {0} else {1};
                    if p.x>e.viewport.width/2 { place=true; }
                }
            }
            if place {
                if s.lanes[s.lane]==0 {s.lanes[s.lane]=1; sound="pop";}
                s.lane=1-s.lane;
            }
            for n in 0..2 {
                if s.lanes[n]>0 { s.lanes[n]=min(270,s.lanes[n]+1); }
            }
            s.won=s.lanes[0]==270 && s.lanes[1]==270;
            if !s.won && s.tick>=1200 {s.lost=true;}
        }
        draw=[background()];
        for n in 0..2 {
            let y=80+n*72;
            let x=44+min(166,s.lanes[n]);
            draw.push(icon(24,x,y));
            if s.lane==n { draw.push(icon(22,x-2,y)); }
            if s.lanes[n]<210 { draw.push(icon(25,max(x+14,218-s.tick/3),y)); }
            if s.lanes[n]>=270 { draw.push(icon(4,213,y-12)); }
        }
        s.counter=((1259-s.tick)/60).to_string()+"s";
    }
    if s.mode=="drive" {
        let gates=[[52,172],[52,52],[204,52],[204,172],[128,172]];
        if run {
            if dx==0 { s.wait=0; }
            else if s.wait==0 { s.heading=(s.heading+dx+16)%16; s.wait=4; }
            else { s.wait-=1; }
            let a=max(0.0,(s.x-128.0).abs()-48.0);
            let b=max(0.0,(s.y-112.0).abs()-32.0);
            let speed=if a*a+b*b>200.0 && a*a+b*b<1800.0 {2.0} else {0.6};
            let throttle=if act {1.0} else {my};
            let angle=s.heading*0.3926990817;
            s.x=max(8.0,min(248.0,s.x+cos(angle)*speed*throttle));
            s.y=max(8.0,min(216.0,s.y+sin(angle)*speed*throttle));
            let gate=gates[s.score];
            if near(s.x,s.y,gate[0],gate[1],13) {
                s.score+=1; sound="pop"; s.won=s.score==5;
            }
        }
        draw=[background(),icon(6+s.heading,s.x,s.y)];
        if !s.won {draw.push(icon(4,gates[s.score][0],gates[s.score][1]));}
        s.counter=s.score.to_string()+" / 5";
    }
    if s.mode=="quest" {
        if run {
            let x=max(20,min(220,s.x+dx*2));
            let y=max(68,min(165,s.y+dy*2));
            if (x<101 || x>159) || (y>=104 && y<=125) {s.x=x;s.y=y;}
            s.cooldown=max(0,s.cooldown-1);
            if s.foe>0 {
                if s.tick%4==0 && s.enemy>s.x+12 {s.enemy-=1;}
                if act && s.cooldown==0 {
                    s.cooldown=14; sound="pop";
                    if near(s.x,s.y,s.enemy,115,26) {s.foe-=1;}
                }
                if s.foe>0 && near(s.x,s.y,s.enemy,115,16) && s.tick%60==0 {
                    s.hp-=1; s.lost=s.hp==0;
                }
            } else if !s.key && near(s.x,s.y,s.enemy,115,12) {
                s.key=true; sound="pop"; s.goal="Cross the bridge to the tower";
            }
            s.won=s.key && near(s.x,s.y,222,115,14);
        }
        draw=[background(),icon(23,s.x,s.y),hero(s)];
        if s.foe>0 {draw.push(icon(2,s.enemy,115+(s.tick/12)%2));}
        else if !s.key {draw.push(icon(5,s.enemy,115));}
        if s.cooldown>7 {draw.push(icon(22,s.x+12,s.y));}
        s.counter="HP "+s.hp.to_string();
    }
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
    s.result=if s.won {"Stage clear!"} else {"Try again"};
    for i in 0..draw.len() {
        draw[i][4]+=e.viewport.width/2-128;
        draw[i][5]+=e.viewport.height/2-112;
    }
    #{state:s, sprites:draw, sound:sound, checkpoint:checkpoint}
}
