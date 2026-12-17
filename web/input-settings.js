import {Bindings, GamepadInput, movementActions} from "./bindings.js";

const SLOT = "input-bindings";
const VERSION = 1;

export async function inputSettings(defaults, saves, clearInput) {
    const bindings = new Bindings(defaults);
    let loadError;
    if (saves) {
        try {
            const record = await saves.load(SLOT);
            if (record) {
                if (record.version !== VERSION) throw Error("Unsupported input preferences version.");
                bindings.restore(record.payload);
            }
        } catch (error) {
            loadError = error.message;
        }
    }
    const gamepads = new GamepadInput();
    const trigger = document.createElement("button");
    trigger.id = "rgine-controls";
    trigger.textContent = "Controls";
    const dialog = document.createElement("dialog");
    dialog.id = "rgine-input-settings";
    dialog.setAttribute("aria-labelledby", "rgine-input-heading");
    dialog.innerHTML = `
        <header><h1 id="rgine-input-heading">Controls</h1><button type="button" data-close>Done</button></header>
        <label>Action <select></select></label>
        <div class="binding"><strong>Keyboard</strong><span data-key-label></span>
            <button type="button" data-capture="keyboard">Rebind</button><button type="button" data-clear="keyboard">Clear</button></div>
        <div class="binding"><strong>Controller</strong><span data-pad-label></span>
            <button type="button" data-capture="gamepad">Rebind</button><button type="button" data-clear="gamepad">Clear</button></div>
        <p data-controller></p>
        <output aria-live="polite"></output>
        <footer><button type="button" data-cancel hidden>Cancel capture</button>
            <button type="button" data-reset>Reset defaults</button></footer>
    `;
    const style = document.createElement("style");
    style.textContent = `
        #rgine-controls {position:fixed;z-index:3;right:calc(var(--inspector-width,0px) + env(safe-area-inset-right) + 12px);
            top:calc(env(safe-area-inset-top) + 12px);background:#172632;color:#f3f8ff;
            border:1px solid #637d8c;border-radius:6px;padding:7px 11px;font:600 14px system-ui;}
        #rgine-input-settings {width:min(580px,calc(100vw - 40px));box-sizing:border-box;
            max-height:calc(100dvh - 24px);overflow:auto;background:#14202a;color:#f3f8ff;
            border:1px solid #527188;border-radius:12px;padding:20px;font:15px system-ui;color-scheme:dark;}
        #rgine-input-settings::backdrop {background:#070d14b8}
        #rgine-input-settings header,#rgine-input-settings footer {display:flex;align-items:center;gap:8px;justify-content:space-between}
        #rgine-input-settings h1 {font-size:1.4rem;margin:0}
        #rgine-input-settings label {display:grid;gap:6px;margin:16px 0}
        #rgine-input-settings .binding {display:grid;grid-template-columns:1fr auto auto;gap:5px 8px;
            padding:10px 0;border-top:1px solid #3b5263}
        #rgine-input-settings strong {grid-column:1/-1}
        #rgine-input-settings button,#rgine-input-settings select {font:inherit;color:inherit;background:#233849;
            border:1px solid #6e8799;border-radius:5px;padding:5px 8px;}
        #rgine-input-settings output,#rgine-input-settings p {display:block;color:#bfccd7;margin:10px 0}
        #rgine-input-settings [data-key-label],#rgine-input-settings [data-pad-label] {overflow-wrap:anywhere}
    `;
    document.head.append(style);
    document.body.append(trigger, dialog);
    const list = dialog.querySelector("select");
    const labels = {"move.left":"Move left", "move.right":"Move right",
        "move.forward":"Move forward", "move.back":"Move back"};
    for (const id of Object.keys(defaults)) list.add(new Option(Object.hasOwn(labels,id) ? labels[id] : id, id));
    const output = dialog.querySelector("output");
    const cancel = dialog.querySelector("[data-cancel]");
    const controller = dialog.querySelector("[data-controller]");
    let capture;
    let writes = Promise.resolve();
    let saveSequence = 0;
    let digital = new Set();
    let message = loadError ? `Saved controls could not be loaded. ${loadError}` : "";

    function refresh() {
        const bound = bindings.controls[list.value];
        dialog.querySelector("[data-key-label]").textContent = bound.keyboard.join(", ") || "Unbound";
        dialog.querySelector("[data-pad-label]").textContent = bound.gamepad.map(control =>
            `${control.mapping === "standard" ? "Standard" : control.device} button ${control.button}`).join(", ") || "Unbound";
        cancel.hidden = !capture;
        output.textContent = message;
    }

    function persist() {
        if (!saves) {
            message = "Controls apply for this session. This build has no save storage.";
            return;
        }
        const record = bindings.preferences;
        const sequence = ++saveSequence;
        message = "Saving controls…";
        const report = text => {
            if (sequence !== saveSequence || message !== "Saving controls…") return;
            message = text;
            refresh();
        };
        writes = writes.then(() => saves.replace(SLOT, VERSION, record)).then(
            () => report("Controls saved."),
            () => report("Controls apply for this session. Preferences could not be saved.")
        );
    }

    function assign(action, device, control) {
        try {
            bindings.assign(action, device, control);
            capture = undefined;
            message = "";
            persist();
        } catch (error) {
            message = error.message;
        }
        refresh();
    }

    trigger.addEventListener("click", () => {
        if (document.pointerLockElement) document.exitPointerLock();
        clearInput();
        gamepads.clear();
        refresh();
        dialog.showModal();
    });
    trigger.addEventListener("keydown", event => {
        if (event.code === "Space" || event.code === "Enter") event.stopPropagation();
    });
    dialog.addEventListener("close", () => {
        capture = undefined;
        clearInput();
        gamepads.clear();
        trigger.focus();
    });
    dialog.addEventListener("click", event => {
        const target = event.target;
        if (target.hasAttribute("data-close")) dialog.close();
        else if (target.hasAttribute("data-cancel")) {
            capture = undefined;
            message = "";
        } else if (target.hasAttribute("data-reset")) {
            bindings.reset();
            capture = undefined;
            message = "";
            persist();
        } else if (target.dataset.capture) {
            capture = {action:list.value, device:target.dataset.capture};
            message = capture.device === "keyboard" ? "Press a key." : "Press a controller button.";
        } else if (target.dataset.clear) {
            assign(list.value, target.dataset.clear, undefined);
        }
        refresh();
    });
    list.addEventListener("change", () => {
        capture = undefined;
        message = "";
        refresh();
    });

    return {
        get open() { return dialog.open; },
        action(code) {
            if (!/^[a-z][a-z0-9]{0,47}$/i.test(code) || code === "Unidentified") return;
            return bindings.action("keyboard", code);
        },
        keydown(event) {
            if (capture?.device === "keyboard") {
                event.preventDefault();
                if (!event.repeat) assign(capture.action, "keyboard", event.code);
            }
        },
        clear() {
            gamepads.clear();
            digital.clear();
        },
        held(action) { return digital.has(action); },
        sample(keys, action) {
            let pads;
            try { pads = Array.from(navigator.getGamepads?.() ?? []); }
            catch { pads = []; }
            const {held, pressed, analog} = gamepads.sample(pads);
            if (dialog.open) {
                digital.clear();
                const count = pads.filter(pad => pad?.connected).length;
                const label = count ? `Controllers connected: ${count}` : "No controller detected";
                if (controller.textContent !== label) controller.textContent = label;
                if (capture?.device === "gamepad" && pressed.length) assign(capture.action, "gamepad", pressed[0]);
                return [0,0];
            }
            for (const control of pressed) action(bindings.action("gamepad", control));
            digital = new Set([
                ...Array.from(keys, key => this.action(key)),
                ...held.map(control => bindings.action("gamepad", control))
            ]);
            const [left,right,forward,back] = movementActions.map(key => Number(digital.has(key)));
            const clamp = value => Math.max(-1, Math.min(1, value));
            return [clamp(right - left + analog[0]), clamp(forward - back + analog[1])];
        }
    };
}
