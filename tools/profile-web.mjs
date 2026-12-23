// Replay against the actual exported player. The replay stays outside the build.
import {chromium} from "../.toolchain/node_modules/playwright-core/index.mjs";
import {hostBuild} from "./browser-host.mjs";
import assert from "node:assert/strict";
import {readFile, writeFile} from "node:fs/promises";
import {createHash} from "node:crypto";
import {join} from "node:path";

const [directory, input, output] = process.argv.slice(2);
assert(directory && input, "usage: node tools/profile-web.mjs EXPORTED_DIRECTORY REPLAY.json [OUTPUT.json]");
const replay = JSON.parse(await readFile(input, "utf8"));
const wasm = await readFile(join(directory, "rgine_render_bg.wasm"));
const report = {wasmSha256:createHash("sha256").update(wasm).digest("hex"), runs:[]};
const {server,base} = await hostBuild(directory);
let browser;
try {
    browser = await chromium.launch({channel:"chrome", headless:true});
    report.chrome = browser.version();
    for (const gl of [false,true]) {
        const page = await browser.newPage({viewport:{width:1280,height:720}});
        const errors = [];
        page.on("pageerror", error=>errors.push(String(error)));
        // Isolate the simulation from the normal host's frame loop and save data.
        await page.route(base+"/", route=>route.fulfill({contentType:"text/html",
            body:'<canvas width="1280" height="720"></canvas>'}));
        await page.goto(base+"/");
        const run = await page.evaluate(async ({replay,gl})=>{
            const {default:init,Player} = await import("./rgine_render.js");
            const {fetchBatch,indexFor} = await import("./stream.js");
            await init();
            const project = await (await fetch("./project.json")).json();
            const files = await fetchBatch(project, Object.keys(project.files), undefined, ()=>{});
            const canvas = document.querySelector("canvas");
            const player = await Player.start(canvas, files, replay.seed, gl, indexFor(project), true);
            const grid = JSON.parse(player.presentation(canvas.width,canvas.height));
            if (grid) {
                canvas.width = grid.viewport.width;
                canvas.height = grid.viewport.height;
            }
            const frame = ()=>new Promise(requestAnimationFrame);
            const draw = ()=>player.draw(canvas.width,canvas.height);
            const warmup = 30;
            for(let i=0;i<warmup;i++){ await frame(); draw(); }
            const supported = player.set_gpu_timing(true);
            const update = [], submit = [], gpu = [];
            let skipped=0, zero=0, invalid=0, pending=0;
            function collect(){
                if(!supported)return;
                const batch = JSON.parse(player.take_gpu_timings());
                gpu.push(...batch.positiveMs);
                zero+=batch.zero;
                invalid+=batch.invalid;
                skipped+=batch.skipped;
                pending=batch.pending;
            }
            const checks = [];
            for (const step of replay.steps) {
                for(let i=0; i<(step.ticks??1); i++){
                    const serialized = JSON.stringify(i ? {movement:step.input?.movement, touch:step.input?.touch} : step.input??{});
                    await frame();
                    const start = performance.now();
                    for (;;) {
                        try { player.step(serialized); break; }
                        catch(error) {
                            if (!error.assetPaths?.length) throw error;
                            player.supply(new Map(error.assetPaths.map(name=>[name,files.get(name)])));
                        }
                    }
                    const beforeDraw = performance.now();
                    draw();
                    update.push(beforeDraw-start);
                    submit.push(performance.now()-beforeDraw);
                    if(update.length%30===0)collect();
                }
                const snapshot = JSON.parse(player.snapshot());
                for (const key of Object.keys(step.expect??{})) {
                    const value = key === "" ? snapshot : key.slice(1).split("/").reduce(
                        (v,k)=>v?.[k.replaceAll("~1","/").replaceAll("~0","~")], snapshot);
                    checks.push({key, value});
                }
            }
            collect();
            for(let i=0;pending && i<120;i++){ await frame(); collect(); }
            function summary(values) {
                if(!values.length)return null;
                values.sort((a,b)=>a-b);
                const at = p=>values[Math.ceil(p*values.length)-1];
                return {median:at(.5), p95:at(.95), samples:values.length};
            }
            const result = {revision:project.revision, profile:project.buildProfile, backend:player.backend(),
                resolution:[canvas.width,canvas.height], seed:replay.seed, warmup, frames:update.length,
                cpuUpdateMs:summary(update), cpuSubmitMs:summary(submit),
                gpuTimestampSupported:supported, gpuMs:summary(gpu),
                coverage:supported ? gpu.length/update.length : null,
                counters:supported ? {zero,invalid,skipped,pending} : null, checks};
            player.set_gpu_timing(false);
            player.free();
            return result;
        },{replay,gl});
        assert.deepEqual(run.checks, replay.steps.flatMap(s=>Object.entries(s.expect??{}).map(([key,value])=>({key,value}))));
        run.assertions=run.checks.length;
        delete run.checks;
        if(gl)assert.equal(run.backend,"Gl");
        if(run.backend==="Gl")assert.equal(run.gpuTimestampSupported,false);
        if(run.counters){
            assert.equal(run.counters.invalid,0);
            assert.equal(run.counters.pending,0);
            assert.equal((run.gpuMs?.samples??0)+run.counters.zero+run.counters.skipped,run.frames);
        }
        assert.deepEqual(errors,[]);
        report.runs.push(run);
        await page.close();
    }
    const json=JSON.stringify(report,null,2);
    if(output)await writeFile(output,json+"\n",{flag:"wx"});
    console.log(json);
} finally {
    await browser?.close();
    server.close();
}
