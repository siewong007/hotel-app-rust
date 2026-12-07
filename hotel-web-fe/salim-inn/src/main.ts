// Salim Inn · From Skyview to Stay — entry point. The page paints first: the
// chapter-1 poster behind the brand mark and progress bar (brief §3 ch. 0:
// "Poster image behind so LCP is instant"). The film's code (film.ts, ~700 kB)
// is requested only after that paint. Preloading it with the page cost the
// first 3D frame nothing measurable either way (it shares the line with the
// poster and fonts), but put 700 kB in front of the page's largest paint as
// Lighthouse models a slow phone: LCP 6.8 s preloaded, 2.9 s like this.
import './styles/main.css';
import './styles/sections.css';
import { lang, ready } from './content';
import { selectLang, type LangCode } from './content/lang';
import { applyCopy } from './applyCopy';
import { watchPlayFit } from './ui/headerFit';
import { atmosphere, MODES, type Mode } from './atmosphere';
import { seasonController, SEASONS, type Season } from './atmosphere/season';

// The page's copy in the visitor's language before anything else runs (the
// English static HTML stays the no-JS and crawler baseline; applyCopy.ts).
// A language other than English is its own small chunk, fetched first.
const copied = ready.then((ok) => {
  if (ok) applyCopy();
});
const picker = document.getElementById('langPicker') as HTMLSelectElement | null;
if (picker) {
  picker.value = lang;
  picker.addEventListener('change', () => selectLang(picker.value as LangCode));
}
// Play film in the top bar only while its row has room (ui/headerFit.ts)
watchPlayFit();

// Sibu's weather in the top bar, with the atmosphere selector (ui/WeatherChip.ts).
// A shared ?atmo=night link shows that atmosphere for this visit only.
const searchParams = new URLSearchParams(location.search);
const atmo = searchParams.get('atmo');
if (atmo && (MODES as readonly string[]).includes(atmo)) atmosphere.setMode(atmo as Mode, false);
const seasonParam = searchParams.get('season');
if (seasonParam && (SEASONS as readonly string[]).includes(seasonParam)) {
  seasonController.setSeason(seasonParam as Season, false);
}

let started = false;
const start = () => {
  if (started) return;
  started = true;
  // the weather chip (its own small chunk) fills its slot (index.html) and
  // asks for the weather after the first paint, which needs neither: in the
  // first script and mounted before it, its code, DOM work and the bar's
  // re-fit were charged to the logo's paint (Lighthouse mobile LCP 2.4 →
  // 2.7 s, 2026-10-14)
  Promise.all([copied, import('./ui/WeatherChip'), import('./ui/SeasonalGarland')])
    .then(([, { mountWeatherChip }, { mountSeasonalGarland }]) => {
      mountWeatherChip(atmosphere, undefined, seasonController);
      mountSeasonalGarland(seasonController);
    })
    .catch((err: unknown) => console.error(err)); // no chip: the page is whole without it
  atmosphere.start();
  seasonController.start();
  copied.then(() => import('./film')).catch((err: unknown) => {
    // no film (offline mid-load, a blocked chunk): the poster and the page's
    // own sections stay, and the preloader steps aside
    console.error(err);
    document.getElementById('preloader')?.classList.add('is-revealing', 'is-done');
  });
};
// after the first contentful paint has been presented (the paint entry is
// timed at presentation; a frame callback runs before it): the next task
try {
  new PerformanceObserver((list, observer) => {
    if (!list.getEntriesByName('first-contentful-paint').length) return;
    observer.disconnect();
    setTimeout(start, 0);
  }).observe({ type: 'paint', buffered: true });
} catch {
  requestAnimationFrame(() => setTimeout(start, 0)); // no paint timing
}
setTimeout(start, 1500); // never wait longer than this

if (typeof navigator !== 'undefined' && 'serviceWorker' in navigator) {
  const enableSw = import.meta.env.PROD || searchParams.get('sw') === '1';
  if (enableSw) {
    window.addEventListener('load', () => {
      void navigator.serviceWorker.register('/salim-inn/sw.js', { scope: '/salim-inn/' }).catch(() => {});
    });
  }
}
