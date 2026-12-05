let leavingDocument = false;

/**
 * Hand the top-level document to another URL, replacing this history entry so
 * Back does not return to the page being left. A module of its own so tests can
 * observe it: jsdom's `location.replace` is unforgeable and cannot be spied on.
 */
function sanitizeDocumentHref(href: string): string {
  const trimmed = href.trim();
  if (!trimmed) return '/';
  if (trimmed.startsWith('/')) {
    if (trimmed.startsWith('//') || trimmed.startsWith('/\\')) return '/';
    return trimmed;
  }
  if (typeof window !== 'undefined') {
    try {
      const parsed = new URL(trimmed, window.location.origin);
      if (
        (parsed.protocol === 'http:' || parsed.protocol === 'https:') &&
        parsed.origin === window.location.origin
      ) {
        return `${parsed.pathname}${parsed.search}${parsed.hash}`;
      }
    } catch {
      return '/';
    }
  }
  return '/';
}

export function replaceDocumentLocation(href: string): void {
  // Flag first: Safari aborts this page's in-flight module loads the moment the
  // navigation starts, and lazyRoute must not answer that with a reload.
  leavingDocument = true;
  window.location.replace(sanitizeDocumentHref(href));
}

/** Reload the current document after marking navigation as intentional. */
export function reloadDocument(): void {
  leavingDocument = true;
  window.location.reload();
}

/** True once replaceDocumentLocation or reloadDocument has started leaving. */
export function isLeavingDocument(): boolean {
  return leavingDocument;
}
