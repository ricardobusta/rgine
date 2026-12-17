export const movementActions = ["move.left", "move.right", "move.forward", "move.back"];
const devices = ["keyboard", "gamepad"];

function controlKey(device, control) {
    if (device === "keyboard") {
        if (typeof control !== "string" || !/^[a-z][a-z0-9]{0,47}$/i.test(control)
            || control === "Unidentified") throw Error("Invalid physical keyboard code.");
        return control;
    }
    if (!control || !Number.isInteger(control.button) || control.button < 0 || control.button > 255) {
        throw Error("Invalid controller button.");
    }
    if (control.mapping === "standard") return "standard:" + control.button;
    if (control.mapping === "raw" && typeof control.device === "string"
        && control.device && [...control.device].length <= 256 && !/[\p{Cc}]/u.test(control.device)) {
        return JSON.stringify([control.mapping, control.device, control.button]);
    }
    throw Error("Invalid controller button.");
}

export class Bindings {
    constructor(defaults) {
        this.defaults = defaults;
        this.reset();
    }

    restore(overrides) {
        if (!overrides || typeof overrides !== "object" || Array.isArray(overrides)) {
            throw Error("Invalid input preferences.");
        }
        const preferences = Object.fromEntries(Object.entries(overrides)
            .filter(([action]) => Object.hasOwn(this.defaults, action)));
        const actions = {keyboard:new Map(), gamepad:new Map()};
        const bindings = Object.entries(this.defaults).map(([action, defaults]) => {
            const override = Object.hasOwn(preferences, action) ? preferences[action] : {};
            if (!override || typeof override !== "object" || Array.isArray(override)
                || Object.keys(override).some(device => !devices.includes(device))) {
                throw Error("Invalid input preferences.");
            }
            const controls = {};
            for (const device of devices) {
                const entries = Object.hasOwn(override, device) ? override[device] : defaults[device];
                if (!Array.isArray(entries) || entries.length > 8) throw Error("Invalid input binding list.");
                controls[device] = entries;
                for (const control of entries) {
                    const key = controlKey(device, control);
                    const other = actions[device].get(key);
                    if (other !== undefined) throw Error(`Control already bound to ${other}.`);
                    actions[device].set(key, action);
                }
            }
            return [action, controls];
        });
        this.preferences = preferences;
        this.controls = Object.fromEntries(bindings);
        this.actions = actions;
    }

    assign(action, device, control) {
        if (!Object.hasOwn(this.defaults, action) || !devices.includes(device)) throw Error("Unknown input binding.");
        if (control !== undefined) {
            const other = this.action(device, control);
            if (other !== undefined && other !== action) throw Error(`Control already bound to ${other}.`);
        }
        const prior = Object.hasOwn(this.preferences, action) ? this.preferences[action] : {};
        this.restore({...this.preferences, [action]:{...prior, [device]:control === undefined ? [] : [control]}});
    }

    reset() {
        this.restore({});
    }

    action(device, control) {
        return this.actions[device].get(controlKey(device, control));
    }
}

export class GamepadInput {
    constructor() {
        this.clear();
    }

    clear() {
        this.previous = new Map();
    }

    sample(pads) {
        const next = new Map();
        const held = [], pressed = [];
        let analog = [0,0];
        for (const pad of pads) {
            if (!pad?.connected) continue;
            const standard = pad.mapping === "standard";
            if (!standard && (typeof pad.id !== "string" || !pad.id || [...pad.id].length > 256
                || /[\p{Cc}]/u.test(pad.id))) continue;
            const prior = this.previous.get(pad.index);
            const same = prior && prior.id === pad.id && prior.standard === standard;
            const down = new Set(), suppressed = new Set();
            for (const [button, state] of Array.from(pad.buttons).slice(0, 256).entries()) {
                if (!state?.pressed) continue;
                down.add(button);
                if (!same || prior.suppressed.has(button)) {
                    suppressed.add(button);
                    continue;
                }
                const control = standard ? {mapping:"standard", button} : {mapping:"raw", device:pad.id, button};
                held.push(control);
                if (!prior.down.has(button)) pressed.push(control);
            }
            const x = pad.axes?.[0] ?? 0;
            const y = -(pad.axes?.[1] ?? 0);
            const length = Math.hypot(x,y);
            const centered = length < .18;
            const armed = centered || (same && prior.armed);
            if (standard && armed && Number.isFinite(length) && !centered) {
                const scale = (Math.min(1,length) - .18) / (.82 * length);
                const vector = [x * scale,y * scale];
                if (Math.hypot(...vector) > Math.hypot(...analog)) analog = vector;
            }
            next.set(pad.index, {id:pad.id, standard, down, suppressed, armed});
        }
        this.previous = next;
        return {held, pressed, analog};
    }
}
