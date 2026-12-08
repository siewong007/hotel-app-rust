import React from 'react';
import ReactDOM from 'react-dom/client';
// Self-hosted Inter. Google Fonts is a cross-origin stylesheet, which the
// production CSP blocks outright (style-src has no fonts.googleapis.com) and
// which the packaged desktop app cannot reach at all when it is offline --
// so the site has been falling back to system fonts everywhere. Serving the
// files ourselves needs no CSP entry: font-src already allows 'self'.
// Latin subsets only: the interface ships in English and Malay, so the
// Cyrillic, Greek and Vietnamese faces would be ~1.2MB of image nothing renders.
import '@fontsource/inter/latin-300.css';
import '@fontsource/inter/latin-400.css';
import '@fontsource/inter/latin-500.css';
import '@fontsource/inter/latin-600.css';
import '@fontsource/inter/latin-700.css';
import '@fontsource/inter/latin-ext-300.css';
import '@fontsource/inter/latin-ext-400.css';
import '@fontsource/inter/latin-ext-500.css';
import '@fontsource/inter/latin-ext-600.css';
import '@fontsource/inter/latin-ext-700.css';
import './index.css';
import { logWebVitals } from './reportWebVitals';
import { initializeDesktopBackendUrl } from './desktop/runtimeApi';
import { dismissBootSplash } from './utils/bootSplash';
import { ensureLocaleLoaded, getActiveLocale, t } from './i18n';

const MODULE_RETRY_PARAM = 'module-retry';

function retryStaleModule(error: unknown): boolean {
  if (typeof window === 'undefined') return false;

  const message = error instanceof Error ? error.message : String(error);
  if (!/importing a module script failed|failed to fetch dynamically imported module|error loading dynamically imported module/i.test(message)) {
    return false;
  }

  const url = new URL(window.location.href);
  if (url.searchParams.has(MODULE_RETRY_PARAM)) return false;

  // Hashed chunks from a prior deployment 404 for any browser still holding
  // the old index.html — a tab open across a deploy, a restored session, or
  // the deploy-swap race — and without this reload the catch below strands
  // the user on "Unable to start the application." until a manual refresh.
  // In dev, Vite also returns 504 "Outdated Optimize Dep" when Safari reuses
  // an optimized dependency URL from before the dev server rebuilt its
  // dependency cache. A one-time navigation with a fresh URL picks up the
  // current document and its module graph; the param caps it at one reload.
  url.searchParams.set(MODULE_RETRY_PARAM, Date.now().toString());
  window.location.replace(url);
  return true;
}

async function bootstrap() {
  await initializeDesktopBackendUrl().catch((error) => {
    console.warn('Desktop backend URL initialization failed:', error);
  });

  let hasCachedSettings = false;
  try {
    hasCachedSettings = Boolean(window.localStorage.getItem('hotelSettings'));
  } catch {
    hasCachedSettings = false;
  }

  const settingsPromise = import('./utils/publicHotelSettings').then((module) =>
    module.applyPublicHotelSettings()
  );

  // Returning browsers render immediately from their cached `hotelSettings` and
  // refresh public settings in the background; first-time visitors wait for the
  // initial branding payload so the login screen displays the hotel identity.
  const [{ default: App }] = await Promise.all([
    import('./App'),
    ...(hasCachedSettings ? [] : [settingsPromise]),
    // Only English ships in the main bundle; every other locale is its own
    // chunk. Fetching it alongside the app shell rather than before it means
    // a non-English user pays no extra round trip, and the first render is
    // already in their language instead of flashing English.
    ensureLocaleLoaded(getActiveLocale()),
  ]);
  if (hasCachedSettings) {
    void settingsPromise;
  }

  const root = ReactDOM.createRoot(
    document.getElementById('root') as HTMLElement
  );

  root.render(
    <App />
  );
  dismissBootSplash();

  const currentUrl = new URL(window.location.href);
  if (currentUrl.searchParams.has(MODULE_RETRY_PARAM)) {
    currentUrl.searchParams.delete(MODULE_RETRY_PARAM);
    window.history.replaceState(window.history.state, '', currentUrl);
  }
}

bootstrap().catch((error) => {
  console.error('Failed to bootstrap application:', error);

  if (retryStaleModule(error)) {
    return;
  }

  dismissBootSplash();
  const root = ReactDOM.createRoot(
    document.getElementById('root') as HTMLElement
  );

  root.render(
    <div style={{ padding: 24, fontFamily: 'Inter, Roboto, Helvetica, Arial, sans-serif' }}>
      {t('errors:appStart')}
    </div>
  );
});

// Monitor and log web vitals for performance tracking
if (import.meta.env.PROD) {
  logWebVitals();
}
