import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { en } from '../content/en';
import { ms } from '../content/ms';
import { zh } from '../content/zh';
import { zhTW } from '../content/zhTW';
import { Preloader, resolvePreloaderLabel } from './Preloader';

function mountPreloaderDom(): HTMLElement {
  document.body.innerHTML = `
    <div class="preloader" id="preloader" role="status" aria-live="polite">
      <div class="preloader__curtain preloader__curtain--left"></div>
      <div class="preloader__curtain preloader__curtain--right"></div>
      <div class="preloader__seam"><span></span></div>
      <div class="preloader__lockup">
        <span class="preloader__pct">00</span>
        <div class="preloader__bar"><span></span></div>
        <p class="preloader__label">Charting Farley, Sibu</p>
      </div>
      <a class="preloader__skip" href="/guest-portal?view=booking">Skip to book</a>
    </div>
  `;
  return document.getElementById('preloader')!;
}

function mockReducedMotion(matches: boolean): void {
  window.matchMedia = vi.fn().mockImplementation((query: string) => ({
    matches: query === '(prefers-reduced-motion: reduce)' ? matches : false,
    media: query,
    onchange: null,
    addEventListener: () => {},
    removeEventListener: () => {},
    addListener: () => {},
    removeListener: () => {},
    dispatchEvent: () => false,
  })) as unknown as typeof window.matchMedia;
}

describe('resolvePreloaderLabel', () => {
  it('translates every PreloaderPhase across all four locales', () => {
    const phases = ['charting', 'world', 'textures', 'geometry', 'tuning', 'ready'] as const;
    for (const bundle of [en, ms, zh, zhTW]) {
      for (const phase of phases) {
        expect(resolvePreloaderLabel(phase, bundle)).toBe(bundle.preloader.phases[phase]);
      }
    }
  });

  it('supports legacy BuildStep keys and falls back cleanly on unknown keys', () => {
    expect(resolvePreloaderLabel('Farley Commercial Centre', en)).toBe('Farley Commercial Centre');
    expect(resolvePreloaderLabel('Sky and light', ms)).toBe(ms.preloader.steps['Sky and light']);
    expect(resolvePreloaderLabel('WebGPU ready', en)).toBe(en.preloader.loading);
    expect(resolvePreloaderLabel('toString', en)).toBe(en.preloader.loading);
  });
});

describe('Preloader', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    document.documentElement.className = '';
    mockReducedMotion(false);
  });

  afterEach(() => {
    vi.useRealTimers();
    document.body.innerHTML = '';
    document.documentElement.className = '';
    vi.restoreAllMocks();
  });

  it('clamps progress monotonically between 0 and 1', () => {
    mountPreloaderDom();
    mockReducedMotion(true); // snaps immediately for deterministic DOM check
    const pre = new Preloader();
    const bar = document.querySelector<HTMLElement>('.preloader__bar span')!;
    const seam = document.querySelector<HTMLElement>('.preloader__seam span')!;
    const pct = document.querySelector<HTMLElement>('.preloader__pct')!;

    pre.set(0.42, 'world');
    expect(bar.style.transform).toBe('scaleX(0.4200)');
    expect(seam.style.transform).toBe('scaleY(0.4200)');
    expect(pct.textContent).toBe('42');
    expect(document.querySelector('.preloader__label')?.textContent).toBe('Shaping the neighbourhood');

    // Lower fraction must not move progress backward
    pre.set(0.15, 'charting');
    expect(bar.style.transform).toBe('scaleX(0.4200)');
    expect(pct.textContent).toBe('42');

    // Values > 1 clamp to 1
    pre.set(1.5, 'tuning');
    expect(bar.style.transform).toBe('scaleX(1.0000)');
    expect(pct.textContent).toBe('100');
  });

  it('reveals skip link only after slow threshold and clears timer when done', () => {
    const el = mountPreloaderDom();
    const pre = new Preloader();

    vi.advanceTimersByTime(2100);
    expect(el.classList.contains('is-slow')).toBe(false);

    vi.advanceTimersByTime(150);
    expect(el.classList.contains('is-slow')).toBe(true);

    // If done before 2200ms, is-slow never appears
    const el2 = mountPreloaderDom();
    const pre2 = new Preloader();
    vi.advanceTimersByTime(500);
    pre2.done();
    vi.advanceTimersByTime(2500);
    expect(el2.classList.contains('is-slow')).toBe(false);
    void pre;
  });

  it('runs Velvet Curtain reveal sequence on standard load', () => {
    const el = mountPreloaderDom();
    const pre = new Preloader();

    vi.advanceTimersByTime(600);
    pre.done();

    expect(el.classList.contains('preloader--fast')).toBe(false);
    expect(el.classList.contains('is-complete')).toBe(true);
    expect(el.classList.contains('is-revealing')).toBe(false);
    expect(document.querySelector('.preloader__label')?.textContent).toBe('Welcome to Salim Inn');

    vi.advanceTimersByTime(260);
    expect(el.classList.contains('is-revealing')).toBe(true);
    expect(el.classList.contains('is-done')).toBe(false);

    vi.advanceTimersByTime(1000);
    expect(el.classList.contains('is-done')).toBe(true);
    expect(document.documentElement.classList.contains('film-live')).toBe(true);
  });

  it('uses fast reveal when assets resolve from cache (<350ms)', () => {
    const el = mountPreloaderDom();
    const pre = new Preloader();

    vi.advanceTimersByTime(80);
    pre.done();

    expect(el.classList.contains('preloader--fast')).toBe(true);
    expect(el.classList.contains('is-complete')).toBe(true);

    vi.advanceTimersByTime(120);
    expect(el.classList.contains('is-revealing')).toBe(true);

    vi.advanceTimersByTime(600);
    expect(el.classList.contains('is-done')).toBe(true);
    expect(document.documentElement.classList.contains('film-live')).toBe(true);
  });

  it('skips curtain animation under prefers-reduced-motion', () => {
    const el = mountPreloaderDom();
    mockReducedMotion(true);
    const pre = new Preloader();

    vi.advanceTimersByTime(500);
    pre.done();

    expect(el.classList.contains('is-complete')).toBe(true);
    expect(el.classList.contains('is-revealing')).toBe(true);

    vi.advanceTimersByTime(80);
    expect(el.classList.contains('is-done')).toBe(true);

    vi.advanceTimersByTime(270);
    expect(document.documentElement.classList.contains('film-live')).toBe(true);
  });
});
