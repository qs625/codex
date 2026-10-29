import type { FilePanelView, FilePreview } from "../types";

function hasHtmlFileExtension(value: string | null | undefined) {
  return /\.(?:html|htm)$/i.test(value ?? "");
}

export function isHtmlFilePreview(preview: FilePreview | null) {
  if (!preview) {
    return false;
  }

  if (preview.language.trim().toLowerCase() === "html") {
    return true;
  }

  return (
    hasHtmlFileExtension(preview.path) ||
    hasHtmlFileExtension(preview.displayPath)
  );
}

export function filePreviewOpenInBrowserActionVisible({
  filePanelView,
  preview,
  previewError,
  previewLoading,
}: {
  filePanelView: FilePanelView;
  preview: FilePreview | null;
  previewError: string | null;
  previewLoading: boolean;
}) {
  return (
    filePanelView === "preview" &&
    !previewLoading &&
    !previewError &&
    isHtmlFilePreview(preview) &&
    Boolean(preview?.localDocument?.url)
  );
}
