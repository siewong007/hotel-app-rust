const isSupportedImageFile = (file: File): boolean => {
  if (file.type === 'application/pdf' || file.name.toLowerCase().endsWith('.pdf')) return false;
  return file.type.startsWith('image/') || /\.(jpe?g|png|webp)$/i.test(file.name);
};

/**
 * Awaits lazy EXIF/metadata stripping & resizing before immediate upload calls.
 */
export const prepareOptionalReceiptFile = async (file: File): Promise<File> => {
  if (!isSupportedImageFile(file)) return file;
  try {
    const { prepareEkycImageUpload } = await import('../../ekyc/utils/ekycImagePrep');
    const prepared = await prepareEkycImageUpload(file);
    if (prepared.previewUrl.startsWith('blob:')) {
      URL.revokeObjectURL(prepared.previewUrl);
    }
    return prepared.file;
  } catch {
    return file;
  }
};

/**
 * Lazy EXIF-stripping receipt prep wrapper for Guest Portal & Check-In upload slots.
 * Keeps `hotel_erp_wasm` completely out of initial Guest Portal bundles until a guest selects an image.
 */
export const prepareOptionalReceiptImage = (
  file: File | null,
  onSelect: (nextFile: File | null) => void,
): void => {
  onSelect(file);
  if (!file || !isSupportedImageFile(file)) return;

  void prepareOptionalReceiptFile(file).then((preparedFile) => {
    if (preparedFile !== file) {
      onSelect(preparedFile);
    }
  });
};
