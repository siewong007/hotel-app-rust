import type { RoomCode } from '../config/site';
import { BATH, DOOR, ROOM_HEIGHT, Z_CORRIDOR, Z_FACADE, roomLayouts, type LayoutItem, type RoomLayout } from '../interiors/roomLayouts';
import { sceneEdits } from '../experience/FrameKey';
import {
  clamp,
  lerp,
  lerpAngle,
  mat4ComposeTRSY,
  mat4Multiply,
  smoothstep,
  transformPoint,
  type Vec3Like,
} from '../math/math';

const DUR = 0.85;
const CEIL_Y = ROOM_HEIGHT - 0.02;

const easeInOut = (t: number) => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2);

interface Pose {
  x: number;
  y: number;
  z: number;
  rotY: number;
  s: number;
}

interface Entry {
  key: string;
  kind: LayoutItem['kind'];
  from: Pose;
  to: Pose;
  now: Pose;
  mode: 'glide' | 'out' | 'in';
}

export interface CurtainVisualState {
  visible: boolean;
  scaleX: number;
  scaleY: number;
  panelScaleX: number;
  panel1OffsetX: number;
}

export class RoomController {
  readonly layouts: Record<RoomCode, RoomLayout> = roomLayouts();
  readonly roomWorldMatrix = new Float32Array(16);
  readonly railBase: number;
  readonly railX1: number;

  current: RoomLayout;
  onChange: ((code: RoomCode) => void) | null = null;

  private t = 1;
  private width: number;
  private wFrom = 0;
  private wTo = 0;
  private shut = { from: 0, to: 0, v: 0 };
  private curt = {
    from: { navy: 1, sage: 0, open: 0, span: 3 },
    to: { navy: 1, sage: 0, open: 0, span: 3 },
    now: { navy: 1, sage: 0, open: 0, span: 3 },
  };
  private exitOpen = 0;
  private doorOpen = 0;
  private doorRad = 0;
  private active = new Map<string, { kind: LayoutItem['kind']; pose: Pose }>();
  private entries = new Map<string, Entry>();
  private propKindByPool = new Map<string, LayoutItem['kind']>();

  private cutaway: { outLeft: boolean; outCorridor: boolean; inBath: boolean } = {
    outLeft: false,
    outCorridor: false,
    inBath: false,
  };
  private streetView = false;
  private far = false;

  readonly doorMatrix = new Float32Array(16);
  readonly leftWallMatrix = new Float32Array(16);
  readonly shutterMatrix = new Float32Array(16);
  readonly scaledMatrix = new Float32Array(16);
  readonly lightLocalPos: [number, number, number] = [0, CEIL_Y - 0.05, 0];
  readonly fillLocalPos: [number, number, number] = [0, CEIL_Y - 0.05, Z_FACADE - 1.4];

  constructor(
    salimFrameMatrix: ArrayLike<number>,
    roomOrigin: [number, number, number],
    railBase: number,
    railX1: number,
    initial: RoomCode = 'DLX',
  ) {
    this.railBase = railBase;
    this.railX1 = railX1;
    const originMat = mat4ComposeTRSY(roomOrigin[0], roomOrigin[1], roomOrigin[2], 0, 1, 1, 1);
    mat4Multiply(salimFrameMatrix, originMat, this.roomWorldMatrix);

    for (const layout of Object.values(this.layouts)) {
      for (const li of layout.items) {
        this.propKindByPool.set(`${li.slot}|${li.variant}`, li.kind);
        this.propKindByPool.set(`${li.slot}|${li.variant}#in`, li.kind);
      }
    }

    this.current = this.layouts[initial] ?? this.layouts.DLX;
    this.width = this.current.width;
    this.select(this.current.code, true);
  }

  get code(): RoomCode {
    return this.current.code;
  }

  get transitioning(): boolean {
    return this.t < 1;
  }

  get currentWidth(): number {
    return this.width;
  }

