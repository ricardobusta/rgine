import assert from "node:assert/strict";
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild, openSample} from "./browser-host.mjs";

const {server, base} = await hostBuild(process.argv[2]);
let browser;
try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const mode of ["default", "webgl2"]) {
        const page = await browser.newPage({viewport:{width:960, height:680}});
        page.setDefaultTimeout(9000);
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        await page.addInitScript(() => {
            let draw, now;
            window.requestAnimationFrame = callback => { draw = callback; };
            window.advance = async ticks => {
                if (now === undefined) {
                    now = performance.now();
                    performance.now = () => now;
                }
                while (ticks > 0) {
                    const count = Math.min(ticks, 6);
                    now += count * 1000 / 60;
                    await draw(now);
                    ticks -= count;
                }
            };
        });
        const step = ticks => page.evaluate(ticks => window.advance(ticks), ticks);
        const press = async key => { await page.keyboard.press(key); await step(2); };
        const move = async (key, ticks) => {
            await page.keyboard.down(key);
            await step(ticks);
            await page.keyboard.up(key);
        };
        const text = selector => page.locator(selector).textContent();
        const panelPixel = async () => {
            const png = await page.locator("canvas").screenshot();
            return page.evaluate(async bytes => {
                const image = await createImageBitmap(new Blob([bytes], {type:"image/png"}));
                const context = new OffscreenCanvas(image.width, image.height).getContext("2d");
                context.drawImage(image, 0, 0);
                const {data} = context.getImageData(Math.floor(image.width * .47),
                    Math.floor(image.height * .57), 8, 8);
                return [0, 1, 2].map(channel => {
                    let sum = 0;
                    for (let index = channel; index < data.length; index += 4) sum += data[index];
                    return sum / 64;
                });
            }, new Uint8Array(png));
        };

        try {
            await page.goto(base + "/?backend=" + mode);
            const canvas = page.locator("canvas[data-backend]");
            await canvas.waitFor();
            assert.equal(await canvas.getAttribute("data-backend"), mode === "webgl2" ? "Gl" : "BrowserWebGpu");
            await step(3);
            await openSample(page, 2, step);
            assert.equal(await text("h1"), "Signal Vault");
            await page.locator('[data-action="start"]').click();
            await step(2);
            await move("d", 20);
            assert.equal(await text(".prompt"), "Relay key");
            await press("e");
            assert.equal(await text('[role="status"]'), "Take the pilot key first.");
            assert.equal(await text('[data-bind="inventory"]'), "0 / 2");

            await move("a", 40);
            assert.equal(await text(".prompt"), "Pilot key");
            await page.locator('[data-action="interact"]').click();
            await step(2);
            assert.equal(await text('[data-bind="inventory"]'), "1 / 2");
            assert.equal(await text(".prompt"), "");

            await page.setViewportSize({width:390, height:844});
            await page.waitForFunction(() => document.querySelector("canvas").width === 390,
                null, {polling:50});
            await move("d", 40);
            assert.equal(await text(".prompt"), "Relay key");
            await press("e");
            assert.equal(await text('[data-bind="inventory"]'), "2 / 2");
            await move("a", 20);
            await move("w", 75);
            assert.equal(await text(".prompt"), "Vault gate");
            const closed = await panelPixel();
            await press("e");
            assert.equal(await text('[role="status"]'), "Gate lifting.");
            await step(30);
            assert.equal(await text('[role="status"]'), "Gate clear. Reach the relay.");
            const open = await panelPixel();
            assert(closed.some((channel, index) => Math.abs(channel - open[index]) > 20),
                "the lifted gate should reveal the corridor: " + JSON.stringify({closed, open}));
            await move("w", 62);
            assert.equal(await text(".prompt"), "Signal relay");
            await press("e");
            assert.equal(await text("h1"), "Signal restored");
            await press("Enter");
            assert.equal(await text("h1"), "Signal Vault");
            await press("Enter");
            assert.equal(await text('[data-bind="inventory"]'), "0 / 2");
            assert.deepEqual(errors, []);
            console.log(mode, "ordered keys, gate lift, portrait focus, completion and reset passed");
        } finally {
            await page.close();
        }
    }
} finally {
    await browser?.close();
    server.close();
}
