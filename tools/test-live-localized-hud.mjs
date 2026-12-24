// Edit localization catalogs in a running preview and check both HUD paths.
import assert from "node:assert/strict";
import {spawn} from "node:child_process";
import {once} from "node:events";
import {readFile, rename, writeFile} from "node:fs/promises";
import {join} from "node:path";
import {createInterface} from "node:readline";
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";

const root = process.argv[2];
assert(root, "usage: node tools/test-live-localized-hud.mjs PROJECT_DIRECTORY");
const manifest = join(root, "game.toml");
const hud = join(root, "hud.html");
const base = await readFile(manifest, "utf8");
const markup = await readFile(hud, "utf8");
const locale = (tag, direction, greeting) => `[localization.locales.${tag}]
direction = "${direction}"
[localization.locales.${tag}.messages]
greeting = "${greeting}"
`;
const catalog = (...locales) => base + '\n[localization]\ndefault = "en"\nfallback = "en"\n' +
    locale("en", "ltr", "Ready") + locales.join("");
const long = "Long message ".repeat(30).trim();

// The preview polls the files, so it must never read one that is half written.
const save = async (path, source) => {
    await writeFile(path + ".tmp", source);
    await rename(path + ".tmp", path);
};

let server, browser;
try {
    await save(manifest, catalog(locale("fr", "ltr", "Pret")));
    server = spawn("target/debug/rgine", ["--project", root, "preview"],
        {stdio:["ignore", "pipe", "inherit"]});
    const first = await createInterface({input:server.stdout})[Symbol.asyncIterator]().next();
    assert(!first.done, "preview host failed to start");
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const backend of ["default", "webgl2"]) {
        await save(hud, markup);
        await save(manifest, catalog(locale("fr", "ltr", "Pret")));
        const page = await browser.newPage({viewport:{width:400,height:800},deviceScaleFactor:2});
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        page.on("console", message => { if (message.type() === "error") errors.push(message.text()); });
        try {
            const label = () => page.screenshot({clip:{x:24,y:24,width:160,height:48}});
            const edit = async (path, source) => {
                const applied = page.waitForResponse(async response =>
                    response.url().includes("/changes?") && response.status() === 200);
                await save(path, source);
                const {revision, error} = await (await applied).json();
                assert.equal(error, undefined);
                await page.waitForResponse(response =>
                    response.url().endsWith("revision=" + revision) && response.status() === 204);
                await page.waitForTimeout(100);
                assert.deepEqual(errors, []);
            };
            const expectCanvas = async () =>
                assert.equal(await page.locator("main").evaluate(node => node.childElementCount), 0);
            const expectDom = async text =>
                assert.equal(await page.locator("[data-l10n=greeting]").textContent(), text);
            await page.goto(first.value + "?locale=fr&backend=" + backend);
            await page.locator("canvas[data-backend]").waitFor();
            await page.waitForTimeout(100);
            await expectCanvas();
            const pret = await label();

            await edit(manifest, catalog(locale("fr", "ltr", "Voici")));
            await expectCanvas();
            assert.notDeepEqual(await label(), pret, "live catalog edit did not reach the canvas");

            await edit(manifest, catalog(locale("fr", "rtl", "Pret")));
            await expectDom("Pret");
            await edit(manifest, catalog(locale("fr", "rtl", "Voici")));
            await expectDom("Voici");

            // Text wider than the engine's glyph texture stays on the DOM path.
            await edit(manifest, catalog(locale("fr", "ltr", long)));
            await expectDom(long);
            // Combining marks need shaping, which the engine font path lacks.
            await edit(manifest, catalog(locale("fr", "ltr", "Pre\u0302t")));
            await expectDom("Pre\u0302t");

            await edit(manifest, catalog());
            await expectCanvas();
            const ready = await label();
            assert.notDeepEqual(ready, pret, "removed locale kept its text");
            await edit(manifest, catalog(locale("fr", "ltr", "Pret")));
            await expectCanvas();
            assert.deepEqual(await label(), ready, "restored locale replaced the default selection");
            assert.equal(await page.evaluate(() => document.documentElement.lang), "en");

            await edit(hud, markup.replace(' data-l10n="greeting"></output>', '>Ready</output>'));
            await edit(manifest, base);
            await expectCanvas();
            assert.deepEqual(await label(), ready, "removing the catalog changed literal text");
            console.log(await page.locator("canvas").getAttribute("data-backend"), "live catalog edits passed");
        } finally {
            await page.close();
        }
    }
} finally {
    await browser?.close();
    if (server && server.exitCode === null && server.signalCode === null) {
        const closed = once(server, "close");
        server.kill();
        await closed;
    }
}
