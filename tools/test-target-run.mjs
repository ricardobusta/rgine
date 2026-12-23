import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild, openSample} from "./browser-host.mjs";
import assert from "node:assert/strict";

const directory=process.argv[2];
assert(directory,"usage: node tools/test-target-run.mjs BUILD_DIRECTORY");
const {server,base}=await hostBuild(directory);
let browser;
try{
    browser=await chromium.launch({channel:"chrome",headless:true});
    for(const mode of ["default","webgl2"]){
        const page=await browser.newPage({viewport:{width:960,height:720}});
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
        const step=ticks=>page.evaluate(n=>window.advance(n),ticks);
        try{
            await page.goto(base+"/?backend="+mode);
            await page.waitForFunction(()=>document.querySelector("canvas").dataset.backend,null,{polling:50});
            await step(2);
            await openSample(page,3,step);

            await page.keyboard.press("Space");
            await step(1);
            assert.equal(await page.locator(".panel").nth(0).innerText(),"SCORE\n1 / 5");
            assert.equal(await page.locator(".panel").nth(1).innerText(),"BEST\n1");
            await page.waitForTimeout(100);
            assert.equal(await page.locator("canvas").getAttribute("data-save"),"saved",
                mode+" best score checkpoint did not finish");

            await page.locator('.top [data-action="pause"]').click();
            await step(1);
            assert.equal(await page.locator(".modal h2").first().textContent(),"Paused");
            await page.keyboard.press("Space");
            await step(20);
            assert.equal(await page.locator(".panel").nth(0).innerText(),"SCORE\n1 / 5",
                "paused simulation must ignore fire input and scheduled gameplay ticks");

            await page.locator('.modal [data-action="pause"]').click();
            await step(1);
            await page.reload();
            await page.waitForFunction(()=>document.querySelector("canvas").dataset.backend,null,{polling:50});
            await step(2);
            await openSample(page,3,step);
            assert.equal(await page.locator(".panel").nth(0).innerText(),"SCORE\n0 / 5");
            assert.equal(await page.locator(".panel").nth(1).innerText(),"BEST\n1",
                "best score must survive application reload");

            await page.locator('.top [data-action="restart"]').click();
            await step(1);
            assert.equal(await page.locator(".panel").nth(0).innerText(),"SCORE\n0 / 5");
            assert.equal(await page.locator(".panel").nth(1).innerText(),"BEST\n1");
            assert.deepEqual(errors,[]);
            console.log(mode,"aim/fire, pause, saved best score and retry passed");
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
