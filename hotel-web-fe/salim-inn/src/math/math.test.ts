import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import {
  CentripetalCatmullRom3,
  mat4CameraWorld,
  mat4Invert,
  mat4Multiply,
  mat4PrincipalProjection,
  projectToNdc,
} from './math';

describe('zero-dep math parity with Three.js', () => {
  it('matches THREE.CatmullRomCurve3 centripetal points to < 1e-6', () => {
    const raw = [
      new THREE.Vector3(-120, 400, 300),
      new THREE.Vector3(20, 120, 80),
      new THREE.Vector3(54, 4.5, 11),
      new THREE.Vector3(56, 2.2, -5),
    ];
    const threeCurve = new THREE.CatmullRomCurve3(raw, false, 'centripetal');
    const liteCurve = new CentripetalCatmullRom3(raw.map((v) => ({ x: v.x, y: v.y, z: v.z })));
    const a = new THREE.Vector3();
    for (let i = 0; i <= 40; i++) {
      const t = i / 40;
      threeCurve.getPoint(t, a);
      const b = liteCurve.getPoint(t);
      expect(b.x).toBeCloseTo(a.x, 6);
      expect(b.y).toBeCloseTo(a.y, 6);
      expect(b.z).toBeCloseTo(a.z, 6);
    }
  });

  it('matches Three.js camera lookAt + roll + asymmetric view offset projection', () => {
    const cam = new THREE.PerspectiveCamera(50, 16 / 9, 0.25, 4200);
    const eye = new THREE.Vector3(48.2, 7.1, 14.4);
    const tgt = new THREE.Vector3(53.5, 2.8, -3.2);
    const rollDeg = 3.56;

    cam.position.copy(eye);
    cam.up.set(0, 1, 0);
    cam.lookAt(tgt);
    cam.rotateZ(THREE.MathUtils.degToRad(rollDeg));

    const W = 1280, H = 800;
    const cx = W * 0.62, cy = H * 0.44, k = H / (2 * Math.tan((52 * Math.PI) / 360));
    const hx = Math.max(cx, W - cx), hy = Math.max(cy, H - cy);
    cam.aspect = hx / hy;
    cam.fov = (2 * Math.atan(hy / k) * 180) / Math.PI;
    cam.setViewOffset(2 * hx, 2 * hy, hx - cx, hy - cy, W, H);
    cam.updateMatrixWorld(true);
    cam.updateProjectionMatrix();

    const mWorld = mat4CameraWorld(eye, tgt, (rollDeg * Math.PI) / 180);
    for (let i = 0; i < 16; i++) expect(mWorld[i]).toBeCloseTo(cam.matrixWorld.elements[i], 5);

    const mProjGL = mat4PrincipalProjection(cx, cy, k, W, H, 0.25, 4200, false);
    for (let i = 0; i < 16; i++) expect(mProjGL[i]).toBeCloseTo(cam.projectionMatrix.elements[i], 5);

    const mView = mat4Invert(mWorld);
    const vpGL = mat4Multiply(mProjGL, mView);
    const ndcGL = projectToNdc({ x: 52, y: 2.5, z: -2.1 }, vpGL);
    const tVec = new THREE.Vector3(52, 2.5, -2.1).project(cam);
    expect(ndcGL.x).toBeCloseTo(tVec.x, 5);
    expect(ndcGL.y).toBeCloseTo(tVec.y, 5);
    expect(ndcGL.z).toBeCloseTo(tVec.z, 5);

    const mProjGpu = mat4PrincipalProjection(cx, cy, k, W, H, 0.25, 4200, true);
    const vpGpu = mat4Multiply(mProjGpu, mView);
    const ndcGpu = projectToNdc({ x: 52, y: 2.5, z: -2.1 }, vpGpu);
    expect(ndcGpu.x).toBeCloseTo(ndcGL.x, 5);
    expect(ndcGpu.y).toBeCloseTo(ndcGL.y, 5);
    expect(ndcGpu.z).toBeGreaterThanOrEqual(0);
    expect(ndcGpu.z).toBeLessThanOrEqual(1);
  });
});
