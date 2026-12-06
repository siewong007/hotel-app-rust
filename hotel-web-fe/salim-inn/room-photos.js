// Dynamic room photos for the landing gallery. External module (not inline) so
// the desktop webview's CSP (script-src 'self', no inline) can execute it.
//
// Fetches active room types from the public API and swaps each bound card's
// <img> to the type's first uploaded photo (its cover). Cards bind via
// data-room-name (normalized, case-insensitive) or an optional data-room-code.
// On any failure the bundled photos in /salim-inn/rooms/ stay in place.
(async () => {
  const grid = document.querySelector('.photo-grid');
  if (!grid) return;

  const baseUrl = await resolveApiBaseUrl();

  let roomTypes;
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 5000);
  try {
    const response = await fetch(`${baseUrl}/api/booking/room-types`, {
      signal: controller.signal,
    });
    if (!response.ok) return;
    roomTypes = await response.json();
  } catch {
    return;
  } finally {
    clearTimeout(timer);
  }
  if (!Array.isArray(roomTypes)) return;

  const normalize = (value) => String(value || '').toLowerCase().replace(/[^a-z0-9]+/g, '');
  const coverOf = (roomType) =>
    Array.isArray(roomType.images)
      ? roomType.images.find((url) => typeof url === 'string' && url.trim().length > 0) || null
      : null;
  // Relative /uploads/... URLs resolve against the backend origin — which in
  // the desktop webview is the runtime-assigned sidecar port, not the page's.
  const absolute = (url) => {
    const trimmed = String(url || '').trim();
    if (!trimmed) return null;
    if (trimmed.startsWith('/')) {
      if (trimmed.startsWith('//') || trimmed.startsWith('/\\')) return null;
      const pathOnly = trimmed.split(/[?#]/)[0];
      if (pathOnly.split('/').includes('..')) return null;
      if (!pathOnly.startsWith('/uploads/') && !pathOnly.startsWith('/salim-inn/')) {
        return null;
      }
      return baseUrl ? `${baseUrl}${trimmed}` : trimmed;
    }
    try {
      const parsed = new URL(trimmed);
      if (parsed.protocol === 'https:' || parsed.protocol === 'http:') {
        return parsed.href;
      }
    } catch {
      return null;
    }
    return null;
  };

  const matchedIds = new Set();
  for (const card of grid.querySelectorAll('figure[data-room-name], figure[data-room-code]')) {
    const nameKey = normalize(card.dataset.roomName);
    const codeKey = normalize(card.dataset.roomCode);
    const roomType = roomTypes.find(
      (t) => (codeKey && normalize(t.code) === codeKey) || (nameKey && normalize(t.name) === nameKey)
    );
    const cover = roomType && coverOf(roomType);
    const resolvedCover = cover && absolute(cover);
    if (!roomType || !resolvedCover) continue;
    const img = card.querySelector('img');
    if (!img) continue;
    matchedIds.add(roomType.id);
    for (const s of card.querySelectorAll('picture > source')) s.remove();
    img.src = resolvedCover;
  }

  // An active type with photos but no static card (e.g. a future Standard
  // Queen) gets one appended ahead of the non-room cards.
  const firstStaticCard = grid.querySelector('figure:not([data-room-name]):not([data-room-code])');
  for (const roomType of roomTypes) {
    const cover = coverOf(roomType);
    const resolvedCover = cover && absolute(cover);
    if (!resolvedCover || matchedIds.has(roomType.id)) continue;
    const figure = document.createElement('figure');
    figure.className = 'photo-card';
    figure.dataset.roomName = roomType.name;
    const img = document.createElement('img');
    img.src = resolvedCover;
    img.alt = `Salim Inn ${roomType.name}`;
    img.loading = 'lazy';
    const caption = document.createElement('figcaption');
    const strong = document.createElement('strong');
    strong.textContent = roomType.name;
    caption.appendChild(strong);
    if (roomType.code) {
      const subtitle = document.createElement('span');
      subtitle.textContent = roomType.code;
      caption.appendChild(subtitle);
    }
    figure.append(img, caption);
    grid.insertBefore(figure, firstStaticCard);
  }
})();

async function resolveApiBaseUrl() {
  // Desktop webview: the backend binds a runtime-probed port, exposed via IPC.
  const tauri = window.__TAURI_INTERNALS__;
  if (tauri && typeof tauri.invoke === 'function') {
    try {
      const status = await tauri.invoke('get_status');
      if (status && status.backend_url) {
        return String(status.backend_url).replace(/\/+$/, '');
      }
    } catch {
      // Fall through to same-origin.
    }
  }
  return '';
}
