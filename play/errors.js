// The error window depends on no game script, asset or HUD. It keeps the first
// report in view, so a failure on every tick shows one window with a count.
export function errorWindow({isRelease, describe, onOpen, onResume, onQuit, onError}) {
    const seen = new Map();
    let total = 0, current, panel, inside, badge, returnFocus;
    const style = "font:inherit;margin:4px 8px 4px 0;padding:10px 16px;border:0;border-radius:6px;cursor:pointer;";

    function button(name, label, action, primary) {
        const element = document.createElement("button");
        element.dataset.error = name;
        element.textContent = label;
        element.style.cssText = style + (primary ? "background:#ffd166;color:#14172a" : "background:#343a5e;color:white");
        element.addEventListener("click", action);
        return element;
    }

    function showBadge() {
        if (isRelease()) return;
        if (!badge) {
            badge = document.createElement("output");
            badge.id = "rgine-error-count";
            badge.style.cssText = "all:initial;position:fixed;top:0;right:0;z-index:10001;padding:4px 8px;background:#9b1c31;" +
                "color:white;font:12px system-ui;pointer-events:none";
            document.body.append(badge);
        }
        badge.textContent = total + (total === 1 ? " error" : " errors");
    }

    function close() {
        panel?.remove();
        panel = undefined;
        returnFocus?.focus?.();
    }

    async function copy(text, area, target) {
        try {
            await navigator.clipboard.writeText(text);
            target.textContent = "Copied";
        } catch {
            // Embedded pages may deny the clipboard. Leave the text selected.
            area.focus();
            area.select();
            target.textContent = document.execCommand("copy") ? "Copied" : "Press Ctrl+C or ⌘C";
        }
    }

    function stop() {
        close();
        onQuit();
        const ended = document.createElement("p");
        ended.id = "rgine-stopped";
        ended.textContent = "The game has stopped. You can close this page.";
        ended.style.cssText = "all:initial;position:fixed;inset:0;margin:0;z-index:10002;display:grid;place-items:center;" +
            "background:#101216;color:white;font:16px system-ui";
        document.body.append(ended);
    }

    function render() {
        const {entry, resumable, live} = current;
        const release = isRelease();
        if (!panel) returnFocus = document.activeElement;
        panel?.remove();
        panel = document.createElement("section");
        panel.id = "rgine-error";
        // Styles from the game HUD must not reach the window.
        inside = panel.attachShadow({mode:"open"});
        panel.setAttribute("role", "alertdialog");
        panel.setAttribute("aria-modal", "true");
        panel.setAttribute("aria-label", "Error");
        panel.style.cssText = "all:initial;position:fixed;inset:0;z-index:10002;display:grid;place-items:center;background:#090d1fb0;" +
            "padding:var(--rgine-safe-top) var(--rgine-safe-right) var(--rgine-safe-bottom) var(--rgine-safe-left)";
        const card = document.createElement("div");
        card.style.cssText = "box-sizing:border-box;width:min(720px,94vw);max-height:94vh;overflow:auto;padding:20px;" +
            "border-radius:10px;border-top:6px solid #e5484d;background:#14172a;color:white;font:15px/1.45 system-ui;" +
            "user-select:text;-webkit-user-select:text";
        const title = document.createElement("h1");
        title.style.cssText = "margin:0 0 8px;font-size:20px";
        title.textContent = live ? "This edit was not applied"
            : release ? "Something went wrong" : "The game stopped on an error";
        const summary = document.createElement("p");
        summary.style.cssText = "margin:0 0 12px;white-space:pre-wrap;overflow-wrap:anywhere";
        summary.textContent = release
            ? "The game ran into a problem. You can try to continue. If it happens again, restart the game and send the text below to its developer."
            : entry.message;
        const count = document.createElement("p");
        count.dataset.error = "count";
        count.style.cssText = "margin:0 0 12px;color:#ffd166";
        count.textContent = "This error happened " + entry.count + " times.";
        count.hidden = entry.count < 2;
        const area = document.createElement("textarea");
        area.readOnly = true;
        area.value = entry.details;
        area.setAttribute("aria-label", "Error details");
        area.style.cssText = "box-sizing:border-box;width:100%;height:min(260px,34vh);margin-bottom:12px;padding:8px;resize:vertical;" +
            "border:0;border-radius:6px;background:#090d1f;color:#cfd6f5;font:12px/1.4 monospace;white-space:pre";
        const note = document.createElement("p");
        note.style.cssText = "margin:0 0 12px;color:#aeb6da";
        note.hidden = resumable;
        note.textContent = "The game cannot continue safely after this error. Restart it to play again.";
        card.append(title, summary, count, area, note);
        const resume = button("resume", live ? "Continue with the last version" : "Continue", () => {
            const context = current;
            current = undefined;
            close();
            showBadge();
            onResume(context);
        }, true);
        const restart = button("restart", "Restart", () => location.reload(), !resumable);
        const copied = button("copy", "Copy", () => copy(entry.details, area, copied));
        const quit = button("quit", "Quit", stop);
        if (resumable) card.append(resume);
        card.append(restart, copied, quit);
        inside.append(card);
        // The window owns the input. The game and its HUD must not see it.
        for (const type of ["keydown", "keyup", "pointerdown", "pointermove", "pointerup", "click", "wheel"]) {
            panel.addEventListener(type, event => event.stopPropagation());
        }
        document.body.append(panel);
        (resumable ? resume : restart).focus();
    }

    return {
        get open() { return !!panel; },
        get total() { return total; },
        report(error, {resumable = true, live = false} = {}) {
            const failure = describe(error, 1);
            const key = failure.code + "\n" + failure.message;
            const entry = seen.get(key) ?? {count:0};
            entry.count++;
            total++;
            // Keep the newest tick and log beside the total for this error.
            Object.assign(entry, failure, {details:describe(error, entry.count).details});
            if (seen.size < 64 || seen.has(key)) seen.set(key, entry);
            console.error(entry.details);
            onError?.(entry);
            // Keep the first failure in view. A later one is logged and counted.
            if (panel && current.entry !== entry) return showBadge();
            current = {entry, resumable:resumable && (current?.resumable ?? true), live};
            if (document.pointerLockElement) document.exitPointerLock();
            showBadge();
            onOpen();
            render();
        },
        /// A good edit replaces the rejected one, so its window has no purpose.
        dismissLive() {
            if (!current?.live) return false;
            const context = current;
            current = undefined;
            close();
            onResume(context);
            return true;
        }
    };
}
