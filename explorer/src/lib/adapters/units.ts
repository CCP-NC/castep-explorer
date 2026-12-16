// CODATA / CASTEP atomic-unit conversion factors.
export const BOHR_TO_ANG = 0.529177210903;
export const HARTREE_TO_EV = 27.211386245988;
export const HA_PER_BOHR_TO_EV_PER_ANG = HARTREE_TO_EV / BOHR_TO_ANG;
export const HA_PER_BOHR3_TO_GPA = 29421.02648438959;
export const CM1_TO_THZ = 0.0299792458;

export type Vec3 = [number, number, number];
export type Mat3 = [Vec3, Vec3, Vec3];

export function vec3Scale(v: Vec3, s: number): Vec3 {
  return [v[0] * s, v[1] * s, v[2] * s];
}

export function mat3Scale(m: Mat3, s: number): Mat3 {
  return [vec3Scale(m[0], s), vec3Scale(m[1], s), vec3Scale(m[2], s)];
}

export function vec3Norm(v: Vec3): number {
  return Math.hypot(v[0], v[1], v[2]);
}

export function mat3Det(m: Mat3): number {
  const [[a, b, c], [d, e, f], [g, h, i]] = m;
  return a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
}
