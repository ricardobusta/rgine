import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {join} from "node:path";

const directory = process.argv[2];
const notices = await readFile(join(directory, "NOTICES.txt"), "utf8");
for (const backend of ["rapier2d", "rapier3d"]) assert(notices.includes(backend + " "));
const {server, base} = await hostBuild(directory);
let browser;
try {
    browser = await chromium.launch({channel: "chrome", headless: true});
    for (const mode of ["default", "webgl2"]) {
        const page = await browser.newPage();
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        try {
            await page.goto(base + "/?backend=" + mode);
            await page.waitForFunction(() => document.querySelector("[data-bind=landed]")?.textContent === "true",
                null, {timeout: 10000});
            assert.equal(await page.locator("[data-bind=entries]").textContent(), "1");
            const backend = await page.locator("canvas").getAttribute("data-backend");
            assert.equal(backend, mode === "webgl2" ? "Gl" : "BrowserWebGpu");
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
            await page.reload();
            await page.locator("canvas[data-backend]").waitFor();
            const advance = count => page.evaluate(count => window.advance(count), count);
            await advance(3);
            await page.locator('[data-action="save"]').click();
            await advance(2);
            await page.locator('canvas[data-save="saved"]').waitFor();
            const saved = await page.evaluate(async () => {
                const {openSaves} = await import("./saves.js");
                const {saveId} = await (await fetch("./project.json")).json();
                const db = await openSaves(saveId);
                try { return (await db.load("checkpoint")).payload; }
                finally { db.close(); }
            });
            assert.equal(saved.physics.tick, 4);
            assert.equal(saved.physics.journal.length, saved.physics.tick);
            assert.equal(saved.entries, 0);
            await page.reload();
            await page.locator("canvas[data-backend]").waitFor();
            await advance(4);
            assert.equal(await page.locator("[data-bind=restored]").textContent(), String(saved.physics.tick));
            await advance(90);
            assert.equal(await page.locator("[data-bind=landed]").textContent(), "true");
            assert.equal(await page.locator("[data-bind=entries]").textContent(), "1");
            assert.deepEqual(errors, []);
            console.log(backend, "2D sensor crossing, IndexedDB physics restore and 3D landing passed");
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
