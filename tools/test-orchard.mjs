import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild, openSample} from "./browser-host.mjs";
import assert from "node:assert/strict";

const directory=process.argv[2];
assert(directory,"usage: node tools/test-orchard.mjs BUILD_DIRECTORY");
const {server,base}=await hostBuild(directory);
let browser;
try{
    browser=await chromium.launch({channel:"chrome",headless:true});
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
        page.setDefaultTimeout(7000);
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
                while(ticks-->0){now+=1000/60;await frame(now);}
            };
        });
        await page.goto(base+"/?backend="+mode);
        await page.waitForFunction(()=>document.querySelector("canvas").dataset.backend,null,{polling:50});
        await page.evaluate(()=>window.advance(1));
        await openSample(page,6,ticks=>page.evaluate(n=>window.advance(n),ticks));
        assert.equal(await page.locator("[data-bind=credits]").textContent(),"12");
        assert.equal(await page.locator("[data-bind=pending]").textContent(),"10",
            "legacy save should migrate and accrue through the controlled startup interval");
        assert.equal(await page.locator("[data-bind=rate]").textContent(),"3");

        await page.evaluate(()=>window.setCalendar(1015));
        await page.evaluate(()=>window.advance(1));
        assert.equal(await page.locator("[data-bind=pending]").textContent(),"20");
        await page.locator('[data-action="claim"]').click();
        await page.evaluate(()=>window.advance(1));
        assert.equal(await page.locator("[data-bind=credits]").textContent(),"72");
        assert.equal(await page.locator("[data-bind=pending]").textContent(),"0");
        await page.waitForTimeout(100);
        assert.equal(await page.locator("canvas").getAttribute("data-save"),"saved",
            mode+" IndexedDB checkpoint did not finish");

        await page.reload();
        await page.waitForFunction(()=>document.querySelector("canvas").dataset.backend,null,{polling:50});
        await page.evaluate(()=>window.advance(1));
        await openSample(page,6,ticks=>page.evaluate(n=>window.advance(n),ticks));
        assert.equal(await page.locator("[data-bind=credits]").textContent(),"72",
            "claimed progress should survive an application reload");
        assert.equal(await page.locator("[data-bind=claims]").textContent(),"1");

        await page.evaluate(()=>window.setCalendar(50000));
        await page.evaluate(()=>window.advance(1));
        assert.equal(await page.locator("[data-bind=pending]").textContent(),"7200",
            "offline production must stop at the upgraded storage cap");
        await page.locator('[data-action="claim"]').click();
        await page.evaluate(()=>window.advance(1));
        assert.equal(await page.locator("[data-bind=credits]").textContent(),"21672");

        await page.locator('[data-action="service_request"]').click();
        await page.evaluate(()=>window.advance(1));
        await page.locator('[data-fake-reward="cancelled"]').click();
        await page.evaluate(()=>window.advance(1));
        assert.equal(await page.locator("[data-bind=credits]").textContent(),"21672",
            "cancelled fake service must not grant a reward");
        for(const outcome of ["failed","unavailable"]){
            await page.locator('[data-action="service_request"]').click();
            await page.evaluate(()=>window.advance(1));
            await page.locator(`[data-fake-reward="${outcome}"]`).click();
            await page.evaluate(()=>window.advance(1));
            assert.equal(await page.locator("[data-bind=credits]").textContent(),"21672");
        }
        await page.locator('[data-fake-reward="confirmed"]').click();
        await page.evaluate(()=>window.advance(1));
        assert.equal(await page.locator("[data-bind=credits]").textContent(),"21672",
            "a reward without an accepted request must be ignored");
        await page.locator('[data-action="service_request"]').click();
        await page.evaluate(()=>window.advance(1));
        await page.locator('[data-fake-reward="confirmed"]').click();
        await page.evaluate(()=>window.advance(1));
        assert.equal(await page.locator("[data-bind=credits]").textContent(),"21672");
        await page.locator('[data-fake-reward="accepted"]').click();
        await page.evaluate(()=>window.advance(1));
        await page.locator('[data-fake-reward="confirmed"]').click();
        await page.evaluate(()=>window.advance(1));
        assert.equal(await page.locator("[data-bind=credits]").textContent(),"21712");
        await page.locator('[data-fake-reward="confirmed"]').click();
        await page.evaluate(()=>window.advance(1));
        assert.equal(await page.locator("[data-bind=credits]").textContent(),"21712",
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
        assert.equal(await page.locator("[data-bind=credits]").textContent(),"21712",
            "a review prompt must not grant a reward");
        await page.locator('canvas[data-save="saved"]').waitFor();
        await page.reload();
        await page.waitForFunction(()=>document.querySelector("canvas").dataset.backend,null,{polling:50});
        await page.evaluate(()=>window.advance(1));
        await openSample(page,6,ticks=>page.evaluate(n=>window.advance(n),ticks));
        assert.equal(await page.locator("[data-bind=credits]").textContent(),"21712");
        await page.locator('[data-fake-reward="confirmed"]').click();
        await page.evaluate(()=>window.advance(1));
        assert.equal(await page.locator("[data-bind=credits]").textContent(),"21712",
            "a restored balance cannot accept a callback from a previous page session");
        assert.deepEqual(errors,[]);
        console.log(mode,"save migration, accelerated growth, cap, claims and fake provider outcomes passed");
        await context.close();
    }
}finally{
    await browser?.close();
    server?.close();
}
