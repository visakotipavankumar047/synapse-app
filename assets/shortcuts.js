document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && !document.getElementById("command-palette")?.open) {
        document.querySelectorAll('[data-collapsed="true"] .rail-trigger:is(:hover, :focus-visible)')
            .forEach(trigger => trigger.setAttribute("data-tooltip-dismissed", ""));
        return;
    }

    const trigger = document.getElementById("quick-search");
    const mac = trigger?.dataset.shortcutModifier === "meta";
    const modifier = mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
    if (!trigger || !modifier || event.altKey || event.shiftKey || event.isComposing || event.key.toLowerCase() !== "k") {
        return;
    }

    if (document.querySelector('dialog[open]:not(#command-palette)')) return;
    event.preventDefault();
    if (!event.repeat) trigger.click();
});

let paletteDismissal = 0;

window.dismissSynapsePalette = async (focusPage = false) => {
    const palette = document.getElementById("command-palette");
    if (!palette?.open || palette.dataset.closing) return;

    const closing = String(++paletteDismissal);
    palette.dataset.closing = closing;
    await Promise.race([
        Promise.allSettled(palette.getAnimations().map(animation => animation.finished)),
        new Promise(resolve => setTimeout(resolve, 170)),
    ]);
    if (palette.dataset.closing !== closing) return;

    palette.close();
    delete palette.dataset.closing;
    if (focusPage) {
        requestAnimationFrame(() => document.getElementById("workspace-main")?.focus({ preventScroll: true }));
    }
};

document.addEventListener("cancel", (event) => {
    if (event.target.id !== "command-palette") return;
    event.preventDefault();
    window.dismissSynapsePalette();
}, true);

document.addEventListener("click", (event) => {
    const palette = event.target;
    if (palette.id !== "command-palette") return;

    const { left, top, right, bottom } = palette.getBoundingClientRect();
    if (event.clientX < left || event.clientX > right || event.clientY < top || event.clientY > bottom) {
        window.dismissSynapsePalette();
    }
});

function resetRailTooltip(event) {
    const trigger = event.target.closest(".rail-trigger[data-tooltip-dismissed]");
    if (trigger && !trigger.contains(event.relatedTarget)) {
        trigger.removeAttribute("data-tooltip-dismissed");
    }
}

document.addEventListener("pointerout", resetRailTooltip);
document.addEventListener("focusout", resetRailTooltip);
