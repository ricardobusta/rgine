// A scene's preload list loads while it plays, so the next scene starts without a wait.
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {join} from "node:path";
import {setTimeout as sleep} from "node:timers/promises";
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";

const folder = process.argv[2];
const {files} = JSON.parse(await readFile(join(folder, "project.json"), "utf8"));
const names = new Map(Object.entries(files).map(([path, hash]) => [hash, path]));
const {base, server} = await hostBuild(folder);
let browser;
try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const backend of ["BrowserWebGpu", "Gl"]) {
        const page = await browser.newPage({viewport:{width:480, height:320}});
        const errors = [], warnings = [], events = [];
        page.on("pageerror", error => errors.push(String(error)));
        page.on("console", message => message.type() === "warning" && warnings.push(message.text()));
        let broken = false;
        await page.route("**/*", async route => {
            const name = names.get(new URL(route.request().url()).pathname.slice(1));
            if (name) events.push(name);
            // The first try to load this wall ahead fails.
            if (name === "north.png" && events.includes("vault.png") && !broken) {
                broken = true;
                return route.abort();
            }
            return route.continue();
        });
        const room = page.locator("[data-bind=rooms]");
        // Note each room and each wait for assets in the order of the requests.
        await page.exposeFunction("note", text => events.push(text));
        await page.addInitScript(() => addEventListener("DOMContentLoaded", () => {
            let shown = "";
            new MutationObserver(() => {
                const text = document.querySelector("[data-bind=rooms]")?.innerText;
                if (text && text !== "0" && text !== shown) window.note("room " + (shown = text));
            }).observe(document.body, {subtree:true, childList:true, characterData:true});
            new MutationObserver(() => {
                if (document.querySelector("canvas").dataset.loading) window.note("wait");
            }).observe(document.querySelector("canvas"), {attributes:true, attributeFilter:["data-loading"]});
        }));
        // Slow the game down, because each room only lasts half a second.
        await page.clock.install();
        await page.goto(base + (backend === "Gl" ? "/?backend=webgl2" : "/"));
        assert.equal(await page.locator("canvas[data-backend]").getAttribute("data-backend"), backend);
        for (let frame = 0; await room.count() === 0 || await room.innerText() !== "5"; frame++) {
            assert(frame < 1000, "the rooms stopped: " + events.join(", "));
            await page.clock.runFor(17);
            await sleep(30);
        }
        assert.deepEqual(errors, []);
        const at = name => {
            const index = events.indexOf(name);
            assert(index >= 0, `${name} is missing in ${events.join(", ")}`);
            return index;
        };
        // The south wall loads in room 1 and its scene starts without a wait.
        const waits = (from, to) => events.slice(at(from), at(to)).filter(event => event === "wait").length;
        // The only wait in room 1 is for the banner that the script retains.
        assert(at("south.png") < at("room 2"), events.join(", "));
        assert.equal(waits("room 1", "room 2"), 1, events.join(", "));
        // The failed preload is only a warning. The next scene loads the wall itself.
        assert(broken);
        assert(warnings.some(text => text.includes("Skipped north-wall")), warnings.join("\n"));
        assert.equal(waits("room 3", "room 4"), 1, events.join(", "));
        console.log(backend, "preloaded the next room and recovered from a failed preload");
        await page.close();
    }
} finally {
    await browser?.close();
    server.close();
}
