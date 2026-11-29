// The aircraft (and its wreckage): paint scheme, panel seams and rivets,
// weathering, the cockpit's instruments and radios, and the transparent pass
// (windows and the propeller blur). Every vertex carries its body-frame
// position at rest (L), so whatever is painted here stays put on moving parts.
// Material, pattern, light and instrument ids follow airframe.rs / cabin.rs.

// tear: up to two breaks through the body frame (plane normal, offset); dmg:
// the mode of each (see damage.rs), scrapes 0..1, raggedness of the edge (m);
// dmg2: oil film on the windshield, crack centre z and y, crack size.
struct Obj { model: mat4x4f, tint: vec4f, glow: vec4f, params: array<vec4f, 6>, tear: array<vec4f, 2>, dmg: vec4f, dmg2: vec4f };
@group(1) @binding(0) var<uniform> O: Obj;
@group(2) @binding(0) var<uniform> CS: Cascade;
// The glass pass only: the lit scene before the glass went on, and its depth.
@group(2) @binding(1) var t_scene: texture_2d<f32>;
@group(2) @binding(2) var t_gdepth: texture_depth_2d;

// params[0] airspeed kt, altitude ft, vertical speed fpm, heading deg
// params[1] pitch deg, bank deg, turn rate deg/s, slip
// params[2] rpm, manifold pressure, fuel left, fuel right (gal)
// params[3] oil temp F, oil pressure psi, EGT 0..1, amps
// params[4] suction, clock (s), gear position, flaps deg
// params[5] nav lights (on: 1000 + the compass card's heading), strobe flash, beacon flash, landing light
// The radios, GPS and counters read G.av (common.wgsl), which is per frame, not per piece.

const M_PAINT = 0u; const M_LIVERY = 1u; const M_ALU = 2u; const M_STEEL = 3u; const M_RUBBER = 4u;
const M_PLASTIC = 5u; const M_FABRIC = 6u; const M_GLASS = 7u; const M_LAMP = 8u; const M_GAUGE = 9u;
const M_BLACK = 10u; const M_EXHAUST = 11u; const M_SCREW = 12u; const M_PROP = 13u; const M_DISPLAY = 14u;
const M_SATIN = 15u; const M_PROPDISC = 16u; const M_LEGEND = 17u; const M_MOULD = 18u;
const P_FUSE = 1u; const P_WING = 2u; const P_CTRL = 3u; const P_COWL = 4u; const P_TAIL = 5u; const P_TREAD = 6u;
const P_LINING = 7u; const P_SEAT = 8u; const P_CARPET = 9u; const P_PANEL = 10u; const P_PLACARD = 11u; const P_KNURL = 12u;
const P_GRAIN = 13u;
// A legend's pattern is its ink: 20 white or black by the ground it is on, 21
// white, 22 black, 23 red, 24 green, 25 amber, 26 cyan; 27-29 lit green, amber, white;
// 30, 31 the course indicator's source annunciator, GPS and NAV, lit green by
// the source in use (G.av[17].w).
const P_INK = 20u;

const WHITE_PAINT = vec3f(0.80, 0.80, 0.78);
const NAVY = vec3f(0.010, 0.024, 0.075);
const ACCENT = vec3f(0.34, 0.018, 0.012);

struct VOut {
  @builtin(position) clip: vec4f,
  @location(0) P: vec3f,
  @location(1) N: vec3f,
  @location(2) col: vec4f,
  @location(3) uv: vec2f,
  @location(4) @interpolate(flat) mat: vec4f,
  @location(5) wear: f32,
  @location(6) L: vec3f,
  @location(7) Nl: vec3f,
};
struct GOut { @location(0) c: vec4f, @location(1) n: vec4f, @location(2) amb: f32 };
struct SOut { @builtin(position) clip: vec4f, @location(0) L: vec3f, @location(1) @interpolate(flat) mat: vec4f };

@vertex fn vs(@location(0) pos: vec3f, @location(1) nrm: vec3f, @location(2) col: vec4f, @location(3) uv: vec2f, @location(4) mat: vec4f) -> VOut {
  let P = (O.model * vec4f(pos, 1.0)).xyz;
  let N = (O.model * vec4f(nrm, 0.0)).xyz;
  return VOut(G.view_proj * vec4f(P, 1.0), P, N, col, uv, mat, mat.z, pos, nrm);
}
@vertex fn vs_shadow(@location(0) pos: vec3f, @location(4) mat: vec4f) -> SOut {
  return SOut(CS.vp * vec4f((O.model * vec4f(pos, 1.0)).xyz, 1.0), pos, mat);
}
@fragment fn fs_shadow(in: SOut) {
  // Sunlight comes in through the windows, the gear wells stay open, and
  // nothing is cast by what has been torn off.
  if (cut_here(in.L, u32(in.mat.y + 0.5)) || u32(in.mat.x + 0.5) == M_GLASS || u32(in.mat.x + 0.5) == M_PROPDISC || tear_d(in.L) > 0.0) { discard; }
}

// ---------------------------------------------------------------- helpers

fn sat(x: f32) -> f32 { return clamp(x, 0.0, 1.0); }
fn nz(p: vec3f) -> vec4f { return textureSampleLevel(t_noise, s_repeat, p, 0.0); }
fn seg_d(p: vec2f, a: vec2f, b: vec2f) -> f32 {
  let pa = p - a;
  let ba = b - a;
  let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-9), 0.0, 1.0);
  return length(pa - ba * h);
}
fn line(d: f32, w: f32) -> f32 { return exp(-d * d / (w * w)); }
fn rot2(p: vec2f, a: f32) -> vec2f { let c = cos(a); let s = sin(a); return vec2f(c * p.x - s * p.y, s * p.x + c * p.y); }
// A row of round-headed rivets along `along`, `across` from the row: 0..1 dome.
fn rivets(along: f32, across: f32, pitch: f32, r: f32) -> f32 {
  let a = (fract(along / pitch + 0.5) - 0.5) * pitch;
  return max(0.0, 1.0 - (a * a + across * across) / (r * r));
}

// Exact signed distance to a polygon of n <= 5 points (negative inside).
fn sd_poly(p: vec2f, vin: array<vec2f, 5>, n: i32) -> f32 {
  var v = vin;
  var d = dot(p - v[0], p - v[0]);
  var s = 1.0;
  var j = n - 1;
  for (var i = 0; i < n; i++) {
    let e = v[j] - v[i];
    let w = p - v[i];
    let b = w - e * clamp(dot(w, e) / dot(e, e), 0.0, 1.0);
    d = min(d, dot(b, b));
    let c1 = p.y >= v[i].y;
    let c2 = p.y < v[j].y;
    let c3 = e.x * w.y > e.y * w.x;
    if ((c1 && c2 && c3) || (!c1 && !c2 && !c3)) { s = -s; }
    j = i;
  }
  return s * sqrt(d);
}
fn quad(a: vec2f, b: vec2f, c: vec2f, d: vec2f) -> array<vec2f, 5> { return array<vec2f, 5>(a, b, c, d, a); }

// Window openings (negative inside); matches airframe::window.
fn window(p: vec3f) -> f32 {
  let zy = vec2f(p.z, p.y);
  var d = sd_poly(zy, array<vec2f, 5>(vec2f(-1.72, 0.31), vec2f(-1.52, 0.07), vec2f(-1.03, 0.64), vec2f(-1.0, 0.80), vec2f(-1.75, 0.80)), 5) + 0.01;
  if (abs(p.x) > 0.3 && p.y < 0.6) {
    d = min(d, sd_poly(zy, quad(vec2f(-1.36, 0.12), vec2f(-0.60, 0.12), vec2f(-0.60, 0.48), vec2f(-0.98, 0.48)), 4) - 0.04);
    d = min(d, sd_poly(zy, quad(vec2f(-0.42, 0.12), vec2f(0.62, 0.12), vec2f(0.42, 0.48), vec2f(-0.42, 0.48)), 4) - 0.04);
  }
  if (p.y > 0.35) {
    d = min(d, sd_poly(vec2f(p.z, p.x), quad(vec2f(0.84, -0.30), vec2f(1.48, -0.17), vec2f(1.48, 0.17), vec2f(0.84, 0.30)), 4) - 0.04);
  }
  return d;
}
// Landing gear wells (only the skin has them); matches airframe::well.
fn well(p: vec3f) -> f32 {
  var d = 1.0;
  if (p.y < -0.40) {
    d = min(d, sd_poly(vec2f(p.z, p.x), quad(vec2f(-3.0, -0.135), vec2f(-1.915, -0.135), vec2f(-1.915, 0.135), vec2f(-3.0, 0.135)), 4) + 0.005);
    let q = vec2f(p.z, abs(p.x));
    let trough = sd_poly(q, quad(vec2f(0.215, 0.37), vec2f(1.15, 0.183), vec2f(1.15, 0.427), vec2f(0.215, 0.55)), 4);
    let bay = sd_poly(q, array<vec2f, 5>(vec2f(1.14, 0.03), vec2f(1.545, 0.03), vec2f(1.545, 0.43), vec2f(1.27, 0.505), vec2f(1.14, 0.44)), 5);
    d = min(d, min(trough, bay) + 0.005);
  }
  return d;
}
fn cut_here(L: vec3f, pt: u32) -> bool {
  return (pt == P_FUSE || pt == P_COWL || pt == P_LINING) && (window(L) < 0.0 || (pt != P_LINING && well(L) < 0.0));
}
fn torn() -> bool { return O.dmg.x != 0.0 || O.dmg.y != 0.0; }
// Signed distance past the piece's break(s): positive where it has been torn
// away. The edge wanders by dmg.w, the same way on both sides of the break,
// so the stump and the part that left share one ragged line.
fn tear_d(L: vec3f) -> f32 {
  if (!torn()) { return -1e3; }
  let jag = O.dmg.w;
  // A few big jags, torn skin between them, and fine shredding along the edge.
  let n1 = (nz(L * 1.4).r - 0.5) * 1.6 + (nz(L * 4.5).b - 0.5) * 0.7;
  let n2 = nz(L * 16.0).g - 0.5;
  var s = -1e3;
  for (var i = 0; i < 2; i++) {
    let m = select(O.dmg.x, O.dmg.y, i == 1);
    if (m == 0.0) { continue; }
    let t = O.tear[i];
    var q = L;
    if (abs(m) > 1.5) { q.x = abs(q.x); }
    var v = dot(q, t.xyz) - t.w + n1 * jag + n2 * jag * 0.35;
    if (m < 0.0) { v = -v; }
    s = max(s, v);
  }
  return s;
}
// Cabin door outline in (z, y).
fn door(L: vec3f) -> f32 {
  return sd_poly(vec2f(L.z, L.y), array<vec2f, 5>(vec2f(-1.47, -0.42), vec2f(-0.47, -0.42), vec2f(-0.47, 0.59), vec2f(-0.99, 0.59), vec2f(-1.47, 0.03)), 5);
}
fn baggage_door(L: vec3f) -> f32 {
  let q = vec2f(L.z - 1.25, L.y + 0.14);
  let b = abs(q) - vec2f(0.20, 0.17) + 0.03;
  return length(max(b, vec2f(0.0))) + min(max(b.x, b.y), 0.0) - 0.03;
}

// ---------------------------------------------------------------- lettering

// The stroke font (glyphs.rs): GSEG holds every glyph's segments, a byte to a
// coordinate, GSTART where each glyph's begin. A string is a Str: six bits a
// glyph, five to a word, and its length. The S(...) and G(...) in this file
// are written out by glyphs::expand before it is compiled, and LEGA / LEGB
// are the two lines of each printed legend in the cockpit.
// @FONT
fn seg_of(w: u32) -> vec4f {
  return vec4f(f32(w & 255u) * 0.01 - 0.5, f32((w >> 8u) & 255u) * 0.0125 - 0.5, f32((w >> 16u) & 255u) * 0.01 - 0.5, f32(w >> 24u) * 0.0125 - 0.5);
}
fn glyph_d(g: u32, p: vec2f) -> f32 {
  var d = 1e3;
  let e = GSTART[g + 1u];
  for (var i = GSTART[g]; i < e; i++) {
    let q = seg_of(GSEG[i]);
    d = min(d, seg_d(p, q.xy, q.zw));
  }
  return d;
}
fn glyph_of(s: Str, k: u32) -> u32 { return (s.c[k / 5u] >> (6u * (k % 5u))) & 63u; }
// Ink of a string at p in glyph units (glyphs 1 wide, 2 tall, set 1.45 apart):
// only the one glyph under p is looked at.
fn text(p: vec2f, s: Str, stroke: f32, aa: f32) -> f32 {
  if (p.y < -0.6 || p.y > 2.6 || p.x < -0.6) { return 0.0; }
  let k = i32(floor((p.x + 0.225) / 1.45));
  if (k < 0 || k >= i32(s.n)) { return 0.0; }
  let g = glyph_of(s, u32(k));
  if (g == G(' ')) { return 0.0; }
  let d = glyph_d(g, vec2f(p.x - f32(k) * 1.45, p.y));
  return 1.0 - smoothstep(stroke - aa, stroke + aa, d);
}
const NOSTR = Str(vec4u(0u), 0u);
fn pick(f: Str, t: Str, c: bool) -> Str { if (c) { return t; } return f; }
fn str_put(s: Str, g: u32) -> Str {
  var r = s;
  if (r.n < 20u) {
    r.c[r.n / 5u] = r.c[r.n / 5u] | (g << (6u * (r.n % 5u)));
    r.n = r.n + 1u;
  }
  return r;
}
// v in decimal on the end of s, at least `digits` long (zero-padded).
fn str_num(s: Str, v: u32, digits: u32) -> Str {
  var n = 1u;
  var p = 1u;
  loop {
    if (n >= 9u || (p * 10u > v && n >= digits)) { break; }
    p = p * 10u;
    n = n + 1u;
  }
  var r = s;
  for (var i = 0u; i < n; i++) {
    r = str_put(r, (v / p) % 10u);
    p = max(p / 10u, 1u);
  }
  return r;
}
fn num_str(v: u32) -> Str { return str_num(NOSTR, v, 1u); }
// A frequency in MHz with `dec` decimals: 118.300, 117.95.
fn freq_str(f: f32, dec: u32) -> Str {
  let k = select(100u, 1000u, dec == 3u);
  let v = u32(round(f * f32(k)));
  return str_num(str_put(str_num(NOSTR, v / k, 3u), G('.')), v % k, dec);
}
// An identifier packed as avionics.rs packs it: up to four glyphs (index + 1), six bits each.
fn ident_str(v: f32) -> Str {
  let u = u32(max(v, 0.0));
  var s = NOSTR;
  for (var k = 0u; k < 4u; k++) {
    let g = (u >> (6u * k)) & 63u;
    if (g == 0u) { break; }
    s = str_put(s, g - 1u);
  }
  return s;
}
// A string set at o: `align` 0 puts its left end there, 0.5 its middle, 1 its
// right end; o is its middle top to bottom. Glyphs h tall, strokes w (glyph units).
fn lettering(p: vec2f, o: vec2f, s: Str, h: f32, align: f32, w: f32, aa: f32) -> f32 {
  let k = h * 0.5;
  let wd = (f32(s.n) * 1.45 - 0.45) * k;
  return text((p - o + vec2f(wd * align, h * 0.5)) / k, s, w, aa / k + 0.02);
}
fn label(p: vec2f, c: vec2f, s: Str, h: f32, aa: f32) -> f32 { return lettering(p, c, s, h, 0.5, 0.17, aa); }

