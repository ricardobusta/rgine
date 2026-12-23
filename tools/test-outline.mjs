// Draw outlines on both browser backends and check where the line appears.
import assert from "node:assert/strict";
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";

const {base, server} = await hostBuild(process.argv[2]);
let browser;
try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const backend of ["BrowserWebGpu", "Gl"]) {
        const page = await browser.newPage({viewport:{width:480, height:360}});
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        page.on("console", message => { if (message.type() === "error") errors.push(message.text()); });
        await page.route(base + "/probe.html", route => route.fulfill({
            contentType:"text/html",
            body:'<!doctype html><link rel="icon" href="data:,"><style>body{margin:0}canvas{display:block}</style>' +
                '<canvas width="480" height="360"></canvas>'
        }));
        await page.goto(base + "/probe.html");
        const actual = await page.evaluate(async gl => {
            const {default:init, Player} = await import("./rgine_render.js");
            const {prepare} = await import("./stream.js");
            await init();
            const pack = await (await fetch("./project.json")).json();
            const canvas = document.querySelector("canvas");
            const game = await prepare(pack, pack.stream.bootstrap, () => {},
                (files, index, decoded) => Player.start(canvas, files, 7, gl, index, false, decoded));
            window.renderFrame = step => {
                if (step) game.step("{}");
                game.draw(canvas.width, canvas.height);
                // Read the canvas in the task that drew it, before the browser clears it.
                // Count the yellow line on each half of the image and keep a digest of it.
                const ctx = new OffscreenCanvas(canvas.width, canvas.height).getContext("2d");
                ctx.drawImage(canvas, 0, 0);
                const {data} = ctx.getImageData(0, 0, canvas.width, canvas.height);
                const lines = [0, 0];
                let digest = 0;
                for (let i = 0; i < data.length; i += 4) {
                    if (data[i] === 255 && data[i+1] === 255 && data[i+2] === 0)
                        lines[Number(i / 4 % canvas.width >= canvas.width / 2)]++;
                    digest = (digest * 31 + data[i] + data[i+1] * 256 + data[i+2] * 65536) % 4294967291;
                }
                return {lines, digest, targets:JSON.parse(game.render_stats()).gpuTargetBytes};
            };
            return game.backend();
        }, backend === "Gl");
        assert.equal(actual, backend);
        let plain;
        const targets = [];
        for (const [frame, [left, right]] of [[0,0],[1,0],[0,1],[1,1],[0,0],[1,0]].entries()) {
            const {lines, digest, targets:bytes} =
                await page.evaluate(step => window.renderFrame(step), frame > 0);
            targets.push(bytes);
            const [l, r] = lines;
            // About four pixels around a square of 70 to 80 pixels.
            for (const [count, shown] of [[l, left], [r, right]])
                assert(shown ? count > 900 && count < 1700 : count === 0, JSON.stringify({frame, lines}));
            if (frame === 0) plain = digest;
            assert.notEqual(digest, 0, "empty image");
            if (frame === 4) assert.equal(digest, plain, "an ended highlight leaves the image unchanged");
        }
        const mask = 480 * 360 * 2;
        assert.deepEqual(targets.map(bytes => bytes - targets[0]), [0, mask, mask, mask, mask, mask],
            "the mask is counted once and reused");
        assert.deepEqual(errors, []);
        await page.close();
        console.log(backend, "outlines on static and moving entities passed");
    }
} finally {
    await browser?.close();
    server.close();
}
