// Play two releases of a game with Rust modules in the browser. The first gets
// its save back, reports failures and stops after a panic. The second reads
// that save, and the first then leaves the newer one alone.
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";
import assert from "node:assert/strict";
import {mkdtemp, rm, symlink} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join, resolve} from "node:path";

const releases = process.argv.slice(2).map(path => resolve(path));

async function exercise(browser, mode) {
    // Saves belong to an address, so both releases take turns at one.
    const root = await mkdtemp(join(tmpdir(), "rgine-modules-"));
    const current = join(root, "game");
    const {server, base} = await hostBuild(current);
    const context = await browser.newContext({viewport:{width:640, height:400}});
    const page = await context.newPage();
    page.setDefaultTimeout(15000);
    const canvas = page.locator("canvas[data-backend]");
    const panel = page.locator("#rgine-error");
    const choice = name => panel.locator(`button[data-error="${name}"]`);
    const details = () => panel.locator("textarea").inputValue();
    // Read committed state through the page's own snapshot calls.
    await page.route("**/rgine_render.js", async route => {
        const response = await route.fetch();
        const text = await response.text();
        await route.fulfill({response, body:text.replace(/^(\s+)snapshot\(\) \{/m,
            "$1snapshot() {\n        window.rgineProbe = () => JSON.parse(this.raw_snapshot());\n" +
            "        return this.raw_snapshot();\n    }\n    raw_snapshot() {")});
    });
    const snapshot = () => page.evaluate(() => window.rgineProbe?.() ?? null);
    async function until(test) {
        for (const end = Date.now() + 15000; Date.now() < end; await page.waitForTimeout(20)) {
            const game = await snapshot();
            if (game && test(game)) return;
        }
        const window = await panel.count() ? await details() : "";
        throw Error(`${mode}: the game never reached ${test}\n${window}\n` + JSON.stringify(await snapshot()));
    }
    const saved = () => page.evaluate(async () => {
        const {openSaves} = await import("./saves.js");
        const store = await openSaves("rgine.module-probes");
        try {
            return (await store.load("checkpoint")).payload.modules.counter;
        } finally {
            store.close();
        }
    });
    async function open(release) {
        await rm(current, {force:true});
        await symlink(releases[release - 1], current, "junction");
        await page.goto(base + "/?backend=" + mode);
        await canvas.waitFor();
        assert.equal(await canvas.getAttribute("data-backend"), mode === "webgl2" ? "Gl" : "BrowserWebGpu");
    }
    async function save() {
        await page.keyboard.press("k");
        await page.locator('canvas[data-save="saved"]').waitFor();
    }

    await open(1);
    await until(game => game.modules.counter);
    for (const count of [1, 2, 3]) {
        await page.keyboard.press("i");
        await until(game => game.modules.counter?.count === count);
    }
    // The HUD shows this script value.
    await until(game => game.state.count === 3);
    await save();
    const first = {interface:"v1", version:1, state:{count:3}};
    assert.deepEqual(await saved(), first);
    await page.keyboard.press("i");
    await until(game => game.modules.counter?.count === 4);

    // A new session gets the saved count, not the later one.
    await open(1);
    await until(game => game.state.restored && game.modules.counter?.count === 3);

    // Returned errors drop their tick, and play continues.
    await page.keyboard.press("t");
    await until(game => game.scene === 'lab' && game.modules.probe);
    for (const [key, reason] of [["f", "module probe failed in step: rule: injected failure"],
                                 ["v", "the state must be an object"]]) {
        await page.keyboard.press(key);
        await panel.waitFor();
        const text = await details();
        assert(text.startsWith("RG-MODULE: ") && text.includes(reason), text);
        const stopped = await snapshot();
        assert.equal(stopped.modules.counter.count, 3);
        await choice("resume").click();
        await until(game => game.tick > stopped.tick + 5);
    }

    // WebAssembly cannot unwind, so a panic ends the player. The save survives.
    await page.keyboard.press("p");
    await panel.waitFor();
    const text = await details();
    assert.match(text, /^RG-PANIC: /);
    assert(text.includes("injected panic") && text.includes("/game/modules/probe/src/lib.rs"), text);
    assert.equal(await choice("resume").count(), 0);
    await choice("restart").click();
    await panel.waitFor({state:"detached"});
    await until(game => game.state.restored && game.modules.counter?.count === 3);
    assert.deepEqual(await saved(), first);

    // The next release converts the save.
    await open(2);
    await until(game => game.state.restored && game.modules.counter?.total === 3);
    await page.keyboard.press("i");
    await until(game => game.modules.counter?.total === 4);
    await save();
    const second = {interface:"v1", version:2, state:{count:4, saves:2, total:4}};
    assert.deepEqual(await saved(), second);

    // The older release says so, and the newer save stays as it was.
    await open(1);
    await panel.waitFor();
    assert.match(await details(), /^RG-MODULE: the save has state version 2 \(v1\) of module counter/);
    assert.deepEqual(await saved(), second);
    await context.close();
    server.close();
    await rm(root, {recursive:true, force:true});
    console.log(mode, "native modules passed");
}

const browser = await chromium.launch({channel:"chrome", headless:true});
try {
    await Promise.all(["default", "webgl2"].map(mode => exercise(browser, mode)));
} finally {
    await browser.close();
}