// A printed legend (glyphs.rs LEGENDS) fitted to its quad: uv -1..1 across a
// quad `aspect` times as wide as it is tall; one line, or two.
fn legend(id: u32, uv: vec2f, aspect: f32, px: f32) -> f32 {
  let a = LEGA[id];
  let b = LEGB[id];
  let p = vec2f(uv.x * aspect, uv.y);
  if (b.n == 0u) {
    let h = min(1.2, 3.5 * aspect / max(f32(a.n) * 1.45 - 0.45, 0.5));
    return lettering(p, vec2f(0.0), a, h, 0.5, 0.15, px);
  }
  let h = min(0.8, 3.5 * aspect / max(f32(max(a.n, b.n)) * 1.45 - 0.45, 0.5));
  let y = h * 0.66;
  return max(lettering(p, vec2f(0.0, y), a, h, 0.5, 0.15, px), lettering(p, vec2f(0.0, -y), b, h, 0.5, 0.15, px));
}

// ---------------------------------------------------------------- paint scheme

fn livery(L: vec3f, aa: f32) -> vec3f {
  var c = WHITE_PAINT;
  let ax = abs(L.x);
  let fin = ax < 0.15 && L.y > 0.33 && L.z > 2.8;
  // Cheat line along the fuselage, sweeping up the tail cone.
  if (!fin && ax < 0.62 && L.y < 0.62 && L.z > -3.16 && L.z < 4.7) {
    let zz = max(L.z - 1.0, 0.0);
    let yc = -0.18 + zz * zz * 0.045;
    let dy = L.y - yc;
    let taper = smoothstep(-3.16, -2.85, L.z);
    let hw = 0.065 * taper;
    let navy = smoothstep(hw + aa, hw - aa, abs(dy));
    let red = smoothstep(0.009 * taper + aa, 0.009 * taper - aa, abs(dy - 0.095 * taper));
    c = mix(c, NAVY, navy);
    c = mix(c, ACCENT, red);
  }
  if (fin) {
    let band = smoothstep(aa, -aa, abs(L.y - 1.09) - 0.07);
    let pin = smoothstep(aa, -aa, abs(L.y - 1.205) - 0.014);
    c = mix(c, NAVY, max(band, smoothstep(1.69 - aa, 1.69 + aa, L.y)));
    c = mix(c, ACCENT, pin);
  }
  // Wing and stabiliser tips, spinner.
  if (ax > 5.26 && L.y > 0.5) { c = NAVY; }
  if (ax > 1.53 && L.z > 3.3 && L.y > -0.1 && L.y < 0.3) { c = NAVY; }
  if (L.z < -3.178) { c = NAVY; }
  // Registration on both sides of the tail cone, reading nose-to-tail on the
  // left and tail-to-nose on the right as painted.
  if (ax > 0.1 && L.z > 1.6 && L.z < 3.0 && L.y > 0.0 && L.y < 0.3) {
    let tx = (2.25 - L.z) * sign(L.x) + 0.44;
    let ink = text(vec2f(tx, L.y - 0.045) / 0.09, S("N4196S"), 0.13, aa / 0.09 + 0.01);
    c = mix(c, NAVY, ink);
  }
  return c;
}

// Grime, exhaust soot, oil and fuel stains, fading: everything a few hundred
// hours of flying leaves on the paint. Returns (colour, extra roughness).
fn weather(L: vec3f, N: vec3f, base: vec3f) -> vec4f {
  var c = base;
  let n = nz(L * 0.35);
  let belly = sat(-N.y * 1.5 + 0.2);
  c *= 1.0 - (0.03 + 0.07 * belly) * n.g;
  // Soot from the exhaust stack streaking back along the belly.
  let d = L.z + 2.1;
  if (d > 0.0 && L.y < -0.2) {
    let cx = 0.335 - min(d, 1.8) * 0.12;
    let spread = 0.05 + d * 0.07;
    let streak = nz(vec3f(L.x * 7.0, L.y * 7.0, L.z * 0.35)).r;
    let soot = exp(-pow((L.x - cx) / spread, 2.0)) * exp(-d / 1.6) * sat(belly * 1.5) * (0.55 + 0.6 * streak);
    c = mix(c, vec3f(0.035, 0.03, 0.026), sat(soot * 1.2));
  }
  // Oil mist from the breather along the belly centreline.
  if (L.y < -0.45 && L.z > -2.2 && L.z < 1.5) {
    let oil = exp(-L.x * L.x / 0.03) * exp(-(L.z + 2.1) / 1.4) * (0.4 + 0.6 * nz(vec3f(L.x * 5.0, 0.0, L.z * 0.5)).b);
    c = mix(c, c * vec3f(0.62, 0.52, 0.36), sat(oil * 0.6));
  }
  // Blue streaks of spilt avgas behind the fuel caps.
  if (L.y > 0.6 && abs(abs(L.x) - 1.55) < 0.12 && L.z > -0.5 && L.z < 0.3) {
    let f = exp(-pow((abs(L.x) - 1.55) / 0.035, 2.0)) * smoothstep(-0.47, -0.42, L.z) * exp(-(L.z + 0.42) / 0.25) * nz(vec3f(L.x * 18.0, 0.0, L.z * 2.0)).r;
    c = mix(c, c * vec3f(0.72, 0.84, 1.0), sat(f * 1.6));
  }
  return vec4f(c, 0.08 * belly * n.b);
}

// ---------------------------------------------------------------- surface relief

fn chord_at(s: f32) -> f32 { return select(1.65 - 0.5 * (s - 2.55) / 2.95, 1.65, s <= 2.55); }

// Height (m), seam dirt, rivet coverage, for the surface pattern.
fn relief(pt: u32, uv: vec2f, L: vec3f, Nl: vec3f, px: f32, wear: f32) -> vec3f {
  var h = 0.0;
  var dirt = 0.0;
  var rv = 0.0;
  let gw = max(0.0007, px * 0.9);
  let ga = 0.00045 * min(1.0, 0.0012 / gw);
  let rr = 0.0024;
  let rf = 1.0 - smoothstep(rr * 0.5, rr * 1.6, px);
  switch pt {
    case 1u: { // fuselage
      let z = uv.x;
      let s = abs(uv.y);
      var st = array<f32, 8>(-1.98, 0.92, 1.52, 2.12, 2.72, 3.32, 3.92, 4.40);
      for (var i = 0; i < 8; i++) {
        let dz = z - st[i];
        if (abs(dz) < 0.04) {
          h -= ga * line(dz, gw);
          dirt += line(dz, gw * 2.5);
          rv = max(rv, rivets(s, abs(abs(dz) - 0.012), 0.027, rr) * rf);
        }
      }
      if (L.y < -0.4 && z > -1.9 && z < 0.9) {
        for (var i = 0; i < 3; i++) {
          let dz = z - (-1.25 + f32(i) * 0.75);
          h -= ga * line(dz, gw);
          dirt += line(dz, gw * 2.5);
          rv = max(rv, rivets(s, abs(abs(dz) - 0.012), 0.027, rr) * rf);
        }
      }
      if (z > 0.92) {
        for (var i = 0; i < 2; i++) {
          let ds = s - select(1.25, 0.6, i == 0);
          h -= ga * line(ds, gw);
          dirt += line(ds, gw * 2.0);
          rv = max(rv, rivets(z, abs(ds - 0.011), 0.027, rr) * rf);
        }
        // Single rows of rivets on the stringers between the laps.
        let k = (fract(s / 0.21) - 0.5) * 0.21;
        rv = max(rv, rivets(z, k, 0.04, rr * 0.9) * rf * 0.8);
      }
      if (abs(L.x) > 0.35) {
        let dd = door(L);
        h -= ga * 1.8 * line(dd, gw * 1.3);
        dirt += line(dd, gw * 3.0);
        if (L.x < 0.0) {
          let bd = baggage_door(L);
          h -= ga * 1.6 * line(bd, gw * 1.2);
          dirt += line(bd, gw * 2.5);
        }
      }
      h += rv * 0.0006;
    }
    case 2u, 5u: { // wing, tail surfaces
      let s = abs(uv.x);
      let av = abs(uv.y);
      let tail = pt == 5u;
      let c = select(chord_at(s), 1.0, tail);
      let xc = av / c;
      let rib_p = select(0.305, 0.21, tail);
      let rib0 = select(0.62, 0.15, tail);
      if (s > rib0 && s < select(5.24, 1.6, tail)) {
        let d = (fract((s - rib0) / rib_p + 0.5) - 0.5) * rib_p;
        rv = max(rv, rivets(av, d, 0.03, rr) * rf);
      }
      let spar = select(0.25 * c, 0.20, tail);
      rv = max(rv, rivets(s, av - spar, 0.03, rr) * rf);
      if (!tail) {
        rv = max(rv, rivets(s, av - 0.66 * c, 0.03, rr) * rf);
        let le = av - 0.13 * c;
        h -= ga * line(le, gw);
        dirt += line(le, gw * 2.0);
        rv = max(rv, rivets(s, abs(le + 0.012), 0.025, rr) * rf);
        for (var i = 0; i < 3; i++) {
          let ds = s - select(select(5.28, 3.9, i == 1), 2.55, i == 0);
          h -= ga * line(ds, gw);
          dirt += line(ds, gw * 2.0);
          if (i < 2) { rv = max(rv, rivets(av, abs(ds) - 0.012, 0.027, rr) * rf); }
        }
      }
      h += rv * 0.0006;
    }
    case 3u: { // control surfaces: stiffening beads across the span
      let d = (fract(abs(uv.x) / 0.075) - 0.5) * 0.075;
      h += 0.0009 * line(d, max(0.0045, px));
      dirt += 0.3 * line(abs(d) - 0.007, gw * 2.0);
    }
    case 4u: { // cowling
      let lines = array<f32, 2>(L.z + 2.975, L.y + 0.085);
      for (var i = 0; i < 2; i++) {
        let d = lines[i];
        h -= ga * 1.4 * line(d, gw);
        dirt += line(d, gw * 2.5);
      }
      if (L.y > 0.15) {
        let q = vec2f(L.z + 2.36, L.x);
        let b = abs(q) - vec2f(0.12, 0.10);
        let od = length(max(b, vec2f(0.0))) + min(max(b.x, b.y), 0.0);
        h -= ga * 1.5 * line(od, gw);
        dirt += line(od, gw * 2.0);
      }
    }
    case 7u: { // cabin lining: door gaps, headliner seams, grain
      if (abs(L.x) > 0.35) {
        let dd = door(L);
        h -= 0.0015 * line(dd, max(0.0015, px));
        dirt += line(dd, max(0.003, px * 2.0));
      }
      if (L.y > 0.46) {
        let d = (fract((L.z + 0.6) / 0.42) - 0.5) * 0.42;
        h -= 0.001 * line(d, max(0.004, px));
        dirt += 0.5 * line(d, 0.006);
      }
      h += 0.00015 * nz(L * 40.0).r * (1.0 - smoothstep(0.0005, 0.002, px));
    }
    case 8u: { // pleated upholstery
      if (abs(Nl.x) < 0.7) {
        let t = fract(L.x / 0.065 + 0.5) * 2.0 - 1.0;
        h += 0.004 * sqrt(max(1.0 - t * t, 0.0));
        dirt += smoothstep(0.85, 1.0, abs(t));
      }
      h += 0.0004 * nz(L * 60.0).g * (1.0 - smoothstep(0.0005, 0.002, px));
    }
    case 9u: { h += 0.0015 * nz(L * 45.0).r * (1.0 - smoothstep(0.001, 0.004, px)); }
    case 10u: { h += 0.0002 * nz(L * 160.0).r * (1.0 - smoothstep(0.0003, 0.0012, px)); }
    case 12u: { h += 0.00025 * sin((L.x + L.y * 1.3 + L.z * 0.7) * 2600.0) * (1.0 - smoothstep(0.0002, 0.0008, px)); }
    case 13u: { // moulded pebble grain, worn smooth where hands go (wear)
      let g = nz(L * 520.0);
      let pebble = smoothstep(0.3, 0.75, g.r) * 0.7 + 0.3 * g.b;
      h += 0.00009 * pebble * (1.0 - 0.8 * sat(wear)) * (1.0 - smoothstep(0.00015, 0.0007, px));
      dirt += 0.25 * (1.0 - pebble) * (1.0 - sat(wear));
    }
    case 6u: { // tyre tread: circumferential grooves
      var c = vec3f(sign(L.x) * 1.25, -1.31, 0.30);
      var r = 0.19;
      var g = vec2f(0.022, 0.048);
      if (L.z < -1.0) { c = vec3f(0.0, -1.335, -2.87); r = 0.165; g = vec2f(0.018, 0.038); }
      let ax = abs(L.x - c.x);
      let rad = length(L.yz - c.yz);
      if (rad > r * 0.9) {
        let gd = min(abs(ax - g.x), abs(ax - g.y));
        h -= 0.002 * line(gd, max(0.003, px));
        dirt += line(gd, max(0.004, px));
      }
    }
    default: {}
  }
  // Fine seams fade with distance rather than widen into dark bands.
  return vec3f(h, sat(dirt) * min(1.0, 0.0022 / gw), rv);
}

// ---------------------------------------------------------------- instruments
// Each instrument only sets up what is on its face below; the graduations,
// arcs, pointers and lettering are then drawn once, so the shader stays small.

