// Use the packaged Wasm player and streaming path without a wall clock or UI loop.
// Scenarios arrive through stdin so no test input has to be shipped in the game.
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";

async function replay({seed, steps, gl}) {
    const {default: init, Player} = await import("./rgine_render.js");
    const {prepare, transfer} = await import("./stream.js");
    await init();
    const project = await (await fetch("./project.json")).json();
    const canvas = document.querySelector("canvas");
    // The UI probes validate the HUD separately. The runtime verifies content hashes.
    const validate = () => {};
    const game = await prepare(project, project.stream.bootstrap, validate,
        (files, index, decoded) => Player.start(canvas, files, seed, gl, index, false, decoded));
    const frames = [game.snapshot()];
    try {
        for (const [index, step] of steps.entries()) {
            for (let tick = 0; tick < step.ticks; tick++) {
                const input = tick === 0 ? step.input : step.held;
                try {
                    game.step(input);
                } catch (error) {
                    if (!error.assetPaths?.length) throw error;
                    const controller = new AbortController();
                    const timer = setTimeout(() => controller.abort(), 15000);
                    try {
                        if (!await transfer(game, project, input, error, validate, controller)) {
                            const status = document.querySelector("#asset-transfer")?.textContent;
                            throw Error("Transfer failed at step " + index + ": " + (status || error));
                        }
                    } finally {
                        clearTimeout(timer);
                    }
                }
            }
            game.draw(canvas.width, canvas.height);
            const stats = JSON.parse(game.render_stats());
            const frame = game.snapshot();
            if (stats.transferBytes !== 0 || stats.scene !== JSON.parse(frame).scene) {
                throw Error("Uncommitted scene or transfer at step " + index + ": " + JSON.stringify(stats));
            }
            frames.push(frame);
        }
        return {backend:game.backend(), frames};
    } finally {
        game.free();
    }
}

const scenarios = JSON.parse(readFileSync(0, "utf8"));
const {base, server} = await hostBuild(process.argv[2]);
const output = {};
let browser;
try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const backend of ["BrowserWebGpu", "Gl"]) {
        output[backend] = {};
        for (const [name, scenario] of Object.entries(scenarios)) {
            const page = await browser.newPage();
            const errors = [];
            page.on("pageerror", error => errors.push(String(error)));
            page.on("console", message => {
                if (message.type() === "error") errors.push(message.text());
            });
            try {
                await page.route(base + "/replay.html", route => route.fulfill({
                    contentType:"text/html",
                    body:'<!doctype html><link rel="icon" href="data:,"><canvas width="320" height="180"></canvas>'
                }));
                await page.goto(base + "/replay.html");
                const result = await page.evaluate(replay, {...scenario, gl:backend === "Gl"});
                assert.equal(result.backend, backend, "requested renderer was unavailable");
                assert.deepEqual(errors, []);
                output[backend][name] = result.frames;
            } catch (error) {
                console.error(process.argv[2], backend, name, errors);
                throw error;
            } finally {
                await page.close();
            }
        }
    }
    process.stdout.write(JSON.stringify(output));
} finally {
    await browser?.close();
    server.close();
}
