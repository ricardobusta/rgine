import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild, openSample} from "./browser-host.mjs";
import assert from "node:assert/strict";
import {mkdir} from "node:fs/promises";

const directory = process.argv[2];
assert(directory, "usage: node tools/test-sunwake.mjs EXTRACTED_BUILD");
const captures = "samples/gallery/.rgine/captures/sunwake";
await mkdir(captures, {recursive:true});
const {server, base} = await hostBuild(directory);
let browser;
try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const mode of ["default", "webgl2"]) {
        const page = await browser.newPage({viewport:{width:1280, height:720}, hasTouch:true});
        page.setDefaultTimeout(5000);
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        page.on("console", msg => {
            if (msg.type() === "error" && !msg.text().includes("404")) errors.push(msg.text());
        });
        // Control only the browser frame clock. Inputs go through the real DOM.
        await page.addInitScript(() => {
            let frame, now;
            window.requestAnimationFrame = callback => { frame = callback; };
            window.advance = async ticks => {
                if (now===undefined) {
                    now = performance.now();
                    performance.now = () => now;
                }
                while (ticks > 0) {
                    const count = Math.min(8, ticks);
                    now += count * 1000 / 60;
                    await frame(now);
                    ticks -= count;
                }
            };
        });
        const step = ticks => page.evaluate(n => window.advance(n), ticks);
        const move = async (key, ticks) => {
            await page.keyboard.down(key);
            await step(ticks);
            await page.keyboard.up(key);
        };
        const press = async key => { await page.keyboard.press(key); await step(2); };
        const text = selector => page.locator(selector).textContent();
        const shot = async name => {
            const png = await page.screenshot({path:captures+"/"+mode+"-"+name+".png"});
            const colors = await page.evaluate(async png => {
                const frame = await createImageBitmap(new Blob([png], {type:"image/png"}));
                const ctx = new OffscreenCanvas(frame.width, frame.height).getContext("2d");
                ctx.drawImage(frame, 0, 0);
                return new Set(new Uint32Array(ctx.getImageData(0, 0, frame.width, frame.height).data.buffer)).size;
            }, new Uint8Array(png));
            assert(colors > 60, name + " looks empty: " + colors + " colors");
        };
        const open = async () => {
            await page.goto(base + "/?backend=" + mode);
            await page.waitForFunction(() => document.querySelector("canvas").dataset.backend, null, {polling:50});
            await step(3);
            if (mode === "webgl2") assert.equal(await page.locator("canvas").getAttribute("data-backend"), "Gl");
            await openSample(page, 1, step);
        };
        try {
            await open();
            assert.equal(await text("h1"), "Sunwake");
            await shot("title");
            await press("Enter");
            await shot("hall");
            // Stand in front of each mirror and turn it until the light passes on.
            const turn = async times => {
                assert.equal(await text(".prompt"), "Turn the mirror");
                while (times-- > 0) { await press("e"); await step(12); }
            };
            await move("d", 30); await move("w", 42); await turn(3);
            await move("d", 60); await turn(1);
            await move("a", 30); await move("w", 90); await move("a", 30); await turn(1);
            await move("a", 120); await turn(2);
            await step(150);
            assert.equal(await text("[data-bind=objective]"), "Walk through the door");
            await page.waitForFunction(() => document.querySelector("canvas").dataset.save === "saved", null, {polling:50});
            await shot("light");
            await move("d", 90); await move("w", 200);
            assert.equal(await text("[data-bind=objective]"), "Free the three parts with light");
            await shot("court");
            await open();
            assert.equal(await text("[data-bind=label]"), "Continue crossing");
            // Continue with every part, then join them at the altar.
            await page.evaluate(async () => {
                const {openSaves} = await import("./saves.js");
                const saves = await openSaves("rgine.gallery");
                await saves.replace("checkpoint", 1, {version:1, games:{
                    sunwake:{version:2, hall:true, parts:[true, true, true], complete:false}}});
                saves.close();
            });
            await open();
            await press("Enter");
            assert.equal(await text("[data-bind=count]"), "3");
            await move("d", 22); await move("w", 320); await move("a", 22);
            assert.equal(await text(".prompt"), "Join the three parts");
            await press("e");
            await step(156);
            assert.equal(await text("h1"), "Daybreak");
            await shot("sunrise");
            await page.waitForFunction(() => document.querySelector("canvas").dataset.audio === "running", null, {polling:50});
            await press("Enter");
            assert.equal(await text("h1"), "Sunwake");
            await page.setViewportSize({width:390,height:844});
            await page.waitForFunction(() => document.querySelector("canvas").width === 390, null, {polling:50});
            await step(3);
            await shot("portrait");
            await press("Enter");
            await shot("portrait-hall");
            const session = await page.context().newCDPSession(page);
            const touch = (type, ...touchPoints) => session.send("Input.dispatchTouchEvent", {type, touchPoints});
            const hold = async (x, y, ticks) => {
                await touch("touchStart", {id:1, x:100, y:500});
                await touch("touchMove", {id:1, x:100 + x, y:500 + y});
                await step(ticks);
                await touch("touchEnd");
            };
            await hold(60, 0, 30);
            await hold(0, -60, 42);
            assert.equal(await text(".prompt"), "Turn the mirror");
            const use = await page.locator(".take").boundingBox();
            await page.mouse.click(use.x + use.width/2, use.y + use.height/2);
            await step(2);
            await page.waitForFunction(() => document.querySelector("canvas").dataset.audio === "running", null, {polling:50});
            assert.deepEqual(errors, []);
            console.log(mode,"light puzzle, door, save, reload, artifact, sunrise, audio and touch controls passed");
        } catch (error) {
            console.error(errors, await page.locator("body").innerText());
            throw error;
        }
        await page.close();
    }
} finally {
    await browser?.close();
    server.close();
}