fn ang_of(uv: vec2f) -> f32 { return atan2(uv.x, uv.y); }
fn unwrap(th: f32, a0: f32) -> f32 { return a0 + fract((th - a0) / 6.2831853) * 6.2831853; }
fn wrapa(a: f32) -> f32 { return a - round(a / 6.2831853) * 6.2831853; }
// Graduations: n intervals between angles a0 and a1, every `per`th long.
fn ticks(uv: vec2f, a0: f32, a1: f32, n: f32, per: f32, px: f32) -> f32 {
  let r = length(uv);
  let th = unwrap(ang_of(uv), min(a0, a1) - 0.05);
  let k = clamp(round((th - a0) / (a1 - a0) * n), 0.0, n);
  let ak = a0 + (a1 - a0) * k / n;
  let major = abs(k - round(k / per) * per) < 0.5;
  let len = select(0.085, 0.17, major);
  let w = select(0.011, 0.022, major);
  let d = abs(wrapa(th - ak)) * r;
  let inr = smoothstep(0.95 - len - px, 0.95 - len + px, r) * smoothstep(0.95 + px, 0.95 - px, r);
  return inr * (1.0 - smoothstep(w - px, w + px, d));
}
fn arc(uv: vec2f, a0: f32, a1: f32, r0: f32, r1: f32, px: f32) -> f32 {
  let r = length(uv);
  let th = unwrap(ang_of(uv), a0 - 0.3);
  let inside = step(a0, th) * step(th, a1);
  return inside * smoothstep(r0 - px, r0 + px, r) * smoothstep(r1 + px, r1 - px, r);
}
fn needle(uv: vec2f, a: f32, len: f32, w: f32, tail: f32, px: f32) -> f32 {
  let d = vec2f(sin(a), cos(a));
  let t = clamp(dot(uv, d), -tail, len);
  let r = w * mix(1.0, 0.3, sat(t / len));
  return 1.0 - smoothstep(-px, px, length(uv - d * t) - r);
}
// Pointers of other shapes: 1 long and thin with an arrow head (the
// altimeter's hundreds), 2 short and broad (thousands), 3 a fine line out to a
// triangle near the rim (ten thousands).
fn pointer(uv: vec2f, a: f32, len: f32, w: f32, tail: f32, kind: f32, px: f32) -> f32 {
  if (kind < 0.5) { return needle(uv, a, len, w, tail, px); }
  let d = vec2f(sin(a), cos(a));
  let along = dot(uv, d);
  let across = abs(uv.x * d.y - uv.y * d.x);
  var hw = w;
  if (kind < 1.5) {
    hw = select(w, w * 2.8 * (len - along) / (len * 0.16), along > len * 0.84);
  } else if (kind < 2.5) {
    hw = select(w, w * (len - along) / (len * 0.3) + w * 0.25, along > len * 0.7);
  } else {
    hw = select(w, w * 5.0 * (len - along) / (len * 0.2), along > len * 0.8);
  }
  let inside = smoothstep(-tail - px, -tail + px, along) * smoothstep(len + px, len - px, along);
  return inside * (1.0 - smoothstep(-px, px, across - max(hw, 0.0)));
}
fn dial(v: f32, vmin: f32, vmax: f32, a0: f32, a1: f32) -> f32 { return a0 + sat((v - vmin) / (vmax - vmin)) * (a1 - a0); }
fn rad(d: f32) -> f32 { return d * 0.017453293; }
// Compass card lettering: N, 3, 6, E, 12 ... for card index 0..11.
fn card_code(k: i32) -> Str {
  let ki = u32((k % 12 + 12) % 12);
  if (ki == 0u) { return S("N"); }
  if (ki == 3u) { return S("E"); }
  if (ki == 6u) { return S("S"); }
  if (ki == 9u) { return S("W"); }
  return num_str(ki * 3u);
}
// A mechanical counter seen through its window: `n` drums, the last tenths
// (black on white, the others white on black), each turning on to its next
// digit as the one after it rolls past 9. q from the window's middle, h a
// digit's height. Returns rgb, and 1 inside the window.
fn drums(q: vec2f, v: f32, n: i32, h: f32, px: f32) -> vec4f {
  let cw = h * 0.74;
  let half = vec2f(cw * f32(n) * 0.5, h * 0.62);
  if (abs(q.x) > half.x || abs(q.y) > half.y) { return vec4f(0.0); }
  let k = clamp(i32(floor((q.x + half.x) / cw)), 0, n - 1);
  let u = max(v, 0.0) / pow(10.0, f32(n - 2 - k));
  var pos = u - floor(u / 10.0) * 10.0;
  if (k < n - 1) { pos = floor(pos) + sat((u * 10.0 - floor(u) * 10.0) - 9.0); }
  let d0 = floor(pos);
  let f = pos - d0;
  let lp = vec2f(q.x - (-half.x + (f32(k) + 0.5) * cw), q.y);
  let gs = h * 0.36;
  let aa = px / gs + 0.03;
  let p0 = (lp - vec2f(0.0, f * h)) / gs + vec2f(0.5, 1.0);
  let p1 = (lp - vec2f(0.0, (f - 1.0) * h)) / gs + vec2f(0.5, 1.0);
  let ink = max(1.0 - smoothstep(0.2 - aa, 0.2 + aa, glyph_d(u32(d0) % 10u, p0)), 1.0 - smoothstep(0.2 - aa, 0.2 + aa, glyph_d(u32(d0 + 1.0) % 10u, p1)));
  let tenth = k == n - 1;
  var c = select(mix(vec3f(0.015), vec3f(0.85), ink), mix(vec3f(0.8, 0.79, 0.75), vec3f(0.01), ink), tenth);
  // The drums are round: darker toward the top and bottom of the window, and dark between them.
  c *= 1.0 - 0.75 * pow(abs(q.y) / half.y, 2.0);
  let gap = abs(fract((q.x + half.x) / cw + 0.5) - 0.5) * cw;
  c *= smoothstep(cw * 0.04, cw * 0.09, gap);
  return vec4f(c, 1.0);
}

