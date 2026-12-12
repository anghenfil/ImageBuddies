import { GalleryImage, GalleryPage } from './api';
import { appendNameChips } from './names';

/** Number of latest composed images that are shown in turn */
const SLIDE_COUNT = 5;
/** How long each image is shown in ms */
const SLIDE_DURATION = 10_000;
/** How often to check for new images in ms */
const POLL_INTERVAL = 5_000;
/** Retry delay in ms if an image could not be loaded */
const FAILED_SLIDE_DELAY = 1_000;

const stage = document.getElementById('slideshow-stage') as HTMLElement;
const statusText = document.getElementById('slideshow-status') as HTMLElement;

/** The latest images, oldest first */
let slides: GalleryImage[] = [];
/** New images, shown before the rotation continues. Oldest first */
let pending: GalleryImage[] = [];
/** Urls of all images ever received, so an image is only treated as new once */
const seen = new Set<string>();
let current: GalleryImage | null = null;
let currentSlide: HTMLElement | null = null;

let timer: number | undefined;
/** Incremented on every advance, so a slow loading image doesn't override a newer one */
let generation = 0;

function schedule(delay: number) {
    window.clearTimeout(timer);
    timer = window.setTimeout(advance, delay);
}

function nextImage(): GalleryImage | null {
    const next = pending.shift();
    if (next) return next;
    if (slides.length === 0) return null;
    // -1 if the current image was dropped in the meantime, then start with the oldest
    const index = current ? slides.indexOf(current) : -1;
    return slides[(index + 1) % slides.length];
}

function createSlide(image: GalleryImage, img: HTMLImageElement): HTMLElement {
    const figure = document.createElement('figure');
    figure.className = 'slide';
    img.alt = image.names.length > 0
        ? `Verblendetes Bild mit Fotos von ${image.names.join(', ')}`
        : 'Verblendetes Bild';
    figure.append(img);

    const caption = document.createElement('figcaption');
    appendNameChips(caption, image.names, image.anonymous);
    if (caption.childElementCount > 0) figure.append(caption);
    return figure;
}

async function advance() {
    const image = nextImage();
    if (!image) return;
    const ownGeneration = ++generation;
    window.clearTimeout(timer);

    // Full resolution images take a while: decode before showing, so they never appear half loaded
    const img = new Image();
    img.decoding = 'async';
    img.src = image.url;
    try {
        await img.decode();
    } catch (error) {
        console.error('Failed to load slide', image.url, error);
        if (ownGeneration === generation) {
            current = image;
            schedule(FAILED_SLIDE_DELAY);
        }
        return;
    }
    if (ownGeneration !== generation) return;

    const slide = createSlide(image, img);
    stage.append(slide);
    // Start the fade in only after the slide was rendered invisible once
    requestAnimationFrame(() => requestAnimationFrame(() => slide.classList.add('visible')));
    const previous = currentSlide;
    if (previous) {
        previous.classList.remove('visible');
        previous.addEventListener('transitionend', () => previous.remove(), { once: true });
        // transitionend doesn't fire with reduced motion or in a background tab
        window.setTimeout(() => previous.remove(), 2_000);
    }
    currentSlide = slide;
    current = image;
    statusText.textContent = '';
    schedule(SLIDE_DURATION);
}

/** Adds new images (newest first, as returned by the api) and drops the oldest ones */
function receive(images: GalleryImage[]) {
    const initial = seen.size === 0;
    const added = images.filter((image) => !seen.has(image.url)).reverse();
    if (added.length === 0) return;

    for (const image of added) {
        seen.add(image.url);
        slides.push(image);
        // Show the images of the first load in normal rotation, starting with the newest
        if (!initial) pending.push(image);
    }
    slides = slides.slice(-SLIDE_COUNT);
    pending = pending.filter((image) => slides.includes(image));

    if (initial) current = slides[slides.length - 2] ?? null;
    // Show new images right away
    advance();
}

async function poll() {
    try {
        const url = new URL('/api/gallery', location.origin);
        url.searchParams.set('limit', String(SLIDE_COUNT));
        const response = await fetch(url, { cache: 'no-store' });
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        const page: GalleryPage = await response.json();
        receive(page.images);
        if (slides.length === 0) statusText.textContent = 'Noch keine Bilder. Lade das erste Foto hoch!';
    } catch (error) {
        // Keep showing the current images, the server may just be restarting
        console.error('Failed to load latest images', error);
    }
    window.setTimeout(poll, POLL_INTERVAL);
}

/** Keeps the projector from going to sleep, where supported (secure contexts only) */
async function keepAwake() {
    if (!('wakeLock' in navigator) || document.visibilityState !== 'visible') return;
    try {
        await navigator.wakeLock.request('screen');
    } catch (error) {
        console.warn('Wake lock not available', error);
    }
}

// The wake lock is released whenever the page is hidden
document.addEventListener('visibilitychange', keepAwake);
keepAwake();
poll();
