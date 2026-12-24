// Inject failures into packaged browser games and check the error window.
import assert from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {mkdtemp, readdir, readFile, rm, writeFile} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {hostBuild, launchChrome, patience} from "./browser-host.mjs";

const root = await mkdtemp(join(tmpdir(), "rgine-errors-"));
const builds = {};
for (const profile of ["development", "release"]) {
    const output = join(root, profile);
    // Only the release build has compact scripts, whose errors all name line 1.
    const options = profile === "release" ? ["--harden", "--symbols", join(root, "symbols")] : [];
    execFileSync("target/debug/rgine",
        ["--project", "fixtures/failures", "export", "--development", ...options, "--output", output]);
    // A release export needs a clean pinned engine. The page reads only this field.
    const index = JSON.parse(await readFile(join(output, "project.json")));
    index.buildProfile = profile;
    await writeFile(join(output, "project.json"), JSON.stringify(index));
    builds[profile] = {index, ...await hostBuild(output)};
}

// Look up copied text with the archive that the export kept.
function explain(text) {
    return JSON.parse(execFileSync("target/debug/rgine",
        ["--project", "fixtures/failures", "explain-error", "--symbols", join(root, "symbols")], {input:text}));
}
{
    const player = await readFile(join(root, "release/rgine_render_bg.wasm"));
    const sections = WebAssembly.Module.customSections;
    const module = await WebAssembly.compile(player);
    for (const name of ["name", ".debug_line", ".debug_info"]) {
        assert.equal(sections(module, name).length, 0, "the package contains section " + name);
    }
    const packaged = await readdir(join(root, "release"));
    assert(!packaged.some(name => name.startsWith("symbols") || name === "archive.json"), "the package contains symbols");
}

