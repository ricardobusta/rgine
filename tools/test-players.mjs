// Two synthetic controllers and a keyboard in the packaged web player.
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";
import assert from "node:assert/strict";

const directory = process.argv[2];
assert(directory, "usage: node tools/test-players.mjs BUILD_DIRECTORY");
const {server, base} = await hostBuild(directory);
let browser;

async function play(backend) {
    const page = await browser.newPage({viewport:{width:900, height:600}});
    const errors = [];
    page.on("pageerror", error => errors.push(String(error)));
    await page.addInitScript(() => {
        const pads = window.pads = [];
        window.connect = (index, id = "Pad " + index) => {
            pads[index] = {index, id, connected:true, mapping:"standard", axes:[0, 0, 0, 0],
                buttons:Array.from({length:17}, () => ({pressed:false, value:0}))};
        };
        window.press = (index, button, down) => {
            pads[index].buttons[button] = {pressed:down, value:Number(down)};
        };
        window.reads = 0;
        navigator.getGamepads = () => { window.reads += 1; return pads; };
    });
    const open = async (query = "") => {
        await page.goto(`${base}/?backend=${backend}${query}`);
        await page.waitForFunction(() => document.querySelector("canvas").dataset.backend);
    };
    await open();
    const used = await page.locator("canvas").getAttribute("data-backend");
    if (backend === "webgl2") assert.equal(used, "Gl");
    const value = key => page.locator(`[data-bind="${key}"]`).textContent();
    const boxes = async () => (await value("boxes")).split(",").map(Number);
    const until = (key, text) => page.waitForFunction(([key, text]) =>
        document.querySelector(`[data-bind="${key}"]`)?.textContent.includes(text), [key, text], {timeout:5000});
    const prompt = player => page.locator("[data-prompt]").nth(player - 1).textContent();
    const tap = async (index, button) => {
        for (const down of [true, false]) {
            await page.evaluate(([...args]) => press(...args), [index, button, down]);
            await page.waitForTimeout(60);
        }
    };
    const push = (index, ...axes) => page.evaluate(([index, axes]) => { pads[index].axes = axes; }, [index, axes]);

    assert.equal(await value("devices"), "connected, connected", "both players have keys");
    assert.deepEqual([await prompt(1), await prompt(2)], ["F", "M"]);
    // A stick only counts after the player has seen it at rest.
    await page.evaluate(() => { connect(0); connect(1); window.reads = 0; });
    await page.waitForFunction(() => window.reads > 0);

    // Each stick moves its own box. A software renderer may take a while to show it.
    const moved = (index, limit) => page.waitForFunction(([index, limit]) =>
        Number(document.querySelector('[data-bind="boxes"]').textContent.split(",")[index]) > limit,
    [index, limit], {timeout:5000});
    await push(0, 1, 0, 0, 0);
    await moved(0, -1.4);
    let [x1, y1, x2, y2] = await boxes();
    assert(x1 > -1.4 && y1 === 1 && x2 === 1.5 && y2 === 1, `${[x1, y1, x2, y2]}`);
    await push(0, 0, 0, 0, 0);
    await push(1, 0, -1, 0, 0);
    await moved(3, 1.1);
    const [stay, , , up] = await boxes();
    assert(up > 1.1 && stay >= x1, `${await value("boxes")}`);
    await push(1, 0, 0, 0, 0);
    await tap(1, 2);
    await until("score", "Player 1: 0. Player 2: 1.");
    assert.deepEqual([await prompt(1), await prompt(2)], ["X", "X"]);
    // The keyboard has one set of keys for each player.
    await page.keyboard.press("KeyF");
    await page.keyboard.press("KeyM");
    await until("score", "Player 1: 1. Player 2: 2.");
    assert.equal(await prompt(1), "F");

    // The second controller opens the menu and the first one uses it.
    await tap(1, 9);
    await until("choice", "Continue");
    await push(0, 0, 1, 0, 0);
    await until("choice", "Restart");
    await push(0, 0, 0, 0, 0);
    await tap(0, 0);
    await until("score", "Player 1: 0. Player 2: 0.");

    // A lost controller leaves its place open for it.
    await page.evaluate(() => { pads[1] = null; });
    await until("devices", "connected, disconnected");
    await page.evaluate(() => connect(3, "Pad 1"));
    await until("devices", "connected, connected");

    // Several touches of one frame arrive in order.
    await page.evaluate(() => {
        const canvas = document.querySelector("canvas");
        for (const [type, pointerId] of [["down", 11], ["down", 12], ["up", 11], ["down", 11], ["cancel", 12], ["up", 11]]) {
            canvas.setPointerCapture = () => {};
            canvas.dispatchEvent(new PointerEvent("pointer" + type,
                {pointerId, pointerType:"touch", clientX:200, clientY:400, bubbles:true}));
        }
    });
    await until("contacts", "down 11,down 12,up 11,down 11,cancel 12,up 11");

    // The HUD's own button opens the controls menu.
    assert(await page.locator("#rgine-controls").isHidden());
    await page.locator("[data-controls]").click();
    const dialog = page.locator("#rgine-input-settings");
    const cell = (id, device) => dialog.locator(`[data-capture="${device}"][data-id="${id}"]`);
    const message = text => page.waitForFunction(text =>
        document.querySelector("#rgine-input-settings output").textContent.includes(text), text, {timeout:5000});
    await cell("fire", "keyboard").click();
    await page.keyboard.press("KeyM");
    await message("M is already bound to Fire of player 2");
    await page.keyboard.press("KeyG");
    await message("Controls saved.");
    assert.equal(await cell("fire", "keyboard").textContent(), "G");
    await cell("fire", "keyboard").click();
    await cell("fire", "keyboard").click({button:"middle"});
    await message("Controls saved.");
    assert.equal(await cell("fire", "keyboard").textContent(), "Middle mouse button");
    await cell("turn.axis", "gamepad").click();
    await push(0, 0, 0, 0, 1);
    await message("Controls saved.");
    assert.equal(await cell("turn.axis", "gamepad").textContent(), "Axis 3");
    await push(0, 0, 0, 0, 0);
    // A controller moves through the menu and leaves it.
    await cell("fire", "keyboard").focus();
    await tap(0, 15);
    assert.equal(await page.evaluate(() => document.activeElement.dataset.clear ?? document.activeElement.dataset.capture), "keyboard");
    await tap(0, 15);
    assert.equal(await page.evaluate(() => document.activeElement.dataset.capture), "gamepad");
    await tap(0, 0);
    await message("Press a controller button");
    await tap(0, 7);
    await message("Controls saved.");
    assert.equal(await cell("fire", "gamepad").textContent(), "RT");
    await page.screenshot({path:`target/players-${backend}.png`});
    await tap(0, 1);
    await dialog.waitFor({state:"hidden"});
    assert.equal(await value("score"), "Player 1: 0. Player 2: 0.", "the menu keeps input from the game");
    await tap(0, 7);
    await until("score", "Player 1: 1.");
    await tap(0, 2);
    await page.mouse.click(300, 400, {button:"middle"});
    await until("score", "Player 1: 2.");

    // The mapping belongs to the saved game.
    await open();
    assert.equal(await prompt(1), "Middle mouse button");

    // A match shows this screen's size and language beside the shared score.
    await open("&locale=pt");
    // The page names its backend before it listens for keys.
    await until("devices", "connected, connected");
    await page.keyboard.press("KeyT");
    await until("title", "Partida");
    assert.equal(await value("result"), "0 : 0");
    const [width, height] = await page.evaluate(() => [innerWidth, innerHeight]);
    assert.equal(await value("screen"), `${width}x${height}, player 0`);
    assert(await page.locator("[data-visible=flash]").isHidden());
    assert.equal(await page.locator("[data-l10n=tagged]").textContent(), "Pegou!");
    assert.deepEqual(errors, []);
    await page.close();
    return used;
}

try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const backend of ["default", "webgl2"]) {
        console.log(backend, await play(backend), "two controllers, shared menu, reconnection, contacts, remapping and match view passed");
    }
} finally {
    await browser?.close();
    server.close();
}
