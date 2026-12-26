// Network fetches happen outside the simulation. Only content hashes are URLs.
// WebAssembly verifies each digest before an input or a reload can commit.
import {decoder_module, decode_media} from "./rgine_render.js";
import {copyLoading, counter, phases} from "./loading.js";

let workersAvailable = typeof Worker !== "undefined";
const mediaKeys = new WeakMap();
const digestPattern = /^[0-9a-f]{64}$/;

export function plaintextAddress(project, hash) {
    return project.mediaEncryption?.plaintext?.[hash] ?? hash;
}

export async function openMedia(project, hash, bytes) {
    const media = project.mediaEncryption;
    const plaintext = plaintextAddress(project, hash);
    if (!media?.plaintext || !Object.hasOwn(media.plaintext,hash)) return bytes;
    if (media.format !== "aes-256-gcm-v1" || !digestPattern.test(media.key) ||
        !digestPattern.test(plaintext) || bytes.length < 28) {
        throw Error("Invalid encrypted media metadata");
    }
    if (!globalThis.crypto?.subtle) {
        throw Error("Encrypted media requires Web Crypto on HTTPS or localhost");
    }
    let key = mediaKeys.get(media);
    if (!key) {
        const raw = Uint8Array.from(media.key.match(/../g), hex=>parseInt(hex,16));
        key = crypto.subtle.importKey("raw",raw,"AES-GCM",false,["decrypt"]);
        mediaKeys.set(media,key);
    }
    const decoded = await crypto.subtle.decrypt({
        name:"AES-GCM",
        iv:bytes.subarray(0,12),
        additionalData:new TextEncoder().encode(plaintext),
        tagLength:128
    },await key,bytes.subarray(12));
    return new Uint8Array(decoded);
}

async function decodeBatch(paths, sources, signal, report) {
    signal?.throwIfAborted();
    const entries = paths.map(path=>{
        const bytes = sources.get(path);
        if (!bytes) throw Error("Missing verified source for "+path);
        return [path,bytes];
    });
    if (workersAvailable && entries.length) {
        const controller = new AbortController();
        const stop = () => controller.abort(signal?.reason);
        signal?.addEventListener("abort",stop,{once:true});
        const count = Math.min(entries.length,navigator.hardwareConcurrency || 2);
        const partitions = Array.from({length:count},()=>[]);
        entries.forEach((entry,index)=>partitions[index%count].push(entry));
        let decoded = 0;
        const decodePart = async part => {
            let worker, cancelled;
            try {
                controller.signal.throwIfAborted();
                return await new Promise((resolve,reject)=>{
                    worker = new Worker(new URL("./decode.js",import.meta.url),{type:"module",name:"rgine-decode"});
                    cancelled = () => reject(controller.signal.reason);
                    controller.signal.addEventListener("abort",cancelled,{once:true});
                    worker.onmessage = ({data})=>{
                        if (data.decoded) report?.(++decoded/entries.length);
                        else if (data.error) reject(Object.assign(Error(data.error),{mediaError:true}));
                        else resolve(data.batch);
                    };
                    worker.onerror = event=>{
                        event.preventDefault();
                        reject(Error(event.message || "Worker startup failed"));
                    };
                    worker.onmessageerror = ()=>{
                        reject(Error("Worker message failed"));
                    };
                    // Preserve the verified inputs for startup/reload retries.
                    worker.postMessage({module:decoder_module(),entries:part});
                });
            } finally {
                if (cancelled) controller.signal.removeEventListener("abort",cancelled);
                worker?.terminate();
            }
        };
        try {
            const batches = await Promise.all(partitions.map(decodePart));
            signal?.throwIfAborted();
            const results = new Map(batches.flatMap(batch=>Array.from(batch)));
            return new Map(paths.map(path=>[path,results.get(path)]));
        } catch (error) {
            stop();
            signal?.throwIfAborted();
            if (error.mediaError) throw error;
            workersAvailable = false;
            console.warn("Decoder worker unavailable, using local Wasm",error);
        } finally {
            signal?.removeEventListener("abort",stop);
        }
    }
    return new Map(entries.map(([path,bytes])=>[path,decode_media(path,bytes)]));
}

