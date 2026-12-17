// Exercise a packaged game below a nested path, embedded by a different origin.
import assert from "node:assert/strict";
import {createServer} from "node:http";
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";

const mount = "/releases/123/game/";
const {base, server} = await hostBuild(process.argv[2], mount);
const parent = createServer((request, response) => {
    const mode = request.url === "/gl" ? "webgl2" : "default";
    response.writeHead(200, {"Content-Type":"text/html"}).end(
        `<iframe width="800" height="500" sandbox="allow-scripts allow-same-origin allow-pointer-lock"
          allow="autoplay; fullscreen" src="${base}${mount}index.html?backend=${mode}"></iframe>`);
});
let browser;
try {
    await new Promise(resolve => parent.listen(0, "127.0.0.1", resolve));
    const origin = "http://127.0.0.1:" + parent.address().port;
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const mode of ["default","gl"]) {
        const page = await browser.newPage({hasTouch:true});
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        await page.route("**/*", async route => {
            const url = new URL(route.request().url());
            if (url.origin === origin || (url.origin === base && url.pathname.startsWith(mount))) {
                return route.continue();
            }
            errors.push("unexpected request " + url.href);
            return route.abort();
        });
        await page.goto(origin + "/" + mode);
        const frame = page.frameLocator("iframe");
        const canvas = frame.locator("canvas[data-backend]");
        await canvas.waitFor({timeout:12000});
        const backend = await canvas.getAttribute("data-backend");
        if (mode === "gl") assert.equal(backend, "Gl");
        await canvas.tap({position:{x:436,y:100}});
        const column = frame.locator("[data-bind=column]");
        await column.filter({hasText:/^3$/}).waitFor({timeout:5000});
        await page.keyboard.press("ArrowLeft");
        await column.filter({hasText:/^2$/}).waitFor({timeout:5000});
        await frame.locator('canvas[data-audio="running"]').waitFor({timeout:5000});
        await page.locator("iframe").evaluate(node => {node.width = "400"; node.height = "800";});
        await frame.locator("[data-bind=centerX]").filter({hasText:/^250$/}).waitFor({timeout:5000});
        const game = page.frames().find(child => child.url().startsWith(base + mount));
        await game.evaluate(async () => {
            const {openSaves} = await import("./saves.js");
            const db = await openSaves("embed-probe");
            await db.replace("slot", 1, {points: 19});
            db.close();
        });
        await page.reload();
        await canvas.waitFor({timeout:12000});
        const next = page.frames().find(child => child.url().startsWith(base + mount));
        assert.equal(await next.evaluate(async () => {
            const {openSaves} = await import("./saves.js");
            const db = await openSaves("embed-probe");
            const save = await db.load("slot");
            db.close();
            return save.payload.points;
        }), 19);
        assert.deepEqual(errors, []);
        console.log(backend, "nested iframe input, resize, audio and save relaunch passed");
        await page.close();
    }
} finally {
    await browser?.close();
    server.close();
    parent.close();
}
