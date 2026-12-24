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
            // Capture the presented view. Every logical pixel must fill a 2x2 block.
            const pixels = async () => {
                const png = await page.locator("canvas").screenshot();
                return page.evaluate(async bytes => {
                    const image = await createImageBitmap(new Blob([bytes], {type:"image/png"}));
                    const ctx = new OffscreenCanvas(image.width, image.height).getContext("2d");
                    ctx.drawImage(image, 0, 0);
                    const data = ctx.getImageData(0, 0, 160, 120).data;
                    const result = [];
                    for (let y = 0; y < 120; y += 2) {
                        for (let x = 0; x < 160; x += 2) {
                            const i = 4 * (160 * y + x);
                            const rgb = [...data.slice(i, i+3)];
                            for (const delta of [4, 640, 644]) {
                                if (rgb.some((v, c) => v !== data[i+delta+c])) {
                                    throw Error("mixed pixel at " + [x, y]);
                                }
                            }
                            result.push(rgb);
                        }
                    }
                    return result;
                }, new Uint8Array(png));
            };
            const before = await page.evaluate(() => window.renderFrame([]));
            assert.equal(before.spriteDrawCalls, 4, "adjacent sheets batch, separated sheets stay ordered");
            assert.equal(before.gpuAssets.atlasBytes, 64 + 16 + 8);
            const first = await pixels();
            const at = (x, y) => first[80*y+x];
            const red = [255,0,0], green = [0,255,0], blue = [0,0,255];
            assert.deepEqual(at(4,5), [255,255,255]);
            assert.deepEqual(at(5,5), red);
            assert.deepEqual(at(10,5), green);
            assert.deepEqual([at(19,10), at(22,10), at(19,15), at(22,15)],
                [green, [255,255,0], red, blue]);
            const [r,g,b] = at(7,5);
            // Non-sRGB surfaces blend encoded values. sRGB targets blend linear values.
            assert(g === 0 && Math.abs(r-b) <= 2 && [128,188].some(n => Math.abs(n-b) <= 2), [r,g,b]);
            assert(at(34,5)[0] > 160 && at(34,5)[0] < 180, "linear filtering");
            await page.evaluate(() => window.renderFrame(["begin"]));
            const shifted = await pixels();
            for (let y = 4; y < 18; y++) {
                for (let x = 3; x < 40; x++) {
                    assert.deepEqual(shifted[80*y+x], at(x+1,y), "one logical pixel of scroll");
                }
            }
            assert.deepEqual(errors, []);
            console.log(backend, "passed sprite transforms, compositing, batching, filtering and scrolling");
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
