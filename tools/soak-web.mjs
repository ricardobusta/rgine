// Play a packaged game that changes scenes by itself and watch browser memory.
// It talks to the page without Playwright, whose record of every network request
// grows with each scene and would hide the player's own memory.
// usage: node tools/soak-web.mjs FOLDER [--minutes 30] [--backend BrowserWebGpu|Gl] [--limit 5]
import assert from "node:assert/strict";
import {createServer} from "node:net";
import {readFile, readdir} from "node:fs/promises";
import {setTimeout as sleep} from "node:timers/promises";
import {parseArgs} from "node:util";
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";

const {values:options, positionals:[folder]} = parseArgs({allowPositionals:true, options:{
    minutes:{type:"string", default:"30"},
    backend:{type:"string", default:"BrowserWebGpu"},
    limit:{type:"string", default:"5"}
}});
const minutes = Number(options.minutes), limit = Number(options.limit);
assert(folder && minutes > 0 && limit > 0, "expected a package folder, a duration and a limit");
const SAMPLES = 200;

// Memory that the browser and all its processes allocated, without the program
// files that they share with other copies of the browser. The GPU process is
// included, and a software GPU keeps its memory there.
async function browserBytes() {
    if (process.platform !== "linux") return undefined;
    const root = process.pid;
    const parents = new Map();
    for (const pid of (await readdir("/proc")).filter(name => /^\d+$/.test(name))) {
        const stat = await readFile(`/proc/${pid}/stat`, "utf8").catch(() => undefined);
        if (stat) parents.set(Number(pid), Number(stat.slice(stat.lastIndexOf(")") + 2).split(" ")[1]));
    }
    let bytes = 0;
    for (const pid of parents.keys()) {
        let parent = pid;
        while (parent && parent !== root) parent = parents.get(parent);
        if (!parent || pid === root) continue;
        const memory = await readFile(`/proc/${pid}/smaps_rollup`, "utf8").catch(() => "");
        for (const [, kilobytes] of memory.matchAll(/^Pss_(?:Anon|Shmem):\s+(\d+)/gm)) bytes += Number(kilobytes) * 1024;
    }
    return bytes;
}

// The same rule as `rgine soak`: skip a tenth, take the level from the next
// tenth and compare the rest with it.
function growth(values) {
    const part = Math.floor(values.length / 10);
    const warmBytes = Math.max(...values.slice(part, 2 * part)), peakBytes = Math.max(...values.slice(2 * part));
    return {warmBytes, peakBytes, percent:Math.max(0, peakBytes / warmBytes - 1) * 100};
}

async function freePort() {
    const probe = createServer();
    await new Promise(resolve => probe.listen(0, "127.0.0.1", resolve));
    const {port} = probe.address();
    await new Promise(resolve => probe.close(resolve));
    return port;
}

// Open a page over the DevTools protocol and return a function that sends commands.
async function openPage(port, url) {
    const target = await (await fetch(`http://127.0.0.1:${port}/json/new?${encodeURIComponent(url)}`, {method:"PUT"})).json();
    const socket = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((resolve, reject) => { socket.onopen = resolve; socket.onerror = reject; });
    const waiting = new Map();
    let sent = 0;
    socket.onmessage = ({data}) => {
        const {id, result, error} = JSON.parse(data);
        const [resolve, reject] = waiting.get(id) ?? [];
        waiting.delete(id);
        if (error) reject?.(Error(error.message)); else resolve?.(result);
    };
    return (method, params = {}) => new Promise((resolve, reject) => {
        const id = ++sent;
        waiting.set(id, [resolve, reject]);
        socket.send(JSON.stringify({id, method, params}));
    });
}

const {base, server} = await hostBuild(folder);
const port = await freePort();
const browser = await chromium.launch({channel:"chrome", headless:true, args:[`--remote-debugging-port=${port}`]});
try {
    const send = await openPage(port, base + (options.backend === "Gl" ? "/?backend=webgl2" : "/"));
    const read = async expression => {
        const {result, exceptionDetails} = await send("Runtime.evaluate", {expression, returnByValue:true});
        assert(!exceptionDetails, exceptionDetails?.text);
        return result.value;
    };
    const until = Date.now() + 20000;
    while (!await read('document.querySelector("canvas")?.dataset.backend')) {
        assert(Date.now() < until, "the player did not start");
        await sleep(100);
    }
    assert.equal(await read('document.querySelector("canvas").dataset.backend'), options.backend);
    // A click lets the page play sound.
    for (const type of ["mousePressed", "mouseReleased"]) {
        await send("Input.dispatchMouseEvent", {type, x:200, y:150, button:"left", clickCount:1});
    }
    const started = Date.now(), duration = minutes * 60000, samples = [];
    while (Date.now() - started < duration) {
        await sleep(Math.max(0, started + duration * (samples.length + 1) / SAMPLES - Date.now()));
        assert.equal(await read('document.querySelector("#rgine-error")?.innerText ?? ""'), "", "the player showed an error");
        await send("HeapProfiler.collectGarbage");
        // The heap size leaves out WebAssembly memory. The total includes it.
        const {usedSize} = await send("Runtime.getHeapUsage");
        samples.push({seconds:(Date.now() - started) / 1000, scriptBytes:usedSize, browserBytes:await browserBytes(),
            rooms:Number(await read('document.querySelector("[data-bind=rooms]").innerText'))});
    }
    const audio = await read('document.querySelector("canvas").dataset.audio');
    assert(samples.at(-1).rooms > samples[0].rooms, "the scenes stopped changing");
    const memory = {script:growth(samples.map(sample => sample.scriptBytes))};
    if (samples[0].browserBytes) memory.browser = growth(samples.map(sample => sample.browserBytes));
    console.log(JSON.stringify({backend:options.backend, browser:browser.version(), minutes, limitPercent:limit, audio,
        sceneChanges:samples.at(-1).rooms - 1, memory,
        samples:samples.filter((_, index) => index % Math.ceil(samples.length / 50) === 0)}, null, 1));
    for (const [name, {percent}] of Object.entries(memory)) {
        assert(percent <= limit, `${name} memory grew ${percent.toFixed(2)}%, limit ${limit}%`);
    }
} finally {
    await browser.close();
    server.close();
}
