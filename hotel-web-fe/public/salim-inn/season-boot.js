// Pre-paint seasonal hydration for the Salim Inn 3D landing page.
// Loaded as an external classic script in <head> so strict CSP (`script-src 'self'`)
// permits execution before first paint with zero theme flash.
(() => {
  try {
    const allowed = {
      normal: true,
      christmas: true,
      hari_raya: true,
      chinese_new_year: true,
      deepavali: true,
      new_year: true,
      merdeka: true,
    };

    const cached = localStorage.getItem('hotelSettings');
    const parsed = cached ? JSON.parse(cached) : null;

    let rawSeason =
      parsed && typeof parsed.seasonal_theme === 'string'
        ? parsed.seasonal_theme.trim().toLowerCase()
        : 'normal';
    let season = allowed[rawSeason] ? rawSeason : 'normal';

    const surfaces =
      parsed &&
      parsed.seasonal_theme_surfaces &&
      typeof parsed.seasonal_theme_surfaces === 'object'
        ? parsed.seasonal_theme_surfaces
        : null;
    if (surfaces && surfaces.guest_landing === false) {
      season = 'normal';
    }

    try {
      const previewRaw = window.sessionStorage
        ? window.sessionStorage.getItem('seasonalThemePreview')
        : null;
      const preview = typeof previewRaw === 'string' ? previewRaw.trim().toLowerCase() : '';
      if (preview && allowed[preview]) {
        season = preview;
      }
    } catch {
      // sessionStorage unavailable
    }

    try {
      const params = new URLSearchParams(window.location.search);
      const querySeason = params.get('season');
      const cleanQuery = querySeason ? querySeason.trim().toLowerCase() : '';
      if (cleanQuery && allowed[cleanQuery]) {
        season = cleanQuery;
      }
    } catch {
      // ignore invalid URL search
    }

    document.documentElement.dataset.season = season;

    const rawEffects = localStorage.getItem('seasonalEffectsEnabled');
    const cleanEffects =
      typeof rawEffects === 'string' ? rawEffects.replace(/["\s]/g, '').toLowerCase() : 'true';
    const effectsOff =
      cleanEffects === 'false' ||
      cleanEffects === '0' ||
      cleanEffects === 'off' ||
      cleanEffects === 'no';
    document.documentElement.dataset.seasonEffects = effectsOff ? 'off' : 'on';

    const rawIntensity =
      localStorage.getItem('seasonalEffectsIntensity') ||
      (parsed && typeof parsed.seasonal_effects_intensity === 'string'
        ? parsed.seasonal_effects_intensity
        : 'standard');
    const cleanIntensity = String(rawIntensity).replace(/["\s]/g, '').toLowerCase();
    document.documentElement.dataset.seasonIntensity =
      cleanIntensity === 'subtle' || cleanIntensity === 'festive' ? cleanIntensity : 'standard';
  } catch {
    document.documentElement.dataset.season = 'normal';
  }
})();