// The face of an instrument: rgb albedo, a = how much of it is luminous paint.
fn gauge(id: u32, uv: vec2f, px: f32) -> vec4f {
  let P0 = O.params[0];
  let P1 = O.params[1];
  let P2 = O.params[2];
  let P3 = O.params[3];
  let P4 = O.params[4];
  let r = length(uv);
  var bg = vec3f(0.012, 0.012, 0.013);
  var ink = 0.0;
  var col = vec3f(0.0);
  var cov = 0.0;
  var ndl = 0.0;
  // Dial: angles, value range, graduations (from tick_from if given).
  var a0 = 0.0; var a1 = 0.0; var vmin = 0.0; var vmax = 1.0; var tn = 0.0; var tper = 1.0; var tick_from = -1e9;
  var q = uv;                       // where the dial is drawn (small gauges sit low)
  // Numbers round the dial: count, first value, step, divisor, radius, height.
  var ln = 0.0; var lfirst = 0.0; var lstep = 1.0; var ldiv = 1.0; var lr = 0.6; var lh = 0.15;
  // Coloured arcs (value from, to, radii; colour) and up to two red lines.
  var arcs: array<vec4f, 3>;
  var arc_col: array<vec3f, 3>;
  var redline = -1e9;
  var redline2 = -1e9;
  // Pointers: angle, length, width, tail; and their shapes.
  var nd: array<vec4f, 3>;
  var nk: array<f32, 3>;
  var nn = 0;
  // Fixed legends on the face (centre, height), and one more in a frame of its own.
  var lab: array<Str, 7>;
  var lab_c: array<vec2f, 7>;
  var lab_h: array<f32, 7>;
  var nl = 0;
  var tp = uv; var tc = vec2f(9.0); var ts = NOSTR; var th = 0.1;
  var hub = true;
  var lum = 1.0;
  let green = vec3f(0.05, 0.4, 0.08);
  let yellow = vec3f(0.6, 0.45, 0.02);
  let red = vec3f(0.6, 0.02, 0.01);
  let orange = vec3f(0.75, 0.33, 0.02);
  switch id {
    case 0u: { // airspeed, knots
      a0 = 0.0; a1 = rad(330.0); vmax = 200.0; tn = 32.0; tper = 2.0; tick_from = 40.0;
      ln = 9.0; lfirst = 40.0; lstep = 20.0; lr = 0.61; lh = 0.14;
      // The 172RG's markings (POH fig. 2-2, indicated): white 42-100 (Vso to
      // full-flap Vfe), green 50-145 (Vs1 to Vno), yellow up to the red line at 164 (Vne).
      arcs[0] = vec4f(50.0, 145.0, 0.86, 0.95); arc_col[0] = green;
      arcs[1] = vec4f(145.0, 164.0, 0.86, 0.95); arc_col[1] = yellow;
      arcs[2] = vec4f(42.0, 100.0, 0.78, 0.85); arc_col[2] = vec3f(0.62);
      redline = 164.0;
      nd[0] = vec4f(dial(P0.x, 0.0, 200.0, a0, a1), 0.86, 0.035, 0.18); nn = 1;
      lab[0] = S("KNOTS"); lab_c[0] = vec2f(0.0, 0.3); lab_h[0] = 0.085;
      lab[1] = S("AIRSPEED"); lab_c[1] = vec2f(0.0, -0.3); lab_h[1] = 0.07;
      nl = 2;
    }
    case 2u: { // altimeter: hundreds, thousands, ten thousands, pressure window, low-altitude flag
      a0 = 0.0; a1 = rad(360.0); vmax = 10.0; tn = 50.0; tper = 5.0;
      ln = 10.0; lfirst = 0.0; lstep = 1.0; lr = 0.66; lh = 0.17;
      let alt = P0.y;
      nd[0] = vec4f(fract(alt / 1000.0) * 6.2831853, 0.84, 0.022, 0.18); nk[0] = 1.0;
      nd[1] = vec4f(fract(alt / 10000.0) * 6.2831853, 0.52, 0.055, 0.1); nk[1] = 2.0;
      nd[2] = vec4f(fract(alt / 100000.0) * 6.2831853, 0.95, 0.008, 0.0); nk[2] = 3.0;
      nn = 3;
      let kb = abs(uv - vec2f(0.53, 0.0)) - vec2f(0.19, 0.075);
      if (max(kb.x, kb.y) < 0.0) { bg = vec3f(0.0); ln = 0.0; tn = 0.0; }
      tc = vec2f(0.53, 0.0); ts = S("29.92"); th = 0.085;
      // The striped flag shows below 10,000 ft and is covered by 15,000.
      let fb = abs(uv - vec2f(0.0, -0.47)) - vec2f(0.12, 0.045);
      if (max(fb.x, fb.y) < 0.0) {
        ln = 0.0; tn = 0.0;
        let x0 = -0.12 + 0.24 * sat((15000.0 - alt) / 5000.0);
        let stripe = step(0.5, fract((uv.x - uv.y) * 8.0));
        bg = select(vec3f(0.0), mix(vec3f(0.8), vec3f(0.015), stripe), uv.x < x0);
      }
      lab[0] = S("ALT"); lab_c[0] = vec2f(0.0, 0.33); lab_h[0] = 0.1;
      lab[1] = S("100 FEET"); lab_c[1] = vec2f(0.0, 0.21); lab_h[1] = 0.06;
      lab[2] = S("MB"); lab_c[2] = vec2f(0.53, -0.13); lab_h[2] = 0.05;
      lab[3] = S("IN HG"); lab_c[3] = vec2f(0.53, 0.13); lab_h[3] = 0.05;
      nl = 4;
    }
    case 5u: { // vertical speed: 0 at nine o'clock, up clockwise
      a0 = rad(-260.0); a1 = rad(80.0); vmin = -2000.0; vmax = 2000.0; tn = 40.0; tper = 5.0;
      ln = 9.0; lfirst = -2000.0; lstep = 500.0; ldiv = 100.0;
      nd[0] = vec4f(dial(P0.z, vmin, vmax, a0, a1), 0.86, 0.035, 0.18); nn = 1;
      lab[0] = S("UP"); lab_c[0] = vec2f(-0.4, 0.18); lab_h[0] = 0.09;
      lab[1] = S("DN"); lab_c[1] = vec2f(-0.4, -0.18); lab_h[1] = 0.09;
      lab[2] = S("VERTICAL SPEED"); lab_c[2] = vec2f(0.1, 0.3); lab_h[2] = 0.055;
      lab[3] = S("100 FEET PER MIN"); lab_c[3] = vec2f(0.1, -0.3); lab_h[3] = 0.05;
      nl = 4;
    }
    case 6u: { // tachometer with its hour meter
      a0 = rad(-135.0); a1 = rad(135.0); vmax = 3500.0; tn = 35.0; tper = 5.0;
      ln = 8.0; lfirst = 0.0; lstep = 500.0; ldiv = 100.0;
      // Green 2100-2700 on the outer arc (7500 ft and above), 2100-2500 inner (below).
      arcs[0] = vec4f(2100.0, 2700.0, 0.9, 0.96); arc_col[0] = green;
      arcs[1] = vec4f(2100.0, 2500.0, 0.82, 0.88); arc_col[1] = green;
      redline = 2700.0;
      nd[0] = vec4f(dial(P2.x, 0.0, vmax, a0, a1), 0.86, 0.035, 0.18); nn = 1;
      let dr = drums(uv - vec2f(0.0, -0.45), G.av[6].z, 5, 0.12, px);
      if (dr.a > 0.0) { bg = dr.rgb; tn = 0.0; ln = 0.0; }
      lab[0] = S("RPM"); lab_c[0] = vec2f(0.0, 0.32); lab_h[0] = 0.09;
      lab[1] = S("×100"); lab_c[1] = vec2f(0.0, 0.2); lab_h[1] = 0.065;
      lab[2] = S("HOURS"); lab_c[2] = vec2f(0.0, -0.6); lab_h[2] = 0.05;
      nl = 3;
    }
    case 7u: { // manifold pressure, with the fuel pressure on its own scale down the right
      a0 = rad(-150.0); a1 = rad(30.0); vmin = 10.0; vmax = 35.0; tn = 25.0; tper = 5.0;
      ln = 6.0; lfirst = 10.0; lstep = 5.0; lh = 0.13; lr = 0.62;
      arcs[0] = vec4f(15.0, 25.0, 0.86, 0.95); arc_col[0] = green;
      nd[0] = vec4f(dial(P2.y, vmin, vmax, a0, a1), 0.86, 0.04, 0.18); nn = 1;
      // 0-10 psi; red lines at 0.5 and 8, green between (POH fig. 2-3). The
      // engine-driven pump gives a few psi once it turns (the boost pump is off).
      let fa0 = rad(165.0); let fa1 = rad(75.0);
      let fp = select(0.0, 3.2 + 1.6 * sat(P2.x / 2700.0), P2.x > 400.0);
      let fq = vec2f(-uv.x, uv.y);   // the scale runs the other way
      ink = max(ink, ticks(fq, -fa0, -fa1, 10.0, 5.0, px));
      let gfp = arc(fq, -dial(8.0, 0.0, 10.0, fa0, fa1), -dial(0.5, 0.0, 10.0, fa0, fa1), 0.86, 0.95, px);
      let rfp = max(arc(fq, -dial(0.5, 0.0, 10.0, fa0, fa1) - 0.012, -dial(0.5, 0.0, 10.0, fa0, fa1) + 0.012, 0.78, 0.97, px), arc(fq, -dial(8.0, 0.0, 10.0, fa0, fa1) - 0.012, -dial(8.0, 0.0, 10.0, fa0, fa1) + 0.012, 0.78, 0.97, px));
      col += green * gfp + red * rfp;
      cov = max(cov, max(gfp, rfp));
      nd[1] = vec4f(dial(fp, 0.0, 10.0, fa0, fa1), 0.86, 0.03, 0.0); nn = 2;
      lab[0] = S("MAN PRESS"); lab_c[0] = vec2f(-0.08, 0.3); lab_h[0] = 0.07;
      lab[1] = S("IN HG"); lab_c[1] = vec2f(-0.08, 0.19); lab_h[1] = 0.06;
      lab[2] = S("FUEL"); lab_c[2] = vec2f(0.12, -0.3); lab_h[2] = 0.07;
      lab[3] = S("PSI"); lab_c[3] = vec2f(0.12, -0.41); lab_h[3] = 0.06;
      lab[4] = S("0"); lab_c[4] = vec2f(sin(fa0), cos(fa0)) * 0.64; lab_h[4] = 0.11;
      lab[5] = S("10"); lab_c[5] = vec2f(sin(fa1), cos(fa1)) * 0.62; lab_h[5] = 0.11;
      nl = 6;
    }
    case 8u, 9u, 10u, 11u, 12u, 13u, 16u, 18u: { // small engine gauges: the scale across the top, the pivot low
      a0 = rad(-60.0); a1 = rad(60.0); tn = 10.0; tper = 5.0;
      q = (uv + vec2f(0.0, 0.35)) * 0.78;
      lr = 0.64; lh = 0.15;
      var v = 0.0; var g0 = 0.0; var g1 = 0.0;
      lab_c[0] = vec2f(0.0, 0.06); lab_h[0] = 0.12;
      lab_c[1] = vec2f(0.0, -0.13); lab_h[1] = 0.1;
      nl = 2;
      switch id {
        case 8u, 9u: { // fuel quantity: 31 gallons usable a side; 2 more unusable below E (the red line)
          v = select(P2.w, P2.z, id == 8u); vmax = 31.0; tn = 4.0; tper = 1.0;
          redline = 0.0;
          lab[0] = pick(S("R FUEL"), S("L FUEL"), id == 8u); lab[1] = S("U.S. GAL");
          let e = vec2f(sin(a0), cos(a0)) * 0.66 / 0.78 - vec2f(0.0, 0.35);
          lab[2] = S("E"); lab_c[2] = e; lab_h[2] = 0.17;
          lab[3] = S("F"); lab_c[3] = vec2f(-e.x, e.y); lab_h[3] = 0.17;
          lab[4] = S("1/2"); lab_c[4] = vec2f(0.0, 0.66 / 0.78 - 0.35); lab_h[4] = 0.12;
          nl = 5;
        }
        case 10u: { // oil temperature: green 100-245, red line 245
          v = P3.x; vmin = 75.0; vmax = 250.0; g0 = 100.0; g1 = 245.0; redline = 245.0;
          ln = 2.0; lfirst = 100.0; lstep = 150.0;
          lab[0] = S("OIL TEMP"); lab[1] = S("°F");
        }
        case 11u: { // oil pressure: red lines 25 and 100, green 60-90
          v = P3.y; vmax = 115.0; g0 = 60.0; g1 = 90.0; redline = 25.0; redline2 = 100.0;
          ln = 2.0; lfirst = 0.0; lstep = 100.0;
          lab[0] = S("OIL PRESS"); lab[1] = S("PSI");
        }
        case 12u: { // ammeter: charging to the right
          v = P3.w; vmin = -60.0; vmax = 60.0;
          ln = 3.0; lfirst = -60.0; lstep = 60.0;
          lab[0] = S("AMPS"); lab[1] = NOSTR;
          lab[2] = S("-"); lab_c[2] = vec2f(-0.42, 0.25); lab_h[2] = 0.12;
          lab[3] = S("+"); lab_c[3] = vec2f(0.42, 0.25); lab_h[3] = 0.12;
          nl = 4;
        }
        case 13u: { // suction: green 4.5-5.4
          v = P4.x; vmin = 3.0; vmax = 7.0; g0 = 4.5; g1 = 5.4;
          ln = 3.0; lfirst = 3.0; lstep = 2.0;
          lab[0] = S("SUCTION"); lab[1] = S("IN HG");
        }
        case 16u: { // exhaust gas temperature: no figures, a reference pointer to lean against
          v = P3.z;
          let rf = needle(q, dial(0.72, 0.0, 1.0, a0, a1), 0.92, 0.022, 0.0, px);
          col += red * rf;
          cov = max(cov, rf);
          lab[0] = S("EGT"); lab[1] = S("°F");
        }
        default: { // cylinder head temperature: green 200-500, red line 500
          v = P3.x * 1.6 + 30.0; vmin = 100.0; vmax = 500.0; g0 = 200.0; g1 = 500.0; redline = 500.0;
          ln = 3.0; lfirst = 100.0; lstep = 200.0;
          lab[0] = S("CYL HEAD"); lab[1] = S("°F");
        }
      }
      if (g1 > g0) { arcs[0] = vec4f(g0, g1, 0.86, 0.95); arc_col[0] = green; }
      nd[0] = vec4f(dial(v, vmin, vmax, a0, a1), 0.9, 0.05, 0.0); nn = 1;
      ndl = 1.0 - smoothstep(0.06 - px, 0.06 + px, length(q));
      hub = false;
    }
    case 14u: { // clock, with a red sweep second hand
      a0 = 0.0; a1 = rad(360.0); vmax = 12.0; tn = 60.0; tper = 5.0;
      ln = 4.0; lfirst = 3.0; lstep = 3.0; lh = 0.2;
      let t = P4.y;
      nd[0] = vec4f(fract(t / 43200.0) * 6.2831853, 0.5, 0.05, 0.1);
      nd[1] = vec4f(fract(t / 3600.0) * 6.2831853, 0.8, 0.035, 0.1);
      nn = 2;
      let sec = needle(uv, floor(t) * 0.10471976, 0.9, 0.012, 0.2, px);
      col = red * sec;
      cov = sec;
    }
    case 1u: { // attitude indicator
      let roll = rad(P1.y);
      let pitch = P1.x;
      let qq = rot2(uv, roll);
      let hz = -pitch * 0.028;
      let sky = vec3f(0.06, 0.2, 0.5);
      let earth = vec3f(0.2, 0.09, 0.03);
      if (r < 0.74) {
        bg = mix(earth, sky, smoothstep(hz - px, hz + px, qq.y));
        ink = 1.0 - smoothstep(0.0, px * 1.5, abs(qq.y - hz) - 0.011);
        // The pitch ladder every 5 degrees, longer and numbered at 10 and 20.
        let k = clamp(round((qq.y - hz) / 0.14), -4.0, 4.0);
        let ten = abs(k - round(k / 2.0) * 2.0) < 0.5;
        let w = select(0.08, 0.19, ten);
        let m = (1.0 - smoothstep(0.0, px, abs(qq.y - hz - k * 0.14) - 0.008)) * step(abs(qq.x), w) * step(0.5, abs(k));
        ink = max(ink, m);
        if (ten && abs(k) > 0.5) { tp = qq; tc = vec2f(select(-0.29, 0.29, qq.x > 0.0), hz + k * 0.14); ts = num_str(u32(abs(k) * 5.0 + 0.5)); th = 0.075; }
      } else {
        // The ring turns with the horizon behind the fixed bank scale.
        bg = mix(earth, sky, step(0.0, qq.y)) * 0.85;
        // Bank scale on the case: 10, 20, 30, 60 and 90 degrees, a dot at 45.
        let a = abs(ang_of(uv)) * 57.29578;
        let mk = select(select(select(round(a / 10.0) * 10.0, 45.0, a > 37.5 && a < 52.5), 60.0, a >= 52.5 && a < 75.0), 90.0, a >= 75.0);
        let d = abs(a - mk) * 0.017453 * r;
        let len = select(0.07, 0.14, mk == 30.0 || mk == 60.0 || mk == 90.0);
        let keep = select(0.0, 1.0, mk != 40.0 && mk != 50.0 && mk != 70.0 && mk != 80.0 && mk != 0.0);
        var mark = (1.0 - smoothstep(0.012, 0.012 + px, d)) * step(0.97 - len, r) * step(mk, 90.5) * keep * select(1.0, 0.0, mk == 45.0);
        mark = max(mark, (1.0 - smoothstep(0.022, 0.022 + px, length(uv - vec2f(sin(rad(45.0)), cos(rad(45.0))) * vec2f(sign(uv.x), 1.0) * 0.9))) * step(0.0, uv.y));
        ink = mark * step(0.0, uv.y + 0.2);
        // The sky pointer on the ring, pointing up at the scale.
        let sp = step(abs(qq.x), (0.86 - qq.y) * 0.45) * step(0.75, qq.y) * step(qq.y, 0.86);
        ink = max(ink, sp);
      }
      // The fixed zero index at the top of the case.
      let zi = step(abs(uv.x), (uv.y - 0.88) * 0.5) * step(uv.y, 0.98);
      // The miniature aeroplane: bars stepping down to a centre dot, on a pylon.
      let ax = abs(uv.x);
      let bar = (1.0 - smoothstep(0.0, px, abs(uv.y) - 0.02)) * step(0.2, ax) * step(ax, 0.52);
      let slope = (1.0 - smoothstep(0.0, px, seg_d(vec2f(ax, uv.y), vec2f(0.2, 0.0), vec2f(0.08, -0.05)) - 0.018));
      let dot_ = 1.0 - smoothstep(0.03, 0.03 + px, length(uv));
      let plane = max(max(bar, slope), max(dot_, zi));
      let pylon = step(ax, (-0.08 - uv.y) * 0.16 + 0.01) * step(uv.y, -0.08) * step(-0.74, uv.y);
      col = orange * plane + vec3f(0.03) * pylon * (1.0 - plane);
      cov = max(plane, pylon);
      hub = false;
    }
    case 4u: { // heading indicator: the card turns under a fixed lubber line
      let hdg = rad(P0.w);
      a0 = 0.0; a1 = rad(360.0); tn = 72.0; tper = 2.0;
      q = rot2(uv, -hdg);
      let k = round((ang_of(uv) + hdg) / rad(30.0));
      let a = k * rad(30.0) - hdg;
      tp = rot2(uv - vec2f(sin(a), cos(a)) * 0.6, a);
      tc = vec2f(0.0);
      ts = card_code(i32(k)); th = 0.17;
      // The heading bug: an orange notched block on the edge of the card.
      let bq = rot2(q, rad(G.av[7].w));
      let bd = abs(ang_of(bq)) * r;
      let bug = step(bd, 0.075) * step(0.84, r) * step(r, 0.97) * (1.0 - step(bd, 0.022) * step(0.9, r));
      // The lubber line, the index marks every 45 degrees round the case, the aeroplane.
      let lub = step(abs(uv.x), (0.98 - uv.y) * 0.4) * step(0.8, uv.y);
      let a45 = abs(wrapa(ang_of(uv) - round(ang_of(uv) / rad(45.0)) * rad(45.0))) * r;
      let idx = step(a45, (r - 0.9) * 0.4) * step(0.9, r) * step(0.2, abs(ang_of(uv)));
      let ax = abs(uv.x);
      let wing = step(abs(uv.y - 0.06 + ax * 0.12), 0.028) * step(ax, 0.3);
      let fus = (1.0 - smoothstep(0.0, px, seg_d(uv, vec2f(0.0, -0.3), vec2f(0.0, 0.22)) - 0.028));
      let tail = step(abs(uv.y + 0.27 + ax * 0.1), 0.02) * step(ax, 0.12);
      let plane = max(max(wing, fus), tail);
      col = orange * max(lub, bug) + vec3f(0.65) * max(plane, idx);
      cov = max(max(lub, bug), max(plane, idx));
      hub = false;
    }
    case 3u: { // turn coordinator
      let qq = rot2(uv, clamp(P1.z / 3.0, -1.6, 1.6) * rad(20.0));
      let wing = (1.0 - smoothstep(0.0, px, abs(qq.y) - 0.025)) * step(abs(qq.x), 0.62);
      let body = 1.0 - smoothstep(0.07, 0.07 + px, length(qq));
      let fin = (1.0 - smoothstep(0.0, px, abs(qq.x) - 0.018)) * step(0.0, qq.y) * step(qq.y, 0.2);
      ink = max(max(wing, body), fin);
      // Level and standard-rate marks either side.
      let a = abs(ang_of(uv));
      let mk = select(rad(110.0), rad(90.0), a < rad(100.0));
      ink = max(ink, (1.0 - smoothstep(0.02, 0.02 + px, abs(a - mk) * r)) * step(0.66, r) * step(r, 0.85));
      // Inclinometer: a ball in a curved glass tube.
      let tube = vec2f(uv.x, uv.y + 0.52 - uv.x * uv.x * 0.25);
      if (abs(tube.y) < 0.09 && abs(tube.x) < 0.45) {
        let lines = 1.0 - smoothstep(0.0, px, abs(abs(tube.x) - 0.1) - 0.008);
        let ball = 1.0 - smoothstep(0.075 - px, 0.075 + px, length(tube - vec2f(clamp(P1.w, -1.0, 1.0) * 0.32, 0.0)));
        bg = mix(vec3f(0.45, 0.45, 0.42), vec3f(0.01), max(ball, lines));
      }
      lab[0] = S("L"); lab_c[0] = vec2f(-0.56, -0.33); lab_h[0] = 0.12;
      lab[1] = S("R"); lab_c[1] = vec2f(0.56, -0.33); lab_h[1] = 0.12;
      lab[2] = S("2 MIN"); lab_c[2] = vec2f(0.0, -0.34); lab_h[2] = 0.07;
      lab[3] = S("TURN COORDINATOR"); lab_c[3] = vec2f(0.0, 0.47); lab_h[3] = 0.06;
      lab[4] = S("D.C. ELEC."); lab_c[4] = vec2f(0.0, 0.35); lab_h[4] = 0.05;
      lab[5] = S("NO PITCH"); lab_c[5] = vec2f(0.0, -0.71); lab_h[5] = 0.05;
      lab[6] = S("INFORMATION"); lab_c[6] = vec2f(0.0, -0.8); lab_h[6] = 0.05;
      nl = 7;
      hub = false;
    }
    case 15u, 21u: { // VOR/LOC/GS indicator driven by the GPS or an ILS (15), plain VOR indicator (21)
      let gps = id == 15u;
      let crs = select(G.av[7].y, G.av[7].x, gps);
      // The OBS card turns so the selected course sits under the index at the top.
      q = rot2(uv, -rad(crs));
      if (r > 0.74) {
        a0 = 0.0; a1 = rad(360.0); tn = 72.0; tper = 2.0;
        let k = round((ang_of(uv) + rad(crs)) / rad(30.0));
        let a = k * rad(30.0) - rad(crs);
        tp = rot2(uv - vec2f(sin(a), cos(a)) * 0.6, a);
        tc = vec2f(0.0); ts = num_str(u32((i32(k) % 12 + 12) % 12) * 3u); th = 0.15;
      }
      let idx = step(abs(uv.x), (uv.y - 0.6) * 0.45) * step(uv.y, 0.74);
      let rcp = step(abs(uv.x), (-uv.y - 0.64) * 0.35) * step(-0.74, uv.y);
      // Five dots each way for the course (and the glideslope), a ring in the middle.
      let k = clamp(round(uv.x / 0.12), -5.0, 5.0);
      var dots = (1.0 - smoothstep(0.02, 0.02 + px, length(uv - vec2f(k * 0.12, 0.0)))) * step(0.5, abs(k));
      dots = max(dots, 1.0 - smoothstep(0.0, px, abs(r - 0.06) - 0.012));
      // The course needle: deflected to the side the course lies (full scale 5
      // dots), from the GPS or, on an ILS, the localizer.
      let I = G.av[17];
      let ils = gps && I.w > 0.5;
      let ils_rx = u32(I.z + 0.5);
      var dev = 0.0;
      if (gps) { dev = clamp(-G.av[2].x / max(G.av[2].y, 1e-3), -1.1, 1.1) * 0.6; }
      if (ils) { dev = select(0.0, clamp(-I.x, -1.1, 1.1) * 0.6, (ils_rx & 1u) != 0u); }
      ndl = (1.0 - smoothstep(0.0, px, abs(uv.x - dev) - 0.016)) * step(abs(uv.y), 0.62);
      // A flag window: TO (white triangle) from the GPS; blank with no station,
      // and for a localizer (which has no to or from).
      let tfb = abs(uv - vec2f(0.33, 0.24)) - vec2f(0.09, 0.07);
      var flags = 0.0;
      var fcol = vec3f(0.0);
      if (max(tfb.x, tfb.y) < 0.0) {
        bg = vec3f(0.0);
        if (gps && !ils) { ink = max(ink, step(abs(uv.x - 0.33), (0.3 - uv.y) * 0.75) * step(0.19, uv.y)); }
      }
      if (gps) {
        let k2 = clamp(round(uv.y / 0.12), -5.0, 5.0);
        dots = max(dots, (1.0 - smoothstep(0.02, 0.02 + px, length(uv - vec2f(0.0, k2 * 0.12)))) * step(0.5, abs(k2)));
        // The glideslope needle: on a glideslope it shows where the path lies
        // (below the middle with the aircraft above it); with none received it
        // is parked in the middle and its flag is out.
        let gs_ok = ils && (ils_rx & 2u) != 0u;
        let gdev = select(0.0, clamp(-I.y, -1.1, 1.1) * 0.6, gs_ok);
        ndl = max(ndl, (1.0 - smoothstep(0.0, px, abs(uv.y - gdev) - 0.014)) * step(abs(uv.x), 0.62));
        let gb = abs(uv - vec2f(0.36, -0.24)) - vec2f(0.11, 0.065);
        if (!gs_ok && max(gb.x, gb.y) < 0.0) { flags = 1.0; tp = uv; tc = vec2f(0.36, -0.24); ts = S("GS"); th = 0.08; }
      } else {
        // No station tuned in range: the NAV flag is out and the needle sits in the middle.
        let nb = abs(uv - vec2f(-0.33, 0.24)) - vec2f(0.13, 0.065);
        if (max(nb.x, nb.y) < 0.0) { flags = 1.0; tp = uv; tc = vec2f(-0.33, 0.24); ts = S("NAV"); th = 0.08; }
      }
      ink = max(ink, dots);
      col = red * flags + orange * max(idx, rcp);
      cov = max(flags, max(idx, rcp));
    }
    case 17u: { // magnetic compass: a card seen edge-on through a window
      let hdg = O.params[5].x % 1000.0;
      let x = uv.x * 32.0 + hdg;
      let k = round(x / 5.0);
      let major = abs(k - round(k / 2.0) * 2.0) < 0.5;
      ink = (1.0 - smoothstep(0.008, 0.008 + px, abs(x - k * 5.0) / 32.0)) * step(select(0.3, 0.05, major), uv.y) * step(uv.y, 0.7);
      let kl = round(x / 30.0);
      tc = vec2f((kl * 30.0 - hdg) / 32.0, -0.35);
      ts = card_code(i32(kl)); th = 0.5;
      let lub = 1.0 - smoothstep(0.0, px, abs(uv.x) - 0.02);
      col = red * lub;
      cov = lub;
      bg = vec3f(0.02, 0.02, 0.022) * (1.0 - 0.4 * uv.y * uv.y);
      hub = false;
    }
    case 20u: { // outside air temperature, degrees C (the standard atmosphere's at this height)
      a0 = rad(-135.0); a1 = rad(135.0); vmin = -40.0; vmax = 50.0; tn = 18.0; tper = 2.0;
      ln = 5.0; lfirst = -40.0; lstep = 20.0; lr = 0.58; lh = 0.2;
      arcs[0] = vec4f(-40.0, 0.0, 0.88, 0.95); arc_col[0] = vec3f(0.05, 0.15, 0.5);
      nd[0] = vec4f(dial(15.0 - 1.98 * P0.y / 1000.0, vmin, vmax, a0, a1), 0.84, 0.045, 0.15); nn = 1;
      lab[0] = S("°C"); lab_c[0] = vec2f(0.0, -0.38); lab_h[0] = 0.17;
      nl = 1;
    }
    case 19u: { // fuel selector plate (forward is up)
      let arms = max(step(abs(uv.x), 0.035) * step(0.15, abs(uv.y)) * step(abs(uv.y), 0.4), step(abs(uv.y), 0.035) * step(0.15, abs(uv.x)) * step(abs(uv.x), 0.3));
      ink = max(arms, 1.0 - smoothstep(0.0, px, abs(r - 0.9) - 0.015));
      lab[0] = S("BOTH"); lab_c[0] = vec2f(0.0, 0.62); lab_h[0] = 0.15;
      lab[1] = S("LEFT"); lab_c[1] = vec2f(-0.56, 0.12); lab_h[1] = 0.13;
      lab[2] = S("RIGHT"); lab_c[2] = vec2f(0.56, 0.12); lab_h[2] = 0.13;
      lab[3] = S("31 GAL"); lab_c[3] = vec2f(-0.56, -0.08); lab_h[3] = 0.07;
      lab[4] = S("31 GAL"); lab_c[4] = vec2f(0.56, -0.08); lab_h[4] = 0.07;
      lab[5] = S("62 GAL"); lab_c[5] = vec2f(0.0, 0.45); lab_h[5] = 0.07;
      nl = 6;
      let off = label(uv, vec2f(0.0, -0.6), S("OFF"), 0.15, px);
      col = red * off;
      cov = off;
      hub = false;
      lum = 0.0;
    }
    case 22u: { // the flight hour recorder: a counter run by the oil pressure switch
      bg = vec3f(0.02);
      let dr = drums(uv - vec2f(0.0, 0.08), G.av[6].y, 5, 0.26, px);
      if (dr.a > 0.0) { bg = dr.rgb; }
      lab[0] = S("HOURS"); lab_c[0] = vec2f(0.0, -0.36); lab_h[0] = 0.14;
      lab[1] = S("1/10"); lab_c[1] = vec2f(0.38, 0.33); lab_h[1] = 0.08;
      nl = 2;
      hub = false;
      lum = 0.0;
    }
    default: {}
  }
  // The dial, drawn once whatever the instrument.
  if (tn > 0.0) {
    var ta0 = a0;
    if (tick_from > -1e8) { ta0 = dial(tick_from, vmin, vmax, a0, a1); }
    ink = max(ink, ticks(q, ta0, a1, tn, tper, px));
    for (var i = 0; i < 3; i++) {
      if (arcs[i].x != arcs[i].y) {
        let m = arc(q, dial(arcs[i].x, vmin, vmax, a0, a1), dial(arcs[i].y, vmin, vmax, a0, a1), arcs[i].z, arcs[i].w, px);
        col += arc_col[i] * m;
        cov = max(cov, m);
      }
    }
    for (var i = 0; i < 2; i++) {
      let rl = select(redline, redline2, i == 1);
      if (rl > -1e8) {
        let m = arc(q, dial(rl, vmin, vmax, a0, a1) - 0.014, dial(rl, vmin, vmax, a0, a1) + 0.014, 0.78, 0.97, px);
        col += red * m;
        cov = max(cov, m);
      }
    }
  }
  for (var i = 0; i < nn; i++) {
    ndl = max(ndl, pointer(q, nd[i].x, nd[i].y, nd[i].z, nd[i].w, nk[i], px));
  }
  // Lettering: the nearest number round the dial, the instrument's own legends.
  if (ln > 0.0) {
    let ang = unwrap(ang_of(q), min(a0, a1) - 0.3);
    let x = vmin + (ang - a0) / (a1 - a0) * (vmax - vmin);
    let k = clamp(round((x - lfirst) / lstep), 0.0, ln - 1.0);
    let v = lfirst + k * lstep;
    let a = a0 + (v - vmin) / (vmax - vmin) * (a1 - a0);
    let c = vec2f(sin(a), cos(a)) * lr;
    if (length(q - c) < length(tp - tc)) {
      tp = q; tc = c; ts = num_str(u32(round(abs(v) / ldiv))); th = lh;
    }
  }
  if (ts.n > 0u) { ink = max(ink, label(tp, tc, ts, th, px)); }
  for (var i = 0; i < nl; i++) {
    if (lab[i].n > 0u) { ink = max(ink, label(uv, lab_c[i], lab[i], lab_h[i], px)); }
  }
  if (hub) {
    let hb = 1.0 - smoothstep(0.075 - px, 0.075 + px, r);
    ndl = ndl * (1.0 - hb);
    col = mix(col, vec3f(0.02), hb);
    cov = max(cov, hb);
  }
  var c = mix(bg, col / max(cov, 1e-3), sat(cov));
  c = mix(c, vec3f(0.78, 0.78, 0.74), ink * (1.0 - cov * 0.5));
  c = mix(c, vec3f(0.82, 0.82, 0.78), ndl);
  c *= 1.0 - 0.6 * smoothstep(0.8, 1.0, r) * step(r, 1.01) * select(1.0, 0.0, id == 17u);
  return vec4f(c, (max(ink, ndl) * 0.8 + cov * 0.2) * lum);
}

