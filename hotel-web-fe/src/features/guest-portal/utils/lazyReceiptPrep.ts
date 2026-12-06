/**
 * Lazy EXIF-stripping receipt prep wrapper for Guest Portal & Check-In upload slots.
 * Keeps `hotel_erp_wasm` completely out of initial Guest Portal bundles until a guest selects an image.
 */
export const prepareOptionalReceiptImage = (
  file: File | null,
  onSelect: (nextFile: File | null) => void,
): void => {
  onSelect(file);
  if (!file) return;
  if (file.type === 'application/pdf' || file.name.toLowerCase().endsWith('.pdf')) return;
  if (!file.type.startsWith('image/') && !/\.(jpe?g|png|webp)$/i.test(file.name)) return;

  void import('../../ekyc/utils/ekycImagePrep')
    .then(({ prepareEkycImageUpload }) => prepareEkycImageUpload(file))
    .then((prepared) => {
      onSelect(prepared.file);
    })
    .catch(() => {
      // Retain original file when canvas/worker prep is unavailable.
    });
};
