// Check the shipped HUD's safe content node while the world remains full bleed.
import assert from "node:assert/strict";
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";

const directory = process.argv[2];
assert(directory, "usage: node tools/test-safe-area.mjs PACKAGE_DIRECTORY");
const pixel = process.argv[3] === "--pixel";
const {base, server} = await hostBuild(directory);
let browser;
try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const backend of ["default", "webgl2"]) {
        const page = await browser.newPage({viewport:{width:400, height:800},
            deviceScaleFactor:pixel ? 2 : 1, hasTouch:true});
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        try {
            await page.goto(base + "/?backend=" + backend);
            await page.locator("canvas[data-backend]").waitFor();
            await page.locator("[data-safe-area]").waitFor();
            async function check(insets, size, scriptInsets) {
                const actual = await page.evaluate(({insets, size}) => {
                    const root = document.documentElement;
                    for (const [side, value] of Object.entries(insets)) {
                        root.style.setProperty("--rgine-safe-" + side, value + "px");
                    }
                    dispatchEvent(new Event("resize"));
                    const rect = selector => {
                        const {x, y, width, height} = document.querySelector(selector).getBoundingClientRect();
                        return [x, y, width, height].map(Math.round);
                    };
                    return {safe:rect("[data-safe-area]"), bleed:rect(".bleed"),
                        canvas:rect("canvas"), button:rect("[data-button]"),
                        viewport:[innerWidth, innerHeight]};
                }, {insets, size});
                assert.deepEqual(actual.viewport, size);
                assert.deepEqual(actual.safe, [insets.left, insets.top,
                    size[0] - insets.left - insets.right,
                    size[1] - insets.top - insets.bottom]);
                assert.deepEqual(actual.bleed, [0, 0, ...size]);
                if (pixel) {
                    assert(Math.abs(actual.canvas[0]) <= 1 && Math.abs(actual.canvas[1]) <= 1);
                    assert(Math.abs(actual.canvas[2] - size[0]) <= 1);
                    assert(Math.abs(actual.canvas[3] - size[1]) <= 1);
                } else {
                    assert.deepEqual(actual.canvas, [0, 0, ...size]);
                }
                assert.equal(actual.button[0] + actual.button[2], size[0] - insets.right - 24);
                assert.equal(actual.button[1] + actual.button[3], size[1] - insets.bottom - 24);
                try {
                    await page.waitForFunction(expected => Object.entries(expected).every(([side, value]) =>
                        document.querySelector(`[data-bind="safe${side[0].toUpperCase() + side.slice(1)}"]`)?.textContent === String(value)),
                    scriptInsets, {timeout:5000});
                } catch (error) {
                    const observed = await page.locator('[data-bind^="safe"]').evaluateAll(nodes =>
                        Object.fromEntries(nodes.map(node => [node.dataset.bind, node.textContent])));
                    throw Error(`${error}: expected ${JSON.stringify(scriptInsets)}, observed ${JSON.stringify(observed)}`);
                }
            }
            await check({top:40, right:30, bottom:30, left:20}, [400, 800],
                pixel ? {top:27, right:20, bottom:20, left:13} :
                    {top:40, right:30, bottom:30, left:20});
            await page.getByRole("button", {name:"Move"}).click();
            await page.waitForFunction(() => document.querySelector('[data-bind="column"]')?.textContent === "0");
            await page.setViewportSize({width:800, height:400});
            await check({top:10, right:40, bottom:20, left:50}, [800, 400],
                pixel ? {top:7, right:27, bottom:13, left:34} :
                    {top:10, right:40, bottom:20, left:50});
            assert.deepEqual(errors, []);
            console.log(backend, pixel ? "pixel safe insets" : "full-resolution safe insets",
                "safe content, full bleed, input and reflow passed");
        } finally {
            await page.close();
        }
    }
} finally {
    await browser?.close();
    server.close();
}
