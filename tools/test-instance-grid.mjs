import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {openSample} from "./browser-host.mjs";
import assert from "node:assert/strict";
import {spawn} from "node:child_process";
import {createInterface} from "node:readline";

const project=process.argv[2]??"samples/gallery";
const server=spawn("target/debug/rgine",["--project",project,"preview"],{
    stdio:["ignore","pipe","inherit"]
});
const lines=createInterface({input:server.stdout});
let browser;
try{
    const first=await lines[Symbol.asyncIterator]().next();
    assert(!first.done,"preview host failed to start");
    const base=first.value.trim();
    browser=await chromium.launch({channel:"chrome",headless:true});
    for(const mode of ["default","webgl2"]){
        const page=await browser.newPage({viewport:{width:1280,height:720}});
        page.setDefaultTimeout(7000);
        const errors=[];
        page.on("pageerror",error=>errors.push(String(error)));
        page.on("console",message=>{
            if(message.type()==="error"&&!message.text().includes("404"))errors.push(message.text());
        });
        await page.addInitScript(()=>{
            let frame,now;
            window.requestAnimationFrame=callback=>{frame=callback;};
            window.advance=async ticks=>{
                if(now===undefined){now=performance.now();performance.now=()=>now;}
                while(ticks-->0){now+=1000/60;await frame(now);}
            };
        });
        try{
            await page.goto(base+"?backend="+mode+"&stats=1");
            await page.waitForFunction(()=>document.querySelector("canvas")?.dataset.backend,null,{polling:50});
            // The panel loads after the renderer and samples only the frames that follow.
            await page.waitForFunction(()=>document.querySelector("#rgine-stats"),null,{polling:50});
            await page.evaluate(()=>window.advance(1));
            await openSample(page,6,ticks=>page.evaluate(n=>window.advance(n),ticks));
            await page.evaluate(()=>window.advance(36));
            await page.waitForFunction(()=>{
                const raw=document.querySelector("#rgine-stats")?.dataset.resources;
                if(!raw)return false;
                try{return JSON.parse(raw).meshInstances>0;}catch{return false;}
            },null,{polling:50});
        }catch(error){
            console.error("browser errors",errors,"page",await page.locator("body").innerText());
            throw error;
        }
        const readStats=async()=>JSON.parse(await page.locator("#rgine-stats").getAttribute("data-resources"));
        let stats=await readStats();
        const pulse = page.locator("[data-presentation]");
        assert.equal(await pulse.textContent(),"Field pulse");
        assert.deepEqual(stats.presentationPool,{capacity:8,active:2,highWater:2,overflows:0});
        assert.equal(stats.meshInstances,256,mode+" should submit all active actors");
        assert.equal(stats.meshDrawCalls,2,mode+" should use one static and one instanced mesh draw");
        assert.equal(stats.instanceUploadBytes,256*20,mode+" should upload each changed transform once");
        assert.equal(stats.gpuAssets.geometryBytes,72*36,
            mode+" should keep one shared marker mesh alongside the static ground");
        assert.equal(stats.gpuAssets.poseBytes,257*20);
        assert.equal(await page.locator("canvas").getAttribute("data-backend"),
            mode==="webgl2"?"Gl":"BrowserWebGpu");

        await page.locator('[data-action="freeze"]').click();
        await page.evaluate(()=>window.advance(60));
        stats=await readStats();
        assert.equal(await pulse.textContent(),"");
        assert.deepEqual(stats.presentationPool,{capacity:8,active:0,highWater:2,overflows:0});
        assert.equal(stats.meshInstances,256);
        assert.equal(stats.instanceUploadBytes,0,
            "unchanged instance transforms should not be uploaded");

        await page.locator('[data-action="freeze"]').click();
        await page.evaluate(()=>window.advance(1));
        await page.locator('[data-action="hide_row"]').click();
        await page.evaluate(()=>window.advance(31));
        stats=await readStats();
        assert.equal(stats.meshInstances,240,"hidden actors should be removed from the compact instance list");
        assert.equal(stats.instanceUploadBytes,240*20,
            "compaction should upload only the visible transform records");

        await page.locator('[data-action="hide_row"]').click();
        await page.evaluate(()=>window.advance(31));
        stats=await readStats();
        assert.equal(stats.meshInstances,256);
        assert.equal(stats.instanceUploadBytes,256*20);

        await page.locator('[data-action="freeze"]').click();
        await page.evaluate(()=>window.advance(31));
        stats=await readStats();
        assert.equal(stats.instanceUploadBytes,0);
        assert.deepEqual(errors,[]);
        console.log(mode,"256-instance batching, changed-only uploads, hidden compaction and restore passed");
        await page.close();
    }
}finally{
    await browser?.close();
    server.kill("SIGTERM");
    lines.close();
}
