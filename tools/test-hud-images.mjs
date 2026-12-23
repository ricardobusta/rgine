// Project PNGs in HUDs drawn by the engine canvas and by the browser.
import assert from "node:assert/strict";
import {spawn} from "node:child_process";
import {readFileSync, writeFileSync} from "node:fs";
import {join} from "node:path";
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";

// The browser decodes the screenshot, so the check does not parse PNG filters.
async function pixel(page, x, y) {
    const shot = (await page.screenshot({clip:{x, y, width:1, height:1}})).toString("base64");
    return page.evaluate(async data => {
        const bytes = Uint8Array.from(atob(data), char => char.charCodeAt(0));
        const image = await createImageBitmap(new Blob([bytes], {type:"image/png"}));
        const context = new OffscreenCanvas(1, 1).getContext("2d");
        context.drawImage(image, 0, 0);
        return [...context.getImageData(0, 0, 1, 1).data.slice(0, 3)];
    }, shot);
}

async function shows(page, x, color) {
    let seen;
    for (let attempt = 0; attempt < 60; attempt++) {
        seen = await pixel(page, x, 50);
        if (seen.every((value, i) => Math.abs(value - color[i]) < 3)) return;
        await page.waitForTimeout(50);
    }
    assert.fail(`expected ${color} at ${x}, got ${seen}`);
}

const preview = process.argv[2] === "--preview";
const target = process.argv[preview ? 3 : 2];
let host, server;
const browser = await chromium.launch({channel:"chrome", headless:true});
try {
    if (preview) {
        server = spawn("target/debug/rgine", ["--project", target, "preview"], {stdio:["ignore", "pipe", "pipe"]});
        const base = await new Promise((resolve, reject) => {
            const read = data => {
                const url = String(data).match(/http:\/\/[\d.:]+/);
                if (url) resolve(url[0]);
            };
            server.stdout.on("data", read);
            server.stderr.on("data", read);
            server.on("exit", () => reject(Error("preview stopped")));
        });
        host = {base};
    } else {
        host = await hostBuild(target);
    }
    for (const backend of ["default", "webgl2"]) {
        const page = await browser.newPage({viewport:{width:400, height:300}});
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        await page.goto(host.base + "/?backend=" + backend);
        await page.locator("canvas[data-backend]").waitFor();
        await shows(page, 50, [255, 0, 0]);
        await shows(page, 150, [0, 255, 0]);
        const drawnByBrowser = await page.locator("main [data-image]").count() === 2;
        assert.equal(drawnByBrowser, preview || process.argv[3] === "browser");
        if (preview) {
            // Saving an image updates the open page. Swap the files, then restore them.
            const red = join(target, "game/assets/sprites/red.png");
            const green = join(target, "game/assets/sprites/green.png");
            const original = readFileSync(red);
            writeFileSync(red, readFileSync(green));
            await shows(page, 50, [0, 255, 0]);
            writeFileSync(red, original);
            await shows(page, 50, [255, 0, 0]);
        }
        assert.deepEqual(errors, []);
        await page.close();
        console.log(backend, preview ? "live HUD images passed" : process.argv[3] + " HUD images passed");
    }
} finally {
    await browser.close();
    host?.server?.close();
    server?.kill();
}
