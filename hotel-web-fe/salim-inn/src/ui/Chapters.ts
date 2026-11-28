// Chapter sections (real DOM copy, in reading order), the chapter dots, and
// the scroll geometry that maps page scroll to the master timeline.
import { copy, fill } from '../content';
import { CHAPTERS, type ChapterDef } from '../experience/Timeline';
import { SITE, WEB_RATES } from '../config/site';
import { regCardHtml } from './BookingPanel';
import { filmViewport } from '../experience/viewport';
import { esc } from '../utils/html';

const minRate = Math.min(...Object.values(WEB_RATES));

export class Chapters {
  readonly sections: HTMLElement[] = [];
  readonly dots: HTMLButtonElement[] = [];
  private story = document.getElementById('story')!;
  /** Scrollable length of the film in px (story height − one viewport). */
  scrollLength = 1;
  onJump: ((p: number) => void) | null = null;
  private active = -1;

  constructor() {
    for (const def of CHAPTERS) {
      const chapter = copy.chapters.find((c) => c.id === def.id)!;
      const sec = document.createElement('section');
      sec.className = `chapter chapter--${def.key}`;
      sec.id = `chapter-${def.id}`;
      sec.dataset.chapter = String(def.id);
      sec.setAttribute('aria-labelledby', `chapter-${def.id}-title`);
      const tag = def.id === 1 ? 'h1' : 'h2';
      const inner = document.createElement('div');
      inner.className = 'chapter__copy';
      // chapter 5 prints the registration card (its twin heads the booking panel)
      inner.innerHTML = `
        <p class="eyebrow line">${esc(chapter.eyebrow)}</p>
        <${tag} class="line" id="chapter-${def.id}-title">${esc(chapter.title)}</${tag}>
        ${def.id === 5 ? regCardHtml('line') : `<p class="chapter__body line">${esc(chapter.body)}</p>`}`;
      if (def.id === 2) inner.insertAdjacentHTML('beforeend', '<div class="nb line" id="nb-ch2"></div>');
      if (def.id === 6) inner.insertAdjacentHTML('beforeend', '<div class="configurator line" id="configurator"></div>');
      if (def.id === 7) inner.insertAdjacentHTML('beforeend', '<div class="nb line" id="nb-ch7"></div>');
      if (def.id === 8) {
        inner.insertAdjacentHTML('beforeend', '<div class="booking-mount line" id="book"></div>');
        inner.setAttribute('data-lenis-prevent', ''); // the panel's column scrolls on its own when it outgrows the screen
      }
      sec.appendChild(inner);
      this.story.appendChild(sec);
      this.sections.push(sec);
    }

    const ol = document.getElementById('chapter-dots')!;
    for (const def of CHAPTERS) {
      const label = copy.chapterNav.labels[def.id - 1];
      const li = document.createElement('li');
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'chapter-dot';
      b.innerHTML = `<span class="chapter-dot__label">${String(def.id).padStart(2, '0')} · ${esc(label)}</span><span class="chapter-dot__pip"></span>`;
      b.setAttribute('aria-label', fill(copy.chapterNav.aria, { id: def.id, label }));
      b.addEventListener('click', () => this.onJump?.(def.p0 + (def.p1 - def.p0) * (def.id === 1 ? 0 : 0.02)));
      li.appendChild(b);
      ol.appendChild(li);
      this.dots.push(b);
    }

    const footer = document.querySelector('.footer-address')!;
    footer.textContent = `${SITE.name} (${SITE.businessNumber}) · ${SITE.address.line1}, ${SITE.address.line2}, ${SITE.address.postcode} ${SITE.address.city}, ${SITE.address.state} · ${SITE.phoneDisplay} · ${SITE.email}`;
    document.querySelector('.footer-osm')!.textContent = copy.footer.osm;
    const rate = document.querySelector('.mobile-cta__rate')!;
    rate.innerHTML = fill(copy.mobileCta.rate, { min: minRate });
    this.layout();
  }

  /** Film length: ~15 screens on desktop, ~13 on phones. */
  layout(): void {
    const { w: vw, h: vh } = filmViewport();
    const screens = vw < 760 ? 13 : 15;
    this.scrollLength = Math.round(vh * screens);
    CHAPTERS.forEach((def: ChapterDef, i) => {
      const h = (def.p1 - def.p0) * this.scrollLength + (i === CHAPTERS.length - 1 ? vh : 0);
      this.sections[i].style.height = `${Math.round(h)}px`;
    });
    this.measured = false;
  }

  // The story's place on the page, measured once its layout may have changed
  // (the chapters re-laid out, the page around them resized) rather than in
  // every frame: read by the frame loop after the previous frame's writes and
  // while the chapter dots' transitions ran, it forced a style and layout
  // pass (262 forced layouts in a 30 s scroll, phone profile).
  private measured = false;
  private top = 0;
  private height = 0;
  private watching = false;

  private measure(): void {
    if (this.measured) return;
    this.top = this.story.getBoundingClientRect().top + window.scrollY;
    this.height = this.story.offsetHeight;
    this.measured = true;
    if (this.watching || typeof ResizeObserver === 'undefined') return;
    this.watching = true;
    const stale = new ResizeObserver(() => { this.measured = false; });
    stale.observe(this.story);
    stale.observe(document.body); // anything above the story moves it
  }

  setActive(id: number): void {
    if (id === this.active) return;
    this.active = id;
    this.sections.forEach((s) => s.classList.toggle('is-active', Number(s.dataset.chapter) === id));
    this.dots.forEach((d, i) => {
      if (CHAPTERS[i].id === id) d.setAttribute('aria-current', 'step');
      else d.removeAttribute('aria-current');
    });
  }

  get storyTop(): number {
    this.measure();
    return this.top;
  }

  /** Height of the whole film in px (the page's own sections follow it). */
  get storyHeight(): number {
    this.measure();
    return this.height;
  }
}
