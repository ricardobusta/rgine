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
        const page = await browser.newPage({viewport:{width:1280, height:720}});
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
            const probes = {
                court:[[389,339,[255,227,155]], [902,339,[169,255,238]]],
                sunrise:[[902,300,[255,242,181]]],
                "portrait-court":[[57,407,[255,227,155]],[333,407,[169,255,238]]]
            }[name];
            if (!probes) return;
            const pixels = await page.evaluate(async ({png, probes}) => {
                const frame = await createImageBitmap(new Blob([png], {type:"image/png"}));
                const ctx = new OffscreenCanvas(frame.width, frame.height).getContext("2d");
                ctx.drawImage(frame,0,0);
                return probes.map(([x,y]) => [...ctx.getImageData(x,y,1,1).data].slice(0,3));
            }, {png:new Uint8Array(png), probes});
            for (const [i, pixel] of pixels.entries()) {
                assert(pixel.every((value,k) => Math.abs(value-probes[i][2][k]) <= 10),
                    name+" unexpected landmark colors "+JSON.stringify(pixels));
            }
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
            await shot("court");
            await move("a",40);
            await move("w",44);
            assert.equal(await text(".prompt"), "Take Dawn prism");
            await press("e");
            await page.waitForFunction(() => document.querySelector("canvas").dataset.save === "saved", null, {polling:50});
            assert.equal(await text("[data-bind=count]"), "1");
            await open();
            assert.equal(await text("[data-bind=label]"), "Continue crossing");
            await press("Enter");
            assert.equal(await text("[data-bind=count]"), "1");
            await move("d",40);
            await move("w",44);
            assert.equal(await text(".prompt"), "Take Tide prism");
            await press("e");
            await move("a",40);
            await move("w",72);
            assert.equal(await text(".prompt"), "Light the beacon");
            await press("e");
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
            await shot("portrait-court");
            const hold = async (key, ticks) => {
                const bounds = await page.locator('[data-move="'+key+'"]').boundingBox();
                assert(bounds && bounds.width > 0);
                await page.mouse.move(bounds.x + bounds.width/2, bounds.y + bounds.height/2);
                await page.mouse.down();
                await step(ticks);
                await page.mouse.up();
            };
            await hold("KeyA", 40);
            await hold("KeyW", 44);
            assert.equal(await text(".prompt"), "Take Dawn prism");
            const use = await page.locator(".take").boundingBox();
            await page.mouse.click(use.x + use.width/2, use.y + use.height/2);
            await step(2);
            assert.equal(await text("[data-bind=count]"), "1");
            assert.deepEqual(errors, []);
            console.log(mode,"title, pickup, save, reload, resume, beacon, audio and restart passed");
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
