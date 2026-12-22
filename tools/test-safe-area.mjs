// Check the shipped HUD's safe content node while the world remains full bleed.
import assert from "node:assert/strict";
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";

const directory = process.argv[2];
assert(directory, "usage: node tools/test-safe-area.mjs PACKAGE_DIRECTORY");
const {base, server} = await hostBuild(directory);
let browser;
try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const backend of ["default", "webgl2"]) {
        const page = await browser.newPage({viewport:{width:400, height:800}, hasTouch:true});
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        try {
            await page.goto(base + "/?backend=" + backend);
            await page.locator("canvas[data-backend]").waitFor();
            await page.locator("[data-safe-area]").waitFor();
            async function check(insets, size) {
                const actual = await page.evaluate(({insets, size}) => {
                    const root = document.querySelector("main");
                    for (const [side, value] of Object.entries(insets)) {
                        root.style.setProperty("--rgine-safe-" + side, value + "px");
                    }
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
                assert.deepEqual(actual.canvas, [0, 0, ...size]);
                assert.equal(actual.button[0] + actual.button[2], size[0] - insets.right - 24);
                assert.equal(actual.button[1] + actual.button[3], size[1] - insets.bottom - 24);
            }
            await check({top:40, right:30, bottom:30, left:20}, [400, 800]);
            await page.getByRole("button", {name:"Move"}).click();
            await page.waitForFunction(() => document.querySelector('[data-bind="column"]')?.textContent === "0");
            await page.setViewportSize({width:800, height:400});
            await check({top:10, right:40, bottom:20, left:50}, [800, 400]);
            assert.deepEqual(errors, []);
            console.log(backend, "safe content, full bleed, input and reflow passed");
        } finally {
            await page.close();
        }
    }
} finally {
    await browser?.close();
    server.close();
}
