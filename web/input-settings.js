// The controls menu. The engine keeps the mapping and its rules. This page
// shows them, passes on the chosen inputs and saves the player's changes.
const SLOT = "input-bindings";
const VERSION = 2;

export async function inputSettings(game, saves, clearInput) {
    let loadError;
    if (saves) {
        try {
            const record = await saves.load(SLOT);
            if (record) game.controls_restore(record.version, JSON.stringify(record.payload));
        } catch (error) {
            loadError = error.message;
        }
    }
    const trigger = document.createElement("button");
    trigger.id = "rgine-controls";
    trigger.textContent = "Controls";
    const dialog = document.createElement("dialog");
    dialog.id = "rgine-input-settings";
    dialog.setAttribute("aria-labelledby", "rgine-input-heading");
    dialog.innerHTML = `
        <header><h1 id="rgine-input-heading">Controls</h1><button type="button" data-close>Done</button>
            <output aria-live="polite"></output></header>
        <label hidden>Player <select></select></label>
        <table><thead><tr><th>Control</th><th>Keyboard and mouse</th><th>Controller</th></tr></thead><tbody></tbody></table>
        <p data-controller></p>
        <footer><button type="button" data-cancel hidden>Cancel</button>
            <button type="button" data-reset>Reset defaults</button></footer>
    `;
    const style = document.createElement("style");
    style.textContent = `
        #rgine-controls {position:fixed;z-index:3;right:calc(var(--inspector-width,0px) + env(safe-area-inset-right) + 12px);
            top:calc(env(safe-area-inset-top) + 12px);background:#172632;color:#f3f8ff;
            border:1px solid #637d8c;border-radius:6px;padding:7px 11px;font:600 14px system-ui;}
        #rgine-input-settings {width:min(680px,calc(100vw - 24px));box-sizing:border-box;
            max-height:calc(100dvh - 24px);overflow:auto;background:#14202a;color:#f3f8ff;
            border:1px solid #527188;border-radius:12px;padding:0 20px 20px;font:15px system-ui;color-scheme:dark;}
        #rgine-input-settings::backdrop {background:#070d14b8}
        #rgine-input-settings header,#rgine-input-settings footer {display:flex;align-items:center;gap:8px;justify-content:space-between}
        #rgine-input-settings header {flex-wrap:wrap;position:sticky;top:0;z-index:1;background:#14202a;padding:16px 0 8px}
        #rgine-input-settings h1 {font-size:1.4rem;margin:0}
        #rgine-input-settings label {display:flex;align-items:center;gap:8px;margin:0 0 10px}
        #rgine-input-settings label[hidden] {display:none}
        #rgine-input-settings table {width:100%;border-collapse:collapse;table-layout:fixed}
        #rgine-input-settings th {text-align:left;font-weight:600;padding:6px 6px 6px 0}
        #rgine-input-settings td {border-top:1px solid #3b5263;padding:5px 6px 5px 0;overflow-wrap:anywhere}
        #rgine-input-settings td > div {display:flex;gap:4px}
        #rgine-input-settings button,#rgine-input-settings select {font:inherit;color:inherit;background:#233849;
            border:1px solid #6e8799;border-radius:5px;padding:5px 8px;min-height:36px}
        #rgine-input-settings [data-capture] {flex:1;text-align:left;overflow-wrap:anywhere}
        #rgine-input-settings [data-capturing] {border-color:#ffd166;color:#ffd166}
        #rgine-input-settings button:disabled {color:#93a5b3;background:none;border-color:#3b5263}
        #rgine-input-settings output,#rgine-input-settings p {display:block;min-height:1.4em;color:#bfccd7;margin:4px 0 8px}
        #rgine-input-settings header output {flex-basis:100%;margin:0}
    `;
    document.head.append(style);
    document.body.append(trigger, dialog);
    const players = dialog.querySelector("select");
    const rows = dialog.querySelector("tbody");
    const output = dialog.querySelector("output");
    const cancel = dialog.querySelector("[data-cancel]");
    const controller = dialog.querySelector("[data-controller]");
    let writes = Promise.resolve();
    let saveSequence = 0;
    let message = loadError ? `Saved controls could not be loaded. ${loadError}` : "";
    let shown;
    let capture;

    function button(text, data, label) {
        const element = document.createElement("button");
        element.type = "button";
        element.textContent = text;
        Object.assign(element.dataset, data);
        if (label) element.setAttribute("aria-label", label);
        return element;
    }

    function refresh() {
        const serialized = game.controls_report();
        const report = JSON.parse(serialized);
        if (!report.capturing) capture = undefined;
        const key = serialized + players.value + message + JSON.stringify(capture);
        if (key === shown) return report;
        shown = key;
        if (players.length !== report.players.length) {
            players.replaceChildren(...report.players.map(({player}) => new Option(player, player)));
        }
        players.parentElement.hidden = report.players.length === 1;
        const player = report.players[Number(players.value || 1) - 1];
        const focus = document.activeElement?.dataset;
        const focused = focus && [focus.capture, focus.clear, focus.id];
        rows.replaceChildren(...player.controls.map(control => {
            const row = document.createElement("tr");
            row.insertCell().textContent = control.title;
            for (const [device, inputs, change] of [["keyboard", control.keyboard, control.changeKeyboard],
                ["gamepad", control.gamepad, control.changeGamepad]]) {
                const cell = document.createElement("div");
                const text = inputs.join(", ") || (change ? "Unassigned" : "–");
                const label = `${control.title}, ${device === "keyboard" ? "keyboard and mouse" : "controller"}: ${text}`;
                const set = button(text, {capture:device, id:control.id}, label);
                set.disabled = !change;
                if (capture?.id === control.id && capture.device === device) set.dataset.capturing = "";
                cell.append(set);
                if (report.style === "free" && change && inputs.length && !control.locked) {
                    cell.append(button("×", {clear:device, id:control.id}, `Clear ${label}`));
                }
                row.insertCell().append(cell);
            }
            return row;
        }));
        if (focused) {
            [...rows.querySelectorAll("button")].find(({dataset}) => dataset.id === focused[2]
                && dataset.capture === focused[0] && dataset.clear === focused[1])?.focus();
        }
        cancel.hidden = !report.capturing;
        output.textContent = report.message || message || (report.style === "free"
            ? "Choose an input to change it."
            : "Choose a control, then press the button to trade places with.");
        controller.textContent = report.controllers ? `Controllers connected: ${report.controllers}` : "No controller detected";
        return report;
    }

    function persist() {
        const changes = game.controls_changes();
        if (changes === undefined) return;
        if (!saves) {
            message = "Controls apply for this session. This build has no save storage.";
            return;
        }
        const sequence = ++saveSequence;
        message = "Saving controls…";
        const report = text => {
            if (sequence !== saveSequence) return;
            message = text;
            if (dialog.open) refresh();
        };
        writes = writes.then(() => saves.replace(SLOT, VERSION, JSON.parse(changes))).then(
            () => report("Controls saved."),
            () => report("Controls apply for this session. Preferences could not be saved.")
        );
    }

    function attempt(change) {
        message = "";
        try {
            change(Number(players.value || 1));
        } catch (error) {
            message = error.message;
        }
        persist();
        refresh();
    }

    // Move the focus to the nearest button in a direction.
    function move(direction) {
        const from = (dialog.contains(document.activeElement) ? document.activeElement : trigger).getBoundingClientRect();
        const center = rect => [rect.left + rect.width / 2, rect.top + rect.height / 2];
        const [x, y] = center(from);
        let best, distance = Infinity;
        for (const element of dialog.querySelectorAll("button:not([hidden]):not(:disabled),select")) {
            if (!element.getClientRects().length || element === document.activeElement) continue;
            const [a, b] = center(element.getBoundingClientRect());
            const [along, across] = {up:[y - b, a - x], down:[b - y, a - x], left:[x - a, b - y], right:[a - x, b - y]}[direction];
            const score = along + Math.abs(across) * 3;
            if (along > 4 && score < distance) [best, distance] = [element, score];
        }
        best?.focus();
        best?.scrollIntoView({block:"nearest"});
    }

    function show() {
        if (dialog.open) return;
        if (document.pointerLockElement) document.exitPointerLock();
        clearInput();
        game.controls_open(true);
        shown = undefined;
        dialog.showModal();
        refresh();
    }

    trigger.addEventListener("click", show);
    trigger.addEventListener("keydown", event => {
        if (event.code === "Space" || event.code === "Enter") event.stopPropagation();
    });
    dialog.addEventListener("cancel", event => {
        // Escape leaves a capture before it leaves the menu.
        if (!capture) return;
        event.preventDefault();
        attempt(() => game.controls_cancel());
    });
    dialog.addEventListener("close", () => {
        capture = undefined;
        message = "";
        game.controls_open(false);
        clearInput();
        if (!trigger.hidden) trigger.focus();
    });
    let swallow = false;
    dialog.addEventListener("pointerdown", event => {
        swallow = false;
        if (capture?.device !== "keyboard" || event.pointerType !== "mouse" || event.target === cancel) return;
        event.preventDefault();
        swallow = true;
        attempt(() => game.input_mouse(event.button, true));
    });
    for (const type of ["contextmenu", "auxclick"]) {
        dialog.addEventListener(type, event => { if (swallow) event.preventDefault(); });
    }
    dialog.addEventListener("click", event => {
        if (swallow) {
            swallow = false;
            event.preventDefault();
            return;
        }
        const target = event.target.closest("button");
        if (!target) return;
        const {capture:device, clear, id} = target.dataset;
        if (target.hasAttribute("data-close")) dialog.close();
        else if (target === cancel) attempt(() => game.controls_cancel());
        else if (target.hasAttribute("data-reset")) attempt(() => game.controls_reset());
        else if (device) {
            attempt(player => {
                game.controls_capture(player, id, device);
                capture = {id, device};
            });
        } else if (clear) attempt(player => game.controls_unbind(player, id, clear));
    });
    players.addEventListener("change", () => attempt(() => game.controls_cancel()));

    return {
        get open() { return dialog.open; },
        show,
        // A HUD with its own button for this menu hides the page's button.
        follow(hasButton) { trigger.hidden = hasButton; },
        keydown(event) {
            if (capture?.device !== "keyboard" || event.code === "Escape") return;
            event.preventDefault();
            if (!event.repeat) attempt(() => game.input_key(event.code, event.key, true, false));
        },
        sample() {
            if (!dialog.open) return;
            for (const step of JSON.parse(game.controls_steps())) {
                if (step === "back") dialog.close();
                else if (step === "accept") document.activeElement?.click?.();
                else move(step);
            }
            if (!dialog.open) return;
            persist();
            refresh();
        }
    };
}
