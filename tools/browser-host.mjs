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
// stepper when the test controls the clock.
export async function openSample(page, key, step) {
    await page.locator(`.grid [data-action="${key}"]`).click();
    await step?.(1);
    await page.locator(".grid").waitFor({state:"detached"});
}
