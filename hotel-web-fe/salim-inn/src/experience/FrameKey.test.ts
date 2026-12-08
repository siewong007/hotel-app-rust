import { describe, expect, it } from 'vitest';
import fc from 'fast-check';
import { FrameKey, sceneEdits } from './FrameKey';

describe('FrameKey (settled frames)', () => {
  it('never matches before a frame was drawn', () => {
    const key = new FrameKey();
    expect(key.begin().add(1).matches()).toBe(false);
  });

  it('matches the last drawn frame exactly, and nothing less', () => {
    const key = new FrameKey();
    key.begin().add(0.5).addAll([1, 2, 3]).commit();
    expect(key.begin().add(0.5).addAll([1, 2, 3]).matches()).toBe(true);
    // a ten-millionth is not nothing: SMAA and shadow texels can show it
    expect(key.begin().add(0.5).addAll([1, 2, 3 + 1e-7]).matches()).toBe(false);
    expect(key.begin().add(0.5 + 1e-15).addAll([1, 2, 3]).matches()).toBe(false);
  });

  it('compares with the last frame drawn, not the last frame seen', () => {
    const key = new FrameKey();
    key.begin().add(1).commit();
    expect(key.begin().add(2).matches()).toBe(false); // drawn, but not committed here
    expect(key.begin().add(1).matches()).toBe(true);
  });

  it('a key of another length never matches', () => {
    const key = new FrameKey();
    key.begin().add(1).add(2).commit();
    expect(key.begin().add(1).matches()).toBe(false);
    expect(key.begin().add(1).add(2).add(3).matches()).toBe(false);
  });

  it('NaN never matches (a value that cannot be compared redraws)', () => {
    const key = new FrameKey();
    key.begin().add(NaN).commit();
    expect(key.begin().add(NaN).matches()).toBe(false);
  });

  it('a key longer than its storage never matches', () => {
    const key = new FrameKey();
    const many = Array.from({ length: 200 }, (_, i) => i);
    key.begin().addAll(many).commit();
    expect(key.begin().addAll(many).matches()).toBe(false);
  });

  it('notifies onBump listeners when sceneEdits.bump() runs and supports unsubscribe', () => {
    let called = 0;
    const off = sceneEdits.onBump(() => { called++; });
    sceneEdits.bump();
    expect(called).toBe(1);
    off();
    sceneEdits.bump();
    expect(called).toBe(1);
  });

  it('detects any 1e-6 perturbation and rejects NaN across arbitrary finite arrays (property-based)', () => {
    fc.assert(
      fc.property(
        fc.array(fc.double({ min: -1e4, max: 1e4, noNaN: true, noDefaultInfinity: true }), {
          minLength: 1,
          maxLength: 64,
        }),
        fc.nat(),
        fc.constantFrom(-1e-6, 1e-6),
        (values, rawIdx, delta) => {
          const key = new FrameKey();
          key.begin().addAll(values).commit();
          expect(key.begin().addAll(values).matches()).toBe(true);

          const perturbed = [...values];
          const idx = rawIdx % perturbed.length;
          perturbed[idx] += delta;
          if (perturbed[idx] !== values[idx]) {
            expect(key.begin().addAll(perturbed).matches()).toBe(false);
          }

          const withNaN = [...values];
          withNaN[idx] = Number.NaN;
          expect(key.begin().addAll(withNaN).matches()).toBe(false);
        },
      ),
      { numRuns: 100 },
    );
  });
});
