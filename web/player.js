import init, { Player } from "./rgine_render.js";
import {openSaves} from "./saves.js";
import {validateControls, virtualControls} from "./controls.js";
import {prepare, transfer} from "./stream.js";

const canvas = document.querySelector("canvas");
const hud = document.querySelector("main");
const status = document.querySelector("#status");
const allowedTags = new Set("div section span button strong em br p h1 h2 h3 small label output style".split(" "));
const allowedAttributes = new Set("style class data-action data-bind data-capture data-release data-visible data-move data-stick data-deadzone data-button data-look data-l10n data-locale aria-label aria-live role".split(" "));

function parseHud(bytes, actions, localization) {
    const template = document.createElement("template");
    template.innerHTML = new TextDecoder().decode(bytes);
    for (const node of template.content.querySelectorAll("*")) {
        if (!allowedTags.has(node.localName) || node.namespaceURI !== "http://www.w3.org/1999/xhtml") {
            throw Error("Unsupported HUD element " + node.localName);
        }
        for (const name of node.getAttributeNames()) {
            if (!allowedAttributes.has(name)) throw Error("Unsupported HUD attribute " + name);
        }
        if (node.hasAttribute("data-locale")) {
            if (node.localName !== "button") throw Error("data-locale must be set on a button");
            if (!localization?.locales[node.dataset.locale]) {
                throw Error("HUD selects an unavailable locale " + node.dataset.locale);
            }
        }
    }
    validateControls(template.content, actions);
    return template.content;
}

function localizeHud(root, localization, selectedTag) {
    const elements = root.querySelectorAll("[data-l10n]");
    if (!localization) {
        if (elements.length) throw Error("HUD uses data-l10n but game.toml has no localization catalogs");
        return;
    }
    const tag = localization.locales[selectedTag] ? selectedTag : localization.default;
    const locale = localization.locales[tag];
    const fallback = localization.locales[localization.fallback];
    document.documentElement.lang = tag;
    root.lang = tag;
    root.dir = locale.direction;
    for (const button of root.querySelectorAll("[data-locale]")) {
        button.setAttribute("aria-pressed", String(button.dataset.locale === tag));
    }
    for (const element of elements) {
        const key = element.dataset.l10n;
        const message = locale.messages[key] ?? fallback.messages[key];
        if (message === undefined) throw Error(`Missing localization key ${key} in ${tag} and fallback catalog`);
        element.textContent = message;
    }
}

async function fetchFile(path) {
    const response = await fetch(path);
    if (!response.ok) throw new Error("Could not load " + path);
    return response;
}

function fail(error) {
    status.hidden = false;
    status.textContent = String(error);
    console.error(error);
}

