// Check a pixel-perfect camera beside a realistic one, and memory across view style switches.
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
        page.setDefaultTimeout(30000);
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
        const step=n=>page.evaluate(n=>window.advance(n),n);
        // Count the blocks of one logical pixel whose corners differ.
        const blocks=async(x,y,width,height,size)=>{
            const png=await page.screenshot({clip:{x,y,width,height}});
            return page.evaluate(async({png,width,height,size})=>{
                const bitmap=await createImageBitmap(new Blob([new Uint8Array(png)],{type:"image/png"}));
                const ctx=new OffscreenCanvas(width,height).getContext("2d");
                ctx.drawImage(bitmap,0,0);
                const data=new Uint32Array(ctx.getImageData(0,0,width,height).data.buffer);
                let mixed=0;
                for(let y=0;y<height;y+=size)for(let x=0;x<width;x+=size){
                    const i=y*width+x;
                    if(data[i]!==data[i+size-1]||data[i]!==data[i+(size-1)*width])mixed++;
                }
                return {mixed,colors:new Set(data).size};
            },{png:[...png],width,height,size});
        };
        const open=async title=>{
            await page.waitForFunction(title=>document.querySelector('[data-bind="title"]')?.textContent===title,
                title,{polling:50});
            // The panel samples its counters every 30 frames.
            await step(36);
            const stats=JSON.parse(await page.locator("#rgine-stats").getAttribute("data-resources"));
            return {assets:stats.gpuAssets,targets:stats.gpuTargetBytes};
        };
        const realistic="Realistic view with a pixel-perfect map";
        const pixel="Pixel-perfect sprites over a realistic view";
        try{
            await page.goto(base+"?backend="+mode+"&stats=1");
            await page.waitForFunction(()=>document.querySelector("canvas")?.dataset.backend,null,{polling:50});
            await page.waitForFunction(()=>document.querySelector("#rgine-stats"),null,{polling:50});
            await step(1);
            await openSample(page,8,step);
            const baseline=await open(realistic);
            assert(baseline.targets>0,"camera targets must be counted");
            assert.deepEqual(await page.locator("canvas").evaluate(c=>[c.width,c.height]),[1280,720]);
            // The 64 by 64 map is enlarged four times in its corner of the full-resolution view.
            const map=await blocks(954,74,256,256,4);
            assert(map.colors>=6,"empty map");
            assert.equal(map.mixed,0,"the map must stay on its pixel grid");
            assert((await blocks(400,100,256,256,4)).mixed>200,"the main view must use the full resolution");
            let other;
            for(let i=0;i<3;i++){
                await page.keyboard.press("Space");
                await step(1);
                const stats=await open(pixel);
                assert(stats.assets.atlasBytes>0&&stats.assets.spriteBytes>0);
                assert.deepEqual(stats,other??stats,"pixel scene memory after switch "+i);
                other=stats;
                await page.keyboard.press("Space");
                await step(1);
                assert.deepEqual(await open(realistic),baseline,"realistic scene memory after switch "+i);
            }
            assert.deepEqual(errors,[]);
            console.log(mode,await page.locator("canvas").getAttribute("data-backend"),
                "mixed views passed, target bytes",baseline.targets,other.targets);
        }catch(error){
            console.error(errors,await page.locator("body").innerText());
            throw error;
        }finally{await page.close();}
    }
}finally{
    await browser?.close();
    lines.close();
    server.kill();
}