export function indexFor(project) {
    const files = project.mediaEncryption ?
        Object.fromEntries(Object.entries(project.files).map(([path,hash])=>[path,plaintextAddress(project,hash)])) :
        project.files;
    return JSON.stringify({files, grids:project.stream.grids, materialGrids:project.stream.materialGrids ?? {}});
}

// Read a whole response and tell `received` the size of each piece. Without
// `keep` the pieces are only counted.
export async function readBody(response, received, keep = true) {
    if (!received || !response.body) return new Uint8Array(await response.arrayBuffer());
    const pieces = [];
    let size = 0;
    const reader = response.body.getReader();
    for (;;) {
        const {done, value} = await reader.read();
        if (done) break;
        if (keep) pieces.push(value);
        size += value.length;
        received(value.length);
    }
    if (!keep) return;
    const bytes = new Uint8Array(size);
    let offset = 0;
    for (const piece of pieces) {
        bytes.set(piece,offset);
        offset += piece.length;
    }
    return bytes;
}

// `received` gets the number of bytes in each piece as it arrives.
export async function fetchBatch(project, paths, signal, validate, received) {
    const groups = new Map();
    for (const name of paths) {
        const hash = project.files[name];
        if (!digestPattern.test(hash)) throw Error("Invalid content address for "+name);
        if (!groups.has(hash)) groups.set(hash, []);
        groups.get(hash).push(name);
    }
    const work = groups.entries();
    const data = new Map();
    const controller = new AbortController();
    const stop = () => controller.abort();
    signal?.addEventListener("abort",stop,{once:true});
    async function worker() {
        for (const [hash,names] of work) {
            const response = await fetch("./"+hash,{signal:controller.signal});
            if (!response.ok) throw Error("Could not load "+names[0]+" (HTTP "+response.status+")");
            let bytes;
            try {
                bytes = await openMedia(project,hash,await readBody(response,received));
            } catch (error) {
                throw Error("Could not open "+names[0]+": "+error.message,{cause:error});
            }
            controller.signal.throwIfAborted();
            for (const name of names) {
                validate(project,name,bytes);
                data.set(name,bytes);
            }
        }
    }
    try {
        signal?.throwIfAborted();
        await Promise.all(Array.from({length:Math.min(4,groups.size)},worker));
        signal?.throwIfAborted();
        return data;
    } finally {
        stop();
        signal?.removeEventListener("abort",stop);
    }
}

// Startup and reload may need extra payloads requested by an enter/reload script.
// Never keep a second copy of the payloads once the player accepts the revision.
export async function prepare(project, initial, validate, apply, progress) {
    const batch = await fetchBatch(project, initial, undefined, validate, progress?.received);
    const index = indexFor(project);
    // Without worker support the runtime can decode directly into its own heap.
    const decoded = workersAvailable ? new Map() : undefined;
    for (;;) {
        try {
            return await apply(batch,index,decoded);
        } catch (error) {
            if (decoded && error.decodePaths?.length) {
                if (error.decodePaths.some(path=>decoded.has(path))) throw error;
                const media = await decodeBatch(error.decodePaths,batch,undefined,progress?.phase(.7));
                for (const [path,result] of media) decoded.set(path,result);
                continue;
            }
            const paths = error.assetPaths;
            if (!paths?.length || paths.some(name=>batch.has(name))) throw error;
            const extra = await fetchBatch(project, paths, undefined, validate);
            for (const [path,bytes] of extra) batch.set(path,bytes);
        }
    }
}

