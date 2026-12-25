import assert from "node:assert/strict";
import {hostBuild, launchChrome} from "./browser-host.mjs";

const {base, server} = await hostBuild(process.argv[2]);
const streamed = process.argv[3] === "--stream-distance-lod";
let browser;
try {
    browser = await launchChrome();
    for (const backend of ["BrowserWebGpu", "Gl"]) {
        const page = await browser.newPage({viewport:{width:480, height:320}});
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        await page.route(base + "/probe.html", route => route.fulfill({
            contentType:"text/html",
            body:'<!doctype html><canvas width="480" height="320"></canvas>'
        }));
        await page.goto(base + "/probe.html");
        const actual = await page.evaluate(async ({gl, streamed}) => {
            const {default:init, Player} = await import("./rgine_render.js");
            const {prepare, transfer} = await import("./stream.js");
            await init();
            const pack = await (await fetch("./project.json")).json();
            if (streamed && pack.stream.bootstrap.some(path => path.endsWith(".rgm"))) {
                throw Error("An unselected LOD mesh is in the bootstrap transfer");
            }
            const canvas = document.querySelector("canvas");
            const game = await prepare(pack, pack.stream.bootstrap, () => {},
                (files, index, decoded) => Player.start(canvas, files, 44, gl, index, false, decoded));
            window.renderFrame = async step => {
                if (step) {
                    try {
                        game.step("{}");
                    } catch (error) {
                        if (!streamed || !error.assetPaths?.length) throw error;
                        if (!await transfer(game, pack, "{}", error, () => {}, new AbortController())) {
                            throw Error("LOD transfer did not commit");
                        }
                    }
                }
                game.draw(canvas.width, canvas.height);
                return JSON.parse(game.render_stats());
            };
            return game.backend();
        }, {gl: backend === "Gl", streamed});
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
            const residentVertices = streamed ? [6,9,3,6][frame] : 9;
            assert.equal(stats.gpuAssets.geometryBytes, residentVertices * 36,
                "resident geometry includes each available mesh once");
            if (streamed) {
                assert.equal(stats.transferBytes, 0);
                assert.equal(stats.memory.cpu.bytes, residentVertices * 32);
            }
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
