// Check the loading indicator of a gallery build over a slow connection.
import assert from "node:assert/strict";
import {createServer} from "node:http";
import {readFile} from "node:fs/promises";
import {join} from "node:path";
import {hostBuild, launchChrome, patience} from "./browser-host.mjs";

const directory = process.argv[2];
assert(directory, "usage: node tools/test-loading.mjs GALLERY_DIRECTORY");
const project = JSON.parse(await readFile(join(directory, "project.json")));
const {base:origin, server:files} = await hostBuild(directory);
const pause = time => new Promise(resolve => setTimeout(resolve, time));
let held, broken = false;
// Send everything in small pieces, and hold the player back when a test asks.
const server = createServer(async (request, response) => {
    if (request.url === "/player.js") await held;
    const hash = request.url.slice(1);
    const source = await fetch(origin + request.url);
    const bytes = Buffer.from(await source.arrayBuffer());
    const wasm = request.url.endsWith(".wasm");
    if (broken && Object.values(project.files).includes(hash)) return response.writeHead(500).end();
    response.writeHead(source.status, {"content-type":source.headers.get("content-type")});
    const piece = wasm ? Math.ceil(bytes.length / 25) : 64 * 1024;
    for (let at = 0; at < bytes.length; at += piece) {
        response.write(bytes.subarray(at, at + piece));
        await pause(wasm ? 40 : 15);
    }
    response.end();
});
await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
const base = "http://127.0.0.1:" + server.address().port;
let browser;
try {
    browser = await launchChrome();
    for (const backend of ["default", "webgl2"]) {
        const page = await browser.newPage();
        page.setDefaultTimeout(20000 * patience);
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        await page.addInitScript(() => {
            // Every value that an indicator shows, by the place of the indicator.
            window.shown = {page:[], scene:[]};
            const set = Element.prototype.setAttribute;
            Element.prototype.setAttribute = function(name, value) {
                if (name === "aria-valuenow") shown[this.dataset.inline === undefined ? "page" : "scene"].push(value);
                return set.call(this, name, value);
            };
        });
        let release;
        held = new Promise(resolve => { release = resolve; });
        await page.goto(base + "/?backend=" + backend, {waitUntil:"commit"});
        // The indicator is there before any script of the player.
        const indicator = page.locator("body > rgine-loading");
        const bar = indicator.locator(".bar");
        await bar.waitFor({state:"visible"});
        assert.equal(await indicator.locator(".spinner").isVisible(), false);
        assert.equal(await page.locator("#status").isVisible(), false, "no advice about servers during a normal load");
        assert.equal(await indicator.evaluate(node => getComputedStyle(node).backgroundColor), "rgb(20, 24, 48)");
        const animation = () => bar.locator("b").evaluate(node => getComputedStyle(node).transform);
        const before = await animation();
        await pause(120);
        assert.notEqual(await animation(), before, "the bar moves without progress");
        release();
        await page.locator(".grid").waitFor();
        await indicator.waitFor({state:"hidden"});
        const rises = values => values.every((value, at) => !at || value >= values[at - 1]);
        const start = await page.evaluate(() => shown.page);
        assert(rises(start), "the bar never moves back: " + start);
        assert(new Set(start.filter(value => value > 5 && value < 80)).size >= 8, "steps of the download: " + start);
        assert(start.at(-1) >= 80 && start.at(-1) <= 100, String(start));
        // A failed scene load offers a retry without an indicator, and the retry
        // starts one again.
        broken = true;
        await page.locator('.grid [data-action="5"]').click();
        const panel = page.locator("#asset-transfer");
        await panel.getByRole("button", {name:"Retry"}).waitFor();
        assert.equal(await panel.locator("rgine-loading").isVisible(), false);
        broken = false;
        await page.evaluate(() => { shown.scene.length = 0; });
        await panel.getByRole("button", {name:"Retry"}).click();
        await panel.locator("rgine-loading .bar").waitFor({state:"visible"});
        await panel.waitFor({state:"detached"});
        const scene = await page.evaluate(() => shown.scene);
        assert(rises(scene), "the scene's bar never moves back: " + scene);
        assert(new Set(scene).size >= 5, "steps of the scene: " + scene);
        assert(await indicator.isHidden());
        assert.deepEqual(errors, []);
        await page.close();
        console.log(backend, "loading indicator passed");
    }
} finally {
    await browser?.close();
    server.close();
    files.close();
}
