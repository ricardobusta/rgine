// Play the gallery with simulated fingers on a phone screen in both directions.
// Usage: node tools/test-touch.mjs EXTRACTED_GALLERY_DIRECTORY [GAME...]
import {hostBuild, launchChrome, patience} from "./browser-host.mjs";
import assert from "node:assert/strict";
import {mkdir} from "node:fs/promises";

// The menu action, the buttons that must be in reach, and what the fingers do.
const games = {
    sunwake: {key:"1", start:'[data-action="start"]', reach:[".take", ".menu"], stick:true, look:true},
    "target-run": {key:"2", reach:[".fire.left", ".fire:not(.left)", '.side [data-action="p"]'], look:true},
    "lantern-isles": {key:"3", reach:[".jump", '[data-action="Escape"]'], stick:true},
    "rush-hour": {key:"4", start:'[data-action="start"]', reach:['.light[data-action="1"]', '.light[data-action="3"]', '.side [data-action="p"]'], look:true},
    "ember-depths": {key:"7", reach:[".fire", '.side [data-action="p"]'], stick:true, look:true},
    "verdant-reach": {key:"5", reach:['[data-action="Escape"]'], stick:true, look:true},
    "prism-rush": {key:"retro_3", reach:['[data-action="touch_jump"]', '[data-action="Escape"]'], stick:true, look:true},
};
const captures = "samples/gallery/.rgine/captures/touch";
await mkdir(captures, {recursive:true});
const [directory, ...wanted] = process.argv.slice(2);
const {server, base} = await hostBuild(directory);
let browser;
try {
    browser = await launchChrome();
    for (const mode of ["default","webgl2"]) for (const name of wanted.length ? wanted : Object.keys(games)) {
        const game = games[name];
        assert(game, "unknown game " + name);
        const page = await browser.newPage({viewport:{width:390,height:844}, isMobile:true, hasTouch:true});
        page.setDefaultTimeout(30000 * patience);
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        page.on("console", msg => { if (msg.type() === "error" && !msg.text().includes("404")) errors.push(msg.text()); });
        await page.addInitScript(() => {
            let frame, now;
            window.requestAnimationFrame = callback => { frame = callback; };
            window.advance = async ticks => {
                if (now === undefined) {
                    now = performance.now();
                    performance.now = () => now;
                }
                while (ticks > 0) {
                    const count = Math.min(6, ticks);
                    now += count * 16.667;
                    await frame(now);
                    await window.gpuIdle?.();
                    ticks -= count;
                }
            };
        });
        const step = ticks => page.evaluate(ticks => window.advance(ticks), ticks);
        const session = await page.context().newCDPSession(page);
        const touch = (type, ...touchPoints) => session.send("Input.dispatchTouchEvent", {type, touchPoints});
        const active = () => page.locator("[data-stick][data-active]").count();
        try {
            await page.goto(base + "/?backend=" + mode);
            await page.waitForFunction(() => document.querySelector("canvas").dataset.backend, null, {polling:50});
            await step(4);
            await page.locator(`.grid [data-action="${game.key}"]`).tap();
            for (let i = 0; i < 40 && await page.locator(".grid").count(); i++) await step(1);
            assert.equal(await page.locator(".grid").count(), 0, name + " must open");
            await step(2);
            if (game.start) {
                await page.locator(game.start).tap();
                await step(2);
            }
            for (const [width, height] of [[390, 844], [844, 390]]) {
                await page.setViewportSize({width, height});
                await page.waitForFunction(width => document.querySelector("canvas").width === width, width, {polling:50});
                await step(3);
                const label = `${mode}-${name}-${width}x${height}`;
                const shot = suffix => page.screenshot({path:`${captures}/${label}${suffix}.png`});
                await shot("");
                for (const selector of game.reach) {
                    const missed = await page.locator(selector).first().evaluate(el => {
                        const {left, top, right, bottom} = el.getBoundingClientRect();
                        if (left < 0 || top < 0 || right > innerWidth || bottom > innerHeight) return "it leaves the screen";
                        const over = document.elementFromPoint((left + right) / 2, (top + bottom) / 2);
                        return el.contains(over) ? "" : "it is under " + over.outerHTML.slice(0, 80);
                    });
                    assert.equal(missed, "", `${label} ${selector}`);
                }
                // One finger lands away from the resting stick, and the other on the scene.
                const left = {id:1, x:width * .3, y:height * .45};
                const pull = height > width ? -60 : 60;
                const right = {id:2, x:width * .62, y:height * .4};
                if (game.stick) {
                    await touch("touchStart", left);
                    await touch("touchMove", {...left, y:left.y + pull});
                    await step(1);
                    assert.equal(await active(), 1, label + " must hold the stick");
                    const style = await page.locator("[data-stick][data-active]").evaluate(el => {
                        const box = el.getBoundingClientRect();
                        const value = name => parseFloat(el.style.getPropertyValue(name));
                        return [box.left + value("--anchor-x"), box.top + value("--anchor-y"), value("--stick-x"), value("--stick-y")];
                    });
                    [left.x, left.y, 0, Math.sign(pull) * 44].forEach((expected, i) =>
                        assert(Math.abs(style[i] - expected) < 1.5, `${label} stick at ${style}`));
                    await step(17);
                    await shot("-move");
                }
                if (game.look) {
                    const fingers = game.stick ? [{...left, y:left.y + pull}] : [];
                    const seen = await page.screenshot();
                    await touch("touchStart", ...fingers, right);
                    await touch("touchMove", ...fingers, {...right, x:right.x + 90});
                    // Chrome holds back the moves of a second finger for up to 200 ms.
                    await page.waitForTimeout(300);
                    await step(1);
                    await shot("-look");
                    const changed = await page.evaluate(async images => {
                        const [a, b] = await Promise.all(images.map(async bytes => {
                            const bitmap = await createImageBitmap(new Blob([new Uint8Array(bytes)]));
                            const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext("2d");
                            context.drawImage(bitmap, 0, 0);
                            return context.getImageData(0, 0, bitmap.width, bitmap.height).data;
                        }));
                        let count = 0;
                        for (let i = 0; i < a.length; i += 4) {
                            if (Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]) > 24) count++;
                        }
                        return count * 4 / a.length;
                    }, [[...seen], [...await page.screenshot()]]);
                    assert(changed > .1, `${label} must turn the camera, but only ${changed} of the view changed`);
                    if (game.stick) assert.equal(await active(), 1, label + " must move and look at once");
                }
                await touch("touchEnd");
                await step(1);
                assert.equal(await active(), 0, label + " must release the stick");
            }
            assert.deepEqual(errors, []);
            console.log(mode, name, "plays with two fingers in portrait and landscape");
        } catch (error) {
            console.error(errors, (await page.locator("main").innerText()).slice(0, 400));
            throw error;
        }
        await page.close();
    }
} finally {
    await browser?.close();
    server.close();
}
