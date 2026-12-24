// Run the exported player with a fresh browser profile for each storage failure.
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild, openSample} from "./browser-host.mjs";
import assert from "node:assert/strict";

const directory = process.argv[2];
const cases = process.argv[3] ? [process.argv[3]] : ["denied", "abort"];
const {server, base} = await hostBuild(directory);

// Restarting Sunwake always asks for a checkpoint with this record.
const fresh = {version:2, hall:false, parts:[false, false, false], complete:false};
const progress = (sunwake, targetRun) => ({version:1, games:{sunwake, ...(targetRun && {target_run:targetRun})}});

async function checkpoint(page, record) {
    return page.evaluate(async seed => {
        const {openSaves} = await import("./saves.js");
        const project = await (await fetch("./project.json")).json();
        const store = await openSaves(project.saveId);
        try {
            if (seed) await store.replace("checkpoint", seed.version, seed.payload);
            return await store.load("checkpoint");
        } finally {
            store.close();
        }
    }, record);
}

async function exercise(page, mode, failure) {
    page.setDefaultTimeout(12000);
    const errors = [];
    page.on("pageerror", error => errors.push(String(error)));
    const stored = {
        abort: {version:1, payload:progress({...fresh, hall:true})},
        rejected: {version:1, payload:progress({version:99, hall:true, futureField:[9, 4]})},
        newer: {version:2, payload:progress({...fresh, hall:true, futureField:[9, 4]}, {version:1, bestScore:87})},
        concurrent: {version:2, payload:progress({...fresh, hall:true, futureField:[7, 6]}, {version:1, bestScore:94})}
    };
    const original = stored[failure];
    if (failure === "denied") {
        await page.addInitScript(() => {
            Object.defineProperty(window, "indexedDB", {
                get() { throw new DOMException("Storage denied by test", "SecurityError"); }
            });
        });
    } else {
        assert(original, "unknown storage case " + failure);
        if (failure !== "concurrent") {
            await page.goto(base + "/project.json");
            assert.deepEqual(await checkpoint(page, original), original);
        }
        if (failure === "abort") {
            await page.addInitScript(() => {
                const put = IDBObjectStore.prototype.put;
                IDBObjectStore.prototype.put = function(value, key) {
                    const request = put.apply(this, arguments);
                    if (this.name === "slots" && key === "checkpoint") {
                        IDBObjectStore.prototype.put = put;
                        this.transaction.abort();
                        window.abortedCheckpoint = true;
                    }
                    return request;
                };
            });
        }
    }

    const canvas = page.locator("canvas[data-backend]");
    const warning = page.locator("#storage-warning");
    const label = page.locator("[data-bind=label]");
    const objective = page.locator("[data-bind=objective]");
    const restart = async () => {
        await page.keyboard.press("Enter");
        await objective.waitFor();
        await page.keyboard.press("r");
    };
    await page.goto(base + "/?backend=" + mode);
    await canvas.waitFor();
    assert.equal(await canvas.getAttribute("data-backend"), mode === "webgl2" ? "Gl" : "BrowserWebGpu");
    if (failure === "rejected") {
        // A script that fails on a save is a defect. Play continues without it.
        await page.locator('#rgine-error button[data-error="resume"]').click();
    }
    await openSample(page, 1);
    // Only a record that the game can read continues an earlier crossing.
    await label.filter({hasText:failure === "abort" ? "Continue crossing" : "Begin crossing"}).waitFor();
    if (failure === "concurrent") {
        // A second connection upgrades the slot after the older player has started.
        assert.deepEqual(await checkpoint(page, original), original);
    }
    if (failure === "denied" || failure === "rejected") await warning.waitFor();
    await restart();
    await warning.waitFor();
    assert.equal(await canvas.getAttribute("data-save"), "unavailable");
    if (failure === "denied") {
        assert.equal(await warning.count(), 1);
    } else if (failure === "abort") {
        assert.equal(await page.evaluate(() => window.abortedCheckpoint), true);
        assert.deepEqual(await checkpoint(page), original, "aborted write changed durable state");
        await page.keyboard.press("r");
        await page.locator('canvas[data-save="saved"]').waitFor();
        assert.deepEqual(await checkpoint(page), {version:1, payload:progress(fresh)});
        await page.reload();
        await canvas.waitFor();
        await openSample(page, 1);
        await label.filter({hasText:"Begin crossing"}).waitFor();
    } else {
        await page.keyboard.press("r");
        assert.deepEqual(await checkpoint(page), original, failure + " save was overwritten after restart");
        await page.reload();
        await warning.waitFor();
        assert.deepEqual(await checkpoint(page), original);
    }
    assert.deepEqual(errors, []);
    console.log(mode, failure, "checkpoint recovery passed");
}

let browser;
try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const mode of ["default", "webgl2"]) {
        for (const failure of cases) {
            const page = await browser.newPage({viewport:{width:960, height:720}});
            try {
                await exercise(page, mode, failure);
            } finally {
                await page.close();
            }
        }
    }
} finally {
    await browser?.close();
    server.close();
}
