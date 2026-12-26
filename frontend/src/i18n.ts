/** Texts used by the scripts, the language is set by the server on <html lang> (see i18n.rs) */

const de = {
    imageAlt: (names: string[]) => names.length > 0
        ? `Verblendetes Bild mit Fotos von ${names.join(', ')}`
        : 'Verblendetes Bild',
    anonymous: 'Anonym',
    moreAnonymous: (count: number) => `+ ${count} anonym`,
    loadingImages: 'Lade Bilder…',
    noImagesYet: 'Noch keine Bilder. Lade das erste Foto hoch!',
    allImagesShown: 'Das waren alle Bilder.',
    loadFailed: 'Bilder konnten nicht geladen werden.',
    retry: 'Erneut versuchen',
    uploading: 'Lädt hoch…',
    description: 'Lade ein Bild hoch, dein Bild wird dann mit Bildern anderer Menschen verblendet! Erschafft zusammen Kunst.'
};

const en: typeof de = {
    imageAlt: (names) => names.length > 0
        ? `Blended image with photos by ${names.join(', ')}`
        : 'Blended image',
    anonymous: 'Anonymous',
    moreAnonymous: (count) => `+ ${count} anonymous`,
    loadingImages: 'Loading images…',
    noImagesYet: 'No images yet. Upload the first photo!',
    allImagesShown: 'That was all images.',
    loadFailed: 'Images could not be loaded.',
    retry: 'Try again',
    uploading: 'Uploading…',
    description: 'Upload an image and your image will be blended with images from other Creatures! Make Art Together.'
};

export const t = document.documentElement.lang === 'en' ? en : de;