async function exercise(context, profile, mode) {
    const release = profile === "release";
    const {base, index} = builds[profile];
    const page = await context.newPage();
    const console_ = [];
    page.on("console", message => console_.push(message.text()));
    const canvas = page.locator("canvas[data-backend]");
    const panel = page.locator("#rgine-error");
    const choice = name => panel.locator(`button[data-error="${name}"]`);
    const details = () => panel.locator("textarea").inputValue();
    const state = name => page.evaluate(key => window.rgineProbe?.()[key], name);
    await page.addInitScript(() => {
        if (!window.GPUAdapter) return;
        const request = GPUAdapter.prototype.requestDevice;
        GPUAdapter.prototype.requestDevice = async function(...options) {
            return window.rgineDevice = await request.apply(this, options);
        };
    });
    async function open() {
        await page.goto(base + "/?backend=" + mode);
        await ready();
    }
    async function ready() {
        await canvas.waitFor();
        await page.waitForFunction(() => window.rgineProbe);
    }
    async function progress() {
        const before = await state("ticks");
        await page.waitForFunction(value => window.rgineProbe().ticks > value + 5, before, {timeout:5000 * patience});
    }
    // Read committed state through the page's own snapshot calls.
    await page.route("**/rgine_render.js", async route => {
        const response = await route.fetch();
        const text = await response.text();
        await route.fulfill({response, body:text.replace(/^(\s+)snapshot\(\) \{/m,
            "$1snapshot() {\n        window.rgineProbe ??= () => JSON.parse(this.raw_snapshot()).state;\n" +
            "        return this.raw_snapshot();\n    }\n    raw_snapshot() {")});
    });
    await open();
    assert.equal(await canvas.getAttribute("data-backend"), mode === "webgl2" ? "Gl" : "BrowserWebGpu");
    await progress();

    // A checkpoint written before the failures must survive them.
    await page.keyboard.press("6");
    await page.locator('canvas[data-save="saved"]').waitFor();

    // One failure: play stops, the text names the cause, and play resumes.
    await page.keyboard.press("1");
    await panel.waitFor();
    const stopped = await state("ticks");
    await page.waitForTimeout(150);
    assert.equal(await state("ticks"), stopped, "the simulation ran behind the window");
    let text = await details();
    assert.match(text, release
        ? /^RG-SCRIPT: stage\.rhai:1:\d+: Runtime error: injected failure, in broken_rule called at 1:\d+/
        : /^RG-SCRIPT: stage\.rhai:3:5: Runtime error: injected failure, in broken_rule called at 11:25/);
    if (release) {
        const {script} = explain(text);
        assert.deepEqual([script.path, script.line, script.column, script.function, script.source],
            ["stage.rhai", 3, 5, "broken_rule", 'throw "injected failure";']);
        assert.deepEqual([script.callers[0].line, script.callers[0].function], [11, "update"]);
    }
    assert(text.includes(`Build: ${index.buildId} (${profile})`) && text.includes("Project: " + index.revision), text);
    assert.match(text, /Scene: stage, tick \d+, seed 42/);
    const shown = await panel.locator("p").first().innerText();
    assert.equal(shown.includes("injected failure"), !release, "release wording is meant for players");
    assert.equal(await panel.locator('[data-error="count"]').isVisible(), false);
    // HUD styles stay out of the window.
    assert.equal((await choice("resume").boundingBox()).y, (await choice("quit").boundingBox()).y);
    // Contexts share one system clipboard, so only one of them uses it.
    if (release && mode === "webgl2") {
        await context.grantPermissions(["clipboard-read", "clipboard-write"], {origin:base});
        await choice("copy").click();
        await choice("copy").filter({hasText:"Copied"}).waitFor();
        assert.equal(await page.evaluate(() => navigator.clipboard.readText()), text);
    }
    // The game must not see keys pressed in the window.
    await page.keyboard.press("2");
    await choice("resume").click();
    await progress();
    assert.equal(await state("stuck"), false);
    assert.equal(await page.locator("#rgine-error-count").count(), release ? 0 : 1);

    // Printed lines reach the console only in development.
    await page.keyboard.press("7");
    await progress();
    assert.equal(console_.some(line => line.includes("stage.rhai:24")), !release);

    // The same error again reuses its count. A misspelled key is an error in both modes.
    await page.keyboard.press("1");
    await panel.waitFor();
    assert.match(await details(), /Occurrences: 2/);
    await page.keyboard.press("Enter");
    await panel.waitFor({state:"detached"});
    await page.keyboard.press("3");
    await panel.waitFor();
    assert.match(await details(), /stage\.rhai:\d+:\d+: Property not found: tikcs/);
    await choice("resume").click();
    await progress();

    // A full pool stops development. Release counts it and plays on.
    await page.keyboard.press("5");
    if (release) {
        await progress();
        assert.equal(await panel.count(), 0);
    } else {
        await panel.waitFor();
        assert.match(await details(), /^RG-POOL: The particles pool is full/);
        await choice("resume").click();
        await progress();
    }

    // A failure on every tick returns in one window with a count.
    await page.keyboard.press("2");
    await panel.waitFor();
    for (let count = 2; count <= 4; count++) {
        await choice("resume").click();
        await page.waitForFunction(n => document.querySelector("#rgine-error")?.shadowRoot.querySelector("textarea").value.includes("Occurrences: " + n),
            count, {timeout:5000 * patience});
        assert.equal(await panel.count(), 1);
    }
    assert.equal(await panel.locator('[data-error="count"]').innerText(), "This error happened 4 times.");
    text = await details();
    assert.equal(text.includes("The pool is full"), true, "the log should quote the dropped work");
    if (process.env.RGINE_CAPTURE) await page.screenshot({path:`${process.env.RGINE_CAPTURE}/${profile}-${mode}.png`});
    await choice("restart").click();
    await panel.waitFor({state:"detached"});
    await ready();
    await progress();
    assert.equal(await state("saved"), 1, "the last valid save should load after the errors");

    // Content that cannot load keeps its own retry panel, and corrupt content is an error.
    const tone = index.files["tone.wav"];
    await page.route("**/" + tone, route => route.fulfill({status:404, body:""}));
    await page.keyboard.press("4");
    await page.locator("#asset-transfer button", {hasText:"Cancel"}).waitFor();
    assert.match(await page.locator("#asset-transfer").innerText(), /Could not load tone\.wav/);
    await page.locator("#asset-transfer button", {hasText:"Cancel"}).click();
    await progress();

    // This size makes WebGL panic in Rust. A WebGPU device reports its own command.
    // Either way the message survives and continuing is not offered.
    await page.evaluate(() => {
        const size = 1 << 20;
        if (window.rgineDevice) window.rgineDevice.createTexture({size:[size, 1], format:"rgba8unorm", usage:16});
        else document.querySelector("canvas").width = size;
    });
    await panel.waitFor();
    text = await details();
    assert.match(text, await page.evaluate(() => !!window.rgineDevice)
        ? /^RG-GRAPHICS: The graphics device rejected a command: / : /^RG-PANIC: .+\.rs:\d+:\d+: /);
    if (release && text.startsWith("RG-PANIC")) {
        const {stack} = explain(text);
        const engine = stack.flat().filter(call => /crates\/render\/src\/\w+\.rs$/.test(call.file ?? ""));
        // The compiler decides which engine functions keep their full name: an
        // inlined one has a short name with its file and line.
        assert(engine.some(call => call.function && call.line > 0), JSON.stringify(stack, null, 1));
        assert(stack.flat().some(call => call.function?.includes("::")), JSON.stringify(stack, null, 1));
    }
    assert.equal(await choice("resume").count(), 0);
    assert(text.includes(index.buildId));
    await choice("quit").click();
    await page.locator("#rgine-stopped").waitFor();
    await open();
    await progress();
    assert.equal(await state("saved"), 1);

    // A lost graphics device needs a restart.
    await page.evaluate(() => {
        if (window.rgineDevice) window.rgineDevice.destroy();
        else document.querySelector("canvas").getContext("webgl2").getExtension("WEBGL_lose_context").loseContext();
    });
    await panel.waitFor();
    assert.match(await details(), /^RG-GRAPHICS: The browser lost the graphics device/);
    assert.equal(await choice("resume").count(), 0);

    // A page that cannot start explains itself too.
    await page.route("**/project.json", route => route.fulfill({status:500, body:""}));
    await page.goto(base + "/?backend=" + mode);
    await panel.waitFor();
    assert.match(await details(), /^RG-PAGE: Could not load project\.json/);
    assert.equal(await choice("resume").count(), 0);
    await page.close();
    console.log(profile, mode, "error window passed");
}

const browser = await launchChrome();
try {
    await Promise.all(["development", "release"].map(async profile => {
        for (const mode of ["default", "webgl2"]) {
            const context = await browser.newContext({viewport:{width:900, height:640}});
            await exercise(context, profile, mode);
            await context.close();
        }
    }));
} finally {
    await browser.close();
    for (const {server} of Object.values(builds)) server.close();
    await rm(root, {recursive:true, force:true});
}