async function start() {
    await init();
    let project = await (await fetchFile("project.json")).json();
    document.title = project.name;
    const requestedLocale = new URL(location.href).searchParams.get("locale");
    const queryLocale = project.localization?.locales[requestedLocale] ? requestedLocale : undefined;
    let selectedLocale = queryLocale ?? project.localization?.default;
    function validateMedia(doc, name, bytes) {
        if (Object.entries(doc.assets).some(([id,asset])=>id.startsWith("ui-") && asset.path===name)) {
            parseHud(bytes,doc.actions,doc.localization);
        }
    }
    const gl = new URL(location.href).searchParams.get("backend") === "webgl2";
    const game = await prepare(project,project.stream.bootstrap,validateMedia,
        (files,index,decoded)=>Player.start(canvas,files,42,gl,index,!!project.livePreview,decoded));
    let pending, reloading = false;
    const lifecycle = [];
    function advance(input) {
        const serialized = JSON.stringify(input);
        try {
            game.step(serialized);
        } catch (error) {
            if (!error.assetPaths?.length) throw error;
            pending = new AbortController();
            canvas.dataset.loading = "true";
            return transfer(game,project,serialized,error,validateMedia,pending).finally(()=>{
                pending = undefined;
                delete canvas.dataset.loading;
            });
        }
    }
    let saves;
    function saveError(error) {
        console.warn("Browser save storage unavailable", error);
        canvas.dataset.save = "unavailable";
        let warning = document.querySelector("#storage-warning");
        if (!warning) {
            warning = document.createElement("output");
            warning.id = "storage-warning";
            warning.style.cssText = "position:fixed;bottom:0;right:0;padding:4px 8px;background:#211c31;color:white;font-size:12px;pointer-events:none";
            document.body.append(warning);
        }
        warning.textContent = "Progress or settings cannot be saved";
    }
    if (project.saveId) {
        try {
            const store = await openSaves(project.saveId);
            saves = store;
            if (project.localization) {
                const preference = await store.migrate("locale", 2, (version,payload) => {
                    if (version === 0) return {tag:project.localization.default};
                    if (version === 1) {
                        return {tag:typeof payload === "string" && project.localization.locales[payload]
                            ? payload : project.localization.default};
                    }
                    throw new Error("Unsupported locale save version " + version);
                });
                if (!queryLocale && project.localization.locales[preference.payload?.tag]) {
                    selectedLocale = preference.payload.tag;
                }
            }
            const record = await store.load("checkpoint");
            if (record) await advance({saved:record.payload});
        } catch (error) { saveError(error); }
    }
    canvas.dataset.backend = game.backend();
    status.hidden = true;

    const keys = new Set();
    const held = new Map();
    const drags = new Map();
    function pressed(key) {
        if (keys.has(key)) return true;
        for (const value of held.values()) if (value === key) return true;
        return false;
    }
    const actions = new Set();
    const decodedSounds = new Map();
    const controls = virtualControls(hud, action, activateAudio);
    const pointers = [];
    const look = [0, 0];
    let viewport;
    let audio;
    let lastSoundEvent;
    let scene;
    let lastTime = performance.now();
    let accumulated = 0;

    let pointerScale = 1;
    function resize() {
        const ratio = devicePixelRatio || 1;
        const width = Math.max(1, Math.round(innerWidth * ratio));
        const height = Math.max(1, Math.round(innerHeight * ratio));
        const layout = JSON.parse(game.presentation(width,height));
        controls.clear();
        canvas.removeAttribute("style");
        pointerScale = layout ? ratio : 1;
        if (layout) {
            viewport = {width,height};
            canvas.width = layout.viewport.width;
            canvas.height = layout.viewport.height;
            const css = n => (n / ratio) + "px";
            Object.assign(canvas.style, {
                position:"fixed", left:css(layout.left), top:css(layout.top),
                width:css(canvas.width * layout.scale), height:css(canvas.height * layout.scale),
                imageRendering:"pixelated"
            });
        } else {
            const scale = Math.min(ratio,2);
            canvas.width = Math.max(1, Math.round(canvas.clientWidth * scale));
            canvas.height = Math.max(1, Math.round(canvas.clientHeight * scale));
            viewport = {width: canvas.clientWidth, height: canvas.clientHeight};
        }
    }
    resize();
    window.addEventListener("resize", resize);

    function action(name) {
        if (project.actions.includes(name)) actions.add(name);
    }
    function activateAudio() {
        audio ??= new AudioContext();
        if (audio.state === "suspended") audio.resume().catch(fail);
    }
    async function playSound(id) {
        if (!audio || !id) return;
        const bytes = game.payload(id);
        if (!bytes) throw Error("Missing audio payload "+id);
        const path = project.assets[id]?.path;
        const hash = project.files[path];
        let decoded = decodedSounds.get(id);
        if (decoded?.hash !== hash) {
            decoded = {hash, buffer:audio.decodeAudioData(bytes.slice().buffer)};
            decodedSounds.set(id,decoded);
        }
        const buffer = await decoded.buffer;
        if (decodedSounds.get(id) !== decoded) return;
        const source = audio.createBufferSource();
        source.buffer = buffer;
        source.connect(audio.destination);
        source.start();
        canvas.dataset.audio = audio.state;
    }
    window.addEventListener("keydown", event => {
        if (pending) {
            if (event.code==="Escape") pending.abort();
            return;
        }
        if (["Space","ArrowUp","ArrowDown","ArrowLeft","ArrowRight"].includes(event.code)) event.preventDefault();
        keys.add(event.code);
        if (event.repeat) return;
        activateAudio();
        const defaults = {KeyE:project.actions.includes("inspect") ? "inspect" : "interact", KeyR:"restart", Enter:"start", Space:"jump"};
        action(defaults[event.code] ?? event.key);
    });
    window.addEventListener("keyup", event => keys.delete(event.code));
    function clearInput() {
        keys.clear();
        held.clear();
        drags.clear();
        actions.clear();
        controls.clear();
        look.fill(0);
    }
    window.addEventListener("blur", clearInput);
    document.addEventListener("visibilitychange", () => {
        if (document.hidden) clearInput();
        lastTime = performance.now();
        const event = {
            lifecycle: document.hidden ? "suspend" : "resume",
            calendar: Math.floor(Date.now() / 1000)
        };
        if (pending || reloading) lifecycle.push(event);
        else step(event)?.catch(fail);
    });
    hud.addEventListener("pointerdown", event => {
        const button = event.target.closest("[data-move]");
        if (!button) return;
        activateAudio();
        button.setPointerCapture(event.pointerId);
        held.set(event.pointerId, button.dataset.move);
    });
    for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) {
        hud.addEventListener(type, event => held.delete(event.pointerId));
    }
    hud.addEventListener("click", event => {
        const locale = event.target.closest("[data-locale]");
        if (locale) {
            selectedLocale = locale.dataset.locale;
            localizeHud(hud, project.localization, selectedLocale);
            if (saves) saves.replace("locale", 2, {tag:selectedLocale}).catch(saveError);
            return;
        }
        const button = event.target.closest("[data-action]");
        if (!button) return;
        if (button.hasAttribute("data-button") && event.detail > 0) return;
        activateAudio();
        action(button.dataset.action);
        if (button.hasAttribute("data-capture") && event.pointerType === "mouse") {
            canvas.requestPointerLock?.()?.catch(error => console.warn(error));
        }
    });
    canvas.addEventListener("contextmenu", event => event.preventDefault());
    for (const phase of ["down", "move", "up", "cancel"]) {
        canvas.addEventListener("pointer" + phase, event => {
            const aim = hud.querySelector("[data-look]:not([hidden])");
            if (event.pointerType === "touch" && (hud.querySelector("[data-move]") || aim)) {
                const id = event.pointerId;
                const last = drags.get(id);
                if (phase === "down") {
                    activateAudio();
                    canvas.setPointerCapture(id);
                } else if (phase === "move" && last) {
                    look[0] += (event.clientX - last.x) * .25;
                    look[1] -= (event.clientY - last.y) * .25;
                } else {
                    drags.delete(id);
                    return;
                }
                drags.set(id, {x:event.clientX, y:event.clientY});
                return;
            }
            if (phase === "down") {
                activateAudio();
                if ((aim || project.actions.includes("interact")) && document.pointerLockElement !== canvas && event.pointerType === "mouse") {
                    canvas.requestPointerLock?.()?.catch(error => console.warn(error));
                    return;
                }
                action(aim?.dataset.look ?? (event.button === 2 ? "inspect" : "interact"));
                if (!document.pointerLockElement) canvas.setPointerCapture(event.pointerId);
            }
            if (phase === "move" && document.pointerLockElement === canvas) {
                look[0] += event.movementX * 0.14;
                look[1] -= event.movementY * 0.14;
                return;
            }
            const pointer = {phase, id:event.pointerId, x:event.clientX * pointerScale, y:event.clientY * pointerScale};
            const last = pointers.at(-1);
            if (phase === "move" && last?.phase === phase && last.id === pointer.id) {
                pointers.pop();
            }
            pointers.push(pointer);
        });
    }

    function show(frame) {
        if (scene !== frame.scene) {
            controls.clear();
            held.clear();
            drags.clear();
            scene = frame.scene;
            const layout = game.payload("ui-" + scene);
            hud.replaceChildren();
            if (layout) hud.append(parseHud(layout, project.actions, project.localization));
            localizeHud(hud, project.localization, selectedLocale);
            if (hud.querySelector("[data-capture],[data-release]") && document.pointerLockElement === canvas) {
                document.exitPointerLock();
            }
        }
        for (const element of hud.querySelectorAll("[data-visible]")) {
            element.hidden = !frame.state[element.dataset.visible];
        }
        if (document.pointerLockElement === canvas && !project.actions.includes("interact") &&
            !hud.querySelector("[data-look]:not([hidden])")?.getClientRects().length) document.exitPointerLock();
        for (const element of hud.querySelectorAll("[data-bind]")) {
            const text = String(frame.state[element.dataset.bind] ?? "");
            if (element.textContent !== text) element.textContent = text;
        }
    }

    function present() {
        const frame = JSON.parse(game.snapshot());
        show(frame);
        if (frame.sound) {
            const key = project.revision + ":" + frame.tick + ":" + frame.sound;
            if (key !== lastSoundEvent) {
                lastSoundEvent = key;
                playSound(frame.sound).catch(fail);
            }
        } else {
            lastSoundEvent = undefined;
        }
        if (frame.checkpoint && saves) {
            canvas.dataset.save = "pending";
            saves.checkpoint(frame.checkpoint).then(() => {
                canvas.dataset.save = "saved";
            }).catch(saveError);
        }
    }

    function step(input) {
        const started = performance.now();
        const loading = advance(input);
        if (loading) return loading.then(committed=>{
            lastTime += performance.now()-started;
            if (committed) present();
            else clearInput();
            pointers.length = 0;
            actions.clear();
        });
        present();
    }

    let meter;
    async function draw(now) {
        try {
            if (pending || reloading) {
                lastTime=now;
                requestAnimationFrame(draw);
                return;
            }
            while (lifecycle.length) await step(lifecycle.shift());
            meter?.begin();
            accumulated += Math.max(0,Math.min(0.25, (now - lastTime) / 1000));
            lastTime = now;
            while (accumulated >= 1 / 60) {
                const movement = [
                    Number(pressed("KeyD") || pressed("ArrowRight")) - Number(pressed("KeyA") || pressed("ArrowLeft")),
                    Number(pressed("KeyW") || pressed("ArrowUp")) - Number(pressed("KeyS") || pressed("ArrowDown"))
                ];
                controls.sample(movement, look);
                if (keys.has("Space") && hud.querySelector('[data-button="hold"][data-action="jump"]:not([hidden])')) action("jump");
                if (hud.querySelector("[data-look]:not([hidden])")) {
                    look[0] += movement[0] * 1.5;
                    look[1] += movement[1] * 1.5;
                }
                const loading = step({actions:[...actions], movement, look,
                    pointer:pointers.shift(), viewport, calendar:Math.floor(Date.now()/1000)});
                viewport = undefined;
                look.fill(0);
                actions.clear();
                accumulated -= 1 / 60;
                if (loading) await loading;
            }
            meter?.beforeRender(scene);
            game.draw(canvas.width, canvas.height);
            meter?.end(now);
            requestAnimationFrame(draw);
        } catch (error) {
            fail(error);
        }
    }
    requestAnimationFrame(draw);
    if (project.livePreview) {
        const {watch,frameMeter} = await import("./preview.js");
        meter = frameMeter(game,canvas);
        watch(project, status, async candidate => {
            if (pending) return false;
            if (candidate.saveId !== project.saveId) throw Error("Refresh the page to switch save storage");
            const layout = doc => doc.files[doc.assets["ui-" + scene]?.path];
            const changed = layout(project) !== layout(candidate);
            const paths = candidate.stream.documents.filter(name=>candidate.files[name]!==project.files[name] ||
                !project.stream.documents.includes(name));
            reloading=true;
            try {
                await prepare(candidate,paths,validateMedia,(changes,index,decoded)=>game.reload(changes,index,decoded));
            } finally { reloading=false; }
            resize();
            project = candidate;
            for (const [id,sound] of decodedSounds) {
                const path = project.assets[id]?.path;
                if (project.files[path] !== sound.hash) decodedSounds.delete(id);
            }
            meter.reset();
            document.title = project.name;
            if (changed) scene = undefined;
            show(JSON.parse(game.snapshot()));
            return true;
        });
    }
}
start().catch(fail);
