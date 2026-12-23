// Served only by the local development host. Poll serially to keep saves ordered.
export function sendLog(text) {
    fetch("./log", {method:"POST", body:text}).catch(error => console.warn("Preview log unavailable", error));
}

// A rejected edit opens the error window once and leaves a marker until a good
// edit arrives. The last working revision stays loaded behind both.
export function watch(project, status, errors, apply) {
    let rejected;
    let diagnostic;
    function report(message) {
        if (diagnostic === message) return;
        diagnostic = message;
        if (message && message !== "Preview server unavailable") errors.report({code:"RG-EDIT", message}, {live:true});
        else if (!message) errors.dismissLive();
        status.hidden = !message;
        status.textContent = message ? "Preview update failed — " + message : "";
        status.style.pointerEvents = "none";
    }
    async function poll() {
        try {
            const response = await fetch("./changes?revision=" + project.revision);
            if (!response.ok) throw Error("Preview server unavailable");
            if (response.status === 204) {
                rejected = undefined;
                report("");
                return;
            }
            const next = await response.json();
            if (next.error) {
                rejected = undefined;
                report(next.error);
                return;
            }
            if (next.revision === rejected?.revision) {
                report(rejected.message);
                return;
            }
            try {
                if (!await apply(next)) return;
            } catch (error) {
                rejected = {revision: next.revision, message: String(error?.message ?? error)};
                throw error;
            }
            project = next;
            rejected = undefined;
            report("");
        } catch (error) {
            report(String(error?.message ?? error));
        } finally {
            setTimeout(poll, 100);
        }
    }
    poll();
}

// This module is served only by the local preview host.
export function frameMeter(game, canvas) {
    const panel = document.createElement("output");
    panel.id = "rgine-stats";
    panel.style.cssText = "position:fixed;bottom:8px;left:8px;padding:8px 10px;border-radius:5px;" +
        "color:#d6ffdc;background:#061522e6;font:12px/1.55 monospace;pointer-events:none;" +
        "white-space:pre;z-index:9999";
    panel.hidden = new URL(location.href).searchParams.get("stats") !== "1";
    panel.setAttribute("aria-live", "off");
    document.body.append(panel);
    const frames = [], update = [], submit = [];
    let last, scene, start, render, width, height;
    function reset() {
        frames.length = update.length = submit.length = 0;
        last = undefined;
        width = canvas.width;
        height = canvas.height;
        game.set_gpu_timing(!panel.hidden && !document.hidden);
        delete panel.dataset.resources;
        delete panel.dataset.timings;
        panel.textContent = "Sampling…";
    }
    reset();
    window.addEventListener("keydown", e => {
        if (e.code !== "F3" || e.repeat) return;
        e.preventDefault();
        panel.hidden = !panel.hidden;
        reset();
    });
    document.addEventListener("visibilitychange", reset);
    function p95(values) {
        values.sort((a,b) => a-b);
        return values[Math.ceil(.95 * values.length)-1];
    }
    const kib = bytes => (bytes/1024).toFixed(1);
    return {
        reset,
        begin() { start = performance.now(); },
        beforeRender(current) {
            if (panel.hidden) return;
            if (current !== scene || width !== canvas.width || height !== canvas.height) {
                scene = current;
                reset();
            }
            render = performance.now();
        },
        end(now) {
            if (panel.hidden) return;
            const end = performance.now();
            if (last !== undefined && now > last) frames.push(now-last);
            last = now;
            update.push(render-start);
            submit.push(end-render);
            if (frames.length < 30) return;
            const stats = JSON.parse(game.render_stats());
            const fps = Math.round(1000*frames.length/frames.reduce((a,b) => a+b, 0));
            const gpu = JSON.parse(game.take_gpu_timings() ?? "null");
            const positive = gpu?.positiveMs.length ?? 0;
            const gpuP95 = positive ? p95(gpu.positiveMs) : null;
            const timing = {
                scene, width, height, fps, frameP95Ms:p95(frames),
                updateP95Ms:p95(update), submitP95Ms:p95(submit),
                gpu:gpu && {p95Ms:gpuP95, positive, zero:gpu.zero, invalid:gpu.invalid,
                    pending:gpu.pending, skipped:gpu.skipped}
            };
            const gpuLine = gpu ? "GPU passes   "+(positive ? "p95 "+gpuP95.toFixed(3)+" ms" : "no positive samples")+
                "\n  "+positive+" positive   "+gpu.zero+" zero   "+(gpu.skipped+gpu.invalid)+" missed" :
                "GPU timestamps unavailable";
            panel.dataset.resources = JSON.stringify(stats);
            panel.dataset.timings = JSON.stringify(timing);
            panel.textContent = [
                stats.scene+"   "+game.backend()+"   "+canvas.width+"×"+canvas.height,
                fps+" FPS   frame p95 "+timing.frameP95Ms.toFixed(2)+" ms",
                "CPU p95   update + UI "+timing.updateP95Ms.toFixed(2)+" ms",
                "          submit      "+timing.submitP95Ms.toFixed(2)+" ms",
                gpuLine,
                stats.triangles+" triangles   GPU assets "+kib(stats.gpuAssetBytes)+" KiB",
                stats.meshDrawCalls+" mesh draws   "+stats.meshInstances+" instances   "+kib(stats.instanceUploadBytes)+" KiB uploaded",
                "CPU resident "+kib(stats.residentBytes)+" KiB"
            ].join("\n");
            frames.length = update.length = submit.length = 0;
        }
    };
}
