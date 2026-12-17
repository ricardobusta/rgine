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
                (files, index, decoded) => Player.start(canvas, files, 44, gl, index, false, decoded));
            window.renderFrame = step => {
                if (step) game.step("{}");
                game.draw(canvas.width, canvas.height);
                return JSON.parse(game.render_stats());
            };
            return game.backend();
        }, backend === "Gl");
        assert.equal(actual, backend);
        const canvas = page.locator("canvas");
        async function colors() {
            const png = await canvas.screenshot();
            return page.evaluate(async bytes => {
                const image = await createImageBitmap(new Blob([bytes], {type:"image/png"}));
                const ctx = new OffscreenCanvas(image.width,image.height).getContext("2d");
                ctx.drawImage(image,0,0);
                const {data} = ctx.getImageData(0,0,image.width,image.height);
                let red = 0, green = 0;
                for (let i = 0; i < data.length; i += 4) {
                    if (data[i] > 150 && data[i] > data[i+1] * 1.5) red++;
                    if (data[i+1] > 150 && data[i+1] > data[i] * 1.5) green++;
                }
                return {red,green};
            }, new Uint8Array(png));
        }
        const expected = [[4,1],[3,2],[2,1],[4,1]];
        for (const [frame, [triangles,draws]] of expected.entries()) {
            const stats = await page.evaluate(step => window.renderFrame(step), frame > 0);
            assert.equal(stats.triangles, triangles);
            assert.equal(stats.meshDrawCalls, draws);
            assert.equal(stats.meshInstances, 2);
            assert.equal(stats.gpuAssets.geometryBytes, 9 * 36, "variants share resident geometry");
            assert.equal(stats.gpuAssets.poseBytes, 3 * 20, "one pose per actor plus the identity");
            const {red,green} = await colors();
            assert.equal(red > 10, frame !== 2, JSON.stringify({frame,red,green}));
            assert.equal(green > 10, frame === 1 || frame === 2, JSON.stringify({frame,red,green}));
        }
        const steady = await page.evaluate(() => window.renderFrame(false));
        assert.equal(steady.instanceUploadBytes, 0);
        assert.deepEqual(errors, []);
        await page.close();
        console.log(backend, "LOD 4 → 3 → 2 → 4 triangles, batching and rendered mesh swaps passed");
    }
} finally {
    await browser?.close();
    server.close();
}