// Load assets for a likely next scene while the current one plays. Report a
// failure to the runtime, which then leaves the asset to the next scene.
export async function preload(project, paths, validate, signal) {
    try {
        const files = await fetchBatch(project,paths,signal,validate);
        const media = paths.filter(path=>/\.(png|rgm)$/.test(path));
        return {files, decoded:media.length ? await decodeBatch(media,files,signal) : new Map()};
    } catch (error) {
        return {files:new Map(), decoded:new Map(), failure:error?.message ?? String(error)};
    }
}

// Equal files share one address and arrive once.
function batchBytes(project, paths) {
    const sizes = new Map(paths.map(path=>[project.files[path],project.sizes?.[path] ?? 0]));
    return [...sizes.values()].reduce((sum,size)=>sum+size,0);
}

// One pending input owns the transfer. Escape aborts all its requests. A failed
// batch keeps the last rendered frame available and retries the original input.
export async function transfer(game, project, input, request, validate, controller) {
    const {signal} = controller;
    const panel = document.createElement("aside");
    panel.id = "asset-transfer";
    panel.setAttribute("role","status");
    panel.style.cssText = "position:fixed;inset:0;z-index:10000;background:#090d1f66;display:grid;place-items:center";
    const card = document.createElement("section");
    card.style.cssText = "text-align:center;max-width:80vw;background:#14172a;color:white;padding:16px;border-radius:10px;overflow-wrap:anywhere";
    const message = document.createElement("p");
    const retry = document.createElement("button");
    retry.textContent = "Retry";
    const cancel = document.createElement("button");
    cancel.textContent = "Cancel";
    cancel.onclick = () => controller.abort();
    for (const button of [retry,cancel]) button.style.cssText = "font:inherit;margin:4px;padding:8px 14px;border-radius:6px;cursor:pointer";
    const indicator = copyLoading();
    if (indicator) card.append(indicator);
    const phase = phases(indicator);
    card.append(message,retry,cancel);
    panel.append(card);
    const show = () => {
        if (!panel.isConnected) {
            if (document.pointerLockElement) document.exitPointerLock();
            document.body.append(panel);
        }
    };
    const timer = setTimeout(show,180);
    const sources = new Map();
    const stop = () => controller.abort();
    window.addEventListener("pagehide",stop);
    try {
        while (!signal.aborted) {
            message.textContent = "Loading assets…";
            retry.hidden = true;
            if (indicator) indicator.hidden = false;
            try {
                if (request.decodePaths?.length) {
                    const media = await decodeBatch(request.decodePaths,sources,signal,phase(.9));
                    signal.throwIfAborted();
                    game.supply_decoded(media);
                    for (const path of request.decodePaths) sources.delete(path);
                } else {
                    const received = counter(batchBytes(project,request.assetPaths),phase(.7));
                    const loaded = await fetchBatch(project,request.assetPaths,signal,validate,received);
                    signal.throwIfAborted();
                    game.supply(loaded);
                    for (const [path,bytes] of loaded) sources.set(path,bytes);
                }
                game.step(input);
                return true;
            } catch (error) {
                if (signal.aborted) break;
                if (error.assetPaths?.length || error.decodePaths?.length) {
                    request = error;
                    continue;
                }
                // The content arrived and the tick itself failed.
                if (error.code) throw error;
                sources.clear();
                game.cancel_transfers();
                show();
                if (indicator) indicator.hidden = true;
                message.textContent = String(error);
                await new Promise(resolve => {
                    retry.hidden = false;
                    retry.onclick = () => {
                        signal.removeEventListener("abort",resolve);
                        resolve();
                    };
                    signal.addEventListener("abort",resolve,{once:true});
                });
                if (signal.aborted) break;
                // Begin a retry from the unmodified session even on a later batch.
                try {
                    game.step(input);
                    return true;
                } catch (next) {
                    if (!next.assetPaths?.length) throw next;
                    request = next;
                }
            }
        }
        return false;
    } finally {
        clearTimeout(timer);
        window.removeEventListener("pagehide",stop);
        panel.remove();
        game.cancel_transfers();
    }
}
