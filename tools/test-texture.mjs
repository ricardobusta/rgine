// Exercise the exported sprite texture through the actual browser renderer.
import assert from "node:assert/strict";
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";

const directory = process.argv[2];
assert(directory, "usage: node tools/test-texture.mjs PACKAGE_DIRECTORY");
const {base, server} = await hostBuild(directory);
let browser;
try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const [webgl, backend] of [[false, "BrowserWebGpu"], [true, "Gl"]]) {
        const page = await browser.newPage({viewport:{width:256, height:224}});
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        try {
            await page.route(base + "/probe.html", route => route.fulfill({
                contentType:"text/html",
                body:'<!doctype html><style>body{margin:0}</style><canvas width="256" height="224"></canvas>'
            }));
            await page.goto(base + "/probe.html");
            const started = await page.evaluate(async gl => {
                const {default:init, Player} = await import("./rgine_render.js");
                const {prepare} = await import("./stream.js");
                await init();
                const pack = await (await fetch("./project.json")).json();
                const canvas = document.querySelector("canvas");
                const game = await prepare(pack, pack.stream.bootstrap, () => {},
                    (files, index, decoded) => Player.start(canvas, files, 11, gl, index, false, decoded));
                window.game = game;
                window.pack = pack;
                game.step(JSON.stringify({viewport:{width:256, height:224}}));
                game.draw(canvas.width, canvas.height);
                return {backend:game.backend(), path:game.sprite_texture_path(),
                    stats:JSON.parse(game.render_stats())};
            }, webgl);
            assert.equal(started.backend, backend);
            assert.equal(started.stats.spriteTextureFormat, "rgba8-srgb");
            assert(started.stats.gpuAssets.atlasBytes > 0, JSON.stringify(started));
            if (webgl || started.path === undefined) {
                assert.equal(started.path, undefined);
                console.log(backend, "portable sprite atlas passed (BC unavailable)");
            } else {
                assert.equal(started.path, "game/pocket-arcade/assets/textures/jump.png");
                const result = await page.evaluate(async () => {
                    const path = game.sprite_texture_path();
                    const digest = pack.spriteTextures[path];
                    const bytes = new Uint8Array(await (await fetch("./" + digest)).arrayBuffer());
                    const bad = bytes.slice();
                    bad[bad.length - 1] ^= 1;
                    let rejected = false;
                    try { game.supply_sprite_texture(path, digest, bad); }
                    catch { rejected = true; }
                    const fallback = JSON.parse(game.render_stats());
                    game.supply_sprite_texture(path, digest, bytes);
                    const canvas = document.querySelector("canvas");
                    game.draw(canvas.width, canvas.height);
                    return {rejected, fallback, compressed:JSON.parse(game.render_stats())};
                });
                assert(result.rejected, "tampered optional texture must be rejected");
                assert.equal(result.fallback.spriteTextureFormat, "rgba8-srgb");
                assert.equal(result.compressed.spriteTextureFormat, "bc3-srgb");
                assert.equal(result.compressed.tileCount, started.stats.tileCount);
                assert(result.compressed.gpuAssets.atlasBytes < started.stats.gpuAssets.atlasBytes / 2,
                    "the active GPU atlas should use compressed blocks");
                console.log(backend, "verified BC3 upload, portable fallback and GPU byte reduction");
            }
            assert.deepEqual(errors, []);
        } finally {
            await page.close();
        }
    }
} finally {
    await browser?.close();
    server.close();
}