// ---------------------------------------------------------------- avionics
// The radio stack's displays. Each is drawn in its own window with q in
// metres from the window's middle (half sizes as cabin.rs builds them); the
// data come in G.av (see common.wgsl).

const KX_COM_HALF = vec2f(0.0285, 0.0062);
const KX_NAV_HALF = vec2f(0.0235, 0.0062);
const XPDR_HALF = vec2f(0.048, 0.0062);
const AP_HALF = vec2f(0.046, 0.0062);
const GNS_HALF = vec2f(0.0475, 0.0215);

fn box(q: vec2f, c: vec2f, h: vec2f) -> f32 { let d = abs(q - c) - h; return max(d.x, d.y); }
fn hline(d: f32, w: f32, px: f32) -> f32 { return 1.0 - smoothstep(w * 0.5 - px * 0.5, w * 0.5 + px * 0.5, abs(d)); }

// Nav-com, gas-discharge digits: COMM active (USE) and standby (STBY) with T
// or R between them, or the NAV pair.
fn disp_kx155(q: vec2f, px: f32, com: bool) -> vec3f {
  let o = vec3f(1.0, 0.36, 0.05);
  let H = select(KX_NAV_HALF, KX_COM_HALF, com);
  let h = 0.0048;
  var t = 0.0;
  if (com) {
    t = lettering(q, vec2f(-H.x + 0.0008, 0.0), freq_str(G.av[4].x, 3u), h, 0.0, 0.2, px);
    t = max(t, lettering(q, vec2f(H.x - 0.0008, 0.0), freq_str(G.av[4].y, 3u), h, 1.0, 0.2, px));
    // R while a signal holds the squelch open (the frequency is busy now and then).
    let busy = fract(sin(floor(G.time.x / 2.7) * 12.9898) * 43758.55) > 0.62;
    if (busy || G.av[6].w > 0.5) { t = max(t, lettering(q, vec2f(0.0, 0.0), pick(S("R"), S("T"), G.av[6].w > 0.5), 0.0032, 0.5, 0.2, px)); }
  } else {
    t = lettering(q, vec2f(-H.x + 0.0008, 0.0), freq_str(G.av[4].z, 2u), h, 0.0, 0.2, px);
    t = max(t, lettering(q, vec2f(H.x - 0.0008, 0.0), freq_str(G.av[4].w, 2u), h, 1.0, 0.2, px));
  }
  return o * t + vec3f(0.012, 0.004, 0.002);
}

// Transponder, gas plasma: pressure altitude (in ALT), mode, reply light, code.
fn disp_kt76(q: vec2f, px: f32) -> vec3f {
  let o = vec3f(1.0, 0.42, 0.06);
  let A = G.av[5];
  let mode = u32(A.y + 0.5);
  if (mode == 0u) { return vec3f(0.0); }
  var t = lettering(q, vec2f(XPDR_HALF.x - 0.001, 0.0), str_num(NOSTR, u32(A.x), 4u), 0.0052, 1.0, 0.2, px);
  if (mode == 3u) {
    t = max(t, lettering(q, vec2f(-XPDR_HALF.x + 0.001, 0.0012), S("FL"), 0.0026, 0.0, 0.2, px));
    t = max(t, lettering(q, vec2f(-XPDR_HALF.x + 0.0058, 0.0), str_num(NOSTR, u32(clamp(A.z / 100.0, 0.0, 999.0) + 0.5), 3u), 0.0052, 0.0, 0.2, px));
  }
  t = max(t, lettering(q, vec2f(0.004, 0.0018), pick(pick(S("ON"), S("ALT"), mode == 3u), S("SBY"), mode == 1u), 0.0026, 0.5, 0.2, px));
  if (A.w > 0.5) { t = max(t, lettering(q, vec2f(0.004, -0.0022), S("R"), 0.0026, 0.5, 0.2, px)); }
  return o * t + vec3f(0.01, 0.004, 0.002);
}

// Autopilot (G.av[19], [20]): the lateral mode at the left with what is armed
// under it, AP in the middle while engaged (flashing after a disconnect), the
// vertical mode and its arming, and on the right the altitude selected (or,
// for a moment after it is changed, the vertical speed).
fn disp_kap140(q: vec2f, px: f32) -> vec3f {
  let c = vec3f(0.55, 0.6, 0.55);
  let A = G.av[19];
  let V = G.av[20];
  let st = u32(A.w + 0.5);
  var t = 0.0;
  if (st == 1u && V.y > 0.5) {
    let vs = u32(abs(V.x) + 0.5);
    var s = pick(S("+"), S("-"), V.x < -0.5);
    if (vs >= 1000u) { s = str_put(str_num(s, vs / 1000u, 1u), G(',')); s = str_num(s, vs % 1000u, 3u); } else { s = str_num(s, vs, 1u); }
    t = lettering(q, vec2f(AP_HALF.x - 0.0068, 0.0), s, 0.0048, 1.0, 0.18, px);
    t = max(t, lettering(q, vec2f(AP_HALF.x - 0.0008, -0.0012), S("FPM"), 0.0022, 1.0, 0.18, px));
  } else {
    let alt = u32(max(G.av[6].x, 0.0));
    var s = NOSTR;
    if (alt >= 1000u) { s = str_put(str_num(NOSTR, alt / 1000u, 1u), G(',')); s = str_num(s, alt % 1000u, 3u); } else { s = num_str(alt); }
    t = lettering(q, vec2f(AP_HALF.x - 0.0068, 0.0), s, 0.0048, 1.0, 0.18, px);
    t = max(t, lettering(q, vec2f(AP_HALF.x - 0.0008, -0.0012), S("FT"), 0.0026, 1.0, 0.18, px));
  }
  let flash = fract(G.time.x * 2.0) < 0.6;
  if (st == 1u || (st == 2u && flash)) {
    t = max(t, lettering(q, vec2f(-0.0115, 0.0), S("AP"), 0.0046, 0.5, 0.2, px));
  }
  if (st == 1u) {
    let lat = u32(A.x + 0.5);
    let vert = u32(A.y + 0.5);
    let arm = u32(A.z + 0.5);
    var ls = S("ROL");
    if (lat == 2u) { ls = S("HDG"); }
    if (lat == 3u) { ls = S("NAV"); }
    if (lat == 4u) { ls = S("APR"); }
    t = max(t, lettering(q, vec2f(-AP_HALF.x + 0.0016, 0.0013), ls, 0.0036, 0.0, 0.18, px));
    var vs = S("VS");
    if (vert == 2u) { vs = S("ALT"); }
    if (vert == 3u) { vs = S("GS"); }
    t = max(t, lettering(q, vec2f(-0.0035, 0.0013), vs, 0.0036, 0.0, 0.18, px));
    // Armed modes, small, under the active ones.
    var la = NOSTR;
    if ((arm & 1u) != 0u) { la = S("NAV ARM"); }
    if ((arm & 2u) != 0u) { la = S("APR ARM"); }
    t = max(t, lettering(q, vec2f(-AP_HALF.x + 0.0016, -0.0032), la, 0.0022, 0.0, 0.18, px));
    var va = NOSTR;
    if ((arm & 2u) != 0u || (arm & 4u) != 0u) { va = S("GS ARM"); }
    if ((arm & 8u) != 0u) { va = S("ALT ARM"); }
    t = max(t, lettering(q, vec2f(-0.0035, -0.0032), va, 0.0022, 0.0, 0.18, px));
  }
  return c * t + vec3f(0.004, 0.005, 0.005);
}

