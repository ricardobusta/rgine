// Record short scenes from the published, engine-owned gallery for the home page.
// Requires Chrome, Playwright Core and ffmpeg. Frames stay in the gallery's ignored cache.
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {spawnSync} from "node:child_process";
import {createServer} from "node:http";
import {mkdir, readFile, rm} from "node:fs/promises";
import {extname, join, normalize, resolve, sep} from "node:path";
import {fileURLToPath} from "node:url";

const root = resolve(fileURLToPath(new URL("..", import.meta.url)));
const frames = join(root, "samples/gallery/.rgine/site-video");
const output = resolve(root, process.argv[3] ?? "site/gallery.mp4");
const fps = 15;
const secondsPerGame = 5;
const types = {".html":"text/html", ".js":"text/javascript", ".css":"text/css",
    ".wasm":"application/wasm", ".json":"application/json"};

const server = createServer(async (request, response) => {
    let name = normalize(new URL(request.url, "http://localhost").pathname);
    if (name.endsWith("/")) name += "index.html";
    const path = resolve(root, "." + name);
    if (!path.startsWith(root + sep)) return response.writeHead(404).end();
    try {
        const bytes = await readFile(path);
        response.writeHead(200, {"content-type":types[extname(path)] ?? "application/octet-stream"}).end(bytes);
    } catch {
        response.writeHead(404).end();
    }
});

function encode() {
    const result = spawnSync("ffmpeg", ["-hide_banner", "-loglevel", "error", "-y",
        "-framerate", String(fps), "-i", join(frames, "%04d.jpg"),
        "-an", "-c:v", "libx264", "-preset", "slow", "-crf", "29",
        "-pix_fmt", "yuv420p", "-movflags", "+faststart", output], {stdio:"inherit"});
    if (result.status !== 0) throw new Error(`ffmpeg failed: ${result.error ?? result.status}`);
}

let browser;
try {
    await rm(frames, {recursive:true, force:true});
    await mkdir(frames, {recursive:true});
    await new Promise((resolve, reject) => server.listen(0, "127.0.0.1", error => error ? reject(error) : resolve()));
    browser = await chromium.launch({channel:"chrome", headless:true});
    const base = `http://127.0.0.1:${server.address().port}/play/`;
    let number = 0;
    const games = ["sunwake", "verdant", "ember", "rush", "lantern", "ridge"];
    if (process.argv[2] && !games.includes(process.argv[2])) throw new Error(`Unknown game: ${process.argv[2]}`);
    for (const game of process.argv[2] ? [process.argv[2]] : games) {
        const page = await browser.newPage({viewport:{width:1280, height:720}, deviceScaleFactor:1});
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        await page.goto(base);
        await page.locator("canvas[data-backend]").waitFor({timeout:20000});
        const key = {sunwake:1, verdant:5, ember:7, rush:4, lantern:3, ridge:"retro_8"}[game];
        await page.locator(`.grid [data-action="${key}"]`).click();
        if (game === "sunwake") await page.locator('[data-action="start"]').click();
        if (game === "rush") await page.locator('[data-action="start"]').click();
        await page.waitForTimeout(700);
        await page.addStyleTag({content:"rgine-ui, #version {visibility:hidden!important}"});
        if (["sunwake", "verdant", "lantern", "ridge"].includes(game)) await page.keyboard.down("w");
        if (game === "ember") await page.mouse.move(640, 390);
        if (game === "ridge") await page.waitForTimeout(3200);
        for (let frame = 0; frame < fps * secondsPerGame; frame++) {
            const started = performance.now();
            if (game === "sunwake" && frame === 35) await page.keyboard.down("d");
            if (game === "sunwake" && frame === 58) await page.keyboard.up("d");
            if (game === "ember" && frame === 8) await page.mouse.down();
            if (game === "ember" && frame === 61) await page.mouse.up();
            if (game === "lantern" && (frame === 15 || frame === 48)) await page.keyboard.press("Space");
            if (game === "lantern" && frame === 25) await page.keyboard.up("w");
            if (game === "lantern" && frame === 45) await page.keyboard.down("w");
            if (game === "lantern" && frame === 64) await page.keyboard.up("w");
            if (game === "rush" && frame === 10) await page.keyboard.press("3");
            if (game === "rush" && frame === 48) await page.keyboard.press("1");
            if (game === "verdant" && frame === 60) await page.keyboard.up("w");
            if (game === "ridge" && frame === 12) await page.keyboard.down("d");
            if (game === "ridge" && frame === 18) await page.keyboard.up("d");
            await page.screenshot({path:join(frames, `${String(number++).padStart(4,"0")}.jpg`), type:"jpeg", quality:82});
            const rest = 1000 / fps - (performance.now() - started);
            if (rest > 0) await page.waitForTimeout(rest);
        }
        await page.close();
        if (errors.length) throw new Error(`${game}: ${errors.join("; ")}`);
        console.log(`Captured ${game}`);
    }
    encode();
    console.log(`Wrote ${output}`);
} finally {
    await browser?.close();
    server.close();
    await rm(frames, {recursive:true, force:true});
}
