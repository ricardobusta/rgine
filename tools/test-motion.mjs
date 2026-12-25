// A display that refreshes twice in each tick must show a new image each time, in order.
import {launchChrome, patience} from "./browser-host.mjs";
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {spawn} from "node:child_process";
import {mkdtempSync, rmSync, writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {createInterface} from "node:readline";

const project=mkdtempSync(join(tmpdir(),"rgine-motion-"));
writeFileSync(join(project,"game.toml"),`version = 1
name = "Motion"
description = "A camera that passes a wall"
entry = "room"
actions = ["stop"]
[scenes]
room = "room.json"
`);
writeFileSync(join(project,"room.json"),JSON.stringify({version:1,id:"room",script:"room.rhai",ambient:[0,0,0],
    lighting:{ambient:[1,1,1],sunlight:[0,0,0]},
    entities:[{id:"wall",position:[0,0,-6],components:{bounds:[2,20,1],color:[255,255,255]}}]}));
writeFileSync(join(project,"room.rhai"),`fn update(s, e) {
    if e.phase == "enter" { s = #{at:-1.0, on:true}; }
    if "stop" in e.input.actions { s.on = false; }
    if s.on && e.phase == "step" { s.at += 0.05; }
    #{state:s, camera:[s.at, 0.0, 0.0, 0.0, 0.0]}
}`);
const server=spawn("target/debug/rgine",["--project",project,"preview"],{stdio:["ignore","pipe","inherit"]});
let browser;
try{
    const first=await createInterface({input:server.stdout})[Symbol.asyncIterator]().next();
    assert(!first.done,"preview host failed to start");
    browser=await launchChrome();
    for(const mode of ["default","webgl2"]){
        const page=await browser.newPage({viewport:{width:640,height:360}});
        page.setDefaultTimeout(30000 * patience);
        const errors=[];
        page.on("pageerror",error=>errors.push(String(error)));
        await page.addInitScript(()=>{
            let frame,now;
            window.requestAnimationFrame=callback=>{frame=callback;};
            window.advance=async(images,time)=>{
                if(now===undefined){now=performance.now();performance.now=()=>now;}
                while(images-->0){now+=time;await frame(now);await window.gpuIdle?.();}
            };
        });
        await page.goto(first.value.trim()+"?backend="+mode);
        await page.waitForFunction(()=>document.querySelector("canvas")?.dataset.backend,null,{polling:50});
        const advance=(images,time)=>page.evaluate(([n,t])=>window.advance(n,t),[images,time]);
        const image=async time=>{
            await advance(1,time);
            const png=await page.screenshot();
            const left=await page.evaluate(async png=>{
                const bitmap=await createImageBitmap(new Blob([new Uint8Array(png)],{type:"image/png"}));
                const ctx=new OffscreenCanvas(bitmap.width,1).getContext("2d");
                ctx.drawImage(bitmap,0,-Math.floor(bitmap.height/2));
                const row=ctx.getImageData(0,0,bitmap.width,1).data;
                for(let x=0;x<bitmap.width;x++)if(row[x*4]>100)return x;
                return -1;
            },[...png]);
            return {left,hash:createHash("sha256").update(png).digest("hex")};
        };
        await advance(8,16.667);
        const images=[];
        for(let i=0;i<10;i++)images.push(await image(8.3335));
        const steps=images.slice(1).map(({left},i)=>images[i].left-left);
        // The wall moves by about 2.6 pixels in each image, and never twice as far.
        assert(images.every(({left})=>left>0),"the wall must be visible");
        assert(steps.every(step=>step>=1&&step<=4),mode+" moved unevenly: "+steps);
        // Nothing of an earlier image may stay behind.
        const still=await image(0);
        assert.equal(still.hash,images.at(-1).hash,"an image must not depend on the one before");
        assert.deepEqual(errors,[]);
        await page.close();
    }
    console.log("Motion between ticks passed on both backends");
}finally{
    await browser?.close();
    server.kill();
    rmSync(project,{recursive:true,force:true});
}
