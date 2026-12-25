// The loading indicator. The page has one from its first paint, in the style
// that [loading] in game.toml selects, and scene changes show a copy of it.
// Its animations only change transforms, so they go on while the page is busy.
const page = document.querySelector("rgine-loading");
// The page's styles stay out of the shadow tree, and so do those of a HUD.
const template = page?.shadowRoot?.innerHTML;

export function setProgress(element, fraction) {
    if (!element) return;
    element.style.setProperty("--progress", fraction.toFixed(4));
    element.setAttribute("aria-valuenow", Math.round(fraction * 100));
}

// Divide a load into phases. Each takes a share of what is left when it starts,
// so the bar never moves back when a load turns out to need more files.
export function phases(element) {
    let base = 0;
    setProgress(element, 0);
    return share => {
        const start = base, room = (1 - start) * share;
        base += room;
        let last = 0;
        return fraction => {
            last = Math.max(last, Math.min(1, fraction || 0));
            setProgress(element, start + room * last);
        };
    };
}

// Turn the sizes of arriving pieces into a fraction of an expected total.
export function counter(total, report) {
    let received = 0;
    return bytes => {
        received += bytes;
        report(total ? received / total : 0);
    };
}

export function hidePageLoading() {
    if (page) page.hidden = true;
}

export const pageLoading = page;

export function copyLoading() {
    if (!page) return;
    const copy = page.cloneNode(false);
    copy.hidden = false;
    copy.dataset.inline = "";
    if (template) copy.attachShadow({mode:"open"}).innerHTML = template;
    return copy;
}
