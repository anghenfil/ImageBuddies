import { t } from './i18n';

const form = document.getElementById('upload-form') as HTMLFormElement;
const cameraInput = document.getElementById('camera-input') as HTMLInputElement;
const galleryInput = document.getElementById('gallery-input') as HTMLInputElement;
const inputs = [cameraInput, galleryInput];
const preview = document.getElementById('preview') as HTMLElement;
const previewImg = document.getElementById('preview-img') as HTMLImageElement;
const submitBtn = document.getElementById('submit-btn') as HTMLButtonElement;
const nameInput = document.getElementById('name-input') as HTMLInputElement;
const NAME_STORAGE_KEY = 'imagebuddies-name';

// Remember the name for the next upload. Storage may be unavailable (e.g. private mode), the name is optional anyway
try {
    nameInput.value = localStorage.getItem(NAME_STORAGE_KEY) ?? '';
} catch { /* ignore */ }

for (const input of inputs) {
    input.addEventListener('change', () => {
        const file = input.files?.[0];
        if (!file) return;
        // Only the most recently used input gets submitted as "photo"
        for (const other of inputs) {
            if (other !== input) {
                other.value = '';
                other.removeAttribute('name');
            }
        }
        input.name = 'photo';

        if (previewImg.src) URL.revokeObjectURL(previewImg.src);
        previewImg.src = URL.createObjectURL(file);
        preview.classList.add('visible');
        submitBtn.disabled = false;
    });
}

// Drag & drop onto the preview box (desktop)
preview.addEventListener('dragover', (event) => {
    event.preventDefault();
    preview.classList.add('dragover');
});

preview.addEventListener('dragleave', (event) => {
    if (!preview.contains(event.relatedTarget as Node | null)) preview.classList.remove('dragover');
});

preview.addEventListener('drop', (event) => {
    event.preventDefault();
    preview.classList.remove('dragover');
    const files = event.dataTransfer?.files;
    if (!files || files.length === 0 || !files[0].type.startsWith('image/')) return;

    galleryInput.files = files;
    galleryInput.dispatchEvent(new Event('change'));
});

form.addEventListener('submit', () => {
    try {
        localStorage.setItem(NAME_STORAGE_KEY, nameInput.value.trim());
    } catch { /* ignore */ }
    submitBtn.disabled = true;
    submitBtn.textContent = t.uploading;
});

// Drop the status message from the URL so a reload doesn't show it again
if (location.search) history.replaceState(null, '', location.pathname);
