import assert from "node:assert/strict";
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";

const directory = process.argv[2];
assert(directory, "usage: node tools/test-canvas-localized-hud.mjs PACKAGE_DIRECTORY");
const {base, server} = await hostBuild(directory);
let browser;

try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const backend of ["default", "webgl2"]) for (const density of [1, 2]) {
        const captures = [];
        for (const tag of ["en", "fr"]) {
            const page = await browser.newPage({viewport:{width:400,height:800},deviceScaleFactor:density});
            const errors = [];
            page.on("pageerror", error => errors.push(String(error)));
            try {
                await page.goto(base + "/?backend=" + backend + "&locale=" + tag);
                await page.locator("canvas[data-backend]").waitFor();
                await page.waitForTimeout(100);
                assert.equal(await page.locator("main").evaluate(node => node.childElementCount), 0);
                captures.push({
                    label:await page.screenshot({clip:{x:24,y:24,width:160,height:48}}),
                    button:await page.screenshot({clip:{x:296,y:728,width:80,height:48}})
                });
                assert.deepEqual(errors, []);
            } finally {
                await page.close();
            }
        }
        assert.notDeepEqual(captures[0].label, captures[1].label,
            "selected locale did not change canvas text");
        assert.deepEqual(captures[0].button, captures[1].button,
            "missing French key did not use the fallback catalog");
        console.log(backend, density + "x", "canvas HUD locale and fallback passed");
    }
} finally {
    await browser?.close();
    server.close();
}
