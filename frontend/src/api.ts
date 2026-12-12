/** Responses of /api/gallery, see gallery.rs */

export interface GalleryImage {
    url: string;
    thumbnail_url: string;
    width: number;
    height: number;
    names: string[];
    anonymous: number;
}

export interface GalleryPage {
    images: GalleryImage[];
    next: string | null;
}
