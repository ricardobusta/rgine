import {hostBuild, openSample, launchChrome, patience} from "./browser-host.mjs";
import assert from "node:assert/strict";

const directory=process.argv[2];
assert(directory,"usage: node tools/test-target-run.mjs BUILD_DIRECTORY");
const {server,base}=await hostBuild(directory);
let browser;
try{
    browser=await launchChrome();
    for(const mode of ["default","webgl2"]){
        const page=await browser.newPage({viewport:{width:960,height:720}});
        page.setDefaultTimeout(7000 * patience);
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
                while(ticks>0){const count=Math.min(6,ticks);now += count * 16.667;await frame(now);await window.gpuIdle?.();ticks-=count;}
            };
        });
        const step=ticks=>page.evaluate(n=>window.advance(n),ticks);
        try{
            await page.goto(base+"/?backend="+mode);
            await page.waitForFunction(()=>document.querySelector("canvas").dataset.backend,null,{polling:50});
            assert.equal(await page.locator("canvas").getAttribute("data-backend"),mode==="webgl2"?"Gl":"BrowserWebGpu");
            await step(2);
            const panel=index=>page.locator(".score div").nth(index).innerText();
            const note=()=>page.locator("[data-bind=notice]").textContent();
            const click=async()=>{await page.mouse.down();await step(1);await page.mouse.up();};
            const captured=()=>page.evaluate(()=>!!document.pointerLockElement);
            // Returns the place of the mouse. Any move from there turns the view.
            const opened=async()=>{
                const card=await page.locator('.grid [data-action="2"]').boundingBox();
                let mouse=[card.x+card.width/2,card.y+card.height/2];
                await openSample(page,2,step);
                // The loading panel can release the mouse. Then the first click takes it back.
                if(!await captured()){
                    mouse=[480,300];
                    await page.mouse.click(...mouse);
                    await page.waitForFunction(()=>document.pointerLockElement,null,{polling:50});
                    await step(1);
                }
                assert.equal(await panel(0),"Score\n0");
                return mouse;
            };
            const [x,y]=await opened();
            await click();
            assert.match(await note(),/^(Miss|Blocked)$/,"a mouse click must fire");
            // Aim lower and wait for a monster to walk into the line of fire.
            await page.mouse.move(x,y+33);
            for(let shot=0;shot<60&&await panel(0)==="Score\n0";shot++){
                await click();
                await step(17);
            }
            assert.notEqual(await panel(0),"Score\n0","a shot along the view must reach a monster");

            await page.keyboard.press("p");
            await step(1);
            await page.waitForFunction(()=>!document.pointerLockElement,null,{polling:50});
            assert.equal(await page.locator(".panel h2").first().textContent(),"Paused");
            const time=await panel(2);
            await step(30);
            assert.equal(await panel(2),time,"paused time must stand still");
            await page.locator('.panel [data-action="p"]').first().click();
            await page.waitForFunction(()=>document.pointerLockElement,null,{polling:50});
            await step(1);
            await page.keyboard.press("p");
            await step(1);
            await page.locator('.panel [data-action="restart"]').first().click();
            await step(1);
            assert.equal(await panel(0),"Score\n0");
            assert.equal(await panel(2),"Wave\n1 / 5");

            // A better score than the stored one is kept across reloads.
            await page.evaluate(async()=>{
                const {openSaves}=await import("./saves.js");
                const saves=await openSaves("rgine.gallery");
                await saves.replace("checkpoint",1,{version:1,games:{target_run:{version:1,bestScore:40}}});
                saves.close();
            });
            await page.reload();
            await page.waitForFunction(()=>document.querySelector("canvas").dataset.backend,null,{polling:50});
            await step(2);
            await opened();
            assert.equal(await panel(3),"Best\n40");
            assert.deepEqual(errors,[]);
            console.log(mode,"mouse fire, moving targets, pause, retry and best score passed");
        }catch(error){
            console.error(errors,await page.locator("body").innerText());
            throw error;
        }
        await page.close();
    }
}finally{
    await browser?.close();
    server.close();
}
