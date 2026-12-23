import assert from "node:assert/strict";
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";

const {base, server} = await hostBuild(process.argv[2]);
let browser;
try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const backend of ["BrowserWebGpu", "Gl"]) {
        const page = await browser.newPage({viewport:{width:480, height:320}});
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        await page.route(base + "/probe.html", route => route.fulfill({
            contentType:"text/html",
            body:'<!doctype html><canvas width="480" height="320"></canvas>'
        }));
        await page.goto(base + "/probe.html");
        const actual = await page.evaluate(async gl => {
            const {default:init, Player} = await import("./rgine_render.js");
            const {prepare} = await import("./stream.js");
            await init();
            const pack = await (await fetch("./project.json")).json();
            const canvas = document.querySelector("canvas");
            const game = await prepare(pack, pack.stream.bootstrap, () => {},
                (files, index, decoded) => Player.start(canvas, files, 15, gl, index, false, decoded));
            window.advance = (ticks, input = {}) => {
                for (let i = 0; i < ticks; i++) game.step(JSON.stringify(input));
                game.draw(canvas.width, canvas.height);
                return JSON.parse(game.render_stats()).skinUploadBytes;
            };
            window.advance(0);
            return game.backend();
        }, backend === "Gl");
        assert.equal(actual, backend);
        async function landmarks() {
            const png = await page.locator("canvas").screenshot();
            return page.evaluate(async bytes => {
                const image = await createImageBitmap(new Blob([bytes], {type:"image/png"}));
                const ctx = new OffscreenCanvas(image.width,image.height).getContext("2d");
                ctx.drawImage(image,0,0);
                const {data} = ctx.getImageData(0,0,image.width,image.height);
                let red = 0, blue = 0, blueX = 0;
                for (let i = 0; i < data.length; i += 4) {
                    const [r,g,b] = [data[i],data[i+1],data[i+2]];
                    if (r > 170 && r > g * 1.35 && r > b * 2) red++;
                    if (b > 170 && b > r * 2 && g > 100) {
                        blue++;
                        blueX += (i / 4) % image.width;
                    }
                }
                return {red,blue,x:blueX / blue};
            }, new Uint8Array(png));
        }
        const before = await landmarks();
        assert.equal(await page.evaluate(() => window.advance(30)), 12 * 36);
        const bent = await landmarks();
        assert.equal(await page.evaluate(() => window.advance(0)), 0);
        await page.evaluate(() => window.advance(30));
        const loop = await landmarks();
        await page.evaluate(() => window.advance(1, {actions:["lean"]}));
        assert.equal(await page.evaluate(() => window.advance(5)), 12 * 36);
        const blended = await landmarks();
        await page.evaluate(() => window.advance(5));
        const lean = await landmarks();
        assert.equal(await page.evaluate(() => window.advance(5)), 0, "a held clip must not upload");
        assert(before.red > 50 && before.blue > 100, JSON.stringify(before));
        assert(bent.x > before.x + 35, JSON.stringify({before,bent}));
        assert.equal(bent.red, before.red, "root geometry must stay fixed");
        assert.deepEqual(loop, before);
        assert(lean.x < blended.x - 10 && blended.x < before.x - 5, JSON.stringify({before,blended,lean}));
        assert.equal(lean.red, before.red, "root geometry must stay fixed");
        assert.deepEqual(errors, []);
        await page.close();
        console.log(backend, "skinned mesh bends, retains its base, loops, and blends to another clip");
    }
} finally {
    await browser?.close();
    server.close();
}
