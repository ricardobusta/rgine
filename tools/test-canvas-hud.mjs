import assert from "node:assert/strict";
import {inflateSync} from "node:zlib";
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";

const directory = process.argv[2];
assert(directory, "usage: node tools/test-canvas-hud.mjs PACKAGE_DIRECTORY");
const pixelGrid = process.argv.includes("--pixel-grid");
const {base, server} = await hostBuild(directory);
let browser;

async function pixel(page, x, y) {
    const png = await page.screenshot({clip:{x,y,width:1,height:1}});
    assert([2, 6].includes(png[25]), "expected RGB or RGBA screenshot");
    const chunks = [];
    for (let offset = 8; offset < png.length;) {
        const length = png.readUInt32BE(offset);
        if (png.toString("ascii", offset + 4, offset + 8) === "IDAT") {
            chunks.push(png.subarray(offset + 8, offset + 8 + length));
        }
        offset += length + 12;
    }
    const rgb = [...inflateSync(Buffer.concat(chunks)).subarray(1, png[25] === 6 ? 5 : 4)];
    return png[25] === 6 ? rgb : [...rgb, 255];
}

try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const backend of ["default", "webgl2"]) for (const density of [1, 2]) {
        const page = await browser.newPage({viewport:{width:400,height:800},deviceScaleFactor:density});
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        try {
            await page.goto(base + "/?backend=" + backend);
            await page.locator("canvas[data-backend]").waitFor();
            await page.evaluate(() => {
                for (const [side,value] of Object.entries({top:40,right:30,bottom:30,left:20})) {
                    document.documentElement.style.setProperty("--rgine-safe-" + side, value + "px");
                }
                dispatchEvent(new Event("resize"));
            });
            await page.waitForTimeout(100);
            assert.equal(await page.locator("main").evaluate(node => node.childElementCount), 0);
            if (pixelGrid) {
                assert.deepEqual(await page.locator("canvas").evaluate(node => [node.width,node.height]),
                    [400 * density, 800 * density]);
                const sky = await pixel(page, 0, 0);
                assert(sky[1] > 100 && sky[2] > 100, "pixel-grid world missing under canvas HUD: " + sky);
            } else {
                assert.deepEqual(await pixel(page, 0, 0), [0, 0, 255, 255]);
            }
            assert.deepEqual(await pixel(page, 25, 45), [0, 255, 0, 255]);
            assert.deepEqual(await pixel(page, 270, 705), [255, 0, 0, 255]);
            if (pixelGrid) {
                await page.setViewportSize({width:430,height:800});
                await page.waitForTimeout(100);
                assert.deepEqual(await page.locator("canvas").evaluate(node => [node.width,node.height]),
                    [430 * density, 800 * density]);
                assert.deepEqual(await pixel(page, 0, 0), [0, 0, 0, 255]);
                const sky = await pixel(page, 16, 0);
                assert(sky[1] > 100 && sky[2] > 100, "pixel-grid world offset is wrong: " + sky);
                assert.deepEqual(await pixel(page, 25, 45), [0, 255, 0, 255]);
                assert.deepEqual(await pixel(page, 320, 705), [255, 0, 0, 255]);
            }
            await page.mouse.click(pixelGrid ? 330 : 300, 720);
            let changed = false;
            for (let attempt = 0; attempt < 30; attempt++) {
                await page.waitForTimeout(50);
                if ((await pixel(page, 0, 0))[0] === 255) {
                    changed = true;
                    break;
                }
            }
            assert(changed, "canvas button did not change the scene");
            assert.deepEqual(errors, []);
            console.log(backend, density + "x", "canvas HUD pixels, safe area and action passed");
        } finally {
            await page.close();
        }
    }
} finally {
    await browser?.close();
    server.close();
}
