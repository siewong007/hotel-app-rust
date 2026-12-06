export interface DemandLoopOptions {
  onTick: (now: number) => boolean;
  onWake?: () => void;
  settleFrames?: number;
}

/** Demand-driven requestAnimationFrame loop that stops scheduling frames once
 *  the scene has settled for `settleFrames` consecutive ticks, and resumes
 *  immediately on `wake()`. */
export class DemandLoop {
  private readonly onTick: (now: number) => boolean;
  private readonly onWake?: () => void;
  private readonly settleFrames: number;
  private rafId = 0;
  private running = false;
  private destroyed = false;
  private idleStreak = 0;
  private _ticks = 0;
  private _sleeps = 0;
  private readonly onVisibilityChange: () => void;

  constructor(options: DemandLoopOptions) {
    this.onTick = options.onTick;
    this.onWake = options.onWake;
    this.settleFrames = Math.max(1, options.settleFrames ?? 2);
    this.onVisibilityChange = () => {
      if (typeof document === 'undefined') return;
      if (document.hidden) this.pause();
      else this.wake();
    };
    if (typeof document !== 'undefined') {
      document.addEventListener('visibilitychange', this.onVisibilityChange);
    }
  }

  get isRunning(): boolean {
    return this.running;
  }

  get ticks(): number {
    return this._ticks;
  }

  get sleeps(): number {
    return this._sleeps;
  }

  wake(): void {
    if (this.destroyed) return;
    if (typeof document !== 'undefined' && document.hidden) return;
    this.idleStreak = 0;
    if (this.running) return;
    this.running = true;
    this.onWake?.();
    this.schedule();
  }

  pause(): void {
    if (this.rafId) {
      cancelAnimationFrame(this.rafId);
      this.rafId = 0;
    }
    this.running = false;
  }

  destroy(): void {
    this.destroyed = true;
    this.pause();
    if (typeof document !== 'undefined') {
      document.removeEventListener('visibilitychange', this.onVisibilityChange);
    }
  }

  private schedule(): void {
    if (!this.running || this.destroyed || this.rafId) return;
    this.rafId = requestAnimationFrame(this.frame);
  }

  private readonly frame = (now: number): void => {
    this.rafId = 0;
    if (!this.running || this.destroyed) return;
    if (typeof document !== 'undefined' && document.hidden) {
      this.running = false;
      return;
    }
    this._ticks++;
    const keepGoing = this.onTick(now);
    if (keepGoing) {
      this.idleStreak = 0;
      this.schedule();
      return;
    }
    this.idleStreak++;
    if (this.idleStreak >= this.settleFrames) {
      this.running = false;
      this._sleeps++;
      return;
    }
    this.schedule();
  };
}
