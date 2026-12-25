// Virtual controls emit the same normalized axes and actions as other devices.
export function validateControls(root, actions) {
    for (const el of root.querySelectorAll("[data-stick]")) {
        const zone = Number(el.dataset.deadzone ?? .14);
        if (!["move","look"].includes(el.dataset.stick) || !(zone >= 0 && zone < 1)) {
            throw Error("Expected data-stick move or look and data-deadzone in [0,1)");
        }
    }
    for (const el of root.querySelectorAll("[data-floating]")) {
        if (el.dataset.stick !== "move") throw Error("data-floating needs data-stick move");
    }
    for (const el of root.querySelectorAll("[data-button]")) {
        if (!["press","hold"].includes(el.dataset.button) || !actions.includes(el.dataset.action)) {
            throw Error("Virtual buttons need press or hold and a declared action");
        }
    }
}

import {uiScale} from "./ui-scale.js";

// Authored pixels from the anchor of a floating stick to its full strength.
const FLOATING_RADIUS = 44;

export function virtualControls(hud, action, activateAudio) {
    const contacts = new Map();
    function drag(contact, event) {
        const el = contact.el;
        const rect = el.getBoundingClientRect();
        const scale = uiScale();
        const place = [event.clientX - rect.left, event.clientY - rect.top];
        const floating = el.dataset.floating !== undefined;
        if (floating && !contact.anchor) {
            contact.anchor = place;
            el.style.setProperty("--anchor-x", place[0] / scale + "px");
            el.style.setProperty("--anchor-y", place[1] / scale + "px");
        }
        const middle = contact.anchor ?? [rect.width / 2, rect.height / 2];
        const radius = floating ? FLOATING_RADIUS * scale : Math.max(1, Math.min(rect.width, rect.height) * .32);
        const x = (place[0] - middle[0]) / radius;
        const y = (place[1] - middle[1]) / radius;
        const distance = Math.hypot(x,y);
        const zone = Number(el.dataset.deadzone ?? .14);
        const length = Math.min(1,distance);
        const dx = x / (distance || 1), dy = y / (distance || 1);
        const power = Math.max(0, length - zone) / (1 - zone);
        contact.x = power * dx;
        contact.y = -power * dy;
        el.style.setProperty("--stick-x", dx * length * radius / scale + "px");
        el.style.setProperty("--stick-y", dy * length * radius / scale + "px");
    }
    function release(id) {
        const contact = contacts.get(id);
        if (!contact) return;
        contacts.delete(id);
        const el = contact.el;
        el.removeAttribute("data-active");
        for (const name of ["--stick-x","--stick-y","--anchor-x","--anchor-y"]) el.style.removeProperty(name);
        if (el.hasPointerCapture(id)) el.releasePointerCapture(id);
    }
    hud.addEventListener("pointerdown", event => {
        const el = event.target.closest("[data-stick],[data-button]");
        if (!el || event.button !== 0) return;
        event.preventDefault();
        for (const active of contacts.values()) if (active.el === el) return;
        activateAudio();
        el.setPointerCapture(event.pointerId);
        const contact = {el, x:0, y:0};
        contacts.set(event.pointerId, contact);
        el.setAttribute("data-active","");
        if (el.dataset.stick) drag(contact,event);
        else action(el.dataset.action);
    });
    hud.addEventListener("pointermove", event => {
        const contact = contacts.get(event.pointerId);
        if (contact?.el.dataset.stick) drag(contact,event);
    });
    for (const type of ["pointerup","pointercancel","lostpointercapture"]) {
        hud.addEventListener(type, event => release(event.pointerId));
    }
    hud.addEventListener("contextmenu", event => {
        if (event.target.closest("[data-stick],[data-button]")) event.preventDefault();
    });
    return {
        clear() {
            for (const id of contacts.keys()) release(id);
        },
        sample(movement, look) {
            for (const [id, {el,x,y}] of contacts) {
                if (!el.isConnected || el.closest("[hidden]")) {
                    release(id);
                } else if (el.dataset.stick === "move") {
                    movement[0] = Math.max(-1, Math.min(1, movement[0] + x));
                    movement[1] = Math.max(-1, Math.min(1, movement[1] + y));
                } else if (el.dataset.stick === "look") {
                    look[0] += x * 2.5;
                    look[1] += y * 2.5;
                } else if (el.dataset.button === "hold") {
                    action(el.dataset.action);
                }
            }
        }
    };
}

// Keep only the latest position of each moving contact until the next tick.
export function queuePointer(pointers, pointer) {
    if (pointer.phase === "move") {
        const last = pointers.findLastIndex(({id}) => id === pointer.id);
        if (last >= 0 && pointers[last].phase === "move") {
            pointers[last] = pointer;
            return;
        }
    }
    pointers.push(pointer);
}
