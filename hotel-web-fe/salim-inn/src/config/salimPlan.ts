import { DIM, FLOOR_Y } from './dimensions';

const S = DIM.salim;
const T = 0.2;
const BW = S.bayWidth;
const Y1 = FLOOR_Y.level1;
const GY = 0.6;
const FFW = DIM.fiveFootWay;
const CAN_Y = DIM.canopyHeight;
const CAN_TOP = 4.5;
const CAN_OUT = DIM.canopyProjection;
const GROUPS = S.windowGroups as unknown as [number, number][];

const XP = BW - T / 2;
const FLIGHT = { z0: -9.2, risers: 16, run: 0.27 };
const TOP_RISER = FLIGHT.z0 - (FLIGHT.risers - 1) * FLIGHT.run;

const STAIR = {
  door: { z0: -7.9, z1: -8.8, h: 2.1 },
  rise: (Y1 - GY) / 20,
  entry: { risers: 4, run: 0.28, z0: -7.65, z1: -8.95 },
  well: { x0: XP - 1.8, x1: XP - 0.56, z0: -7.8 },
  flight: FLIGHT,
  top: { z1: TOP_RISER - 1.4, door: { z0: TOP_RISER - 0.2, z1: TOP_RISER - 1.1 } },
  passage: { x0: XP - 0.36, x1: XP + 0.84 },
};

/** Interior plan shared with interior builders and runtime controllers (local frame). */
export const PLAN = {
  lobby: { x0: BW + T / 2, x1: 2 * BW - T / 2, z0: -11.6, z1: -FFW },
  door: { x0: S.entrance.x0, x1: S.entrance.x1, h: S.entrance.head },
  stair: STAIR,
  corridor: { z0: -9.2, z1: -7.6 },
  frontRoomDepth: 7.4,
  showcaseBay: 1,
  showcaseRight: BW + (GROUPS[0][1] + GROUPS[1][0]) / 2,
  showcaseDoor: { x0: BW + 2.2, x1: BW + 3.2 },
  reception: {
    x0: 2 * BW - T / 2 - 1.35,
    x1: 2 * BW - T / 2,
    z0: -FFW - 0.34,
    z1: -FFW - 0.34 - 2.35,
    soffit: 2.25,
  },
  counter: {
    x: 2 * BW - T / 2 - 1.35 + 0.325,
    z: -FFW - 0.34 - 2.35 / 2,
    length: 2.35,
    depth: 0.65,
    rotY: -Math.PI / 2,
  },
  windowSill: 0.95,
  windowHead: 2.3,
  lobbyCeiling: 2.95,
  floor: GY,
  canopy: { y: CAN_Y, top: CAN_TOP, out: CAN_OUT },
};

/** Configurator room window bounds (level 1, lobby bay, first group). */
export const SHOWCASE_WINDOW = {
  x0: BW + GROUPS[0][0],
  x1: BW + GROUPS[0][1],
  get centre() {
    return (this.x0 + this.x1) / 2;
  },
};
