import assert from "node:assert/strict";
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";

const {base, server} = await hostBuild(process.argv[2]);
let browser;
try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const backend of ["BrowserWebGpu", "Gl"]) {
        const page = await browser.newPage({viewport:{width:160, height:120}});
        try {
            const errors = [];
            page.on("pageerror", error => errors.push(String(error)));
            await page.route(base + "/probe.html", route => route.fulfill({
                contentType:"text/html",
                body:'<!doctype html><style>body{margin:0}</style><canvas width="160" height="120"></canvas>'
            }));
            await page.goto(base + "/probe.html");
            const actual = await page.evaluate(async gl => {
                const {default:init, Player} = await import("./rgine_render.js");
                const {prepare} = await import("./stream.js");
                await init();
                const pack = await (await fetch("./project.json")).json();
                const canvas = document.querySelector("canvas");
                const game = await prepare(pack, pack.stream.bootstrap, () => {},
                    (files, index, decoded) => Player.start(canvas, files, 1, gl, index, false, decoded));
                window.renderFrame = actions => {
                    game.step(JSON.stringify({viewport:{width:160, height:120}, actions}));
                    game.draw(canvas.width, canvas.height);
                    return JSON.parse(game.render_stats());
                };
                return game.backend();
            }, backend === "Gl");
            assert.equal(actual, backend);
            const colors = async () => {
                const png = await page.locator("canvas").screenshot();
                return page.evaluate(async bytes => {
                    const image = await createImageBitmap(new Blob([bytes], {type:"image/png"}));
                    const ctx = new OffscreenCanvas(image.width, image.height).getContext("2d");
                    ctx.drawImage(image, 0, 0);
                    return [12,15,18].map(x => [...ctx.getImageData(x, 12, 1, 1).data]);
                }, new Uint8Array(png));
            };
            const red = [255,0,0,255], green = [0,255,0,255], blue = [0,0,255,255];
            const before = await page.evaluate(() => window.renderFrame([]));
            assert.equal(before.tileCount, 1);
            const initial = await colors();
            assert.deepEqual(initial, [red, red, blue]);
            const burst = await page.evaluate(() => window.renderFrame(["begin"]));
            assert.equal(burst.triangles - before.triangles, 4);
            assert.equal(burst.tileCount, 1);
            const [lit, unlit, foreground] = await colors();
            assert(lit[0] === 0 && lit[1] >= 132 && lit[1] <= 142 && lit[2] === 0, JSON.stringify(lit));
            assert.deepEqual(unlit, green);
            assert.deepEqual(foreground, blue);
            await page.evaluate(() => window.renderFrame(["begin"]));
            assert.deepEqual(await colors(), [lit, unlit, foreground], "reused slots preserve emission order");
            const expired = await page.evaluate(() => window.renderFrame([]));
            assert.equal(expired.triangles, before.triangles);
            assert.equal(expired.tileCount, 1);
            assert.deepEqual(await colors(), initial);
            const steady = await page.evaluate(() => window.renderFrame([]));
            assert.equal(steady.spriteUploadBytes, 0);
            assert.deepEqual(errors, []);
            console.log(backend, "passed sprite color, lighting, foreground order, expiry, tile count, and idle upload checks");
        } catch (error) {
            console.error(backend, error);
            process.exitCode = 1;
        } finally {
            await page.close();
        }
    }
} finally {
    await browser?.close();
    server.close();
}
