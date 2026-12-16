import { chromium } from "../.toolchain/node_modules/playwright-core/index.mjs";
import { hostBuild } from "./browser-host.mjs";
import { readFile } from "node:fs/promises";
import assert from "node:assert/strict";
import { join } from "node:path";

const directory = process.argv[2];
assert(directory, "usage: node tools/test-web.mjs BUILD_DIRECTORY");
const index = JSON.parse(await readFile(join(directory,"project.json")));
assert(!Object.keys(index.files).some(path => path.endsWith("opening.json") || path.endsWith("reflow.json") || path.endsWith("offline.json")));
assert((await readFile(join(directory,"NOTICES.txt"),"utf8")).includes("Rgine contributors"));
assert((await readFile(join(directory,"NOTICES.txt"),"utf8")).includes("Rhai 1.27.0 (MIT OR Apache-2.0)"));
const {server, base} = await hostBuild(directory);
let browser;
try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const mode of ["default","webgl2"]) {
        const page = await browser.newPage({viewport:{width:800,height:500},hasTouch:true});
        await page.addInitScript(()=>{
            window.audioProbe={decoded:0,started:0};
            const decode=AudioContext.prototype.decodeAudioData;
            AudioContext.prototype.decodeAudioData=function(...args){
                audioProbe.decoded++;
                return decode.apply(this,args);
            };
            const start=AudioBufferSourceNode.prototype.start;
            AudioBufferSourceNode.prototype.start=function(...args){
                audioProbe.started++;
                return start.apply(this,args);
            };
        });
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        page.on("console", message => {
            if (message.type() === "error" && !message.text().includes("404")) errors.push(message.text());
        });
        await page.goto(base + "/?backend=" + mode);
        await page.waitForFunction(() => document.querySelector("canvas").dataset.backend || document.querySelector("#status").textContent !== "Loading…", null, {timeout:10000});
        assert.deepEqual(errors, []);
        const backend = await page.locator("canvas").getAttribute("data-backend");
        if (mode === "webgl2") assert.equal(backend,"Gl");
        assert(backend);
        const result = await page.evaluate(async mode => {
            const {openSaves} = await import("./saves.js");
            let saves = await openSaves("contract-" + mode);
            await saves.transact("main", "initial", 1, () => ({pending:12}));
            let rolledBack = false;
            try {
                await saves.transact("main", "claim", 2, () => {throw Error("injected failure")});
            } catch {
                rolledBack = (await saves.load("main")).payload.pending === 12;
            }
            await saves.transact("main", "claim", 2, (version, data) => ({credits:data.pending,pending:0}));
            await saves.replace("locale",1,"ja");
            const locale = await saves.migrate("locale",2,(version,data)=>({tag:version===1?data:"en"}));
            let migrationRolledBack = false;
            await saves.replace("rollback",1,"old");
            try {
                await saves.migrate("rollback",2,()=>{throw Error("injected migration failure")});
            } catch {
                migrationRolledBack = (await saves.load("rollback")).payload === "old";
            }
            await saves.replace("future",3,"newer");
            let newerSchemaRejected = false;
            try { await saves.migrate("future",2,()=>"downgrade"); }
            catch { newerSchemaRejected = true; }
            saves.close();
            saves = await openSaves("contract-" + mode);
            const repeated = await saves.transact("main", "claim", 2, () => {throw Error("duplicate")});
            const slot = await saves.load("main");
            const localeSlot = await saves.load("locale");
            saves.close();
            return {rolledBack,repeated,slot,locale,localeSlot,migrationRolledBack,newerSchemaRejected};
        },mode);
        assert.deepEqual(result,{rolledBack:true,repeated:{credits:12,pending:0},slot:{version:2,payload:{credits:12,pending:0}},
            locale:{version:2,payload:{tag:"ja"}},localeSlot:{version:2,payload:{tag:"ja"}},
            migrationRolledBack:true,newerSchemaRejected:true});
        const bound = key => page.locator('[data-bind="' + key + '"]');
        await page.keyboard.press("ArrowLeft");
        await page.waitForFunction(() => document.querySelector("canvas").dataset.audio === "running", null, {timeout:5000});
        assert.equal(await bound("column").innerText(), "0");
        await page.waitForTimeout(80);
        assert.deepEqual(await page.evaluate(()=>audioProbe),{decoded:1,started:1},
            "one simulation sound event must decode and play only once");
        await page.touchscreen.tap(436,100);
        await page.waitForFunction(() => document.querySelector("[data-bind=column]")?.innerText === "3", null, {timeout:3000});
        assert.equal(await bound("centerX").innerText(), "437");
        const png = await page.screenshot({path:join("target","probe-" + mode + ".png")});
        const samples = await page.evaluate(async bytes => {
            const bitmap = await createImageBitmap(new Blob([bytes], {type:"image/png"}));
            const ctx = new OffscreenCanvas(bitmap.width, bitmap.height).getContext("2d");
            ctx.drawImage(bitmap,0,0);
            return [400,790].map(x => [...ctx.getImageData(x,250,1,1).data]);
        }, new Uint8Array(png));
        for (const [index, expected] of [[0,[215,144,72,255]],[1,[13,18,25,255]]]) {
            assert(samples[index].every((v,i)=> Math.abs(v-expected[i]) <= 2), JSON.stringify(samples));
        }
        await page.setViewportSize({width:400, height:800});
        await page.waitForFunction(() => document.querySelector("[data-bind=centerX]")?.innerText === "350", null, {timeout:3000});
        assert.deepEqual(errors, []);
        console.log(mode, backend, samples, "keyboard, audio, touch, reflow, IndexedDB migration, rollback and retry passed");
        await page.close();
    }
} finally {
    await browser?.close();
    server.close();
}