  select(code: RoomCode, instant = false): void {
    const target = this.layouts[code];
    if (!target) return;
    sceneEdits.bump();
    const changed = target !== this.current;
    this.current = target;

    const now = new Map<string, { kind: LayoutItem['kind']; pose: Pose }>();
    for (const [k, v] of this.active) {
      now.set(k, { kind: v.kind, pose: { ...v.pose } });
    }
    const to = new Map<string, { li: LayoutItem; pose: Pose }>();
    for (const li of target.items) {
      to.set(`${li.slot}|${li.variant}`, { li, pose: { x: li.x, y: li.y, z: li.z, rotY: li.rotY, s: 1 } });
    }
    const slotOf = (key: string) => key.split('|')[0];
    const bySlotTo = new Map<string, Pose>();
    for (const [key, v] of to) bySlotTo.set(slotOf(key), v.pose);
    const bySlotNow = new Map<string, Pose>();
    for (const [key, v] of now) bySlotNow.set(slotOf(key), v.pose);
    const sameWall = (a: Pose, b: Pose) => Math.abs(Math.cos(a.rotY) - Math.cos(b.rotY)) < 0.2;

    this.entries.clear();
    for (const [key, cur] of now) {
      const p = cur.pose;
      if (to.has(key)) {
        const dest = to.get(key)!.pose;
        this.entries.set(key, {
          key,
          kind: cur.kind,
          from: p,
          to: sameWall(p, dest) ? dest : { ...p, s: 0 },
          now: { ...p },
          mode: sameWall(p, dest) ? 'glide' : 'out',
        });
        if (!sameWall(p, dest)) {
          const inKey = `${key}#in`;
          const inEntry: Entry = {
            key: inKey,
            kind: to.get(key)!.li.kind,
            from: { ...dest, s: 0 },
            to: dest,
            now: { ...dest, s: 0.0001 },
            mode: 'in',
          };
          this.entries.set(inKey, inEntry);
          this.active.set(inKey, { kind: inEntry.kind, pose: { ...inEntry.now } });
        }
      } else {
        const next = bySlotTo.get(slotOf(key));
        const dest = next && sameWall(p, next) ? { ...next, s: 0 } : { ...p, s: 0 };
        this.entries.set(key, { key, kind: cur.kind, from: p, to: dest, now: { ...p }, mode: 'out' });
      }
    }
    for (const [key, v] of to) {
      if (now.has(key)) continue;
      const prev = bySlotNow.get(slotOf(key));
      const from = prev && sameWall(prev, v.pose) ? { ...prev, s: 0 } : { ...v.pose, s: 0 };
      const inEntry: Entry = {
        key,
        kind: v.li.kind,
        from,
        to: v.pose,
        now: { ...from, s: 0.0001 },
        mode: 'in',
      };
      this.entries.set(key, inEntry);
      this.active.set(key, { kind: v.li.kind, pose: { ...inEntry.now } });
    }

    this.wFrom = this.width;
    this.wTo = target.width;
    this.shut.from = this.shut.v;
    this.shut.to = target.window ? 0 : 1;
    this.curt.from = { ...this.curt.now };
    this.curt.to = {
      navy: target.curtain === 'navy' ? 1 : 0,
      sage: target.curtain === 'sage' ? 1 : 0,
      open: target.curtainOpen,
      span: this.railX1 - target.railFrom,
    };

    this.t = instant ? 1 : 0;
    this.apply(instant ? 1 : 0);
    if (instant) this.settle();
    if (changed && !instant) this.onChange?.(code);
  }

  private apply(t: number): void {
    const e = easeInOut(t);
    this.width = lerp(this.wFrom, this.wTo, e);
    mat4ComposeTRSY(-this.width, 0, 0, 0, 1, 1, 1, this.leftWallMatrix);
    mat4ComposeTRSY(0, 0, 0, 0, this.width, 1, 1, this.scaledMatrix);
    this.shut.v = lerp(this.shut.from, this.shut.to, e);
    mat4ComposeTRSY((1 - this.shut.v) * 3.2, 0, 0, 0, 1, 1, 1, this.shutterMatrix);

    const c = this.curt;
    c.now = {
      navy: lerp(c.from.navy, c.to.navy, e),
      sage: lerp(c.from.sage, c.to.sage, e),
      open: lerp(c.from.open, c.to.open, e),
      span: lerp(c.from.span, c.to.span, e),
    };

    for (const en of this.entries.values()) {
      const ks =
        en.mode === 'glide'
          ? e
          : en.mode === 'out'
            ? easeInOut(Math.min(1, t / 0.55))
            : easeInOut(clamp((t - 0.35) / 0.65, 0, 1));
      en.now.x = lerp(en.from.x, en.to.x, e);
      en.now.y = lerp(en.from.y, en.to.y, e);
      en.now.z = lerp(en.from.z, en.to.z, e);
      en.now.rotY = lerpAngle(en.from.rotY, en.to.rotY, e);
      en.now.s = Math.max(0.0001, lerp(en.from.s, en.to.s, ks));
      const act = this.active.get(en.key);
      if (act) act.pose = { ...en.now };
    }

    const zc = (Z_FACADE + Z_CORRIDOR) / 2 + 0.6;
    this.lightLocalPos[0] = -this.width / 2;
    this.lightLocalPos[1] = CEIL_Y - 0.05;
    this.lightLocalPos[2] = zc;
    this.fillLocalPos[0] = -this.width / 2;
    this.fillLocalPos[1] = CEIL_Y - 0.05;
    this.fillLocalPos[2] = Z_FACADE - 1.4;
  }

  private settle(): void {
    for (const [key, en] of this.entries) {
      if (en.mode !== 'out') continue;
      this.active.delete(key);
    }
    for (const [key, en] of this.entries) {
      if (!key.endsWith('#in')) continue;
      const base = key.slice(0, -3);
      this.active.delete(key);
      this.active.set(base, { kind: en.kind, pose: { ...en.now } });
    }
    this.entries.clear();
  }

  update(dt: number): void {
    if (this.t >= 1) return;
    this.t = Math.min(1, this.t + dt / DUR);
    this.apply(this.t);
    if (this.t >= 1) this.settle();
  }

