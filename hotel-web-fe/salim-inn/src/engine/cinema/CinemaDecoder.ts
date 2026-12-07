import { clamp } from '../../math/math';
import { fetchArrayBufferWithProgress } from '../../utils/fetchProgress';

export interface CinemaSegmentMeta {
  id: string;
  url: string;
  pStart: number;
  pEnd: number;
  frameCount: number;
  bytes: number;
}

export interface CinemaManifest {
  codec: string;
  width: number;
  height: number;
  gopSize: number;
  segments: CinemaSegmentMeta[];
}

export interface ScinFrameEntry {
  offset: number;
  length: number;
  isKey: boolean;
}

export interface ScinSegment {
  width: number;
  height: number;
  frameCount: number;
  gopSize: number;
  pStart: number;
  pEnd: number;
  frames: ScinFrameEntry[];
  bytes: Uint8Array;
}

export function parseScin(buf: ArrayBuffer): ScinSegment {
  if (buf.byteLength < 32) throw new Error('SCIN buffer too small');
  const u8 = new Uint8Array(buf);
  if (u8[0] !== 0x53 || u8[1] !== 0x43 || u8[2] !== 0x49 || u8[3] !== 0x4e) {
    throw new Error('Invalid SCIN magic');
  }
  const dv = new DataView(buf);
  const version = dv.getUint32(4, true);
  if (version !== 1) throw new Error(`Unsupported SCIN version: ${version}`);
  const width = dv.getUint32(8, true);
  const height = dv.getUint32(12, true);
  const frameCount = dv.getUint32(16, true);
  const gopSize = dv.getUint32(20, true);
  const pStart = dv.getFloat32(24, true);
  const pEnd = dv.getFloat32(28, true);
  if (32 + frameCount * 12 > buf.byteLength) throw new Error('Truncated SCIN frame table');

  const frames: ScinFrameEntry[] = [];
  for (let i = 0; i < frameCount; i++) {
    const row = 32 + i * 12;
    frames.push({
      offset: dv.getUint32(row, true),
      length: dv.getUint32(row + 4, true),
      isKey: (dv.getUint32(row + 8, true) & 1) !== 0,
    });
  }
  return { width, height, frameCount, gopSize, pStart, pEnd, frames, bytes: u8 };
}

export class CinemaDecoder {
  readonly manifest: CinemaManifest;
  private segments = new Map<string, ScinSegment>();
  private loading = new Map<string, Promise<ScinSegment>>();
  private decoder: VideoDecoder | null = null;
  private targetTs = -1;
  private tsCounter = 1;
  private lastSegId = '';
  private lastFedIdx = -1;
  private currentSegId = '';
  private currentIdx = -1;
  private decoding = false;
  private queuedP: number | null = null;
  private onFrameCb: ((frame: VideoFrame, segId: string, idx: number) => void) | null = null;
  private lastDelivered: VideoFrame | null = null;

  constructor(manifest: CinemaManifest) {
    this.manifest = manifest;
  }

  static async isSupported(manifest: CinemaManifest): Promise<boolean> {
    if (typeof VideoDecoder === 'undefined') return false;
    try {
      const support = await VideoDecoder.isConfigSupported({
        codec: manifest.codec,
        codedWidth: manifest.width,
        codedHeight: manifest.height,
        hardwareAcceleration: 'no-preference',
      });
      return Boolean(support.supported);
    } catch {
      return false;
    }
  }

  onFrame(cb: (frame: VideoFrame, segId: string, idx: number) => void): void {
    this.onFrameCb = cb;
  }

  getCurrentFrame(): VideoFrame | null {
    return this.lastDelivered;
  }

  async init(onProgress?: (fraction: number) => void): Promise<void> {
    const ok = await CinemaDecoder.isSupported(this.manifest);
    if (!ok) throw new Error(`WebCodecs codec unsupported: ${this.manifest.codec}`);

    this.decoder = new VideoDecoder({
      output: (frame) => {
        const isTarget = frame.timestamp === this.targetTs;
        if (isTarget) {
          this.lastDelivered?.close();
          this.lastDelivered = frame;
          this.onFrameCb?.(frame, this.lastSegId, this.lastFedIdx);
        } else {
          frame.close();
        }
      },
      error: (err) => {
        console.warn('[salim-cinema] VideoDecoder error:', err);
      },
    });
    this.decoder.configure({
      codec: this.manifest.codec,
      codedWidth: this.manifest.width,
      codedHeight: this.manifest.height,
      hardwareAcceleration: 'no-preference',
      optimizeForLatency: true,
    });

    if (this.manifest.segments.length > 0) {
      await this.ensureSegment(this.manifest.segments[0], onProgress);
      // Pre-warm remaining rail segments lazily in background
      for (let i = 1; i < this.manifest.segments.length; i++) {
        void this.ensureSegment(this.manifest.segments[i]);
      }
      await this.seekProgress(0);
    }
  }

