import { GalleryImage, GalleryPage } from './api';
import { appendNameChips } from './names';

/** Minimum column width in px, the gallery gets as many columns as fit */
const MIN_COLUMN_WIDTH = 300;
/** Must match the gap of .gallery and .gallery-column in main.css */
const GAP = 16;
/** Height of a caption relative to the column width, only used to pick the shortest column */
const CAPTION_HEIGHT = 0.15;
/** Start loading the next page this far before the end of the page is reached */
const PRELOAD_MARGIN = 1200;

const gallery = document.getElementById('gallery') as HTMLElement;
const sentinel = document.getElementById('gallery-sentinel') as HTMLElement;
const statusText = document.getElementById('gallery-status') as HTMLElement;

interface Card {
    element: HTMLElement;
    /** height / width */
    ratio: number;
}

const cards: Card[] = [];
let columns: HTMLElement[] = [];
let columnHeights: number[] = [];

let next: string | null = null;
let done = false;
let loading = false;

/**
 * Masonry layout: every card goes into the currently shortest column.
 * New cards are only appended, so cards that are already shown never move while scrolling.
 */
function placeCard(card: Card) {
    let shortest = 0;
    for (let i = 1; i < columnHeights.length; i++) {
        if (columnHeights[i] < columnHeights[shortest]) shortest = i;
    }
    columns[shortest].append(card.element);
    columnHeights[shortest] += card.ratio + CAPTION_HEIGHT;
}

function layout() {
    const count = Math.max(1, Math.floor((gallery.clientWidth + GAP) / (MIN_COLUMN_WIDTH + GAP)));
    if (count === columns.length) return;

    columns = Array.from({ length: count }, () => {
        const column = document.createElement('div');
        column.className = 'gallery-column';
        return column;
    });
    columnHeights = new Array(count).fill(0);
    gallery.replaceChildren(...columns);
    for (const card of cards) placeCard(card);
}

function createCard(image: GalleryImage): Card {
    const figure = document.createElement('figure');
    figure.className = 'gallery-card';

    const link = document.createElement('a');
    link.href = image.url;
    link.target = '_blank';
    link.rel = 'noopener';

    const img = document.createElement('img');
    // Firefox ignores loading if it is set after src
    img.loading = 'lazy';
    img.decoding = 'async';
    img.src = image.thumbnail_url;
    // Reserves the space before the image is loaded, so lazy loading doesn't make the page jump
    img.width = image.width;
    img.height = image.height;
    img.style.aspectRatio = `${image.width} / ${image.height}`;
    img.alt = image.names.length > 0
        ? `Verblendetes Bild mit Fotos von ${image.names.join(', ')}`
        : 'Verblendetes Bild';
    img.addEventListener('load', () => img.classList.add('loaded'), { once: true });
    link.append(img);
    figure.append(link);

    const caption = document.createElement('figcaption');
    appendNameChips(caption, image.names, image.anonymous);
    if (caption.childElementCount > 0) figure.append(caption);

    return { element: figure, ratio: image.height / image.width };
}

function showStatus(text: string, retry = false) {
    statusText.textContent = text;
    if (retry) {
        const button = document.createElement('button');
        button.className = 'link-button';
        button.type = 'button';
        button.textContent = 'Erneut versuchen';
        button.addEventListener('click', () => loadMore());
        statusText.append(' ', button);
    }
}

function sentinelNearViewport(): boolean {
    return sentinel.getBoundingClientRect().top < window.innerHeight + PRELOAD_MARGIN;
}

async function loadMore() {
    if (loading || done) return;
    loading = true;
    showStatus('Lade Bilder…');

    try {
        const url = new URL('/api/gallery', location.origin);
        if (next) url.searchParams.set('before', next);
        const response = await fetch(url);
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        const page: GalleryPage = await response.json();

        for (const image of page.images) {
            const card = createCard(image);
            cards.push(card);
            placeCard(card);
        }
        next = page.next;
        done = next === null;

        if (cards.length === 0) {
            showStatus('Noch keine Bilder. Lade das erste Foto hoch!');
        } else {
            showStatus(done ? 'Das waren alle Bilder.' : '');
        }
    } catch (error) {
        console.error('Failed to load gallery page', error);
        showStatus('Bilder konnten nicht geladen werden.', true);
        loading = false;
        return;
    }
    loading = false;

    // The observer only fires on changes: on large screens the sentinel may still be visible after a page
    if (!done && sentinelNearViewport()) loadMore();
}

layout();
new ResizeObserver(() => layout()).observe(gallery);
new IntersectionObserver((entries) => {
    if (entries.some((entry) => entry.isIntersecting)) loadMore();
}, { rootMargin: `0px 0px ${PRELOAD_MARGIN}px 0px` }).observe(sentinel);
