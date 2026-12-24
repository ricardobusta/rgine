import { chromium } from "../.toolchain/node_modules/playwright-core/index.mjs";
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { extname, join } from "node:path";

export async function hostBuild(directory, prefix = "/") {
    const types = {".html":"text/html", ".js":"text/javascript", ".wasm":"application/wasm", ".json":"application/json"};
    const server = createServer(async (req, res) => {
        const path = new URL(req.url, "http://localhost").pathname;
        if (!path.startsWith(prefix)) return res.writeHead(404).end();
        const name = path.slice(prefix.length) || "index.html";
        if (!/^[a-zA-Z0-9_-]+(?:\.[a-z]+)?$/.test(name)) return res.writeHead(404).end();
        try {
            const bytes = await readFile(join(directory, name));
            res.writeHead(200, {"content-type":types[extname(name)] ?? "application/octet-stream"}).end(bytes);
        } catch {
            res.writeHead(404).end();
        }
    });
    await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
    const base = "http://127.0.0.1:" + server.address().port;
    return {server, base};
}

// Open one sample of samples/gallery from its menu. Pass the page's own frame
// stepper when the test controls the clock. Such clocks advance 16.667 ms per tick,
// because rounding can leave 1000 / 60 just short of a tick and drop the input.
export async function openSample(page, key, step) {
    await page.locator(`.grid [data-action="${key}"]`).click();
    await step?.(1);
    await page.locator(".grid").waitFor({state:"detached"});
}

// Chrome offers no WebGPU adapter on a machine without a GPU. RGINE_SOFTWARE_GPU=1
// draws WebGPU with the software adapter that ships with Chrome, and WebGL2 with the
// system's Vulkan driver (Mesa's lavapipe, from mesa-vulkan-drivers on Ubuntu), which
// is much faster. Other switches leave WebGPU canvases blank. Leave the variable unset
// on a computer with a GPU, so the tests cover the real driver.
const SOFTWARE_GPU = ["--enable-unsafe-webgpu", "--use-webgpu-adapter=swiftshader",
    "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--use-angle=vulkan"];

const softwareGpu = process.env.RGINE_SOFTWARE_GPU === "1";

// Drawing in software takes seconds for a frame of a large 3D scene. Multiply
// time limits by this. It changes how long a test waits, never what it expects.
export const patience = softwareGpu ? 10 : 1;

// Frames submitted faster than software can draw them pile up and stall input and
// screenshots. Let pages wait: before each animation frame, and in a test's own clock
// through `await window.gpuIdle?.()`.
function waitForGpu() {
    if (window.gpuIdle) return;
    const devices = new Set(), contexts = new Set();
    if (window.GPUAdapter) {
        const request = GPUAdapter.prototype.requestDevice;
        GPUAdapter.prototype.requestDevice = async function(...options) {
            const device = await request.apply(this, options);
            devices.add(device);
            return device;
        };
    }
    const getContext = HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext = function(...options) {
        const context = getContext.apply(this, options);
        if (context instanceof WebGL2RenderingContext) contexts.add(context);
        return context;
    };
    async function finish(gl) {
        const fence = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
        gl.flush();
        while (!gl.isContextLost() && gl.getSyncParameter(fence, gl.SYNC_STATUS) !== gl.SIGNALED) {
            await new Promise(resolve => setTimeout(resolve, 2));
        }
        gl.deleteSync(fence);
    }
    window.gpuIdle = () => Promise.all([
        ...[...devices].map(device => device.queue.onSubmittedWorkDone()), ...[...contexts].map(finish)]);
    const schedule = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = callback => schedule(async () => {
        await window.gpuIdle();
        callback(performance.now());
    });
}

export async function launchChrome({args = []} = {}) {
    const browser = await chromium.launch({channel:"chrome", headless:true, args:[...args, ...(softwareGpu ? SOFTWARE_GPU : [])]});
    if (softwareGpu) {
        for (const open of ["newContext", "newPage"]) {
            const create = browser[open].bind(browser);
            browser[open] = async options => {
                const target = await create(options);
                await target.addInitScript(waitForGpu);
                return target;
            };
        }
    }
    return browser;
}
