// Early title/favicon swap, before the app bundle renders. Loaded as a classic
// external script (not inline) so the desktop webview's CSP
// (script-src 'self', no inline) can execute it; classic + in <head> keeps the
// pre-paint, no-flash timing of the previous inline block.
//
// The title comes from the hotel settings cache that boot refreshes from the
// unauthenticated `settings/public` endpoint (src/index.tsx). RootLayout sets
// the same title once React mounts — this only avoids showing index.html's
// static placeholder in between.
(() => {
  const guestExact = new Set(['/guest-portal', '/portal', '/offers', '/register', '/login', '/verify-email', '/complete-profile']);
  const guestPrefixes = ['/guest-checkin', '/booking/recover-payment', '/legal', '/unsubscribe'];
  const pathname = window.location.pathname;
  const isGuestExperience =
    guestExact.has(pathname) ||
    guestPrefixes.some((prefix) => pathname === prefix || pathname.startsWith(`${prefix}/`));

  // Boot-splash theme: pick the surface the app will mount with, before first
  // paint, so the static splash in index.html/guest.html doesn't flash the
  // wrong background. Staff reads `themeMode` (dark default); the guest app
  // reads `guestThemeMode`, accepts 'system', and falls back to legacy
  // `themeMode` then the OS preference. Mirrors normalizeThemeMode /
  // normalizeGuestThemePreference — keep in sync.
  try {
    const surface = document.documentElement.dataset.bootSurface;
    const stored =
      surface === 'guest'
        ? (localStorage.getItem('guestThemeMode') ?? localStorage.getItem('themeMode'))
        : localStorage.getItem('themeMode');
    const media = window.matchMedia ? window.matchMedia('(prefers-color-scheme: light)') : null;
    const light =
      stored === 'light' ||
      (surface === 'guest' && stored !== 'dark' && media !== null && media.matches);
    document.documentElement.dataset.bootTheme = light ? 'light' : 'dark';
  } catch {
    document.documentElement.dataset.bootTheme = 'dark';
  }

  try {
    var allowedSeasons = {
      normal: true,
      christmas: true,
      hari_raya: true,
      chinese_new_year: true,
      deepavali: true,
      new_year: true,
      merdeka: true,
    };
    const surface = document.documentElement.dataset.bootSurface;
    const cached = localStorage.getItem('hotelSettings');
    const parsed = cached ? JSON.parse(cached) : null;
    let previewRaw = null;
    try {
      previewRaw = window.sessionStorage ? window.sessionStorage.getItem('seasonalThemePreview') : null;
    } catch {
      previewRaw = null;
    }
    const normalizedPreview =
      typeof previewRaw === 'string' ? previewRaw.trim().toLowerCase() : '';
    const rawSeason = parsed && typeof parsed.seasonal_theme === 'string'
      ? parsed.seasonal_theme.trim().toLowerCase()
      : 'normal';
    var resolvedSeason = allowedSeasons[rawSeason] ? rawSeason : 'normal';
    var surfaces = parsed && parsed.seasonal_theme_surfaces && typeof parsed.seasonal_theme_surfaces === 'object'
      ? parsed.seasonal_theme_surfaces
      : null;
    var surfaceKey = surface === 'guest' ? 'guest_portal' : 'staff_pms';
    if (surfaces && surfaces[surfaceKey] === false) {
      resolvedSeason = 'normal';
    }
    if (normalizedPreview && allowedSeasons[normalizedPreview]) {
      resolvedSeason = normalizedPreview;
    }
    document.documentElement.dataset.season = resolvedSeason;

    const rawEffects = localStorage.getItem('seasonalEffectsEnabled');
    const cleanEffects = typeof rawEffects === 'string' ? rawEffects.replace(/["\s]/g, '').toLowerCase() : 'true';
    const effectsOff = cleanEffects === 'false' || cleanEffects === '0' || cleanEffects === 'off' || cleanEffects === 'no';
    document.documentElement.dataset.seasonEffects = effectsOff ? 'off' : 'on';

    var rawIntensity =
      localStorage.getItem('seasonalEffectsIntensity') ||
      (parsed && typeof parsed.seasonal_effects_intensity === 'string'
        ? parsed.seasonal_effects_intensity
        : 'standard');
    var cleanIntensity = String(rawIntensity).replace(/["\s]/g, '').toLowerCase();
    document.documentElement.dataset.seasonIntensity =
      cleanIntensity === 'subtle' || cleanIntensity === 'festive' ? cleanIntensity : 'standard';

    const hotelName = parsed ? parsed.hotel_name : null;
    if (typeof hotelName === 'string' && hotelName.trim()) {
      document.title = hotelName.trim();
      // Sign-in/register card eyebrow — a CSS ::before, so it needs the name as
      // a quoted custom property. RootLayout re-applies this once React mounts.
      document.documentElement.style.setProperty(
        '--auth-brand-eyebrow',
        JSON.stringify(hotelName.trim())
      );
    }
  } catch {
    document.documentElement.dataset.season = 'normal';
    // Unreadable cache (private mode, corrupt JSON) — keep the static defaults.
  }

  if (!isGuestExperience) return;

  const favicon = document.getElementById('app-favicon');
  if (favicon) favicon.href = '/salim-inn/salim-inn-icon.svg';
})();
