// Draw the page's HUD at the project's scale, as the engine canvas does. The HUD
// is laid out on a page that is smaller by the scale and then enlarged to fill it.
const SKIPPED = String.raw`/\*[\s\S]*?\*/|"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|url\([^)]*\)`;
const NUMBER = String.raw`(?<![\w#.-])[-+]?(?:\d+\.?\d*|\.\d+)`;
const SCREEN = new RegExp(`${SKIPPED}|(?<media>@media[^{]*)|` +
    String.raw`(?<screen>${NUMBER}[dsl]?v(?:w|h|min|max)\b|\benv\([^()]*\))`, "gi");
const LENGTH = new RegExp(String.raw`(${NUMBER})(px|r?em)\b`, "gi");
// The authored text of each style element that this module changed.
const authored = new Map();
let scale = 1;

// Lengths of the screen keep their size, so they shrink before the enlargement.
// A media query compares the real page, so its lengths grow.
function convert(css) {
    return css.replace(SCREEN, (text, ...rest) => {
        const {media, screen} = rest.at(-1);
        if (media) return media.replace(LENGTH, (_, number, unit) => number * scale + unit);
        return screen ? `calc(${screen} / var(--rgine-ui-scale))` : text;
    });
}

// Prepare a parsed HUD before it enters the page.
export function scaleHud(content) {
    authored.clear();
    for (const style of content.querySelectorAll("style")) {
        authored.set(style, style.textContent);
        style.textContent = convert(style.textContent);
    }
    for (const node of content.querySelectorAll("[style]")) {
        node.setAttribute("style", convert(node.getAttribute("style")));
    }
}

// Set the scale, or remove it with undefined.
export function setUiScale(value) {
    const root = document.querySelector("rgine-ui");
    if (value === undefined) root.removeAttribute("style");
    else {
        const size = 100 / value + "%";
        root.style.cssText = `position:fixed;left:0;top:0;width:${size};height:${size};pointer-events:none;` +
            `transform-origin:0 0;transform:scale(${value});--rgine-ui-scale:${value}`;
    }
    if (scale === (value ?? 1)) return;
    scale = value ?? 1;
    for (const [style, css] of authored) style.textContent = convert(css);
}

// Visible CSS pixels in one authored pixel of the HUD.
export const uiScale = () => scale;
