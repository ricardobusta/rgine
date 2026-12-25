// Draw game shaders on both browser backends, then let the browser reject one.
import assert from "node:assert/strict";
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";

const width = 480, height = 360;
const {base, server} = await hostBuild(process.argv[2]);
let browser;

async function checkImages(backend) {
    const page = await browser.newPage({viewport:{width, height}});
    const errors = [];
    page.on("pageerror", error => errors.push(String(error)));
    page.on("console", message => { if (message.type() === "error") errors.push(message.text()); });
    await page.route(base + "/probe.html", route => route.fulfill({
        contentType:"text/html",
        body:'<!doctype html><link rel="icon" href="data:,"><style>body{margin:0}canvas{display:block}</style>' +
            `<canvas width="${width}" height="${height}"></canvas>`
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
        window.renderFrame = action => {
            if (action) game.step(JSON.stringify({actions:[action]}));
            game.draw(canvas.width, canvas.height);
            // Read the canvas in the task that drew it, before the browser clears it.
            const ctx = new OffscreenCanvas(canvas.width, canvas.height).getContext("2d");
            ctx.drawImage(canvas, 0, 0);
            const row = ctx.getImageData(0, canvas.height / 2, canvas.width, 1).data;
            const stats = JSON.parse(game.render_stats());
            return {row:Array.from(row), targets:stats.gpuTargetBytes, tier:stats.renderingTier};
        };
        return game.backend();
    }, backend === "Gl");
    assert.equal(actual, backend);

    const frame = action => page.evaluate(name => window.renderFrame(name), action);
    const pixel = ({row}, x) => row.slice(x * 4, x * 4 + 3);
    const near = (a, b) => a.every((value, i) => Math.abs(value - b[i]) <= 2);
    const outside = await frame();
    assert.equal(outside.tier, backend === "Gl" ? "portable" : "standard");
    const inside = await frame("dive");
    const again = await frame("rise");
    // The Vulkan player shows these colours for the first and the last wall.
    for (const [x, color] of [[60, [105, 25, 68]], [width - 60, [128, 42, 133]]])
        assert(near(pixel(outside, x), color), `${x}: ${pixel(outside, x)}`);
    // The left surface colours the image as the view volume does from inside it.
    // The right one has other parameters.
    for (let x = 0; x < width / 2 - 1; x++)
        assert(near(pixel(outside, x), pixel(inside, x)), `${x}: ${pixel(outside, x)} and ${pixel(inside, x)}`);
    for (let x = width / 2 + 1; x < width - 40; x++)
        assert(!near(pixel(outside, x), pixel(inside, x)), `${x}: ${pixel(outside, x)}`);
    assert.deepEqual(again.row, outside.row);
    // The view volume adds a colour and a depth image to the scene copy.
    const image = 4 * width * height;
    assert.equal(inside.targets - outside.targets, 2 * image);
    assert.equal(again.targets, outside.targets);
    assert.deepEqual(errors, []);
    await page.close();
    console.log(backend, "game shaders passed");
}

async function checkRejection(mode) {
    const page = await browser.newPage({viewport:{width, height}});
    // A browser may refuse a shader that the tools accepted.
    await page.addInitScript(() => {
        if (window.GPUDevice) {
            const create = GPUDevice.prototype.createShaderModule;
            GPUDevice.prototype.createShaderModule = function(options) {
                const code = options.label === "shaders/water.wgsl"
                    ? options.code.replace("let behind = scene_color", "let behind = missing_color")
                    : options.code;
                return create.call(this, {...options, code});
            };
        }
        const source = WebGL2RenderingContext.prototype.shaderSource;
        WebGL2RenderingContext.prototype.shaderSource = function(shader, code) {
            source.call(this, shader, code.includes("turn_hue") ? code + "\nbroken" : code);
        };
    });
    await page.goto(base + "/?backend=" + mode);
    const panel = page.locator("#rgine-error");
    await panel.waitFor();
    const text = await panel.locator("textarea").inputValue();
    assert.match(text, mode === "webgl2"
        ? /^RG-SHADER: shaders\/water\.wgsl/ : /^RG-SHADER: shaders\/water\.wgsl:23:18: /, text);
    await panel.locator('button[data-error="resume"]').click();
    await panel.waitFor({state:"detached"});
    await page.waitForTimeout(300);
    assert.equal(await panel.count(), 0, "a rejected shader is reported once");
    await page.close();
    console.log(mode, "rejected shader passed");
}

try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    await Promise.all(["BrowserWebGpu", "Gl"].map(checkImages));
    await Promise.all(["default", "webgl2"].map(checkRejection));
} finally {
    await browser?.close();
    server.close();
}
