import { CHAPTERS } from '../experience/Timeline';
import { ROOM_ORDER, roomLayouts } from '../interiors/roomLayouts';
import { ROOM_VIEWS } from '../interiors/roomViewsData';
import { roomFactsHtml } from './Configurator';
import { copy, roomName } from '../content';
import { POSTER_DIR } from './Fallback';
import type { Chapters } from './Chapters';
import type { RoomCode } from '../config/site';
import { esc } from '../utils/html';

const POSTER_REV: Partial<Record<number, number>> = { 1: 1, 2: 2, 3: 4, 4: 4, 5: 4, 6: 2, 7: 2, 8: 2 };
const posterUrl = (id: number, shape: 'wide' | 'tall', ext: 'avif' | 'webp' | 'jpg' = 'jpg') =>
  `${POSTER_DIR}/ch${id}-${shape}.${ext}${POSTER_REV[id] ? `?v=${POSTER_REV[id]}` : ''}`;

export function startTier6Compositor(chapters: Chapters, onPick: (code: RoomCode) => void): void {
  const root = document.documentElement;
  root.classList.add('is-tier6', 'film-live');
  const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  const stage = document.createElement('div');
  stage.className = 't6-stage';
  stage.setAttribute('aria-hidden', 'true');

  const frames: HTMLElement[] = CHAPTERS.map((ch, idx) => {
    const id = ch.id;
    const fig = document.createElement('figure');
    fig.className = `t6-frame t6-frame--${id}${idx === 0 ? ' is-active' : ''}`;
    fig.innerHTML = `<picture><source media="(max-width: 760px)" type="image/avif" srcset="${posterUrl(id, 'tall', 'avif')}"><source media="(max-width: 760px)" type="image/webp" srcset="${posterUrl(id, 'tall', 'webp')}"><source media="(max-width: 760px)" srcset="${posterUrl(id, 'tall')}"><source type="image/avif" srcset="${posterUrl(id, 'wide', 'avif')}"><source type="image/webp" srcset="${posterUrl(id, 'wide', 'webp')}"><img src="${posterUrl(id, 'wide')}" alt="${esc(copy.fallback.alts[id - 1])}" loading="${id <= 2 ? 'eager' : 'lazy'}" decoding="async"></picture>`;
    stage.appendChild(fig);
    return fig;
  });
  document.body.prepend(stage);

  let activeChapter = CHAPTERS[0].id;
  const setFrame = (id: number) => {
    activeChapter = id;
    root.dataset.chapter = String(id);
    chapters.setActive(id);
    frames.forEach((f, idx) => f.classList.toggle('is-active', CHAPTERS[idx].id === id));
  };

  chapters.sections.forEach((sec) => {
    sec.style.height = '';
    sec.classList.add('is-active');
  });

  chapters.onJump = (p) => {
    const i = CHAPTERS.findIndex((c) => p >= c.p0 && p < c.p1 + 1e-6);
    const idx = Math.max(0, i);
    chapters.sections[idx]?.scrollIntoView({ behavior: reduced ? 'auto' : 'smooth' });
  };

  const io = new IntersectionObserver(
    (entries) => {
      for (const e of entries) {
        if (e.isIntersecting) {
          setFrame(Number((e.target as HTMLElement).dataset.chapter));
        }
      }
    },
    { rootMargin: '-45% 0px -45% 0px' },
  );
  chapters.sections.forEach((s) => io.observe(s));

  const scrolled = () => root.classList.toggle('still-scrolled', window.scrollY > 4);
  window.addEventListener('scroll', scrolled, { passive: true });
  scrolled();

  const host = document.getElementById('configurator');
  if (host) mountTier6RoomPicker(host, onPick);

  (window as unknown as Record<string, unknown>).__salim = {
    backend: 'css',
    goto: async (p: number) => {
      const i = CHAPTERS.findIndex((c) => p >= c.p0 && p < c.p1 + 1e-6);
      const idx = Math.max(0, i);
      const sec = chapters.sections[idx];
      sec?.scrollIntoView({ behavior: 'auto' });
      setFrame(CHAPTERS[idx].id);
      return {
        progress: p,
        chapter: activeChapter,
        calls: 0,
        triangles: 0,
        backend: 'css',
      };
    },
    info: () => ({
      backend: 'css',
      tier: 'low',
      gpu: 'compositor',
      reason: 'tier-6 css scroll-driven',
      calibration: 'css@compositor 0.0 ms',
      dpr: window.devicePixelRatio || 1,
      progress: 0,
      calls: 0,
      triangles: 0,
      programs: 0,
      textures: 0,
      frames: { drawn: 0, settled: 0 },
      idle: true,
      ticks: 0,
      sleeps: 0,
    }),
    bench: () => 0,
    benchWall: async () => ({ cpuMs: 0, gpuWallMs: 0 }),
  };
}

function mountTier6RoomPicker(host: HTMLElement, onPick: (code: RoomCode) => void): void {
  const layouts = roomLayouts();
  host.classList.add('is-active');
  host.innerHTML = `
    <div class="cfg-tabs" role="tablist" aria-label="${esc(copy.configurator.tabsAria)}">${ROOM_ORDER.map((c) => `<button type="button" class="cfg-tab" role="tab" id="t6-tab-${esc(c)}" aria-controls="t6-room">${esc(roomName(c))}</button>`).join('')}</div>
    <div class="fb-room" id="t6-room" role="tabpanel">
      <figure class="fb-room__photo"><picture><source type="image/avif"><source type="image/webp"><img alt="" decoding="async"></picture><figcaption></figcaption></figure>
      <div class="cfg-panel"></div>
    </div>`;
  const tabs = [...host.querySelectorAll<HTMLButtonElement>('.cfg-tab')];
  const img = host.querySelector('img')!;
  const avifSrc = host.querySelector<HTMLSourceElement>('source[type="image/avif"]');
  const webpSrc = host.querySelector<HTMLSourceElement>('source[type="image/webp"]');
  const cap = host.querySelector('figcaption')!;
  const panel = host.querySelector('.cfg-panel')!;
  const room = host.querySelector('.fb-room')!;
  const show = (code: RoomCode, user: boolean) => {
    const l = layouts[code];
    tabs.forEach((b, i) => {
      const on = ROOM_ORDER[i] === code;
      b.setAttribute('aria-selected', String(on));
      b.tabIndex = on ? 0 : -1;
    });
    room.setAttribute('aria-labelledby', `t6-tab-${code}`);
    const photo = ROOM_VIEWS[code].photo;
    if (photo) {
      if (avifSrc) avifSrc.srcset = photo.replace(/\.jpg$/i, '.avif');
      if (webpSrc) webpSrc.srcset = photo.replace(/\.jpg$/i, '.webp');
      img.src = photo;
    }
    img.alt = `${copy.configurator.photo}: ${roomName(code)}`;
    cap.textContent = `${copy.configurator.photo} · ${l.photoFlag ? copy.configurator.photoFlag : roomName(code)}`;
    panel.innerHTML = roomFactsHtml(l);
    if (user) onPick(code);
  };
  tabs.forEach((b, i) => {
    b.addEventListener('click', () => show(ROOM_ORDER[i], true));
  });
  show('DLX', false);
}
