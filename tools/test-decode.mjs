// Compare the same fixed scene with the decoder worker and the local fallback.
import {hostBuild, openSample, launchChrome, patience} from "./browser-host.mjs";
import {createHash} from "node:crypto";
import assert from "node:assert/strict";

const directory=process.argv[2];
assert(directory,"usage: node tools/test-decode.mjs EXPORTED_GALLERY");
const {server,base}=await hostBuild(directory);
let browser;
try {
    browser=await launchChrome();
    console.log("Chrome",browser.version());
    for(const backend of ["default","webgl2"]){
        const page=await browser.newPage({viewport:{width:1280,height:720}});
        const errors=[],warnings=[];
        page.on("pageerror",e=>errors.push(String(e)));
        page.on("console",m=>{
            if(m.text().includes("Decoder worker unavailable"))warnings.push(m.text());
        });
        await page.addInitScript(()=>{
            // Hold the game clock at the meadow spawn for a repeatable pixel comparison.
            window.requestAnimationFrame=callback=>{window.drawFrame=callback;};
            const probe=window.probe={workers:0,active:0,maxActive:0,capacity:navigator.hardwareConcurrency||2,bytes:0,paths:[],ticks:0,stalls:[]};
            let last=performance.now();
            const timer=setInterval(()=>{
                const now=performance.now();
                probe.stalls.push(now-last);
                last=now;
                if(probe.active)probe.ticks++;
            },8);
            window.finishProbe=()=>{
                clearInterval(timer);
                return {...probe,stalls:undefined,maxGapMs:Math.max(0,...probe.stalls)};
            };
            if(location.search.includes("fallback")){
                window.Worker=undefined;
                return;
            }
            if(location.search.includes("blocked")){
                window.Worker=class {
                    constructor(){throw new DOMException("Workers disabled","SecurityError");}
                };
                return;
            }
            window.Worker=class extends Worker{
                constructor(...args){
                    super(...args);
                    probe.workers++;
                    probe.active++;
                    probe.maxActive=Math.max(probe.maxActive,probe.active);
                    const start=performance.now();
                    this.addEventListener("message",event=>{
                        if(!event.data.batch)return;
                        probe.workerMs=performance.now()-start;
                        for(const [path,[,data]] of event.data.batch){
                            probe.paths.push(path);
                            probe.bytes+=data.byteLength;
                        }
                    });
                }
                terminate(){probe.active--;super.terminate();}
            };
        });
        let expected;
        for(const mode of ["fallback","worker","blocked"]){
            await page.goto(base+"/?backend="+backend+"&"+mode);
            await page.waitForFunction(()=>window.drawFrame,null,{polling:25,timeout:20000 * patience});
            // One tick shows the menu. The next opens the meadow, which loads and decodes its media.
            await page.evaluate(()=>window.drawFrame(0));
            await page.evaluate(()=>window.drawFrame(17));
            await openSample(page,5,()=>page.evaluate(()=>window.drawFrame(34)));
            // Wait for the timer to observe any final synchronous work.
            await page.waitForTimeout(20);
            const probe=await page.evaluate(()=>window.finishProbe());
            assert.equal(warnings.length>0,mode==="blocked");
            assert.equal(probe.workers>0,mode==="worker");
            assert.equal(probe.active,0);
            if(mode==="worker"){
                assert(probe.paths.includes("game/verdant-walk/assets/textures/materials.png") && probe.paths.includes("game/verdant-walk/assets/models/shore.rgm"));
                assert(probe.bytes>3072*2048*4);
                assert(probe.ticks>0,"the event loop must run while the worker decodes");
                if(probe.capacity>1)assert(probe.maxActive>1,"independent decodes should overlap");
            }
            // An earlier timestamp draws again without advancing the simulation.
            await page.evaluate(()=>window.drawFrame(0));
            const actualBackend=await page.locator("canvas").getAttribute("data-backend");
            assert.equal(actualBackend,backend==="webgl2"?"Gl":"BrowserWebGpu");
            const shot=await page.screenshot();
            assert(shot.length>100000,"empty scene");
            const hash=createHash("sha256").update(shot).digest("hex");
            if(expected)assert.equal(hash,expected,"worker and fallback frames must match");
            expected=hash;
            console.log(actualBackend,mode,"max timer gap",probe.maxGapMs.toFixed(1),"ms",
                "worker",probe.workerMs?.toFixed(1)??"off","timer ticks",probe.ticks,
                "decoded bytes",probe.bytes,"frame",hash);
            assert.deepEqual(errors,[]);
        }
        await page.close();
    }
} finally {
    await browser?.close();
    server.close();
}
