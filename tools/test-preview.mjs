// Measure from a scene write through a visible HUD change in a running player.
import {launchChrome, patience} from "./browser-host.mjs";
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { cp, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { once } from "node:events";

const root = await mkdtemp(join(tmpdir(), "rgine-preview-"));
let server, browser;
try {
    await cp("fixtures/contracts", root, {recursive:true, filter:path => !path.endsWith(".rgine")});
    const extra=join(root,"later.bin");
    await writeFile(extra,"inactive");
    const mesh=join(root,"triangle.rgm");
    const triangle=width=>{
        const data=Buffer.alloc(4+3*24);
        data.write("RGM1");
        data.writeFloatLE(width,4+24);
        data.writeFloatLE(1,4+48+4);
        return data;
    };
    await writeFile(mesh,triangle(1));
    const manifest=join(root,"game.toml");
    await writeFile(manifest,await readFile(manifest,"utf8")+
        '\n[assets.later]\npath="later.bin"\n[assets.triangle]\npath="triangle.rgm"\n');
    const bank=join(root,"bank.json");
    await writeFile(bank,JSON.stringify({...JSON.parse(await readFile(bank,"utf8")),required:["later"]}));
    const path = join(root, "board.json");
    const board = JSON.parse(await readFile(path, "utf8"));
    board.required.push("triangle");
    await writeFile(path,JSON.stringify(board));
    const resize = async columns => {
        board.data.columns = columns;
        await writeFile(path, JSON.stringify(board));
    };
    server = spawn("target/debug/rgine", ["--project", root, "preview"], {
        stdio:["ignore","pipe","inherit"]
    });
    const lines = createInterface({input:server.stdout});
    const first = await lines[Symbol.asyncIterator]().next();
    assert(!first.done, "preview host failed to start");
    browser = await launchChrome();
    for (const mode of ["default", "webgl2"]) {
        const page = await browser.newPage({viewport:{width:400,height:800}});
        const errors = [];
        page.on("pageerror", error => errors.push(String(error)));
        await page.addInitScript(()=>{
            window.decodedWidths=[];
            window.Worker=class extends Worker {
                constructor(...args){
                    super(...args);
                    this.addEventListener("message",event=>{
                        const mesh=event.data.batch?.get("triangle.rgm");
                        if(mesh)window.decodedWidths.push(mesh[1][8]);
                    });
                }
            };
        });
        await page.goto(first.value + "?backend=" + mode);
        const waitCenter = expected => page.waitForFunction(
            value => document.querySelector("[data-bind=centerX]")?.innerText === String(value),
            expected, {timeout:5000 * patience});
        await page.waitForSelector("[data-bind=column]");
        await page.mouse.click(350, 50);
        await waitCenter(350);
        let transfers = 0;
        page.on("request", request => {
            if (/\/[a-f0-9]{64}$/.test(request.url())) transfers++;
        });
        const elapsed = [];
        for (let i=0; i<22; i++) {
            const start = performance.now();
            await resize(i % 2 ? 4 : 5);
            await waitCenter(i % 2 ? 350 : 280);
            if (i >= 2) elapsed.push(performance.now() - start);
        }
        assert.equal(transfers, 22, "expected one changed JSON document per save");
        // Changing a deferred file alone must not transfer it to the active scene.
        const pending=page.waitForResponse(async response=>{
            if(!response.url().includes("/changes?")||response.status()!==200)return false;
            const next=await response.json();
            return Boolean(next.files?.["later.bin"]);
        });
        await writeFile(extra,"unused-"+mode);
        const index=await (await pending).json();
        assert(!index.stream.bootstrap.includes("later.bin"));
        await page.waitForResponse(response=>response.url().endsWith("revision="+index.revision)&&response.status()===204);
        assert.equal(transfers,22,"inactive asset should remain deferred during reload");
        const width=mode==="default"?1:2;
        assert.deepEqual(await page.evaluate(()=>window.decodedWidths),[width],
            "parameter edits should reuse the resident mesh");
        const edited=page.waitForResponse(async response=>response.url().includes("/changes?") &&
            response.status()===200 && (await response.json()).files?.["triangle.rgm"]!==index.files["triangle.rgm"]);
        await writeFile(mesh,triangle(width+1));
        const revision=(await (await edited).json()).revision;
        await page.waitForResponse(response=>response.url().endsWith("revision="+revision)&&response.status()===204);
        assert.deepEqual(await page.evaluate(()=>window.decodedWidths),[width,width+1]);
        assert.equal(transfers,23,"a changed mesh should transfer once");
        await waitCenter(350);
        const script = join(root, "board.rhai");
        const source = await readFile(script, "utf8");
        await writeFile(script, source.replace("state.centerX = left", "state.centerX = 1 + left"));
        await waitCenter(351);
        await writeFile(script, source);
        await waitCenter(350);
        // Malformed source and a valid document rejected by the script must
        // both leave the old player interactive until a good edit arrives.
        const status = page.locator("#status");
        await writeFile(path,"{");
        await status.waitFor({state:"visible", timeout:5000 * patience});
        assert.match(await status.innerText(), /board.json/);
        // The rejected edit stops play in the error window until it is dismissed.
        const rejected = page.locator('#rgine-error button[data-error="resume"]');
        await rejected.click();
        await page.locator("#rgine-error").waitFor({state:"detached"});
        await page.keyboard.press("ArrowLeft");
        await waitCenter(250);
        await resize(0);
        await page.waitForFunction(() => document.querySelector("#status").textContent.includes("Invalid board size"), null, {timeout:5000 * patience});
        await resize(5);
        await waitCenter(200);
        await status.waitFor({state:"hidden", timeout:5000 * patience});
        // A good edit also closes a window that is still open.
        await page.locator("#rgine-error").waitFor({state:"detached"});
        assert.match(await readFile(join(root,".rgine/logs/preview.log"),"utf8"), /Invalid board size/);
        assert.equal(await page.locator("[data-bind=column]").innerText(), "2");
        const hud = join(root, "board.html");
        const original = await readFile(hud,"utf8");
        await writeFile(hud, "<unsupported></unsupported>");
        await status.waitFor({state:"visible", timeout:5000 * patience});
        assert.equal(await page.locator("[data-bind=column]").innerText(), "2");
        await writeFile(hud, original.replace("Placement test","New title"));
        await page.getByText("New title").waitFor({timeout:5000 * patience});
        await writeFile(hud, original);
        await resize(4);
        await waitCenter(250);
        // Observe an actual multi-file CLI transaction through the live watcher.
        const batch = async (id, changes, expected) => {
            const file = join(root,"changes.json");
            await writeFile(file,JSON.stringify({changes}));
            const cli = (...args) => JSON.parse(execFileSync("target/debug/rgine",["--project",root,...args]));
            const {revision,nextRevision} = cli("plan",file);
            const seen = page.waitForResponse(response => response.url().endsWith("revision="+nextRevision)
                && response.status()===204, {timeout:5000 * patience});
            cli("apply",file,"--revision",revision,"--next-revision",nextRevision,"--operation",mode+"-"+id);
            await seen;
            const pixel = await page.evaluate(async bytes => {
                const bitmap = await createImageBitmap(new Blob([bytes],{type:"image/png"}));
                const ctx = new OffscreenCanvas(bitmap.width,bitmap.height).getContext("2d");
                ctx.drawImage(bitmap,0,0);
                return [...ctx.getImageData(200,400,1,1).data];
            }, new Uint8Array(await page.screenshot()));
            assert(pixel.every((v,i)=>Math.abs(v-expected[i])<=2), JSON.stringify({mode,id,pixel}));
        };
        const light = z => ({op:"set_lighting",scene:"board",
            lighting:{ambient:[0,0,0],sunlight:[1,0,0],direction:[0,0,z]}});
        await batch("key",[
            {op:"add_entity",scene:"board",entity:{id:"root",position:[0,0,0]}},
            {op:"reparent",scene:"board",id:"cat",parent:"root"},
            {op:"prefab_field",prefab:"piece",pointer:"/color/0",value:180},
            light(1)
        ],[164,0,0,255]);
        await batch("reverse",[light(-1)],[0,0,0,255]);
        await batch("shift",[{op:"set_position",scene:"board",id:"root",position:[3,0,0]},
            {op:"prefab_field",prefab:"piece",pointer:"/color/0",value:235}
        ],[13,18,25,255]);
        await resize(4);
        assert.deepEqual(errors, []);
        elapsed.sort((a,b) => a-b);
        const backend = await page.locator("canvas").getAttribute("data-backend");
        assert.equal(backend, mode === "webgl2" ? "Gl" : "BrowserWebGpu");
        console.log(backend, "Lighting and hierarchy passed. 20 saves to HUD (ms)", {median:(elapsed[9]+elapsed[10])/2,p95:elapsed[18]});
        await page.close();
    }
} finally {
    await browser?.close();
    if (server && server.exitCode === null && server.signalCode === null) {
        const closed = once(server,"close");
        server.kill();
        await closed;
    }
    await rm(root,{recursive:true,force:true});
}
