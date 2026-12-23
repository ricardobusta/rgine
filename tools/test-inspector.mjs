// Edit live physics bodies through the inspector of a development export of
// fixtures/physics. Build it with tools/build-web --inspector physics-2d,physics-3d.
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";
import assert from "node:assert/strict";

const {server, base} = await hostBuild(process.argv[2]);
let browser;
try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const mode of ["default", "webgl2"]) {
        const page = await browser.newPage();
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        await page.addInitScript(() => {
            let draw, now = 0;
            window.requestAnimationFrame = callback => { draw = callback; };
            performance.now = () => now;
            window.advance = async count => {
                while (count-- > 0) {
                    now += 16.667;
                    await draw(now);
                }
            };
        });
        const advance = count => page.evaluate(count => window.advance(count), count);
        const list = page.locator("#inspector-bodies");
        const section = page.locator("section", {has:list});
        const field = name => section.getByLabel("Body position " + name);
        const button = name => section.getByRole("button", {name});
        const data = async () => JSON.parse(await section.locator("pre").textContent());
        const height = async () => Number(await field("Y").inputValue());
        try {
            await page.goto(base + "/?backend=" + mode);
            await page.locator("canvas[data-backend]").waitFor();
            const backend = await page.locator("canvas").getAttribute("data-backend");
            assert.equal(backend, mode === "webgl2" ? "Gl" : "BrowserWebGpu");

            // The first scene is flat, so the third coordinate is hidden.
            await advance(3);
            assert.deepEqual(await list.locator("option").allTextContents(), ["actor", "zone"]);
            assert.equal(await field("Z").isVisible(), false);
            await field("X").fill("3");
            await button("Move").click();
            assert.equal(await field("X").inputValue(), "3");
            assert.equal(await page.locator("[data-bind=entries]").textContent(), "0");
            await field("X").fill("0");
            await button("Move").click();
            await advance(20);

            // Entering and leaving the trigger loads the scene with the ball.
            assert.deepEqual(await list.locator("option").allTextContents(), ["ball", "floor"]);
            assert.equal(await field("Z").isVisible(), true);
            await advance(120);
            assert(Math.abs(await height() - 0.5) < 0.03);
            assert.deepEqual((await data()).touching, ["floor"]);
            await list.selectOption("floor");
            assert.deepEqual((await data()).desc.shape, {kind:"trimesh", vertices:4, triangles:2});
            await section.getByLabel("Enabled").uncheck();
            await advance(60);
            await list.selectOption("ball");
            assert(await height() < -2);
            await list.selectOption("floor");
            await button("Reset edits").click();
            assert.equal(await section.getByLabel("Enabled").isChecked(), true);
            await list.selectOption("ball");
            await button("Move").isEnabled();
            await field("Y").fill("9000000");
            await button("Move").click();
            assert.match(await section.locator("output").textContent(), /within/);
            await field("Y").fill("4");
            await button("Move").click();
            assert.equal(await height(), 4);
            assert.equal(await section.locator("output").textContent(), "");
            await advance(180);
            assert(Math.abs(await height() - 0.5) < 0.03);
            assert.deepEqual(errors, []);
            if (process.argv[3]) await page.screenshot({path:`${process.argv[3]}-${mode}.png`});
            console.log(backend, "body list, movement, activation, reset and rejected edits passed");
        } catch (error) {
            console.error(errors, await page.locator("body").innerText());
            throw error;
        } finally {
            await page.close();
        }
    }
} finally {
    await browser?.close();
    server.close();
}
