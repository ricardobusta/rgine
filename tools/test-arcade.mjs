import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild, openSample} from "./browser-host.mjs";
import assert from "node:assert/strict";
import {mkdir} from "node:fs/promises";

const captures = "samples/gallery/.rgine/captures";
await mkdir(captures,{recursive:true});
const {server,base} = process.argv[2].startsWith("http:") ? {base:process.argv[2]} : await hostBuild(process.argv[2]);
let browser;
try {
    browser = await chromium.launch({channel:"chrome",headless:true});
    for (const mode of ["default","webgl2"]) {
        const page = await browser.newPage({viewport:{width:768,height:672},hasTouch:true});
        page.setDefaultTimeout(6000);
        const errors=[];
        page.on("pageerror",error=>errors.push(String(error)));
        page.on("console",msg=>{if(msg.type()==="error" && !msg.text().includes("404")) errors.push(msg.text());});
        await page.addInitScript(()=>{
            let frame,now;
            window.requestAnimationFrame=callback=>{frame=callback;};
            window.advance = async ticks => {
                if (now===undefined) {
                    now = performance.now();
                    performance.now = () => now;
                }
                while(ticks>0){
                    const count=Math.min(6,ticks);
                    now+=count*1000/60;
                    await frame(now);
                    ticks-=count;
                }
            };
        });
        const step=n=>page.evaluate(n=>window.advance(n),n);
        const press=async key=>{await page.keyboard.press(key);await step(1);};
        const hold=async (key,n,jump=false)=>{
            await page.keyboard.down(key);
            if(jump)await page.keyboard.press("Space");
            await step(n);
            await page.keyboard.up(key);
        };
        const shot=async label=>{
            const png=await page.screenshot({path:captures+"/"+mode+"-"+label+".png"});
            if(typeof label!=="number")return;
            // The centre strip excludes the CSS HUD. Every 3x3 block should be one texel.
            const stats=await page.evaluate(async ({png,label})=>{
                const bitmap=await createImageBitmap(new Blob([png],{type:"image/png"}));
                const ctx=new OffscreenCanvas(bitmap.width,bitmap.height).getContext("2d");
                ctx.drawImage(bitmap,0,0);
                const data=new Uint32Array(ctx.getImageData(153,153,462,345).data.buffer);
                let mixed=0;
                for(let y=0;y<345;y+=3)for(let x=0;x<462;x+=3){
                    const i=y*462+x;
                    if(data[i]!==data[i+2]||data[i]!==data[i+924])mixed++;
                }
                const point={7:[330,420],8:[385,390],9:[386,310]}[label];
                return {mixed,colors:new Set(data).size,rgb:point&&[...ctx.getImageData(...point,1,1).data]};
            },{png:new Uint8Array(png),label});
            assert(stats.colors>=6,"empty stage "+label);
            if(label!==3)assert.equal(stats.mixed,0,"pixel grid stage "+label);
            const color=stats.rgb;
            if(label===7||label===8)assert(color[0]>160 && color[2]<100,"fox or kart missing "+color);
            if(label===9)assert(color[2]>130 && color[1]<120,"slime missing "+color);
        };
        try {
            await page.goto(base+"/project.json");
            await page.evaluate(async()=>{
                const {openSaves}=await import("./saves.js");
                const saves=await openSaves("rgine.gallery");
                await saves.replace("checkpoint",1,{version:1,games:{arcade:{version:1,completed:["push","push"]}}});
                saves.close();
            });
            const loadProgress=()=>page.evaluate(async()=>{
                const {openSaves}=await import("./saves.js");
                const saves=await openSaves("rgine.gallery");
                try {
                    return await saves.load("checkpoint");
                } finally {
                    saves.close();
                }
            });
            const stored=completed=>({version:1,payload:{version:1,games:{arcade:{version:2,completed}}}});
            const progress=page.locator('[data-bind="completionCount"]');
            await page.goto(base+"/?backend="+mode);
            await page.waitForFunction(()=>document.querySelector("canvas").dataset.backend,null,{polling:50});
            await step(4);
            await page.locator('canvas[data-save="saved"]').waitFor();
            assert.deepEqual(await loadProgress(),stored(["push"]),"the menu must commit the migrated record");
            assert.equal(await progress.textContent(),"1");
            const dimensions=()=>page.evaluate(()=>[document.querySelector("canvas").width,document.querySelector("canvas").height]);
            assert.deepEqual(await dimensions(),[768,672],"the canvas keeps the display resolution");
            assert.equal(await page.locator("canvas").getAttribute("data-backend"), mode==="webgl2"?"Gl":"BrowserWebGpu");
            await shot("menu");
            for(let i=1;i<=9;i++){
                await openSample(page,"retro_"+i,step);
                await step(1);
                await shot(i);
                if(i===1){
                    await hold("d",14); await hold("d",42,true); await hold("d",45,true);
                } else if(i===2){
                    await hold("d",21);await hold("a",21);await hold("s",11);await hold("d",21);
                } else if(i===3){
                    await press("Space");await hold("a",24);await press("Space");await hold("d",48);await press("Space");
                } else if(i===4){
                    await press("Space");await press("Space");await step(270);
                } else if(i===5){
                    await hold("w",38);
                    for (const ticks of [60,76,60,38]){await hold("d",16);await hold("w",ticks);}
                } else if(i===6){
                    await hold("d",28);await press("Space");await step(14);await press("Space");await hold("d",65);
                } else if(i===7){
                    await hold("w",40,true);await hold("d",40,true);await hold("w",40,true);
                } else if(i===8){
                    await page.keyboard.down("w");await hold("a",40);await step(70);
                    await hold("d",80);await step(20);await hold("a",40);await step(90);
                    await page.keyboard.up("w");
                } else {
                    await hold("w",33);await press("Space");await step(14);await press("Space");
                    await hold("w",6);await hold("d",25);await hold("w",39);
                }
                assert.equal(await page.locator(".win").isVisible(),true,"stage "+i);
                assert.equal(await page.locator("h2").textContent(),"Stage clear!");
                if(i===1)await page.waitForFunction(()=>document.querySelector("canvas").dataset.audio==="running",null,{polling:50});
                await press("r");
                assert.equal(await page.locator(".win").isVisible(),false);
                await press("Escape");
                assert.equal(await page.locator("h1").textContent(),"Rgine Gallery");
                assert.equal(await progress.textContent(),String(Math.max(2,i)),
                    "returning to the menu preserves progress without counting a repeated clear");
            }
            const allStages=["push","jump","aim","command","drive","quest","leap","kart","grove"];
            await page.locator('canvas[data-save="saved"]').waitFor();
            assert.deepEqual(await loadProgress(),stored(allStages));
            await page.reload();
            await page.locator("canvas[data-backend]").waitFor();
            await step(4);
            assert.equal(await progress.textContent(),"9");
            await page.setViewportSize({width:390,height:844});
            await page.waitForFunction(()=>document.querySelector("canvas").width===390,null,{polling:50});
            await openSample(page,"retro_6",step);await step(2);
            await shot("portrait");
            const center=async selector=>{
                const box=await page.locator(selector).boundingBox();
                return {x:box.x+box.width/2,y:box.y+box.height/2};
            };
            const stick=await center("[data-stick]:not([data-floating])");
            const button=await center('[data-button="press"]');
            const session=await page.context().newCDPSession(page);
            const touch=(type,...touchPoints)=>session.send("Input.dispatchTouchEvent",{type,touchPoints});
            const right={...stick,id:1,x:stick.x+40};
            await touch("touchStart",{...stick,id:1});
            await touch("touchMove",right);
            await step(28);
            await touch("touchStart",right,{...button,id:2});
            await step(1);
            await touch("touchCancel");
            await step(14);
            assert.equal(await page.locator("[data-active]").count(),0);
            await touch("touchStart",{...button,id:2});await step(1);await touch("touchEnd");
            await touch("touchStart",right);await step(65);await touch("touchEnd");
            assert.equal(await page.locator(".win").isVisible(),true,"virtual stick + attack");
            await press("Escape");
            await shot("portrait-menu");
            await page.locator('.grid [data-action="retro_8"]').tap();
            await step(2);
            await shot("portrait-kart");
            const gas=await center('[data-button="hold"]');
            const left={...stick,id:1,x:stick.x-40};
            const pedal={...gas,id:2};
            const steer=async dir=>{
                await touch("touchMove",{...stick,x:stick.x+40*dir,id:1},pedal);
                await page.waitForFunction(direction=>{
                    const knob=parseFloat(document.querySelector("[data-stick]:not([data-floating])").style.getPropertyValue("--stick-x"));
                    return direction===0 ? Math.abs(knob)<1 : direction*knob>25;
                },dir,{polling:20});
            };
            await touch("touchStart",left);
            await touch("touchStart",left,pedal);
            await step(40);
            await steer(0);
            await step(70);
            assert.match(await page.locator(".score").textContent(),/^1 \/ 3/);
            await steer(1);
            await step(80);await steer(0);await step(20);
            await steer(-1);
            await step(40);await steer(0);await step(55);await touch("touchEnd");
            assert.equal(await page.locator("h2").textContent(),"Stage clear!");
            if(process.argv[2].startsWith("http:")){
                const meter=page.locator("#rgine-stats");
                await press("Escape");await press("F3");
                const sample=async scene=>{
                    for(let i=0;i<32;i++){
                        await step(1);
                        // The simulated clock advances faster than GPU map callbacks.
                        if(i%4===3) await page.waitForTimeout(16);
                    }
                    const entry=JSON.parse(await meter.getAttribute("data-resources"));
                    const timing=JSON.parse(await meter.getAttribute("data-timings"));
                    assert.equal(timing.scene,scene);
                    assert(timing.fps>0 && timing.frameP95Ms>0);
                    if(mode==="webgl2") assert.equal(timing.gpu,null);
                    if(timing.gpu){
                        assert.equal(timing.gpu.invalid,0);
                        assert(timing.gpu.pending<=4);
                        assert(timing.gpu.positive+timing.gpu.zero>0);
                        if(timing.gpu.positive)assert(timing.gpu.p95Ms>0);
                        else assert.equal(timing.gpu.p95Ms,null);
                    }else assert.match(await meter.textContent(),/GPU timestamps unavailable/);
                    assert.equal(entry.scene,scene);
                    assert.equal(entry.transferBytes,0,"transfer bytes must be released after activation");
                    assert.equal(Object.values(entry.gpuAssets).reduce((a,b)=>a+b),entry.gpuAssetBytes);
                    return entry;
                };
                const menu=await sample("menu");
                assert.equal(menu.gpuAssets.spriteBytes,0);
                assert.equal(menu.gpuAssets.atlasBytes,0);
                assert.equal(menu.gpuAssets.geometryBytes,0);
                let previous;
                for(let cycle=0;cycle<4;cycle++){
                    await openSample(page,"retro_7",step);
                    const scene=await sample("leap");
                    assert.equal(scene.gpuAssets.atlasBytes,0);
                    assert.equal(scene.gpuAssets.spriteBytes,0);
                    assert(scene.gpuAssets.geometryBytes>0 && scene.gpuAssets.poseBytes>0);
                    if(previous)assert.deepEqual(scene,previous);
                    previous=scene;
                    await press("Escape");
                    assert.deepEqual(await sample("menu"),menu);
                }
                console.log(mode,"stable menu and leap GPU asset bytes",menu.gpuAssetBytes,previous.gpuAssetBytes);
                await press("F3");
                assert(await meter.isHidden());
                assert.equal(await meter.getAttribute("data-timings"),null);
            }else{
                assert.equal(await page.locator("#rgine-stats").count(),0);
            }
            assert.deepEqual(errors,[]);
            console.log(mode,await page.locator("canvas").getAttribute("data-backend"),"nine routes, restart, menu, portrait and simultaneous touch passed");
        } catch(error) {
            console.error(errors,await page.locator("body").innerText());
            throw error;
        } finally {await page.close();}
    }
    for (const [tag,title,direction] of [
        ["ar","معرض Rgine","rtl"],
        ["ja","Rgine ギャラリー","ltr"]
    ]) {
        const page=await browser.newPage({viewport:{width:768,height:672}});
        page.setDefaultTimeout(6000);
        await page.addInitScript(()=>{
            let frame,now;
            window.requestAnimationFrame=callback=>{frame=callback;};
            window.advance=async ticks=>{
                if(now===undefined){now=performance.now();performance.now=()=>now;}
                while(ticks-->0){now+=1000/60;await frame(now);}
            };
        });
        await page.goto(base+"/?locale="+tag);
        await page.waitForFunction(()=>document.querySelector("canvas").dataset.backend,null,{polling:50});
        await page.evaluate(()=>window.advance(2));
        assert.equal(await page.locator("html").getAttribute("lang"),tag);
        assert.equal(await page.locator("main").getAttribute("dir"),direction);
        assert.equal(await page.locator("h1").textContent(),title);
        assert.equal(await page.locator('[data-l10n="genre_platformer"]').textContent(),"Platformer",
            "missing locale key should use the configured fallback catalog");
        await page.close();
    }
    const saveContext=await browser.newContext({viewport:{width:768,height:672}});
    const seedPage=await saveContext.newPage();
    await seedPage.goto(base+"/project.json");
    await seedPage.evaluate(async()=>{
        const {openSaves}=await import("./saves.js");
        const saves=await openSaves("rgine.gallery");
        await saves.replace("locale",1,"ja");
        saves.close();
    });
    await seedPage.close();
    const switchPage=await saveContext.newPage();
    switchPage.setDefaultTimeout(6000);
    await switchPage.addInitScript(()=>{
        let frame,now;
        window.requestAnimationFrame=callback=>{frame=callback;};
        window.advance=async ticks=>{
            if(now===undefined){now=performance.now();performance.now=()=>now;}
            while(ticks-->0){now+=1000/60;await frame(now);}
        };
    });
    await switchPage.goto(base+"/");
    await switchPage.waitForFunction(()=>document.querySelector("canvas").dataset.backend,null,{polling:50});
    const enter=async()=>{
        await switchPage.evaluate(()=>window.advance(2));
    };
    await enter();
    assert.equal(await switchPage.locator("h1").textContent(),"Rgine ギャラリー",
        "legacy locale preference should migrate before the first HUD frame");
    assert.deepEqual(await switchPage.evaluate(async()=>{
        const {openSaves}=await import("./saves.js");
        const saves=await openSaves("rgine.gallery");
        const record=await saves.load("locale");saves.close();return record;
    }),{version:2,payload:{tag:"ja"}});
    await switchPage.locator('[data-action="settings"]').click();
    await enter();
    assert.equal(await switchPage.locator("h1").textContent(),"設定");
    await switchPage.locator('[data-locale="ar"]').click();
    assert.equal(await switchPage.locator("h1").textContent(),"الإعدادات");
    assert.equal(await switchPage.locator('[data-locale="ar"]').getAttribute("aria-pressed"),"true");
    await switchPage.waitForFunction(async()=>{
        const {openSaves}=await import("./saves.js");
        const saves=await openSaves("rgine.gallery");
        const record=await saves.load("locale");saves.close();
        return record?.version===2&&record.payload.tag==="ar";
    });
    await switchPage.locator('[data-action="Escape"]').click();
    await enter();
    assert.equal(await switchPage.locator("h1").textContent(),"معرض Rgine");
    await switchPage.locator('.grid [data-action="retro_1"]').click();
    await switchPage.evaluate(()=>window.advance(2));
    await switchPage.locator(".top [data-action=Escape]").click();
    await switchPage.evaluate(()=>window.advance(2));
    assert.equal(await switchPage.locator("h1").textContent(),"معرض Rgine",
        "the selected locale should survive scene changes");
    await switchPage.reload();
    await switchPage.waitForFunction(()=>document.querySelector("canvas").dataset.backend,null,{polling:50});
    await enter();
    assert.equal(await switchPage.locator("h1").textContent(),"معرض Rgine",
        "the selected locale should survive reloads");
    await saveContext.close();
    console.log("Arabic RTL, Japanese CJK and per-key fallback passed");
} finally {await browser?.close();server?.close();}