  private async ensureSegment(
    meta: CinemaSegmentMeta,
    onProgress?: (fraction: number) => void,
  ): Promise<ScinSegment> {
    const cached = this.segments.get(meta.id);
    if (cached) {
      onProgress?.(1);
      return cached;
    }
    const inflight = this.loading.get(meta.id);
    if (inflight) return inflight;
    const req = (async () => {
      const buf = await fetchArrayBufferWithProgress(meta.url, {
        expectedBytes: meta.bytes,
        onProgress: onProgress ? (_loaded, _total, frac) => onProgress(frac) : undefined,
      });
      const seg = parseScin(buf);
      this.segments.set(meta.id, seg);
      return seg;
    })();
    this.loading.set(meta.id, req);
    try {
      return await req;
    } finally {
      this.loading.delete(meta.id);
    }
  }

  private pickTarget(p: number): { meta: CinemaSegmentMeta; clampedP: number } {
    const segs = this.manifest.segments;
    for (const s of segs) {
      if (p >= s.pStart && p <= s.pEnd) return { meta: s, clampedP: p };
    }
    // Ch 6 handoff gap (0.795 .. 0.885): stick cleanly to adjacent boundary frame
    if (segs.length >= 3 && p > segs[1].pEnd && p < segs[2].pStart) {
      return p <= (segs[1].pEnd + segs[2].pStart) * 0.5
        ? { meta: segs[1], clampedP: segs[1].pEnd }
        : { meta: segs[2], clampedP: segs[2].pStart };
    }
    const last = segs[segs.length - 1];
    return p < segs[0].pStart
      ? { meta: segs[0], clampedP: segs[0].pStart }
      : { meta: last, clampedP: last.pEnd };
  }

  async seekProgress(p: number): Promise<VideoFrame | null> {
    if (!this.decoder || this.manifest.segments.length === 0) return null;
    if (this.decoding) {
      this.queuedP = p;
      return this.lastDelivered;
    }

    const { meta, clampedP } = this.pickTarget(p);
    const span = Math.max(1e-6, meta.pEnd - meta.pStart);
    const frac = clamp((clampedP - meta.pStart) / span, 0, 1);
    const idx = Math.min(meta.frameCount - 1, Math.max(0, Math.round(frac * (meta.frameCount - 1))));

    if (this.currentSegId === meta.id && this.currentIdx === idx && this.lastDelivered) {
      return this.lastDelivered;
    }

    this.decoding = true;
    try {
      const seg = await this.ensureSegment(meta);
      let startIdx = 0;
      const forwardSmall =
        this.lastSegId === meta.id &&
        this.lastFedIdx >= 0 &&
        idx > this.lastFedIdx &&
        idx - this.lastFedIdx <= seg.gopSize;

      if (forwardSmall) {
        startIdx = this.lastFedIdx + 1;
      } else {
        for (let k = idx; k >= 0; k--) {
          if (seg.frames[k].isKey) {
            startIdx = k;
            break;
          }
        }
      }

      if (this.decoder.state === 'closed') return null;

      let finalTs = -1;
      for (let i = startIdx; i <= idx; i++) {
        const entry = seg.frames[i];
        const ts = this.tsCounter++ * 16667;
        if (i === idx) {
          finalTs = ts;
          this.targetTs = ts;
        }
        const chunk = new EncodedVideoChunk({
          type: entry.isKey ? 'key' : 'delta',
          timestamp: ts,
          duration: 16667,
          data: seg.bytes.subarray(entry.offset, entry.offset + entry.length),
        });
        this.decoder.decode(chunk);
      }

      this.lastSegId = meta.id;
      this.lastFedIdx = idx;
      this.currentSegId = meta.id;
      this.currentIdx = idx;
      void finalTs;
      await this.decoder.flush();
    } finally {
      this.decoding = false;
      const nextP = this.queuedP;
      this.queuedP = null;
      if (nextP !== null) {
        void this.seekProgress(nextP);
      }
    }
    return this.lastDelivered;
  }

  dispose(): void {
    this.lastDelivered?.close();
    this.lastDelivered = null;
    if (this.decoder && this.decoder.state !== 'closed') {
      try { this.decoder.close(); } catch { /* ignore */ }
    }
    this.decoder = null;
  }
}
