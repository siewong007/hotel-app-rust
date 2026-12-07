// Chapter 0: Velvet Curtain preloader — tracks streamed asset bytes with
// spring-damped motion, maps engine phases to localized hospitality copy, and
// parts the curtain smoothly once the 3D scene has painted its first frames.
import { copy, type Copy } from '../content';
import type { BuildStep, PreloaderPhase } from '../content/en';

const SLOW_THRESHOLD_MS = 2200;
const FAST_CACHE_THRESHOLD_MS = 350;

export function resolvePreloaderLabel(key: string, bundle: Copy = copy): string {
  const phases = bundle.preloader.phases;
  if (Object.prototype.hasOwnProperty.call(phases, key)) {
    return phases[key as PreloaderPhase];
  }
  const steps = bundle.preloader.steps;
  if (Object.prototype.hasOwnProperty.call(steps, key)) {
    return steps[key as BuildStep];
  }
  return bundle.preloader.loading;
}

export class Preloader {
  private el: HTMLElement | null;
  private seam: HTMLElement | null;
  private bar: HTMLElement | null;
  private pctEl: HTMLElement | null;
  private labelEl: HTMLElement | null;
  private target = 0;
  private displayed = 0;
  private rafId = 0;
  private finished = false;
  private startedAt: number;
  private lastLabel = '';
  private slowTimer: number | null = null;
  private reducedMotion: boolean;

  constructor() {
    this.el = typeof document !== 'undefined' ? document.getElementById('preloader') : null;
    this.seam = this.el?.querySelector<HTMLElement>('.preloader__seam span') ?? null;
    this.bar = this.el?.querySelector<HTMLElement>('.preloader__bar span') ?? null;
    this.pctEl = this.el?.querySelector<HTMLElement>('.preloader__pct') ?? null;
    this.labelEl = this.el?.querySelector<HTMLElement>('.preloader__label') ?? null;
    this.startedAt = performance.now();
    this.reducedMotion =
      typeof window !== 'undefined' &&
      typeof window.matchMedia === 'function' &&
      window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    this.lastLabel = this.labelEl?.textContent?.trim() ?? '';

    if (this.el && typeof window !== 'undefined') {
      this.slowTimer = window.setTimeout(() => {
        if (!this.finished) this.el?.classList.add('is-slow');
      }, SLOW_THRESHOLD_MS);
    }
  }

  setPhase(fraction: number, phase: PreloaderPhase): void {
    this.set(fraction, resolvePreloaderLabel(phase, copy));
  }

  set(fraction: number, labelOrPhase?: string): void {
    if (this.finished) return;
    this.target = Math.max(this.target, Math.min(1, fraction));

    if (labelOrPhase && this.labelEl) {
      const next =
        Object.prototype.hasOwnProperty.call(copy.preloader.phases, labelOrPhase) ||
        Object.prototype.hasOwnProperty.call(copy.preloader.steps, labelOrPhase)
          ? resolvePreloaderLabel(labelOrPhase, copy)
          : labelOrPhase;
      if (next !== this.lastLabel) {
        this.lastLabel = next;
        this.labelEl.textContent = next;
      }
    }

    if (this.reducedMotion) {
      this.displayed = this.target;
      this.render();
      return;
    }

    this.ensureLoop();
  }

  private ensureLoop(): void {
    if (this.rafId || this.finished) return;
    const step = () => {
      this.rafId = 0;
      if (this.finished) return;
      const diff = this.target - this.displayed;
      if (Math.abs(diff) < 0.002) {
        this.displayed = this.target;
        this.render();
        return;
      }
      this.displayed += diff * 0.14;
      this.render();
      this.rafId = requestAnimationFrame(step);
    };
    this.rafId = requestAnimationFrame(step);
  }

  private render(): void {
    const clamped = Math.max(0, Math.min(1, this.displayed));
    const scale = clamped.toFixed(4);
    if (this.seam) this.seam.style.transform = `scaleY(${scale})`;
    if (this.bar) this.bar.style.transform = `scaleX(${scale})`;
    if (this.pctEl) this.pctEl.textContent = String(Math.round(clamped * 100)).padStart(2, '0');
  }

  done(): void {
    if (this.finished) return;
    this.finished = true;

    if (this.slowTimer !== null) {
      window.clearTimeout(this.slowTimer);
      this.slowTimer = null;
    }
    if (this.rafId) {
      cancelAnimationFrame(this.rafId);
      this.rafId = 0;
    }

    this.target = 1;
    this.displayed = 1;
    this.render();

    const readyText = resolvePreloaderLabel('ready', copy);
    if (this.labelEl && this.lastLabel !== readyText) {
      this.lastLabel = readyText;
      this.labelEl.textContent = readyText;
    }

    const el = this.el;
    const root = typeof document !== 'undefined' ? document.documentElement : null;

    if (!el) {
      root?.classList.add('film-live');
      return;
    }

    const elapsed = performance.now() - this.startedAt;

    if (this.reducedMotion) {
      el.classList.add('is-complete', 'is-revealing');
      window.setTimeout(() => el.classList.add('is-done'), 80);
      window.setTimeout(() => root?.classList.add('film-live'), 350);
      return;
    }

    if (elapsed < FAST_CACHE_THRESHOLD_MS) {
      el.classList.add('preloader--fast', 'is-complete');
      window.setTimeout(() => el.classList.add('is-revealing'), 120);
      window.setTimeout(() => {
        el.classList.add('is-done');
        root?.classList.add('film-live');
      }, 720);
      return;
    }

    el.classList.add('is-complete');
    window.setTimeout(() => el.classList.add('is-revealing'), 260);
    window.setTimeout(() => {
      el.classList.add('is-done');
      root?.classList.add('film-live');
    }, 1260);
  }
}

export const nextFrame = () => new Promise<void>((r) => requestAnimationFrame(() => r()));