// Track-up map coordinates (nm) of a point east, north of the aircraft (nm).
fn track_up(en: vec2f, trk: f32) -> vec2f {
  let c = cos(trk);
  let s = sin(trk);
  return vec2f(en.x * c - en.y * s, en.x * s + en.y * c);
}

// GPS / nav / com: the COM and VLOC windows down the left quarter, the map
// page of the NAV group, the annunciator bar along the bottom.
fn disp_gns(q: vec2f, px: f32) -> vec3f {
  let H = GNS_HALF;
  let white = vec3f(0.9);
  let cyan = vec3f(0.1, 0.8, 0.95);
  let green = vec3f(0.15, 0.9, 0.3);
  let magenta = vec3f(0.95, 0.2, 0.9);
  let rule = vec3f(0.3, 0.42, 0.5);
  let lx = -H.x + 0.54 * H.x;           // the COM/VLOC column's right edge
  let fx = H.x - 0.0175;                // the data fields' left edge
  let by = -H.y + 0.0062;               // the annunciator bar's top
  let lw = max(px, 0.00016);
  var c = vec3f(0.0);
  // Rules between the windows.
  var ru = hline(q.y - by, lw, px);
  ru = max(ru, hline(q.x - lx, lw, px) * step(by, q.y));
  ru = max(ru, hline(q.y - 0.0047, lw, px) * step(q.x, lx));
  c = mix(c, rule, ru);
  if (q.y < by) {
    // CDI source, flight phase; the page group and its pages (the second, the map, shown).
    let y = (by - H.y) * 0.5;
    // On an ILS the course indicator is driven by the nav receiver (VLOC).
    let ils = G.av[17].w > 0.5;
    var t = lettering(q, vec2f(-H.x + 0.0016, y), pick(S("GPS"), S("VLOC"), ils), 0.0026, 0.0, 0.17, px);
    c = mix(c, green, t);
    t = lettering(q, vec2f(-H.x + 0.0135, y), pick(pick(S("ENR"), S("TERM"), G.av[2].z > 0.5), S("ILS"), ils), 0.0026, 0.0, 0.17, px);
    t = max(t, lettering(q, vec2f(H.x - 0.0175, y), S("NAV"), 0.0026, 1.0, 0.17, px));
    let k = clamp(round((q.x - (H.x - 0.0144)) / 0.0021), 0.0, 6.0);
    let sq = box(q, vec2f(H.x - 0.0144 + k * 0.0021, y), vec2f(0.00068));
    t = max(t, select(hline(sq, lw * 0.8, px) * step(sq, 0.0004), 1.0 - smoothstep(-px * 0.5, px * 0.5, sq), k == 1.0));
    return mix(c, white, t);
  }
  if (q.x < lx) {
    let cx = (-H.x + lx) * 0.5;
    var t = lettering(q, vec2f(-H.x + 0.0012, 0.0188), S("COM"), 0.0018, 0.0, 0.16, px);
    t = max(t, lettering(q, vec2f(-H.x + 0.0012, 0.0024), S("VLOC"), 0.0018, 0.0, 0.16, px));
    t = max(t, lettering(q, vec2f(cx, 0.0138), freq_str(G.av[3].x, 3u), 0.0038, 0.5, 0.19, px));
    t = max(t, lettering(q, vec2f(cx, -0.0026), freq_str(G.av[3].z, 2u), 0.0038, 0.5, 0.19, px));
    c = mix(c, white, t);
    var s = lettering(q, vec2f(cx, 0.0083), freq_str(G.av[3].y, 3u), 0.0038, 0.5, 0.19, px);
    s = max(s, lettering(q, vec2f(cx, -0.0083), freq_str(G.av[3].w, 2u), 0.0038, 0.5, 0.19, px));
    return mix(c, cyan, s);
  }
  if (q.x > fx) {
    // Data fields: small white names over green values.
    let fh = (H.y - by) * 0.25;
    let i = clamp(floor((H.y - q.y) / fh), 0.0, 3.0);
    let top = H.y - i * fh;
    let A = G.av[0];
    let W = G.av[1];
    var name = pick(S("WPT"), S("RWY"), G.av[17].w > 0.5); var val = ident_str(W.w); var unit = NOSTR;
    if (i == 1.0) { name = S("DTK"); val = str_put(str_num(NOSTR, u32(round(W.z)) % 360u, 3u), G('°')); }
    if (i == 2.0) {
      name = S("DIS"); unit = S("NM");
      let d = u32(round(W.y * 10.0));
      val = pick(num_str(u32(round(W.y))), str_num(str_put(num_str(d / 10u), G('.')), d % 10u, 1u), W.y < 99.95);
    }
    if (i == 3.0) { name = S("GS"); unit = S("KT"); val = num_str(u32(round(A.y))); }
    let t = lettering(q, vec2f(fx + 0.0012, top - 0.0019), name, 0.0018, 0.0, 0.16, px);
    let u = lettering(q, vec2f(H.x - 0.0008, top - 0.0067), unit, 0.0018, 1.0, 0.16, px);
    let v = lettering(q, vec2f(H.x - select(0.0008, 0.0050, unit.n > 0u), top - 0.0059), val, 0.0034, 1.0, 0.19, px);
    c = mix(c, white, max(t, u));
    c = mix(c, green, v);
    return mix(c, rule, hline(q.x - fx, lw, px));
  }
  // The map: track up, the aircraft low in the middle, the range to the top edge.
  let A = G.av[0];
  let trk = rad(A.x);
  let o = vec2f((lx + fx) * 0.5, by + 0.0082);
  let k = (H.y - o.y) / max(A.z, 0.5);
  let mp = (q - o) / k;                 // nm, track up
  let pw = px / k;
  // The direct-to course in magenta, from where it was set to the waypoint.
  let R = G.av[16];
  let ca = track_up(R.zw, trk);
  let cb = track_up(R.xy, trk);
  c = mix(c, magenta, 1.0 - smoothstep(0.00035 / k - pw, 0.00035 / k + pw, seg_d(mp, ca, cb)));
  // Airports nearby: a ring with the main runway through it, and the identifier.
  var t = 0.0;
  var sym = 0.0;
  for (var i = 0; i < 8; i++) {
    let ap = G.av[8 + i];
    if (ap.w <= 0.0) { continue; }
    let p = track_up(ap.xy, trk);
    let d = mp - p;
    let rr = 0.0011 / k;
    if (dot(d, d) < 36.0 * rr * rr) {
      sym = max(sym, 1.0 - smoothstep(0.00022 / k - pw, 0.00022 / k + pw, abs(length(d) - rr)));
      if (ap.z >= 0.0) {
        let ra = rad(ap.z) - trk;
        let rd = vec2f(sin(ra), cos(ra)) * rr * 1.7;
        sym = max(sym, 1.0 - smoothstep(0.0003 / k - pw, 0.0003 / k + pw, seg_d(d, -rd, rd)));
      }
    }
    t = max(t, lettering(q, o + p * k + vec2f(0.0017, 0.0011), ident_str(ap.w), 0.0021, 0.0, 0.17, px));
  }
  c = mix(c, vec3f(0.4, 0.65, 1.0), sym);
  c = mix(c, white, t);
  // The aircraft, outlined in black so it stands out over the course line.
  let s = (q - o) / 0.0026;
  var ac = 0.0;
  var rim = 0.0;
  for (var i = 0; i < 2; i++) {
    let g = select(0.0, 0.12, i == 0);
    let a = max(max(step(abs(s.x), 0.14 + g) * step(abs(s.y + 0.1), 0.95 + g), step(abs(s.y - 0.25 + abs(s.x) * 0.25), 0.15 + g) * step(abs(s.x), 0.9 + g)), step(abs(s.y + 0.85), 0.12 + g) * step(abs(s.x), 0.4 + g));
    if (i == 0) { rim = a; } else { ac = a; }
  }
  c = mix(mix(c, vec3f(0.0), rim), white, ac);
  // The range in the lower left corner.
  let rs = str_put(str_put(num_str(u32(A.z + 0.5)), G('N')), G('M'));
  return mix(c, white, lettering(q, vec2f(lx + 0.0012, by + 0.0019), rs, 0.0021, 0.0, 0.17, px));
}

fn display(id: u32, uv: vec2f, px: f32) -> vec3f {
  switch id {
    case 0u: { return disp_kx155(uv * KX_COM_HALF, px, true); }
    case 6u: { return disp_kx155(uv * KX_NAV_HALF, px, false); }
    case 1u: { return disp_kap140(uv * AP_HALF, px); }
    case 2u: { return disp_kt76(uv * XPDR_HALF, px); }
    case 3u: { return disp_gns(uv * GNS_HALF, px); }
    default: { return vec3f(0.0); }
  }
}

// ---------------------------------------------------------------- lighting

fn ggx(ndh: f32, a: f32) -> f32 {
  let a2 = a * a;
  let d = ndh * ndh * (a2 - 1.0) + 1.0;
  return a2 / (PI * d * d);
}
fn vis(ndv: f32, ndl: f32, a: f32) -> f32 {
  let k = a * 0.5;
  return 0.25 / ((ndv * (1.0 - k) + k) * (ndl * (1.0 - k) + k));
}

// Lit colour, normal and SSR weight, and whether the fragment lies in an opening.
struct Shaded { c: vec4f, n: vec4f, kill: f32, amb: f32 };

// Pieces with openings cut in them (skin, lining) discard; everything else
// goes through fs_solid, which never does, so early depth testing stays on.
@fragment fn fs(in: VOut) -> GOut {
  let s = surface(in);
  if (s.kill > 0.5) { discard; }
  return GOut(s.c, s.n, s.amb);
}
@fragment fn fs_solid(in: VOut) -> GOut {
  let s = surface(in);
  return GOut(s.c, s.n, s.amb);
}

