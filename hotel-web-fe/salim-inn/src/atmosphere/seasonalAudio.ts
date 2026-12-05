// Zero-asset synthesized Web Audio festive chimes & interactive sky firework crackle.
// Strictly opt-in (muted by default); AudioContext is created only when enabled by click.
import type { Season } from './season';

const SEASON_SCALES: Record<Exclude<Season, 'normal'>, readonly number[]> = {
  christmas: [523.25, 659.25, 783.99, 987.77, 1046.5],
  hari_raya: [293.66, 369.99, 440.0, 587.33, 659.25],
  chinese_new_year: [329.63, 392.0, 440.0, 523.25, 659.25],
  deepavali: [349.23, 440.0, 523.25, 587.33, 698.46],
  new_year: [392.0, 493.88, 587.33, 783.99, 987.77],
  merdeka: [349.23, 440.0, 523.25, 659.25, 783.99],
};

class SeasonalAudioEngine {
  private ctx: AudioContext | null = null;
  private timer: number | null = null;
  private activeSeason: Season = 'normal';
  private enabled = false;

  private ensureContext(): AudioContext | null {
    if (typeof window === 'undefined') return null;
    const AudioCtor =
      window.AudioContext ||
      (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtor) return null;
    if (!this.ctx) {
      this.ctx = new AudioCtor();
    }
    if (this.ctx.state === 'suspended') {
      void this.ctx.resume();
    }
    return this.ctx;
  }

  sync(season: Season, active: boolean): void {
    this.activeSeason = season;
    if (!active || season === 'normal') {
      this.enabled = false;
      this.stopLoop();
      return;
    }
    this.enabled = true;
    this.ensureContext();
    if (this.timer === null && typeof window !== 'undefined') {
      this.playChime(season);
      this.timer = window.setInterval(() => {
        if (this.enabled && this.activeSeason !== 'normal') {
          this.playChime(this.activeSeason);
        }
      }, 2800);
    }
  }

  private playChime(season: Exclude<Season, 'normal'>): void {
    const ctx = this.ctx;
    if (!ctx || ctx.state !== 'running') return;
    const notes = SEASON_SCALES[season];
    const freq = notes[Math.floor(Math.random() * notes.length)];
    const now = ctx.currentTime;

    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = season === 'christmas' || season === 'new_year' ? 'sine' : 'triangle';
    osc.frequency.setValueAtTime(freq, now);

    gain.gain.setValueAtTime(0.0001, now);
    gain.gain.exponentialRampToValueAtTime(0.032, now + 0.08);
    gain.gain.exponentialRampToValueAtTime(0.0001, now + 1.4);

    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start(now);
    osc.stop(now + 1.45);
  }

  playBurst(season: Season): void {
    if (!this.enabled || season === 'normal') return;
    const ctx = this.ensureContext();
    if (!ctx) return;
    const notes = SEASON_SCALES[season];
    const now = ctx.currentTime;

    notes.slice(0, 3).forEach((freq, idx) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = 'sine';
      osc.frequency.setValueAtTime(freq * 1.5, now + idx * 0.06);
      gain.gain.setValueAtTime(0.0001, now + idx * 0.06);
      gain.gain.exponentialRampToValueAtTime(0.038, now + idx * 0.06 + 0.03);
      gain.gain.exponentialRampToValueAtTime(0.0001, now + idx * 0.06 + 0.65);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(now + idx * 0.06);
      osc.stop(now + idx * 0.06 + 0.7);
    });
  }

  private stopLoop(): void {
    if (this.timer !== null && typeof window !== 'undefined') {
      window.clearInterval(this.timer);
      this.timer = null;
    }
  }

  dispose(): void {
    this.enabled = false;
    this.stopLoop();
    if (this.ctx) {
      void this.ctx.close();
      this.ctx = null;
    }
  }
}

export const seasonalAudio = new SeasonalAudioEngine();
