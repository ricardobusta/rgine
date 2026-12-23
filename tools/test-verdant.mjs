import { chromium } from "../.toolchain/node_modules/playwright-core/index.mjs";
import { hostBuild, openSample } from "./browser-host.mjs";
import assert from "node:assert/strict";
import { mkdir, readFile } from "node:fs/promises";
import { resolve } from "node:path";

const directory = process.argv[2];
assert(directory, "usage: node tools/test-verdant.mjs EXPORTED_BUILD");
const project = JSON.parse(await readFile(resolve(directory,"project.json"),"utf8"));
assert.equal(project.assets.materials.path,"game/verdant-walk/assets/textures/materials.png","the scene exports its packed material atlas");
assert.deepEqual(project.stream.materialGrids.materials,[3072,2048],"the stream index declares material-atlas dimensions independently from sprite atlases");
const materialPng = await readFile(resolve(directory,project.files["game/verdant-walk/assets/textures/materials.png"]));
assert.equal(materialPng.subarray(0,8).toString("hex"),"89504e470d0a1a0a","material atlas is a PNG");
assert.deepEqual([materialPng.readUInt32BE(16),materialPng.readUInt32BE(20)],[3072,2048]);
const leafMesh = await readFile(resolve(directory,project.files["game/verdant-walk/assets/models/leaves.rgm"]));
assert.equal(leafMesh.subarray(0,4).toString(),"RGM2","leaf cards use the UV mesh format");
assert.equal((leafMesh.length-4)%96,0,"RGM2 contains complete triangles");
for(let offset=4;offset<leafMesh.length;offset+=32){
    assert(leafMesh.readFloatLE(offset+24)>=2/3 && leafMesh.readFloatLE(offset+24)<=1,"leaf UV selects the leaf atlas tile");
    assert(leafMesh.readFloatLE(offset+28)>=.5 && leafMesh.readFloatLE(offset+28)<=1,"leaf UV selects the leaf atlas row");
}
const captures = "samples/gallery/.rgine/captures/verdant-walk";
await mkdir(captures,{recursive:true});
const {server,base} = await hostBuild(directory);
let browser;
try {
    browser = await chromium.launch({channel:"chrome",headless:true});
    for (const backend of ["webgpu","webgl2"]) {
        const page = await browser.newPage({viewport:{width:1280,height:720}});
        const errors=[];
        page.on("pageerror",error=>errors.push(String(error)));
        await page.goto(base+"/?backend="+backend);
        await page.waitForFunction(()=>document.querySelector("canvas")?.dataset.backend, null, {timeout:15000});
        const canvas=page.locator("canvas");
        assert.equal(await canvas.getAttribute("data-backend"),backend==="webgpu"?"BrowserWebGpu":"Gl");
        await openSample(page,5);
        const size=await canvas.evaluate(e=>[e.width,e.height,e.clientWidth,e.clientHeight]);
        assert.deepEqual(size,[1280,720,1280,720],"default rendering follows the full-resolution canvas");
        await page.waitForTimeout(500);
        const screenshot=await page.screenshot({path:captures+"/browser-"+backend+".png"});
        const sky=await page.evaluate(async bytes=>{
            const bitmap=await createImageBitmap(new Blob([bytes],{type:"image/png"}));
            const ctx=new OffscreenCanvas(bitmap.width,bitmap.height).getContext("2d");
            ctx.drawImage(bitmap,0,0);
            return [[686,95],[686,152],[686,205]].map(([x,y])=>[...ctx.getImageData(x,y,1,1).data]);
        },new Uint8Array(screenshot));
        assert.notDeepEqual(sky[0],sky[1],"sky changes from zenith to horizon");
        assert.notDeepEqual(sky[1],sky[2],"sky gradient continues toward the horizon");
        const materialSamples=await page.evaluate(async bytes=>{
            const bitmap=await createImageBitmap(new Blob([bytes],{type:"image/png"}));
            const ctx=new OffscreenCanvas(bitmap.width,bitmap.height).getContext("2d");ctx.drawImage(bitmap,0,0);
            const sample=(x,y,w,h)=>{
                const data=ctx.getImageData(x,y,w,h).data;const colors=new Set();
                for(let i=0;i<data.length;i+=20) colors.add(`${data[i]},${data[i+1]},${data[i+2]}`);
                return colors.size;
            };
            // Compare patches at equal height to cancel the HUD vignette.
            const meanRed=(x,y)=>{
                const data=ctx.getImageData(x,y,16,10).data;
                let sum=0;
                for(let i=0;i<data.length;i+=4) sum+=data[i];
                return sum/160;
            };
            return {ground:sample(300,520,240,100),foliage:sample(180,135,130,75),
                trailContrast:meanRed(604,558)-meanRed(478,558),
                cloudContrast:meanRed(633,95)-meanRed(865,95)};
        },new Uint8Array(screenshot));
        assert(materialSamples.ground>12,"mapped ground materials have visible texture variation");
        assert(materialSamples.foliage>12,"foliage cards render textured canopy detail");
        assert(materialSamples.trailContrast>30,"oak casts a shadow across the left side of the trail");
        assert(materialSamples.cloudContrast>25,"cloud bank stands out against clear sky");
        const waterPixels=bytes=>page.evaluate(async bytes=>{
            const bitmap=await createImageBitmap(new Blob([bytes],{type:"image/png"}));
            const ctx=new OffscreenCanvas(bitmap.width,bitmap.height).getContext("2d");ctx.drawImage(bitmap,0,0);
            return [[820,450],[860,450],[900,450],[940,450],[980,450],[1020,450]].map(([x,y])=>[...ctx.getImageData(x,y,1,1).data]);
        },new Uint8Array(bytes));
        const beforeWater=await waterPixels(screenshot);
        assert(beforeWater.some(c=>c[2]>c[0]+8),"pond has blue water reflections");
        await page.waitForTimeout(500);
        const afterWater=await waterPixels(await page.screenshot());
        assert(beforeWater.some((c,i)=>c.some((v,k)=>Math.abs(v-afterWater[i][k])>2)),"animated water changes rendered pixels");
        await page.keyboard.down("KeyW");
        await page.waitForTimeout(600);
        await page.keyboard.up("KeyW");
        await page.mouse.click(640,360);
        await page.mouse.move(700,360);
        await page.waitForTimeout(250);
        assert.equal(await page.locator(".title").textContent(),"Verdant Reach");
        assert((await page.locator(".notice").textContent()).includes("waterfall"));
        assert.deepEqual(errors,[]);
        console.log(backend,"1280x720, clouds, trail shadow, textured foliage, animated water and input smoke checks passed");
        await page.close();
    }
} finally {
    await browser?.close();
    server.close();
}
