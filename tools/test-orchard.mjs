import {hostBuild, openSample, launchChrome, patience} from "./browser-host.mjs";
import assert from "node:assert/strict";

const directory=process.argv[2];
assert(directory,"usage: node tools/test-orchard.mjs BUILD_DIRECTORY");
const {server,base}=await hostBuild(directory);
let browser;
try{
    browser=await launchChrome();
    for(const mode of ["default","webgl2"]){
        const context=await browser.newContext({viewport:{width:900,height:760}});
        const seed=await context.newPage();
        await seed.goto(base+"/project.json");
        await seed.evaluate(async()=>{
            const {openSaves}=await import("./saves.js");
            const saves=await openSaves("rgine.gallery");
            await saves.replace("checkpoint",1,{version:1,games:{orchard:{version:1,last:1000,pending:5,credits:12,level:1}}});
            saves.close();
        });
        await seed.close();

        const page=await context.newPage();
        page.setDefaultTimeout(30000 * patience);
        const errors=[];
        page.on("pageerror",error=>errors.push(String(error)));
        page.on("console",message=>{
            if(message.type()==="error"&&!message.text().includes("404"))errors.push(message.text());
        });
        await page.addInitScript(()=>{
            let frame,now,calendar=1005;
            window.requestAnimationFrame=callback=>{frame=callback;};
            Date.now=()=>calendar*1000;
            window.setCalendar=value=>{calendar=value;};
            window.advance=async ticks=>{
                if(now===undefined){now=performance.now();performance.now=()=>now;}
                while(ticks-->0){now+=16.667;await frame(now);await window.gpuIdle?.();}
            };
        });
        await page.goto(base+"/?backend="+mode);
        await page.waitForFunction(()=>document.querySelector("canvas").dataset.backend,null,{polling:50});
        assert.equal(await page.locator("canvas").getAttribute("data-backend"),mode==="webgl2"?"Gl":"BrowserWebGpu");
        await page.evaluate(()=>window.advance(1));
        await openSample(page,6,ticks=>page.evaluate(n=>window.advance(n),ticks));
        const text=key=>page.locator(`[data-bind=${key}]`).first().textContent();
        assert.equal(await text("credits"),"27","an older save should turn its harvest into coins");
        const step=async ticks=>page.evaluate(n=>window.advance(n),ticks);
        const press=async action=>{await page.locator(`[data-action="${action}"]`).first().click();await step(1);};

        // A tap on the front tree picks its fruit. The ray follows the camera of the scene.
        await page.evaluate(()=>window.setCalendar(1015));
        await step(1);
        await page.mouse.click(450,500);
        await step(1);
        assert.equal(await text("basket0"),"3","a tap on the middle tree should pick three apples");
        await press("claim");
        assert.equal(await text("basket0"),"8");
        await step(180);
        await press("sell_1");
        assert.equal(await text("credits"),"37","the first guest pays ten coins for two apples");
        assert.equal(await text("doneText"),"1 / 20");
        await page.waitForFunction(()=>document.querySelector("canvas").dataset.save!=="pending",null,{polling:50});
        assert.equal(await page.locator("canvas").getAttribute("data-save"),"saved",
            mode+" IndexedDB checkpoint did not finish");

        await page.reload();
        await page.waitForFunction(()=>document.querySelector("canvas").dataset.backend,null,{polling:50});
        await page.evaluate(()=>window.advance(1));
        await openSample(page,6,ticks=>page.evaluate(n=>window.advance(n),ticks));
        assert.equal(await text("credits"),"37","sold fruit should survive an application reload");
        assert.equal(await text("basket0"),"6");

        await page.evaluate(()=>window.setCalendar(500000));
        await step(1);
        await press("claim");
        assert.equal(await text("basket0"),"15","a tree holds at most three fruits after a long absence");
        await press("gift");

        await page.locator('[data-action="service_request"]').click();
        await page.evaluate(()=>window.advance(1));
        await page.locator('[data-fake-reward="cancelled"]').click();
        await page.evaluate(()=>window.advance(1));
        assert.equal(await text("credits"),"37",
            "cancelled fake service must not grant a reward");
        for(const outcome of ["failed","unavailable"]){
            await page.locator('[data-action="service_request"]').click();
            await page.evaluate(()=>window.advance(1));
            await page.locator(`[data-fake-reward="${outcome}"]`).click();
            await page.evaluate(()=>window.advance(1));
            assert.equal(await text("credits"),"37");
        }
        await page.locator('[data-fake-reward="confirmed"]').click();
        await page.evaluate(()=>window.advance(1));
        assert.equal(await text("credits"),"37",
            "a reward without an accepted request must be ignored");
        await page.locator('[data-action="service_request"]').click();
        await page.evaluate(()=>window.advance(1));
        await page.locator('[data-fake-reward="confirmed"]').click();
        await page.evaluate(()=>window.advance(1));
        assert.equal(await text("credits"),"37");
        await page.locator('[data-fake-reward="accepted"]').click();
        await page.evaluate(()=>window.advance(1));
        await page.locator('[data-fake-reward="confirmed"]').click();
        await page.evaluate(()=>window.advance(1));
        assert.equal(await text("credits"),"77");
        await page.locator('[data-fake-reward="confirmed"]').click();
        await page.evaluate(()=>window.advance(1));
        assert.equal(await text("credits"),"77",
            "duplicate provider results must not pay twice");
        await page.locator('[data-action="review_request"]').click();
        await page.evaluate(()=>window.advance(1));
        await page.locator('[data-fake-review="accepted"]').click();
        await page.evaluate(()=>window.advance(1));
        assert.match(await page.locator('[data-service-diagnostic]').textContent(),
            /review_prompts: accepted \(delivered\)/);
        await page.locator('[data-fake-review="closed"]').click();
        await page.evaluate(()=>window.advance(1));
        assert.match(await page.locator('[data-service-diagnostic]').textContent(),
            /review_prompts: closed \(delivered\)/);
        assert.equal(await text("credits"),"77",
            "a review prompt must not grant a reward");
        await page.locator('canvas[data-save="saved"]').waitFor();
        await page.reload();
        await page.waitForFunction(()=>document.querySelector("canvas").dataset.backend,null,{polling:50});
        await page.evaluate(()=>window.advance(1));
        await openSample(page,6,ticks=>page.evaluate(n=>window.advance(n),ticks));
        assert.equal(await text("credits"),"77");
        await press("gift");
        await page.locator('[data-fake-reward="confirmed"]').click();
        await page.evaluate(()=>window.advance(1));
        assert.equal(await text("credits"),"77",
            "a restored balance cannot accept a callback from a previous page session");
        assert.deepEqual(errors,[]);
        console.log(mode,"save migration, taps, orders, capped growth and fake provider outcomes passed");
        await context.close();
    }
}finally{
    await browser?.close();
    server?.close();
}
