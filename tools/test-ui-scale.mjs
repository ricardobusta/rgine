// Check that [ui_scale] enlarges the HUD on the page and on the engine canvas alike.
// The native test a_ui_scale_enlarges_the_hud_and_its_controls expects the same places.
import assert from "node:assert/strict";
import {hostBuild, launchChrome, patience} from "./browser-host.mjs";

const [directory, kind] = process.argv.slice(2);
assert(["page", "plain", "canvas"].includes(kind), "usage: node tools/test-ui-scale.mjs PACKAGE_DIRECTORY page|plain|canvas");
const {base, server} = await hostBuild(directory);
let browser;
try {
    browser = await launchChrome();
    const page = await browser.newPage({viewport:{width:400, height:800}, deviceScaleFactor:2, hasTouch:true});
    const errors = [];
    page.on("pageerror", error => errors.push(String(error)));
    await page.goto(base + "/?backend=webgl2");
    await page.locator("canvas[data-backend]").waitFor();
    const places = () => page.evaluate(() => Object.fromEntries(
        [".card", ".wide", ".phone", ".inline", "[data-safe-area]"].map(selector => {
            const {x, y, width, height} = document.querySelector(selector).getBoundingClientRect();
            return [selector, [x, y, width, height].map(Math.round)];
        })));
    // Red pixels of the middle row and column of the card.
    async function card() {
        const png = (await page.screenshot({scale:"css"})).toString("base64");
        return page.evaluate(async png => {
            const image = await createImageBitmap(new Blob([Uint8Array.from(atob(png), c => c.charCodeAt(0))]));
            const context = new OffscreenCanvas(image.width, image.height).getContext("2d");
            context.drawImage(image, 0, 0);
            const {data} = context.getImageData(0, 0, image.width, image.height);
            const box = [Infinity, Infinity, 0, 0];
            for (let i = 0; i < data.length; i += 4) {
                if (data[i] < 200 || data[i + 2] > 60) continue;
                const x = i / 4 % image.width, y = Math.floor(i / 4 / image.width);
                box[0] = Math.min(box[0], x); box[1] = Math.min(box[1], y);
                box[2] = Math.max(box[2], x + 1); box[3] = Math.max(box[3], y + 1);
            }
            return [box[0], box[1], box[2] - box[0], box[3] - box[1]];
        }, png);
    }
    async function shows(expected) {
        const until = Date.now() + 5000 * patience;
        for (;;) {
            const actual = await card();
            if (String(actual) === String(expected)) return;
            assert(Date.now() < until, `expected the card at ${expected}, found ${actual}`);
            await page.waitForTimeout(100);
        }
    }
    if (kind === "canvas") {
        assert.equal(await page.locator("main > *").count(), 0);
        await shows([20, 10, 100, 50]);
        await page.setViewportSize({width:800, height:1200});
        await shows([40, 20, 200, 100]);
        await page.setViewportSize({width:1200, height:800});
        await shows([40, 20, 200, 100]);
    } else {
        await page.locator(".card").waitFor({state:"attached"});
        await page.evaluate(() => {
            for (const [side, value] of Object.entries({top:40, right:30, bottom:30, left:20})) {
                document.documentElement.style.setProperty("--rgine-safe-" + side, value + "px");
            }
        });
        const phone = {".card":[20,10,100,50], ".wide":[0,100,200,80], ".phone":[0,200,10,10],
            ".inline":[0,300,100,20], "[data-safe-area]":[20,40,350,730]};
        assert.deepEqual(await places(), phone);
        const scale = kind === "page" ? 2 : 1;
        await page.setViewportSize({width:800, height:1200});
        await page.waitForFunction(scale => document.querySelector(".card").getBoundingClientRect().width === 100 * scale,
            scale, {timeout:5000 * patience});
        assert.deepEqual(await places(), scale === 2 ?
            {".card":[40,20,200,100], ".wide":[0,200,400,120], ".phone":[0,400,20,20],
                ".inline":[0,600,200,40], "[data-safe-area]":[20,40,750,1130]} :
            {".card":[20,10,100,50], ".wide":[0,100,400,120], ".phone":[0,0,0,0],
                ".inline":[0,300,200,20], "[data-safe-area]":[20,40,750,1130]});
        // Half of the stick's authored reach gives half of its strength, and
        // the ring is drawn around the finger.
        await page.mouse.move(200, 800);
        await page.mouse.down();
        await page.mouse.move(200 + 22 * scale, 800);
        await page.waitForFunction(() => document.querySelector('[data-bind="strength"]').textContent === "half",
            undefined, {timeout:5000 * patience});
        assert.deepEqual(await page.locator("[data-floating]").evaluate(node =>
            ["--anchor-x", "--anchor-y", "--stick-x"].map(name => parseFloat(node.style.getPropertyValue(name)))),
        [200 / scale, 800 / scale, 22]);
        await page.mouse.up();
        await page.setViewportSize({width:400, height:800});
        await page.waitForFunction(() => document.querySelector(".card").getBoundingClientRect().width === 100,
            undefined, {timeout:5000 * patience});
        assert.deepEqual(await places(), phone);
    }
    assert.deepEqual(errors, []);
    console.log(kind, "UI scale passed");
} finally {
    await browser?.close();
    server.close();
}