  setDoor(open: number): void {
    this.doorOpen = open;
    this.doorRad = Math.PI * 0.52 * smoothstep(open, 0, 1);
    mat4ComposeTRSY(DOOR.x1 - 0.02, 0, Z_CORRIDOR - 0.1, this.doorRad, 1, 1, 1, this.doorMatrix);
  }

  openCurtainsForExit(v: number): void {
    this.exitOpen = clamp(v, 0, 1);
  }

  setStreetView(on: boolean): void {
    this.streetView = on;
  }

  setFar(on: boolean): void {
    this.far = on;
  }

  cutawayFor(local: Vec3Like | null): void {
    const w = this.width;
    const outLeft = !!local && local.x < -w - 0.02;
    const outCorridor = !!local && local.z < Z_CORRIDOR - 0.02;
    const inBath = !!local && local.x < -w + BATH.w + 0.25 && local.z < Z_CORRIDOR + BATH.d + 0.25;
    this.cutaway = { outLeft, outCorridor, inBath };
  }

  get corridorWallVisible(): boolean {
    return !this.cutaway.outCorridor;
  }

  getCurtainState(tone: 'navy' | 'sage'): CurtainVisualState {
    const toneVal = this.curt.now[tone];
    const open = lerp(this.curt.now.open, 1, this.exitOpen);
    const panelScaleX = lerp(1, 0.2, clamp(open, 0, 1));
    return {
      visible: toneVal > 0.002,
      scaleX: this.curt.now.span / this.railBase,
      scaleY: Math.max(0.0001, toneVal),
      panelScaleX,
      panel1OffsetX: this.railBase - (this.railBase / 2) * panelScaleX,
    };
  }

  getActivePropTransform(poolKey: string): { visible: boolean; matrix: Float32Array } {
    const entry = this.active.get(poolKey);
    if (!entry) return { visible: false, matrix: mat4ComposeTRSY(0, 0, 0, 0, 1, 1, 1) };
    const hide = this.far || (this.streetView && entry.kind !== 'bed') || entry.pose.s < 0.001;
    const p = entry.pose;
    return {
      visible: !hide,
      matrix: mat4ComposeTRSY(p.x, p.y, p.z, p.rotY, p.s, p.s, p.s),
    };
  }

  isTagVisible(nodeTag: string): boolean {
    if (nodeTag === 'roomShell') return true;
    if (nodeTag === 'roomStreetHidden' || nodeTag.startsWith('roomFitting:')) {
      return !this.streetView && !this.far;
    }
    if (nodeTag.startsWith('roomScaled:')) {
      return nodeTag === 'roomScaled:bulk-corridor' || (!this.streetView && !this.far);
    }
    if (nodeTag === 'roomLeftWall') return true;
    if (nodeTag === 'roomLeftWallMesh') return !this.cutaway.outLeft;
    if (nodeTag === 'roomBath') return !(this.cutaway.inBath || this.cutaway.outLeft || this.cutaway.outCorridor) && !this.far;
    if (nodeTag === 'roomShowerBlue') {
      return !(this.cutaway.inBath || this.cutaway.outLeft || this.cutaway.outCorridor) && !this.far && this.current.shower === 'blue';
    }
    if (nodeTag === 'roomShowerWhite') {
      return !(this.cutaway.inBath || this.cutaway.outLeft || this.cutaway.outCorridor) && !this.far && this.current.shower === 'white';
    }
    if (nodeTag === 'roomCorridorWall' || nodeTag === 'roomDoor') return !this.cutaway.outCorridor;
    if (nodeTag === 'roomShutter') return this.shut.v > 0.002;
    if (nodeTag.startsWith('roomCurtainRail:navy') || nodeTag.startsWith('roomCurtainPanel:navy')) {
      return this.curt.now.navy > 0.002;
    }
    if (nodeTag.startsWith('roomCurtainRail:sage') || nodeTag.startsWith('roomCurtainPanel:sage')) {
      return this.curt.now.sage > 0.002;
    }
    return true;
  }

  bedCentre(): Vec3Like | null {
    let sx = 0, sy = 0, sz = 0, w = 0;
    for (const item of this.active.values()) {
      if (item.kind !== 'bed' || item.pose.s < 0.01) continue;
      // Approximate centre offset +0.95 m along bed local +X rotated by rotY, at y=0.35 m
      const cx = item.pose.x + Math.cos(item.pose.rotY) * 0.95 * item.pose.s;
      const cz = item.pose.z - Math.sin(item.pose.rotY) * 0.95 * item.pose.s;
      const world = transformPoint(this.roomWorldMatrix, cx, item.pose.y + 0.35 * item.pose.s, cz);
      sx += world.x * item.pose.s;
      sy += world.y * item.pose.s;
      sz += world.z * item.pose.s;
      w += item.pose.s;
    }
    if (w <= 0) return null;
    return { x: sx / w, y: sy / w, z: sz / w };
  }

  getDebugDoorOpen(): number {
    return this.doorOpen;
  }
}
