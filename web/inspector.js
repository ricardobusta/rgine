export function createInspector(game, blocked, clearInput) {
    const styles = document.createElement("style");
    styles.textContent = `
        body {--inspector-width:min(24rem, 46vw)}
        body > canvas {width:calc(100vw - var(--inspector-width))}
        body > main {right:var(--inspector-width)}
        #scene-inspector {
            position:fixed;z-index:5;inset:0 0 0 auto;box-sizing:border-box;width:var(--inspector-width);
            overflow:auto;padding:16px;background:#121c25;color:#eaf2fa;border-left:1px solid #355067;
            font:14px system-ui,sans-serif;color-scheme:dark;
            user-select:text;-webkit-user-select:text;
        }
        #scene-inspector h1 {margin:0 0 7px;font-size:1.2rem}
        #scene-inspector section + section {margin-top:18px;border-top:1px solid #355067;padding-top:6px}
        #scene-inspector label {display:block;margin:9px 0 4px}
        #scene-inspector select {box-sizing:border-box;width:100%;font:inherit}
        #scene-inspector input,#scene-inspector select,#scene-inspector button {
            color:inherit;background:#1c2c39;border:1px solid #4c6679;border-radius:4px;padding:4px;
        }
        #scene-inspector button {padding:5px 8px;margin:5px 7px 5px 0;cursor:pointer}
        #scene-inspector button:disabled {opacity:.55;cursor:default}
        #scene-inspector .position {display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:5px}
        #scene-inspector .position input {box-sizing:border-box;width:100%;font:inherit}
        #scene-inspector pre {white-space:pre-wrap;overflow-wrap:anywhere;background:#101820;padding:8px}
        #scene-inspector output {display:block;padding:4px 0;color:#ffc493}
    `;
    document.head.append(styles);
    const panel = document.createElement("aside");
    panel.id = "scene-inspector";
    panel.setAttribute("aria-label", "Scene inspector");
    panel.innerHTML = `<h1>Scene inspector</h1><div data-scene></div>`;
    document.body.append(panel);
    for (const type of ["keydown", "keyup", "pointerdown", "pointerup"]) {
        panel.addEventListener(type, event => event.stopPropagation());
    }
    panel.addEventListener("focusin", clearInput);
    let scene, lastUpdate = -Infinity;

    // One list with its live position and activation controls.
    function createSection({key, title, position, details, read, write, describe}) {
        const section = document.createElement("section");
        section.innerHTML = `
            <label for="inspector-${key}">${title}</label>
            <select id="inspector-${key}" size="8"></select>
            <form>
                <label>${position}</label>
                <div class="position">
                    <input aria-label="${position} X" type="number" step="any" required>
                    <input aria-label="${position} Y" type="number" step="any" required>
                    <input aria-label="${position} Z" type="number" step="any" required>
                </div>
                <label><input type="checkbox" data-active> Enabled</label>
                <button type="submit">Move</button><button type="button" data-reset>Reset edits</button>
                <output aria-live="polite"></output>
            </form>
            <details open><summary>${details}</summary><pre></pre></details>
        `;
        panel.append(section);
        const list = section.querySelector("select");
        const form = section.querySelector("form");
        const positions = [...section.querySelectorAll('input[type="number"]')];
        const active = form.querySelector("[data-active]");
        const move = form.querySelector('[type="submit"]');
        const reset = form.querySelector("[data-reset]");
        const output = form.querySelector("output");
        const detail = section.querySelector("pre");
        let editing = false;

        function select() {
            editing = false;
            output.textContent = "";
        }

        function refresh() {
            const selection = list.value;
            const pending = blocked();
            form.hidden = !selection;
            move.disabled = pending;
            active.disabled = pending;
            if (!selection) {
                detail.textContent = "";
                return;
            }
            const data = JSON.parse(read(selection));
            positions.forEach((input, index) => {
                // Flat scenes have no third coordinate.
                input.hidden = input.disabled = index >= data.worldPosition.length;
                if (!editing) input.value = data.worldPosition[index] ?? "";
            });
            active.checked = data.active;
            reset.disabled = pending || !data.edited;
            detail.textContent = JSON.stringify(describe(data), null, 2);
        }

        function apply(edit) {
            try {
                if (blocked()) throw Error("Wait for the scene transfer to finish.");
                write(list.value, JSON.stringify(edit));
                select();
            } catch (error) {
                output.textContent = error.message;
            }
            refresh();
        }

        list.addEventListener("change", () => {
            select();
            refresh();
        });
        positions.forEach(input => input.addEventListener("input", () => editing = true));
        form.addEventListener("submit", event => {
            event.preventDefault();
            const position = positions.filter(input => !input.disabled).map(input => input.valueAsNumber);
            if (position.every(Number.isFinite)) apply({op:"move", position});
        });
        active.addEventListener("change", () => apply({op:"setActive", active:active.checked}));
        reset.addEventListener("click", () => apply({op:"reset"}));
        return {
            refresh,
            fill(options) {
                list.replaceChildren(options);
                if (list.options.length) list.selectedIndex = 0;
                select();
            },
            show(visible) { section.hidden = !visible; }
        };
    }

    const objects = createSection({
        key:"hierarchy", title:"Scene hierarchy", position:"World position", details:"Object data",
        read:id => game.inspector_entity(scene, id),
        write:(id, edit) => game.inspector_edit(scene, id, edit),
        describe:data => data.entity
    });
    const bodies = createSection({
        key:"bodies", title:"Physics bodies", position:"Body position", details:"Body data",
        read:id => game.inspector_body(scene, id),
        write:(id, edit) => game.inspector_edit_body(scene, id, edit),
        describe:data => ({...data.live, ...data.body})
    });

    function listObjects() {
        const snapshot = JSON.parse(game.inspector_hierarchy());
        scene = snapshot.scene;
        panel.querySelector("[data-scene]").textContent = scene;
        const children = new Map();
        for (const entry of snapshot.entities) {
            if (!children.has(entry.parent)) children.set(entry.parent, []);
            children.get(entry.parent).push(entry.id);
        }
        const options = document.createDocumentFragment();
        const pending = (children.get(null) ?? []).slice().reverse().map(id => [id, 0]);
        while (pending.length) {
            const [id, depth] = pending.pop();
            const indent = "\u00a0\u00a0".repeat(Math.min(depth, 24));
            options.append(new Option(indent + id, id));
            for (const child of (children.get(id) ?? []).slice().reverse()) {
                pending.push([child, depth + 1]);
            }
        }
        objects.fill(options);
        objects.show(snapshot.entities.length);
        const names = document.createDocumentFragment();
        for (const id of snapshot.bodies) names.append(new Option(id, id));
        bodies.fill(names);
        bodies.show(snapshot.bodies.length);
    }

    function refreshAll() {
        objects.refresh();
        bodies.refresh();
    }

    listObjects();
    refreshAll();
    return {
        width: () => window.innerWidth - panel.offsetWidth,
        refresh(currentScene, now) {
            if (currentScene && currentScene !== scene) listObjects();
            else if (now - lastUpdate < 200) return;
            lastUpdate = now;
            refreshAll();
        }
    };
}
