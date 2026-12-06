import { afterEach, describe, expect, it, vi } from 'vitest';
import { DemandLoop } from './DemandLoop';

describe('DemandLoop (0-Hz idle)', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it('sleeps after consecutive settled frames and resumes immediately on wake()', () => {
    const queue: FrameRequestCallback[] = [];
    let nextId = 1;
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      queue.push(cb);
      return nextId++;
    });
    vi.stubGlobal('cancelAnimationFrame', vi.fn());

    let active = true;
    let woken = 0;
    const loop = new DemandLoop({
      settleFrames: 2,
      onWake: () => { woken++; },
      onTick: () => active,
    });

    loop.wake();
    expect(loop.isRunning).toBe(true);
    expect(woken).toBe(1);
    expect(queue).toHaveLength(1);

    // Tick 1: still active
    queue.shift()!(16);
    expect(loop.ticks).toBe(1);
    expect(loop.isRunning).toBe(true);
    expect(queue).toHaveLength(1);

    // Tick 2: settled once (streak=1 < 2), keeps one confirmation frame scheduled
    active = false;
    queue.shift()!(32);
    expect(loop.ticks).toBe(2);
    expect(loop.isRunning).toBe(true);
    expect(loop.sleeps).toBe(0);
    expect(queue).toHaveLength(1);

    // Tick 3: settled twice (streak=2), stops scheduling rAF
    queue.shift()!(48);
    expect(loop.ticks).toBe(3);
    expect(loop.isRunning).toBe(false);
    expect(loop.sleeps).toBe(1);
    expect(queue).toHaveLength(0);

    // Wake restarts cleanly
    active = true;
    loop.wake();
    expect(woken).toBe(2);
    expect(loop.isRunning).toBe(true);
    expect(queue).toHaveLength(1);

    loop.destroy();
  });

  it('resets idle streak if wake() is called during settle countdown', () => {
    const queue: FrameRequestCallback[] = [];
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      queue.push(cb);
      return queue.length;
    });
    vi.stubGlobal('cancelAnimationFrame', vi.fn());

    let active = false;
    const loop = new DemandLoop({ settleFrames: 2, onTick: () => active });
    loop.wake();
    queue.shift()!(16); // streak = 1
    expect(loop.isRunning).toBe(true);
    loop.wake(); // resets streak to 0 while already running
    queue.shift()!(32); // streak = 1 again, does not sleep yet
    expect(loop.isRunning).toBe(true);
    expect(loop.sleeps).toBe(0);
    queue.shift()!(48); // streak = 2 -> sleeps
    expect(loop.isRunning).toBe(false);
    expect(loop.sleeps).toBe(1);
    loop.destroy();
  });

  it('pauses on pause() and stops scheduling after destroy()', () => {
    const queue: FrameRequestCallback[] = [];
    const cancel = vi.fn();
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      queue.push(cb);
      return 77;
    });
    vi.stubGlobal('cancelAnimationFrame', cancel);

    const loop = new DemandLoop({ onTick: () => true });
    loop.wake();
    expect(loop.isRunning).toBe(true);
    loop.pause();
    expect(cancel).toHaveBeenCalledWith(77);
    expect(loop.isRunning).toBe(false);

    loop.destroy();
    loop.wake();
    expect(loop.isRunning).toBe(false);
  });
});
