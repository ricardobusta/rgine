// Network fetches happen outside the simulation. Only content hashes are URLs.
// WebAssembly verifies each digest before an input or a reload can commit.
export function indexFor(project) {
    return JSON.stringify({files:project.files, grids:project.stream.grids, materialGrids:project.stream.materialGrids ?? {}});
}

export async function fetchBatch(project, paths, signal, validate) {
    const groups = new Map();
    for (const name of paths) {
        const hash = project.files[name];
        if (!/^[a-f0-9]{64}$/.test(hash)) throw Error("Invalid content address for "+name);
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
            const bytes = new Uint8Array(await response.arrayBuffer());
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
export async function prepare(project, initial, validate, apply) {
    const batch = await fetchBatch(project, initial, undefined, validate);
    const index = indexFor(project);
    for (;;) {
        try {
            return await apply(batch,index);
        } catch (error) {
            const paths = error.assetPaths;
            if (!paths?.length || paths.some(name=>batch.has(name))) throw error;
            const extra = await fetchBatch(project, paths, undefined, validate);
            for (const [path,bytes] of extra) batch.set(path,bytes);
        }
    }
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
    card.append(message,retry,cancel);
    panel.append(card);
    const show = () => {
        if (!panel.isConnected) {
            if (document.pointerLockElement) document.exitPointerLock();
            document.body.append(panel);
        }
    };
    const timer = setTimeout(show,180);
    const stop = () => controller.abort();
    window.addEventListener("pagehide",stop);
    try {
        while (!signal.aborted) {
            message.textContent = "Loading assets…";
            retry.hidden = true;
            try {
                const loaded = await fetchBatch(project,request.assetPaths,signal,validate);
                signal.throwIfAborted();
                game.supply(loaded);
                game.step(input);
                return true;
            } catch (error) {
                if (signal.aborted) break;
                if (error.assetPaths?.length) {
                    request = error;
                    continue;
                }
                show();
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
                game.cancel_transfers();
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