fn surface(in: VOut) -> Shaded {
  let id = u32(in.mat.x + 0.5);
  let pt = u32(in.mat.y + 0.5);
  // Everything that needs screen derivatives first, while control flow is uniform.
  let dPx = dpdx(in.P);
  let dPy = dpdy(in.P);
  let px = max(length(dPx), length(dPy));
  let duv = max(length(dpdx(in.uv)), length(dpdy(in.uv)));
  let rel = relief(pt, in.uv, in.L, in.Nl, px, in.wear);
  let hx = dpdx(rel.x);
  let hy = dpdy(rel.x);
  let cuts = pt == P_FUSE || pt == P_COWL || pt == P_LINING;
  var wd = 1.0;
  var wl = 1.0;
  if (cuts) { wd = window(in.L); }
  if (pt == P_FUSE || pt == P_COWL) { wl = well(in.L); }
  // The well outlines are drawn in plan (z, x); on the steep sides of the
  // belly that stretches distances along the skin, so measure the edge there.
  let wl_s = wl * px / max(length(vec2f(dpdx(wl), dpdy(wl))), 1e-7);
  let td = tear_d(in.L);
  let kill = (cuts && (wd < 0.0 || wl < 0.0)) || id == M_GLASS || id == M_PROPDISC || td > 0.0;

  var n0 = in.N;
  if (dot(n0, n0) < 1e-10) { n0 = -in.P; }
  n0 = normalize(n0);
  let r1 = cross(dPy, n0);
  let r2 = cross(n0, dPx);
  let det = dot(dPx, r1);
  var N = n0;
  if (abs(det) > 1e-14) { N = normalize(abs(det) * n0 - sign(det) * (hx * r1 + hy * r2)); }
  let V = normalize(in.P);
  var Ng = n0;
  let back = dot(n0, V) > 0.0;
  if (back) { N = -N; Ng = -n0; }
  let l = light_at(in.P);
  let night = 1.0 - smoothstep(-0.08, 0.1, dot(l.upn, G.sun_dir.xyz));
  let L = in.L;
  let ns = nz(L * 2.1);
  let fine = nz(L * 13.0);

  var albedo = in.col.rgb;
  var rough = 0.5;
  var metal = 0.0;
  var emit = vec3f(0.0);
  var spec_k = 1.0;
  var ssr = 0.0;
  var ao = in.col.a;
  let cav = 1.0 - rel.y * 0.4;

  switch id {
    case 0u, 1u, 15u: {
      if (id == 1u) { albedo = livery(L, px * 1.2); }
      rough = select(0.13 + 0.08 * ns.g, 0.5 + 0.15 * ns.g, id == 15u);
      // Each skin panel's paint aged a little differently.
      albedo *= 0.985 + 0.03 * fine.a * select(0.4, 1.0, id == 1u);
      if (id == 1u || pt == P_FUSE) {
        let w = weather(L, in.Nl, albedo);
        albedo = w.rgb;
        rough += w.a;
        // Chipped paint where things get knocked: leading edges, around fasteners.
        let chip = smoothstep(0.80, 0.83, nz(L * 7.0).b + in.wear * 0.07) * sat(in.wear * 1.5);
        albedo = mix(albedo, vec3f(0.55, 0.56, 0.58), chip);
        metal = chip;
        rough = mix(rough, 0.35, chip);
        // Bugs on the leading edges.
        let bugs = smoothstep(0.86, 0.9, nz(L * 9.0).a) * smoothstep(0.75, 0.97, in.wear) * sat(-in.Nl.z * 2.0) * (1.0 - smoothstep(0.002, 0.008, px));
        albedo = mix(albedo, vec3f(0.12, 0.09, 0.03), bugs * 0.7);
        ssr = 1.0;
      }
      // Window sealant and the edges of the gear wells.
      if (pt == P_FUSE || pt == P_COWL) {
        let gk = smoothstep(0.016 + px, 0.016 - px, wd) * step(-0.001, wd);
        let we = smoothstep(0.004 + px, 0.004 - px, wl_s) * step(-0.001, wl);
        albedo = mix(albedo, vec3f(0.012), max(gk, we * 0.6));
        rough = mix(rough, 0.6, gk);
        ssr *= 1.0 - gk;
        if (pt == P_COWL && L.z < -2.97) {
          // Cooling air inlets in the nose bowl.
          let e1 = length((vec2f(abs(L.x), L.y) - vec2f(0.235, 0.05)) / vec2f(0.105, 0.068));
          let e2 = length((L.xy - vec2f(0.0, -0.33)) / vec2f(0.11, 0.045));
          let inlet = smoothstep(1.0 + px * 10.0, 1.0 - px * 10.0, min(e1, e2));
          albedo = mix(albedo, vec3f(0.006) * (0.4 + 0.6 * smoothstep(0.0, 1.0, min(e1, e2))), inlet);
          rough = mix(rough, 0.9, inlet);
          ao *= 1.0 - 0.6 * inlet;
          ssr *= 1.0 - inlet;
        }
      }
      albedo *= cav;
      // Rivet heads catch a little grime round their edges.
      albedo *= 1.0 - rel.z * (1.0 - rel.z) * 0.35 - rel.z * 0.03;
    }
    case 2u: { // bare aluminium
      metal = 1.0;
      rough = 0.22 + 0.18 * fine.g;
      albedo *= 0.9 + 0.12 * ns.r;
      ssr = 0.6;
    }
    case 3u: { // steel: 0 machined, 1 chrome, 2 cast iron / heat-tinted
      metal = 1.0;
      rough = select(select(0.25, 0.05, in.mat.w > 0.5 && in.mat.w < 1.5), 0.45, in.mat.w > 1.5);
      if (in.mat.w > 1.5) {
        albedo = mix(albedo, vec3f(0.30, 0.16, 0.07), smoothstep(0.4, 0.7, fine.r) * 0.6);
        metal = 0.8;
      }
      ssr = 0.5;
    }
    case 4u: { // rubber: dusty, the tread worn lighter
      rough = 0.85;
      albedo = mix(albedo, vec3f(0.07, 0.065, 0.058), sat(rel.y * 0.0 + smoothstep(0.3, 0.8, ns.g) * 0.4 + select(0.0, 0.45, pt == P_TREAD && rel.y < 0.3)));
      spec_k = 0.4;
    }
    case 5u: {
      rough = 0.5 + 0.2 * fine.b;
      spec_k = 0.6;
      albedo *= cav;
      if (pt == P_PLACARD) {
        let t = fract(in.uv * vec2f(220.0, 340.0));
        let txt = step(0.3, t.y) * step(t.y, 0.72) * step(0.45, nz(vec3f(in.uv * 300.0, 0.5)).r);
        albedo = mix(albedo, vec3f(0.02), txt * 0.8 * (1.0 - smoothstep(0.0003, 0.001, px)));
      }
    }
    case 6u: { // fabric: rough with a soft sheen at grazing angles
      rough = 0.95;
      spec_k = 0.15;
      albedo *= cav * (0.9 + 0.2 * fine.r);
      let ndv = max(dot(N, -V), 0.0);
      albedo *= 1.0 + 0.35 * pow(1.0 - ndv, 3.0);
    }
    case 8u: { // light lens
      rough = 0.08;
      let ch = u32(in.mat.w + 0.5);
      let P4 = O.params[4];
      let P5 = O.params[5];
      var on = 0.0;
      var k = 0.0;
      switch ch {
        case 0u, 1u, 2u: { on = step(999.0, P5.x); k = mix(0.08, 0.6, night); }
        case 3u: { on = P5.y; k = 3.0; }
        case 4u: { on = P5.z; k = mix(0.5, 0.6, night); }
        case 5u: { on = P5.w; k = mix(0.3, 0.8, night); }
        case 6u: { on = step(0.999, P4.z); k = mix(0.05, 0.01, night); }
        case 7u: { on = step(P4.z, 0.001); k = mix(0.05, 0.01, night); }
        case 9u, 10u, 11u: { on = select(0.0, 1.0, u32(G.av[7].z + 0.5) == ch - 8u); k = mix(0.05, 0.01, night); }
        case 12u: { on = step(O.params[3].w, -1.0); k = mix(0.05, 0.01, night); }
        default: { on = 1.0; k = 0.004; }
      }
      emit = in.col.rgb * on * k * G.sun_dir.w;
      if (ch == 5u) { emit *= 0.6 + 0.4 * smoothstep(1.0, 0.0, length(in.uv)); }
      albedo = in.col.rgb * 0.15;
      ssr = 0.5;
    }
    case 9u: { // instrument face under glass
      let g = gauge(u32(in.mat.w + 0.5), in.uv, max(duv * 1.2, 0.004));
      albedo = g.rgb;
      rough = 0.04;
      spec_k = 0.5;
      emit = g.rgb * g.a * G.sun_dir.w * 0.0035 * night;
    }
    case 10u: { // matte black: scuffed
      rough = 0.65 + 0.2 * fine.g;
      albedo *= 0.8 + 0.5 * smoothstep(0.6, 0.9, fine.a);
      spec_k = 0.5;
    }
    case 11u: { // exhaust: heat-tinted, sooted at the outlet
      metal = 0.75;
      rough = 0.45;
      let t = sat((L.y + 0.45) / -0.3);
      albedo = mix(vec3f(0.42, 0.33, 0.20), vec3f(0.18, 0.16, 0.20), t) * (0.6 + 0.6 * fine.r);
      albedo = mix(albedo, vec3f(0.35, 0.18, 0.08), smoothstep(0.55, 0.8, ns.b) * 0.6);
      albedo = mix(albedo, vec3f(0.02), smoothstep(-2.2, -2.11, L.z));
    }
    case 12u: { // screw head: a cross recess, paint worn off the rim
      let q = in.uv;
      let cr = min(max(abs(q.x) - 0.15, abs(q.y) - 0.62), max(abs(q.y) - 0.15, abs(q.x) - 0.62));
      let slot = 1.0 - smoothstep(-0.05, 0.05, cr);
      let kind = in.mat.w;
      metal = select(1.0, select(0.0, 0.4, kind > 1.5), kind > 0.5);
      rough = select(0.3, select(0.18, 0.5, kind > 1.5), kind > 0.5);
      if (kind > 0.5 && kind < 1.5) {
        let worn = smoothstep(0.6, 0.85, length(q)) * smoothstep(0.4, 0.7, fine.g) + slot * 0.6;
        albedo = mix(albedo, vec3f(0.5, 0.5, 0.52), sat(worn));
        metal = sat(worn);
      }
      albedo *= 1.0 - slot * 0.9;
      ao *= 1.0 - slot * 0.7;
    }
    case 13u: { // propeller: grey face, black back, painted tips, eroded edge
      let r = in.uv.x;
      let front = in.uv.y > 0.0;
      albedo = select(vec3f(0.018), vec3f(0.30, 0.30, 0.31), front);
      rough = select(0.75, 0.4, front);
      let tip = smoothstep(0.864, 0.866, r);
      let band = smoothstep(0.865, 0.867, r) * smoothstep(0.885, 0.883, r);
      albedo = mix(albedo, vec3f(0.78, 0.78, 0.74), tip);
      albedo = mix(albedo, vec3f(0.5, 0.03, 0.02), band);
      let ero = smoothstep(0.5, 0.95, in.wear) * smoothstep(0.35, 0.9, r) * smoothstep(0.4, 0.7, fine.r);
      albedo = mix(albedo, vec3f(0.6, 0.6, 0.62), ero);
      metal = ero;
    }
    case 14u: { // backlit display under glass
      albedo = vec3f(0.01);
      rough = 0.05;
      emit = display(u32(in.mat.w + 0.5), in.uv, max(px, 0.00003)) * G.sun_dir.w * mix(0.09, 0.012, night);
    }
    case 17u: { // printed legend: placards, key tops, lettering on the panel
      let lg = legend(u32(in.mat.w + 0.5), in.uv, max(in.wear, 0.05), max(duv * 0.9, 0.012));
      let k = pt - P_INK;
      var ink_c = select(vec3f(0.012), vec3f(0.7, 0.7, 0.67), dot(albedo, vec3f(0.33)) < 0.2);
      switch k {
        case 1u, 9u: { ink_c = vec3f(0.72, 0.72, 0.69); }
        case 2u: { ink_c = vec3f(0.012); }
        case 3u: { ink_c = vec3f(0.55, 0.03, 0.02); }
        case 4u, 7u: { ink_c = vec3f(0.08, 0.5, 0.12); }
        case 5u, 8u: { ink_c = vec3f(0.7, 0.4, 0.04); }
        case 6u: { ink_c = vec3f(0.1, 0.45, 0.6); }
        default: {}
      }
      var lit = k >= 7u && k <= 9u;
      if (k == 10u || k == 11u) {
        lit = (G.av[17].w > 0.5) == (k == 11u);
        ink_c = select(vec3f(0.72, 0.72, 0.69), vec3f(0.08, 0.5, 0.12), lit);
      }
      // Lit legends (annunciators) glow; the rest are paint, lit by the cabin.
      if (lit) { emit = ink_c * lg * G.sun_dir.w * mix(0.03, 0.006, night); }
      albedo = mix(albedo * cav, ink_c, lg);
      rough = 0.55 - 0.15 * lg;
      spec_k = 0.5;
    }
    case 18u: { // moulded thermoplastic: semi-gloss, pebble grained, polished
      // and a shade lighter where hands have worked it for years
      let wear = sat(in.wear);
      rough = mix(0.36 + 0.08 * fine.g, 0.17, wear);
      albedo *= cav * (0.94 + 0.12 * fine.r) * (1.0 + 0.9 * wear);
      albedo += vec3f(0.006, 0.0055, 0.005) * wear;
      spec_k = 0.85;
    }
    default: {}
  }

  // Damage. The inside of a torn skin: primer, stringers and ribs, no paint.
  let exterior = pt == P_WING || pt == P_TAIL || pt == P_CTRL || pt == P_FUSE || pt == P_COWL;
  if (torn() && back && exterior) {
    var inner = vec3f(0.30, 0.36, 0.24) * (0.7 + 0.5 * fine.g);
    let rib = line((fract((abs(L.x) - 0.62) / 0.305 + 0.5) - 0.5) * 0.305, 0.012);
    let str_ = line((fract(L.y / 0.09 + 0.5) - 0.5) * 0.09, 0.006) * select(0.0, 1.0, pt == P_FUSE);
    inner *= 1.0 - 0.5 * max(rib, str_);
    albedo = inner;
    metal = 0.0;
    rough = 0.6;
    spec_k = 0.5;
    ssr = 0.0;
    emit = vec3f(0.0);
    // Open to the sky through the break: more light gets in than the bake knew.
    ao = max(ao, 0.55);
  }
  // The torn edge: bare, crumpled metal curling back from the break.
  if (torn()) {
    let rip = smoothstep(-0.05, -0.004, td);
    let shred = nz(L * 40.0).r;
    albedo = mix(albedo, vec3f(0.36, 0.37, 0.39) * (0.5 + 0.8 * shred), rip);
    metal = mix(metal, 0.85, rip);
    rough = mix(rough, 0.5, rip);
    N = normalize(N + (nz(L * 23.0).gba - 0.5) * rip * 1.2);
    ao *= 1.0 - 0.35 * rip;
  }
  // Scrapes and dents from trees, roofs and the ground, streaked back along
  // the airflow; green smears where foliage went over the leading edges.
  if (O.dmg.z > 0.0 && exterior && (id == M_LIVERY || id == M_PAINT || id == M_SATIN)) {
    let scuff = O.dmg.z;
    // Where it gets knocked: leading edges, the belly, and patches at random.
    let where_ = sat(in.wear * 1.5 + sat(-in.Nl.y) * 0.5) * 0.6 + 0.6 * smoothstep(0.55, 0.8, nz(L * 1.7).a);
    let sc = nz(vec3f(L.x * 9.0, L.y * 9.0, L.z * 1.3));
    let scratch = smoothstep(0.84 - 0.2 * scuff * where_, 0.9 - 0.2 * scuff * where_, sc.r) * scuff * where_;
    albedo = mix(albedo, vec3f(0.5, 0.5, 0.52), scratch * 0.8);
    metal = max(metal, scratch * 0.7);
    rough = mix(rough, 0.4, scratch);
    let sap = smoothstep(0.4, 0.95, in.wear) * scuff * smoothstep(0.45, 0.7, sc.b);
    albedo = mix(albedo, vec3f(0.12, 0.16, 0.05), sap * 0.5);
    // Dents.
    N = normalize(N + (nz(L * 4.0).gba - 0.5) * 0.3 * scuff * where_ * smoothstep(0.5, 0.75, nz(L * 2.3).r));
  }

  // Wreckage: soot and burn-through.
  let cn = nz(L * 0.35 + O.glow.w);
  let char = clamp(O.tint.a * 1.6 - cn.g * 0.7, 0.0, 1.0);
  albedo = mix(albedo, vec3f(0.015, 0.013, 0.012), char);
  rough = mix(rough, 0.9, char);
  metal *= 1.0 - char;
  ssr *= 1.0 - char;

  // Light: sun (with the aircraft's own fine shadow), sky, ground bounce, moon.
  let sh = shadow_at(in.P, Ng);
  let Ls = G.sun_dir.xyz;
  let ndl = max(dot(N, Ls), 0.0);
  let ndv = max(dot(N, -V), 1e-3);
  let H = normalize(Ls - V);
  let a = max(rough * rough, 0.002);
  let F0 = mix(vec3f(0.04), albedo, metal);
  let Fs = F0 + (1.0 - F0) * pow(1.0 - max(dot(-V, H), 0.0), 5.0);
  let spec = l.sun * ggx(max(dot(N, H), 0.0), a) * vis(ndv, ndl, a) * Fs * ndl * sh * spec_k;
  // Inside the cabin, light bounces around off every surface: a fill that the
  // occlusion term alone would miss.
  let inside = step(abs(L.x), 0.58) * step(-1.42, L.z) * step(L.z, 1.5) * step(L.y, 0.62) * select(0.0, 1.0, id != M_LIVERY && pt != P_FUSE && pt != P_COWL);
  // (The baked occlusion already counts only the sky seen through the
  // windows; the eye adapts to the dimmer cabin, main.rs / cockpit.rs.)
  let amb_ao = mix(ao * ao * (3.0 - 2.0 * ao), 0.06 + 0.94 * ao, inside);
  let fill = (l.amb * 0.2 + l.sun * max(dot(l.upn, Ls), 0.0) * 0.03) * (0.25 + 0.75 * ao) * inside;
  let bounce = l.sun * max(dot(l.upn, Ls), 0.0) * 0.05 * sat(0.5 - 0.5 * dot(N, l.upn)) + l.sun * max(dot(l.upn, Ls), 0.0) * 0.025;
  let moon = moon_light(l.upn, l.h) * max(dot(N, G.moon.xyz), 0.0);
  let diffuse = albedo * (1.0 - metal) * ((l.sun * ndl * sh + moon) / PI + (l.amb * (0.55 + 0.45 * dot(N, l.upn)) + bounce) * amb_ao + fill + point_light(in.P, N));
  let R = reflect(V, N);
  let env_sharp = env_reflect(in.P, R, l.upn, false);
  let env_soft = sky_lut(normalize(mix(R, l.upn, 0.5))) * 0.9;
  let Fe = F0 + (max(vec3f(1.0 - rough), F0) - F0) * pow(1.0 - ndv, 5.0);
  let spec_occ = sat(pow(ndv + ao, 2.0) - 1.0 + ao) * ao;
  let envw = Fe * spec_occ * spec_k;
  var c = diffuse + spec + mix(env_sharp, env_soft, sat(rough * 1.6)) * envw;
  // The cabin has its own occlusion baked in; only the outside takes the screen-space kind.
  g_amb = albedo * (1.0 - metal) * (l.amb * (0.55 + 0.45 * dot(N, l.upn)) + bounce) * amb_ao * (1.0 - inside);
  // Instrument flood lighting at night, warm and dim, inside the cabin.
  c += albedo * vec3f(1.0, 0.62, 0.38) * G.sun_dir.w * 0.0025 * night * inside * ao;
  c += emit;
  // Embers along the charred edges while it burns.
  let ember = smoothstep(0.45, 0.7, cn.b) * smoothstep(0.2, 0.6, char) * O.glow.x;
  c += vec3f(1.0, 0.28, 0.04) * ember * G.sun_dir.w * 1.5;
  // Screen-space reflections (in the composite) only where they would show.
  let rw = dot(envw, vec3f(0.333));
  let reflect_w = select(0.0, rw, ssr > 0.0 && rough < 0.3 && rw > 0.09) * ssr;
  return Shaded(vec4f(c, 1.0), vec4f(N, -reflect_w), select(0.0, 1.0, kill), amb_share(c));
}

// ---------------------------------------------------------------- transparent pass

