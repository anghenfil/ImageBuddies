import { t } from './i18n';

/** Number of name colors in main.css (.name.c0 ...) */
const NAME_COLORS = 7;

/** Same name, same color */
function nameColor(name: string): number {
    let hash = 0;
    for (const char of name) hash = (hash * 31 + char.codePointAt(0)!) >>> 0;
    return hash % NAME_COLORS;
}

/** Appends a colored chip per uploader name and one for the anonymous uploads */
export function appendNameChips(container: HTMLElement, names: string[], anonymous: number) {
    // Names are user input: only ever set them as text
    for (const name of names) {
        const chip = document.createElement('span');
        chip.className = `name c${nameColor(name)}`;
        chip.textContent = name;
        container.append(chip);
    }
    if (anonymous > 0) {
        const chip = document.createElement('span');
        chip.className = 'name anonymous';
        chip.textContent = names.length > 0 ? t.moreAnonymous(anonymous) : t.anonymous;
        container.append(chip);
    }
}
