// Drive the shipped DOM controls and observe parameters on real Web Audio nodes.
import assert from "node:assert/strict";
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";

const {server, base} = await hostBuild(process.argv[2]);
let browser;
try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    for (const [mode, backend] of [["default", "BrowserWebGpu"], ["webgl2", "Gl"]]) {
        const page = await browser.newPage();
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        await page.addInitScript(() => {
            let draw, now = 0;
            window.requestAnimationFrame = callback => { draw = callback; };
            performance.now = () => now;
            window.advance = async ticks => {
                while (ticks > 0) {
                    const count = Math.min(ticks, 6);
                    now += 16.667 * count;
                    await draw(now);
                    ticks -= count;
                }
            };
            window.probe = {pans:[], gains:[], disconnected:0, starts:[]};
            const panner = AudioContext.prototype.createStereoPanner;
            const gain = AudioContext.prototype.createGain;
            const createSource = AudioContext.prototype.createBufferSource;
            const monitor = (parameter, values) => {
                const target = parameter.setTargetAtTime;
                parameter.setTargetAtTime = function(value, ...rest) {
                    values.push(value);
                    return target.call(this, value, ...rest);
                };
            };
            AudioContext.prototype.createStereoPanner = function() {
                const node = panner.call(this);
                probe.initialPan = node.pan;
                monitor(node.pan, probe.pans);
                const disconnect = node.disconnect;
                node.disconnect = function() {
                    probe.disconnected++;
                    return disconnect.call(this);
                };
                return node;
            };
            AudioContext.prototype.createGain = function() {
                const node = gain.call(this);
                probe.initialGain = node.gain;
                monitor(node.gain, probe.gains);
                return node;
            };
            AudioContext.prototype.createBufferSource = function() {
                const node = createSource.call(this);
                const start = node.start;
                node.start = function(...args) {
                    probe.starts.push({channels:node.buffer.numberOfChannels,
                        pan:probe.initialPan?.value, gain:probe.initialGain?.value});
                    return start.apply(this, args);
                };
                return node;
            };
        });
        const requests = [];
        page.on("request", request => requests.push(request.url()));
        await page.goto(base + "/?backend=" + mode);
        await page.locator("canvas[data-backend]").waitFor();
        assert.equal(await page.locator("canvas").getAttribute("data-backend"), backend);
        const blob = await page.evaluate(async () => {
            const index = await (await fetch("./project.json")).json();
            return index.files["spatial.wav"];
        });
        assert(!requests.includes(base + "/" + blob), "spatial clip was fetched before its cue");
        await page.keyboard.press("p");
        await page.evaluate(() => window.advance(1));
        await page.waitForFunction(() => probe.starts.length === 1, null, {polling:30});
        const [played] = await page.evaluate(() => probe.starts);
        assert.equal(played.channels, 1);
        assert(played.pan > .7 && played.gain > 0 && played.gain < .6, JSON.stringify(played));
        assert.equal(requests.filter(url => url === base + "/" + blob).length, 1);
        await page.keyboard.down("a");
        await page.evaluate(() => window.advance(12));
        await page.keyboard.up("a");
        const following = await page.evaluate(() => ({pan:probe.pans.at(-1), gain:probe.gains.at(-1)}));
        assert(following.pan > played.pan, JSON.stringify(following));
        assert(following.gain < played.gain, JSON.stringify(following));
        await page.evaluate(() => window.advance(60));
        assert.equal(await page.evaluate(() => probe.disconnected), 1);
        assert.deepEqual(errors, []);
        await page.close();
        console.log(backend, "streamed spatial WAV, listener motion and voice completion passed");
    }
} finally {
    await browser?.close();
    server.close();
}