// How far a window bends the view through it (radians along its two in-plane
// axes). Formed acrylic is never optically flat: broad lens-like swells, faint
// ripples drawn into the sheet, and worse where it is clamped at the frame and
// where the windshield is pulled round its corners.
fn glass_bend(g: vec2f, edge: f32, curve: f32) -> vec2f {
  let a = textureSampleLevel(t_wave, s_repeat, g * 0.8 + vec2f(0.31, 0.77), 0.0).rg * 2.0 - 1.0;
  let b = textureSampleLevel(t_wave, s_repeat, vec2f(g.x * 0.3, g.y * 2.4) + vec2f(0.61, 0.23), 0.0).rg * 2.0 - 1.0;
  let c = textureSampleLevel(t_wave, s_repeat, g * 2.7 + vec2f(0.13, 0.52), 0.0).rg * 2.0 - 1.0;
  let s = a * 0.005 + vec2f(b.x * 0.3, b.y) * 0.0026 + c * 0.0006;
  return s * (1.0 + 2.5 * edge + 1.5 * curve);
}
// What the inside of a window mirrors, seen from the cabin: the glareshield
// in the windshield (lit where the sun falls on it), elsewhere the dim cabin.
fn cabin_mirror(p0: vec3f, r: vec3f, l: Light, ls: vec3f) -> vec3f {
  var t = 0.01;
  for (var i = 0; i < 22; i++) {
    let p = p0 + r * t;
    let g = (GS_Z + 0.025 - p.z) / 0.46;
    if (g >= 0.0 && g <= 1.0 && abs(p.x) < 0.56 && p.y < 0.185 + 0.12 * g * g * g) {
      let up = normalize(O.model[1].xyz);
      let sg = shadow_at((O.model * vec4f(p, 1.0)).xyz, up);
      let weave = 0.75 + 0.5 * nz(p * 23.0).g;
      // Black fabric, a little dusty.
      return vec3f(0.055, 0.054, 0.056) * weave / PI * (l.sun * max(ls.y, 0.0) * sg + l.amb * 0.55);
    }
    if (p.y < 0.17 && p.z < GS_Z + 0.03) { break; }
    t += 0.03;
  }
  // Seats, lining, a shirt: lighter and darker patches as the eye moves.
  return l.amb * 0.035 * (0.5 + 1.0 * nz(r * 0.9 + vec3f(0.3, 0.1, 0.6)).r);
}
const GS_Z = -1.30; // cabin::PANEL_Z

@fragment fn fs_glass(in: VOut) -> @location(0) vec4f {
  let px = max(length(dpdx(in.P)), length(dpdy(in.P)));
  let id = u32(in.mat.x + 0.5);
  let V = normalize(in.P);
  var N = normalize(in.N);
  let from_inside = dot(N, V) > 0.0;
  if (from_inside) { N = -N; }
  let l = light_at(in.P);
  let sh = shadow_at(in.P, N);
  let Ls = G.sun_dir.xyz;
  if (id == M_PROPDISC) {
    // The blur of the spinning blades: their share of each ring, a slow
    // shutter beat, painted tips showing as a ring.
    let r = length(in.uv) * 0.975;
    if (r < 0.2 || r > 0.975) { discard; }
    let c = max(0.155 - 0.11 * pow((r - 0.55) / 0.42, 2.0), 0.05);
    var cover = 2.0 * c / (6.2831853 * r);
    let ang = atan2(in.L.y + 0.03, in.L.x);
    let beat = 0.65 + 0.35 * cos(2.0 * (ang - G.time.x * 1.9));
    let tip = smoothstep(0.86, 0.87, r);
    // One blade snapped: only the inner part of the disc is swept twice.
    if (torn()) { cover *= select(0.5, 1.0, r < 0.45); }
    let lit = l.sun * max(dot(N, Ls), 0.0) * sh / PI + l.amb * 0.8;
    let back = from_inside == false && dot(in.N, -V) > 0.0;
    var col = select(vec3f(0.30), vec3f(0.02), dot(in.N, V) < 0.0);
    col = mix(col, vec3f(0.78, 0.78, 0.74), tip);
    let alpha = sat(cover * beat * O.tint.x * (1.0 - smoothstep(0.955, 0.975, r)) * 1.3);
    let _b = back;
    return vec4f(col * lit * alpha, alpha);
  }
  let d = window(in.L);
  let cov = 1.0 - smoothstep(-px, px, d);
  if (cov <= 0.0) { discard; }
  let ndv = max(dot(N, -V), 0.0);
  let F = 0.04 + 0.96 * pow(1.0 - ndv, 5.0);
  let R = reflect(V, N);
  // The body frame (rigid): where the eye is, and the window's own axes.
  let ml = transpose(mat3x3f(O.model[0].xyz, O.model[1].xyz, O.model[2].xyz));
  let eye_l = -(ml * O.model[3].xyz);
  let in_cabin = from_inside && abs(eye_l.x) < 0.6 && eye_l.y > -0.5 && eye_l.y < 0.85 && eye_l.z > -1.3 && eye_l.z < 1.6;
  let wind = abs(in.Nl.x) < 0.5;
  let tb = select(vec3f(0.0, 0.0, 1.0), vec3f(1.0, 0.0, 0.0), wind);
  let bb = select(vec3f(0.0, 1.0, 0.0), vec3f(0.0, 0.454, 0.891), wind);
  let g2 = vec2f(dot(in.L, tb), dot(in.L, bb));
  // Looking out, the glass mostly mirrors the dim cabin.
  var env = l.amb * 0.035;
  if (!from_inside) { env = env_reflect(in.P, R, l.upn, true); }
  // A sheet has two faces, and from inside both mirror the cabin.
  if (in_cabin) { env = cabin_mirror(in.L, ml * R, l, ml * Ls) * 2.0 / (1.0 + F); }
  let H = normalize(Ls - V);
  let ndl = max(dot(N, Ls), 0.0);
  let glint = l.sun * ggx(max(dot(N, H), 0.0), 0.02) * vis(max(ndv, 1e-3), ndl, 0.02) * ndl * sh * (0.04 + 0.96 * pow(1.0 - max(dot(-V, H), 0.0), 5.0));
  // Dust, smudges, grime along the edges and bugs low on the windshield; they
  // light up when you look toward the sun.
  let L = in.L;
  let n1 = nz(L * 2.3);
  let n2 = nz(L * 17.0);
  var haze = 0.012 + 0.03 * smoothstep(0.45, 0.85, n1.r) + 0.02 * smoothstep(0.6, 0.9, n2.g);
  haze += 0.06 * smoothstep(-0.05, 0.0, d);
  // Dried rain: rings of grime left where drops evaporated, in clusters.
  var spots = 0.0;
  let spot_cs = 0.016;
  let fine = 1.0 - smoothstep(spot_cs * 0.06, spot_cs * 0.25, px);
  if (fine > 0.0) {
    let cl = smoothstep(0.5, 0.78, nz(L * 1.6 + vec3f(0.4, 0.0, 0.2)).g);
    if (cl > 0.0) {
      let cell = floor(g2 / spot_cs);
      var sp = 0.0;
      for (var j = -1; j <= 1; j++) { for (var i = -1; i <= 1; i++) {
        let c = cell + vec2f(f32(i), f32(j));
        if (hash2(c + 41.3) > 0.3) { continue; }
        let o = (c + vec2f(hash2(c + 7.7), hash2(c + 13.1))) * spot_cs;
        let rad = spot_cs * (0.15 + 0.5 * hash2(c + 23.9) * hash2(c + 29.3));
        let q = (g2 - o) / rad;
        let rr = length(q * vec2f(1.0, 1.0 + 0.3 * hash2(c + 3.3))) + 0.12 * (nz(vec3f(q * 0.8 + c, 0.5) * 0.2).r - 0.5);
        let ring = 1.0 - smoothstep(0.0, max(0.22, px * 1.2 / rad), abs(rr - 0.88));
        let fill = (1.0 - smoothstep(0.75, 0.95, rr)) * 0.3;
        sp = max(sp, max(ring, fill));
      } }
      spots = sp * cl * fine;
      haze += spots * 0.05;
    }
  }
  let bugs = smoothstep(0.86, 0.9, nz(L * 12.0).a) * step(L.z, -1.25) * smoothstep(0.55, 0.2, L.y) * (1.0 - smoothstep(0.002, 0.008, px));
  let toward = pow(max(dot(V, Ls), 0.0), 6.0);
  let lit = l.sun * sh * (0.15 + 2.5 * toward) + l.amb * 0.6;
  var rgb = env * F + glint + haze * lit * 0.35 + vec3f(0.05, 0.04, 0.02) * bugs * (l.amb + l.sun * sh * 0.2);
  // The spots scatter forward: they glow round the sun, and are faint grey otherwise.
  let fwd = max(dot(V, Ls), 0.0);
  rgb += spots * (l.amb * 0.02 + l.sun * sh * (0.003 + 0.06 * pow(fwd, 6.0) + 0.5 * pow(fwd, 60.0)));
  var trans = (1.0 - F) * (1.0 - haze) * (1.0 - bugs * 0.9) * 0.93;
  // Hairline scratches from years of wiping, fixed in the plastic. Each one
  // scatters sunlight only when it lies across the line to the sun, so the
  // lit ones ring the sun and slide round as the head moves.
  let face = dot(V, Ls);
  if (face > 0.2) {
    let dv = V - Ls;
    let d2 = vec2f(dot(dv, normalize((O.model * vec4f(tb, 0.0)).xyz)), dot(dv, normalize((O.model * vec4f(bb, 0.0)).xyz)));
    let dn = d2 / max(length(d2), 1e-5);
    let cs = 0.014;
    let cell = floor(g2 / cs);
    let w = max(px * 0.7, 0.00005);
    var sc = 0.0;
    for (var j = -1; j <= 1; j++) { for (var i = -1; i <= 1; i++) {
      let c = cell + vec2f(f32(i), f32(j));
      if (hash2(c) > 0.85) { continue; }
      // Mostly the circular strokes of a polishing cloth, some random.
      let o = (c + vec2f(hash2(c + 3.1), hash2(c + 5.7))) * cs;
      let swirl = normalize(vec2f(-(o.y - 0.4), o.x + 0.1) + vec2f(1e-4));
      let ra = hash2(c + 17.3) * 3.14159;
      let sd = normalize(mix(vec2f(cos(ra), sin(ra)), swirl, step(0.35, hash2(c + 2.9))));
      let len = cs * (0.8 + 2.2 * hash2(c + 9.2));
      let q = g2 - o;
      let along = dot(q, sd);
      let across = abs(q.x * sd.y - q.y * sd.x);
      let ln = (1.0 - smoothstep(w * 0.5, w * 1.5, across)) * (1.0 - smoothstep(len * 0.3, len * 0.5, abs(along)));
      let m = 1.0 - abs(dot(sd, dn));
      sc = max(sc, ln * pow(m, 14.0) * (0.25 + 0.75 * hash2(c + 1.7)));
    } }
    sc *= sqrt(min(1.0, 0.00015 / w));
    rgb += l.sun * sh * sc * (0.015 + 0.6 * pow(face, 18.0) + 12.0 * pow(face, 120.0)) * 1.6;
    // The ones too fine to see one by one, and the smears a rag leaves: a
    // milky, blotchy glare round the sun.
    let smear = 0.35 + 1.3 * smoothstep(0.3, 0.8, n1.g) + 0.5 * n2.b;
    rgb += l.sun * sh * smear * (0.002 + 0.03 * pow(face, 24.0) + 0.12 * pow(face, 400.0)) * 0.5;
  }
  if (L.z < -0.95) {
    // Engine oil blown back over the windshield: a brown film, thickest low
    // down, drawn up and back by the airflow into streaks.
    let oil = O.dmg2.x;
    if (oil > 0.0) {
      let st = nz(vec3f(L.x * 14.0, L.y * 2.2 - L.z * 1.6, 0.3));
      let low = 1.0 - clamp((L.y - 0.05) / 0.8, 0.0, 1.0);
      let film = clamp((st.r * 0.7 + st.g * 0.45 + low * 0.7 - 1.05 + oil * 1.1) * 2.5, 0.0, 1.0) * smoothstep(0.0, 0.15, oil);
      rgb += vec3f(0.22, 0.13, 0.05) * film * (l.amb * 0.8 + l.sun * sh * 0.25 + l.sun * toward * 0.6);
      trans *= 1.0 - film * 0.92;
    }
    // A crack: radial spokes with rings between, scattering the light.
    let size = O.dmg2.w;
    if (size > 0.0) {
      let q = vec2f(L.z, L.y) - O.dmg2.yz;
      let r = length(q);
      if (r < size * 1.05) {
        let th = atan2(q.y, q.x);
        let k = round(th / 0.8976);
        let ak = k * 0.8976 + 0.25 * sin(k * 4.7) + 0.35 * (nz(vec3f(r * 5.0, k * 0.3, 0.7)).r - 0.5);
        let spoke = (1.0 - smoothstep(0.0, px * 1.5 + 0.0012, abs(sin(th - ak)) * r)) * step(r, size * (0.75 + 0.25 * nz(vec3f(k, 0.2, 0.4)).g));
        let ring = (1.0 - smoothstep(0.0, px * 1.5 + 0.001, abs(fract(r / (size * 0.28) + 0.3 * nz(vec3f(th, 0.5, 0.1)).r) - 0.5) * size * 0.28)) * step(r, size * 0.7) * step(size * 0.08, r);
        let web = max(spoke, ring * 0.7) * (1.0 - smoothstep(size * 0.6, size, r)) + (1.0 - smoothstep(0.0, size * 0.1, r)) * 0.6;
        rgb += web * (l.amb * 0.9 + l.sun * sh * (0.08 + 0.5 * toward));
        trans *= 1.0 - web * 0.7;
      }
    }
  }
  if (in_cabin) {
    // From inside, the glass replaces what is behind it: the view out, bent
    // by the acrylic and tinted by it (darker in a band along the top of the
    // windshield). Whatever lies in front of the glass is not bent.
    var tint = vec3f(0.95, 0.98, 0.965);
    if (wind && L.z < -0.95) { tint *= mix(vec3f(1.0), vec3f(0.62, 0.72, 0.69), smoothstep(0.64, 0.77, L.y)); }
    let edge = 1.0 - smoothstep(0.0, 0.08, -d);
    let curve = select(0.0, smoothstep(0.12, 0.45, abs(in.Nl.x)), wind);
    let bend = glass_bend(g2, edge, curve);
    let dw = (O.model * vec4f(tb * bend.x + bb * bend.y, 0.0)).xyz;
    var seen = textureLoad(t_scene, vec2i(in.clip.xy), 0).rgb;
    let cp = G.view_proj * vec4f(V + dw, 0.0);
    if (cp.w > 1e-4) {
      let uv = vec2f(0.5 + 0.5 * cp.x / cp.w, 0.5 - 0.5 * cp.y / cp.w);
      let q = vec2i(clamp(uv * G.screen.xy, vec2f(0.0), G.screen.xy - 1.0));
      if (textureLoad(t_gdepth, q, 0) <= in.clip.z) { seen = textureSampleLevel(t_scene, s_clamp, uv, 0.0).rgb; }
    }
    return vec4f((rgb + seen * trans * tint) * cov, cov);
  }
  let alpha = 1.0 - trans;
  return vec4f(rgb * cov, alpha * cov);
}
