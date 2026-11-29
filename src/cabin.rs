//! The cabin: lining and carpet, the instrument panel with its gauges, radios,
//! switches and breakers, the moving controls, seats and belts, and the glass.
use crate::airframe::*;
use glam::{Mat3, Quat, Vec2, Vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

pub const PANEL_Z: f32 = -1.30;
const FLOOR_Y: f32 = -0.585;

/// Instrument ids (vertex `mat.w` on GAUGE); keep in step with plane.wgsl.
pub mod gauge {
    pub const ASI: f32 = 0.0;
    pub const AI: f32 = 1.0;
    pub const ALT: f32 = 2.0;
    pub const TC: f32 = 3.0;
    pub const HI: f32 = 4.0;
    pub const VSI: f32 = 5.0;
    pub const TACH: f32 = 6.0;
    pub const MP: f32 = 7.0;
    pub const FUEL_L: f32 = 8.0;
    pub const FUEL_R: f32 = 9.0;
    pub const OIL_T: f32 = 10.0;
    pub const OIL_P: f32 = 11.0;
    pub const AMPS: f32 = 12.0;
    pub const SUCTION: f32 = 13.0;
    pub const CLOCK: f32 = 14.0;
    pub const CDI: f32 = 15.0;
    pub const EGT: f32 = 16.0;
    pub const COMPASS: f32 = 17.0;
    pub const CHT: f32 = 18.0;
    pub const FUEL_SEL: f32 = 19.0;
    pub const OAT: f32 = 20.0;
    /// the second course indicator (VOR only)
    pub const CDI2: f32 = 21.0;
    /// the flight hour recorder
    pub const HOBBS: f32 = 22.0;
}

const PANEL_COL: Mat = mt(mat::PLASTIC, 0.035, 0.036, 0.038);
const TRIM: Mat = mt(mat::PLASTIC, 0.30, 0.29, 0.27);
const UPHOLSTERY: Mat = mt(mat::FABRIC, 0.085, 0.09, 0.105);
const STRAP: Mat = mt(mat::FABRIC, 0.05, 0.055, 0.065);
const KNOB: Mat = mt(mat::MOULD, 0.02, 0.02, 0.022).pat(pat::GRAIN);

pub fn build(b: &mut Builder) {
    let mut m = Mesh::default();
    lining(&mut m);
    panel(&mut m);
    pedestal(&mut m);
    seats(&mut m);
    fittings(&mut m);
    extras(&mut m);
    b.fixed("cabin", G_FUSE, m);
    controls(b);
    glass(b);
}

/// Quad with a [-1, 1] local frame, facing ax x ay.
fn rect(m: &mut Mesh, mm: &Mat, c: Vec3, ax: Vec3, ay: Vec3, hx: f32, hy: f32) {
    let n = ax.cross(ay).normalize();
    let base = m.v.len() as u32;
    for (u, v) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        m.push(c + ax * (u * hx) + ay * (v * hy), n, [u, v], mm, 0.0);
    }
    m.i.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}
fn circle(c: Vec2, r: f32, n: usize) -> Vec<Vec2> {
    (0..n).map(|k| { let a = -(k as f32) / n as f32 * TAU; c + Vec2::new(a.cos(), a.sin()) * r }).collect()
}
/// Strap or bar between two points, `w` wide, lying flat against `n`.
fn strap(m: &mut Mesh, mm: &Mat, a: Vec3, c: Vec3, n: Vec3, w: f32, t: f32) {
    let d = (c - a).normalize();
    let x = n.cross(d).normalize();
    let rot = Quat::from_mat3(&Mat3::from_cols(x, d, x.cross(d)));
    m.rbox(mm, (a + c) * 0.5, Vec3::new(w * 0.5, (c - a).length() * 0.5, t * 0.5), t * 0.45, rot);
}

// ---------------------------------------------------------------- shell

fn inner(z: f32) -> Sec {
    let mut s = sec(z);
    s.w -= 0.035;
    s.top -= 0.045;
    s
}
/// Half width of the cabin lining at station z, height y.
fn inner_x(z: f32, y: f32) -> f32 {
    let s = inner(z);
    let (mut a, mut c) = (0.0f32, PI);
    for _ in 0..30 {
        let mid = (a + c) * 0.5;
        if sec_pt(&s, mid).y > y { a = mid } else { c = mid }
    }
    sec_pt(&s, (a + c) * 0.5).x
}

/// Height of the cabin lining's roof at station z, lateral position x.
fn inner_top_y(z: f32, x: f32) -> f32 {
    let s = inner(z);
    let x = x.abs();
    let (mut a, mut c) = (0.0f32, FRAC_PI_2);
    for _ in 0..30 {
        let mid = (a + c) * 0.5;
        if sec_pt(&s, mid).x < x { a = mid } else { c = mid }
    }
    sec_pt(&s, (a + c) * 0.5).y
}

fn lining(m: &mut Mesh) {
    // Side walls and headliner, one side then its mirror; the windows are cut
    // out of it in the shader, as they are out of the skin.
    let (z0, z1) = (-2.03f32, 1.55f32);
    let nz = 110;
    let nt = 60;
    let mut side = Mesh::default();
    let rows: Vec<Vec<_>> = (0..=nz)
        .map(|i| {
            let z = z0 + (z1 - z0) * i as f32 / nz as f32;
            let s = inner(z);
            let (mut a, mut c) = (0.0f32, PI);
            // (A little below the carpet, so no light shows along the seam.)
            for _ in 0..30 {
                let mid = (a + c) * 0.5;
                if sec_pt(&s, mid).y > FLOOR_Y - 0.015 { a = mid } else { c = mid }
            }
            let thf = a;
            let mut arc = 0.0;
            let mut prev = sec_pt(&s, 0.0);
            (0..=nt)
                .map(|k| {
                    let p = sec_pt(&s, k as f32 / nt as f32 * thf);
                    arc += (p - prev).length();
                    prev = p;
                    (Vec3::new(p.x, p.y, z), [z, arc], 0.0)
                })
                .collect()
        })
        .collect();
    side.grid(&TRIM.pat(pat::LINING), &rows, false, true);
    for v in &mut side.v {
        let y = v.pos[1];
        let c = if y > 0.47 {
            Vec3::new(0.50, 0.49, 0.46)
        } else if y < -0.36 {
            Vec3::new(0.10, 0.10, 0.10)
        } else {
            Vec3::new(0.30, 0.29, 0.27)
        };
        v.col = [c.x, c.y, c.z, 1.0];
        if y > 0.47 {
            v.mat[0] = mat::FABRIC;
        }
    }
    let l = side.mirror_x();
    m.append(&side);
    m.append(&l);
    // Baggage bulkhead.
    let s = inner(z1);
    let ring: Vec<Vec3> = (0..48).map(|k| { let p = sec_pt(&s, k as f32 / 48.0 * TAU); Vec3::new(p.x, p.y.max(FLOOR_Y), z1) }).collect();
    m.fan(&TRIM, Vec3::new(0.0, 0.0, z1), &ring, Vec3::NEG_Z);
    // Carpet, rising toward the firewall in the footwells, with the nose wheel hump.
    let floor_y = |z: f32| if z > -1.62 { FLOOR_Y } else { FLOOR_Y + (-1.62 - z) * 0.28 };
    let carpet = mt(mat::FABRIC, 0.045, 0.048, 0.055).pat(pat::CARPET);
    m.patch(&carpet, 80, 16, false, |a, c| {
        let z = z0 + (z1 - z0) * a;
        // Wall to wall: tucked a little under the lining where it meets the floor.
        let x = (c - 0.5) * 2.0 * (inner_x(z, floor_y(z)) + 0.008);
        (Vec3::new(x, floor_y(z), z), [z, x], 0.0)
    });
    // The nose wheel stows under the hump, through a notch in the firewall.
    let hump = [(-2.07f32, -0.17f32), (-1.86, -0.17), (-1.86, 0.17), (-2.07, 0.17)];
    cover(m, &carpet, &hump, -0.29, &[true, true, true, false]);
    // The main gear legs fold into troughs under the rear floor, the wheels
    // into tubs in the baggage area.
    let mut tubs = Mesh::default();
    cover(&mut tubs, &carpet, &[(0.20, 0.355), (1.13, 0.17), (1.13, 0.46), (0.20, 0.46)], -0.455, &[true, false, true, true]);
    cover(&mut tubs, &carpet, &[(1.13, 0.0), (1.549, 0.0), (1.549, 0.46), (1.13, 0.46)], -0.235, &[false, true, true, true]);
    m.append(&tubs.mirror_x());
    m.append(&tubs);
    // Firewall.
    for (x0, x1, y0) in [(-0.55f32, -0.145f32, -0.47f32), (-0.145, 0.145, -0.30), (0.145, 0.55, -0.47)] {
        // Inside the lining at its front edge: its top corners would
        // otherwise stand up through the cowl deck in front of the windshield.
        m.patch(&GREY, 6, 6, false, |a, c| {
            let x = x0 + (x1 - x0) * a;
            let top = 0.30f32.min(inner_top_y(-2.03, x) - 0.005);
            let y = y0 + (top - y0) * c;
            let x = x.signum() * x.abs().min(inner_x(-2.03, y) - 0.005);
            (Vec3::new(x, y, -2.03), [x, y], 0.0)
        });
    }
    // Seat rails.
    for xs in [-0.27f32, 0.27] {
        for dx in [-0.15f32, 0.15] {
            m.rbox(&ALU.pat(pat::KNURL), Vec3::new(xs + dx, FLOOR_Y + 0.008, -0.62), Vec3::new(0.012, 0.009, 0.42), 0.003, Quat::IDENTITY);
        }
    }
    // Door armrests, handles and window latches.
    for sx in [-1.0f32, 1.0] {
        m.rbox(&mt(mat::PLASTIC, 0.22, 0.21, 0.2), Vec3::new(sx * 0.515, -0.07, -0.95), Vec3::new(0.035, 0.028, 0.2), 0.02, Quat::IDENTITY);
        m.rbox(&CHROME, Vec3::new(sx * 0.53, 0.09, -0.66), Vec3::new(0.008, 0.008, 0.05), 0.006, Quat::from_rotation_x(0.3));
        m.rbox(&BLACK, Vec3::new(sx * 0.538, 0.09, -0.66), Vec3::new(0.004, 0.025, 0.06), 0.004, Quat::IDENTITY);
        m.rbox(&KNOB, Vec3::new(sx * 0.53, 0.115, -0.98), Vec3::new(0.01, 0.006, 0.03), 0.004, Quat::IDENTITY);
        // Air vents at the top corners of the windshield.
        let c = Vec3::new(sx * 0.47, 0.545, -0.93);
        m.lathe(&KNOB, c, Vec3::new(-sx * 0.3, -1.0, 0.5), &[[0.03, -0.004], [0.03, 0.0], [0.024, 0.006], [0.02, 0.006]], 20, false);
        m.dome(&mt(mat::PLASTIC, 0.12, 0.12, 0.12), c, Vec3::new(-sx * 0.3, -1.0, 0.5), 0.02, 0.012, 14, 0.0);
        // Sun visors, folded up.
        m.rbox(&mt(mat::PLASTIC, 0.06, 0.07, 0.06), Vec3::new(sx * 0.27, 0.565, -0.93), Vec3::new(0.16, 0.004, 0.065), 0.004, Quat::from_rotation_x(0.12));
        m.tube(&CHROME, &[Vec3::new(sx * 0.10, 0.575, -0.995), Vec3::new(sx * 0.44, 0.575, -0.995)], &|_| 0.004, 6, true);
    }
    // Dome light.
    m.lathe(&mt(mat::PLASTIC, 0.7, 0.7, 0.66), Vec3::new(0.0, inner(-0.2).top, -0.2), Vec3::NEG_Y, &[[0.04, 0.0], [0.04, 0.006], [0.032, 0.012], [0.0, 0.014]], 20, true);
}

// ---------------------------------------------------------------- instrument panel

/// (instrument, x, y, face radius). The flight instruments in a T before the
/// pilot with the two course indicators beside them, manifold pressure and
/// revs under them; the engine cluster to their left (fuel, oil, cylinder
/// head, ammeter, clock); suction, exhaust gas and the hour recorder on the
/// right, as in the 172RG handbook's panel (fig. 7-2).
const GAUGES: [(f32, f32, f32, f32); 20] = [
    (gauge::ASI, -0.365, 0.090, 0.040),
    (gauge::AI, -0.270, 0.090, 0.040),
    (gauge::ALT, -0.175, 0.090, 0.040),
    (gauge::TC, -0.365, -0.005, 0.040),
    (gauge::HI, -0.270, -0.005, 0.040),
    (gauge::VSI, -0.175, -0.005, 0.040),
    (gauge::MP, -0.370, -0.105, 0.034),
    (gauge::TACH, -0.170, -0.105, 0.036),
    (gauge::CDI, -0.075, 0.090, 0.040),
    (gauge::CDI2, -0.075, -0.005, 0.040),
    (gauge::FUEL_L, -0.510, 0.105, 0.022),
    (gauge::FUEL_R, -0.450, 0.105, 0.022),
    (gauge::OIL_T, -0.510, 0.040, 0.022),
    (gauge::OIL_P, -0.450, 0.040, 0.022),
    (gauge::CHT, -0.510, -0.025, 0.022),
    (gauge::AMPS, -0.450, -0.025, 0.022),
    (gauge::CLOCK, -0.480, -0.093, 0.026),
    (gauge::SUCTION, 0.235, 0.100, 0.025),
    (gauge::EGT, 0.300, 0.100, 0.025),
    (gauge::HOBBS, 0.365, 0.100, 0.021),
];
const STACK: [f32; 4] = [-0.022, 0.162, -0.128, 0.152]; // x0, x1, y0, y1
/// The panel's face (the plane things are mounted on).
const F: f32 = PANEL_Z + 0.0005;
/// Where the control wheels' shafts come through the panel.
const YOKE_Y: f32 = -0.09;
const PANEL_RGB: Vec3 = Vec3::new(0.035, 0.036, 0.038);
const KEYCAP: Mat = mt(mat::PLASTIC, 0.055, 0.056, 0.06);
const BEZEL: Mat = mt(mat::PLASTIC, 0.045, 0.046, 0.05);

/// Ink for a legend (its pattern; see plane.wgsl).
mod ink {
    pub const AUTO: f32 = 20.0;
    pub const WHITE: f32 = 21.0;
    pub const LIT_GREEN: f32 = 27.0;
    /// the course indicator's source annunciator: lit green by the source in use
    pub const SRC_GPS: f32 = 30.0;
    pub const SRC_NAV: f32 = 31.0;
}

/// A printed legend (one of glyphs::LEGENDS) on a quad facing ax × ay, on a
/// ground of colour `bg`.
fn legend(m: &mut Mesh, text: &str, c: Vec3, ax: Vec3, ay: Vec3, hx: f32, hy: f32, inkc: f32, bg: Vec3) {
    let mm = mt(mat::LEGEND, bg.x, bg.y, bg.z).pat(inkc).x(crate::glyphs::legend_id(text) as f32);
    let n = ax.cross(ay).normalize();
    let base = m.v.len() as u32;
    // (The quad's aspect rides in the wear slot, for the shader to fit the text.)
    for (u, v) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        m.push(c + ax * (u * hx) + ay * (v * hy), n, [u, v], &mm, hx / hy);
    }
    m.i.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}
/// Lettering on the panel itself.
fn plac(m: &mut Mesh, text: &str, x: f32, y: f32, hx: f32, hy: f32) {
    legend(m, text, Vec3::new(x, y, F + 0.0003), Vec3::X, Vec3::Y, hx, hy, ink::WHITE, PANEL_RGB);
}
/// A push key with its legend on top.
fn key(m: &mut Mesh, c: Vec3, hx: f32, hy: f32, text: &str, inkc: f32) {
    m.rbox(&KEYCAP, c + Vec3::Z * 0.0016, Vec3::new(hx, hy, 0.0016), 0.0009, Quat::IDENTITY);
    if !text.is_empty() {
        legend(m, text, c + Vec3::Z * 0.0033, Vec3::X, Vec3::Y, hx * 0.86, hy * 0.78, inkc, KEYCAP.col);
    }
}
/// A round knob on its shaft, knurled round the side.
fn knob(m: &mut Mesh, mm: &Mat, c: Vec3, axis: Vec3, r: f32, h: f32) {
    m.lathe(&mm.pat(pat::KNURL), c, axis, &[[r * 0.97, 0.0], [r, h * 0.12], [r, h * 0.82], [r * 0.9, h], [0.0, h]], 24, false);
}
/// The concentric pair of tuning knobs a radio has: big outer, small inner.
fn concentric(m: &mut Mesh, c: Vec3, r: f32) {
    knob(m, &KNOB, c, Vec3::Z, r, 0.0065);
    knob(m, &KNOB, c + Vec3::Z * 0.0065, Vec3::Z, r * 0.6, 0.0075);
}
/// A knob with lobes or teeth round its rim (`square` crenellations, else
/// rounded scallops): the prop and mixture controls, for feel in the dark.
fn lobed(m: &mut Mesh, mm: &Mat, c: Vec3, axis: Vec3, r: f32, h: f32, lobes: f32, depth: f32, square: bool) {
    let ax = axis.normalize();
    let u = ax.any_orthonormal_vector();
    let w = ax.cross(u);
    let prof = [(0.25f32, 0.0f32), (0.95, 0.0), (1.0, 0.12), (1.0, 0.82), (0.93, 0.96), (0.7, 1.0), (0.0, 1.0)];
    let rows: Vec<Vec<(Vec3, [f32; 2], f32)>> = prof
        .iter()
        .map(|&(f, t)| {
            (0..=72)
                .map(|k| {
                    let a = k as f32 / 72.0 * TAU;
                    let s = (a * lobes).cos();
                    let bump = if square { (s * 6.0).clamp(-1.0, 1.0) * 0.5 + 0.5 } else { s * 0.5 + 0.5 };
                    // The lobes stand out on the rim; the face stays round.
                    let rr = r * f * (1.0 - depth * (1.0 - bump) * ((f - 0.6) / 0.4).clamp(0.0, 1.0));
                    (c + ax * (h * t) + (u * a.cos() + w * a.sin()) * rr, [a * r, t * h], 0.0)
                })
                .collect()
        })
        .collect();
    m.grid(mm, &rows, true, true);
}
/// A rocker switch in its bezel; `up` the way it is rocked.
fn rocker(m: &mut Mesh, x: f32, y: f32, mm: &Mat, up: bool, face: Option<&str>) {
    m.rbox(&BLACK, Vec3::new(x, y, F + 0.002), Vec3::new(0.0075, 0.0125, 0.002), 0.0015, Quat::IDENTITY);
    let rot = Quat::from_rotation_x(if up { -0.18 } else { 0.18 });
    let c = Vec3::new(x, y, F + 0.006);
    m.rbox(mm, c, Vec3::new(0.006, 0.0105, 0.004), 0.002, rot);
    if let Some(t) = face {
        legend(m, t, c + rot * Vec3::new(0.0, 0.0, 0.00405), rot * Vec3::X, rot * Vec3::Y, 0.0045, 0.0025, ink::WHITE, mm.col);
    }
}
/// A push-pull control: shaft, knob (`body` draws it at the given point,
/// facing aft), and its legend on the panel below.
fn push_pull(m: &mut Mesh, x: f32, y: f32, text: &str, body: &dyn Fn(&mut Mesh, Vec3)) {
    m.lathe(&BLACK, Vec3::new(x, y, F), Vec3::Z, &[[0.009, 0.0], [0.009, 0.002], [0.0055, 0.0035], [0.004, 0.0035]], 20, false);
    m.tube(&CHROME, &[Vec3::new(x, y, F - 0.01), Vec3::new(x, y, F + 0.012)], &|_| 0.0032, 10, false);
    body(m, Vec3::new(x, y, F + 0.012));
    plac(m, text, x, y - 0.021, 0.019, 0.0045);
}

fn panel(m: &mut Mesh) {
    let z = PANEL_Z;
    let outline: Vec<Vec2> = [(-0.545, -0.245), (0.545, -0.245), (0.545, 0.150), (0.30, 0.166), (0.0, 0.171), (-0.30, 0.166), (-0.545, 0.150)].iter().map(|&(x, y)| Vec2::new(x, y)).collect();
    let mut holes: Vec<Vec<Vec2>> = GAUGES.iter().map(|g| circle(Vec2::new(g.1, g.2), g.3 + 0.001, 32)).collect();
    holes.push(vec![Vec2::new(STACK[0], STACK[2]), Vec2::new(STACK[0], STACK[3]), Vec2::new(STACK[1], STACK[3]), Vec2::new(STACK[1], STACK[2])]);
    m.slab(&PANEL_COL.pat(pat::PANEL), &outline, &holes, Vec3::new(0.0, 0.0, z), Vec3::X, Vec3::Y, 0.012);
    // The glareshield: a padded shelf from the panel lip to the windshield.
    let gs = mt(mat::FABRIC, 0.03, 0.03, 0.032);
    m.patch(&gs, 24, 10, false, |a, c| {
        let x = (a - 0.5) * 1.09;
        let t = c;
        let zz = z + 0.025 - t * 0.46;
        let arch = 0.008 * (1.0 - (x / 0.55).powi(2));
        let y = 0.166 + arch + 0.022 * (t * PI).sin() * (1.0 - t).max(0.0).sqrt() + 0.12 * t * t * t;
        // Tucked under the cowl deck and the windshield at the sides.
        let y = y.min(fuse_top_y(zz, x) - 0.025);
        // ...and inside the side walls, which close in as they rise toward
        // the windshield (else the corners poke out through the skin).
        let xc = x.signum() * x.abs().min(inner_x(zz, y) - 0.012);
        let y = y.min(fuse_top_y(zz, xc) - 0.025);
        let xc = xc.signum() * xc.abs().min(inner_x(zz, y) - 0.012);
        (Vec3::new(xc, y, zz), [x, t], 0.0)
    });
    m.tube(&gs, &[Vec3::new(-0.545, 0.172, z + 0.022), Vec3::new(0.0, 0.180, z + 0.022), Vec3::new(0.545, 0.172, z + 0.022)], &|_| 0.012, 10, true);

    // Instruments: recessed face, bezel, mounting screws, and the knobs that
    // set them (each where a screw would be).
    for (k, &(id, x, y, r)) in GAUGES.iter().enumerate() {
        let c = Vec3::new(x, y, z - 0.010);
        m.disc(&mt(mat::GAUGE, 0.02, 0.02, 0.02).x(id), c, Vec3::Z, Vec3::Y, r, 48);
        m.lathe(&BLACK, c, Vec3::Z, &[[r, 0.0], [r, 0.0095], [r + 0.0035, 0.0125], [r + 0.0065, 0.0112], [r + 0.0068, 0.0098]], 48, false);
        let q = r * 1.06;
        let kr = (r * 0.2).clamp(0.0045, 0.0075);
        // (knob at lower left, lower right; its radius, height)
        let knobs: [Option<f32>; 2] = match id {
            _ if id == gauge::ALT => [Some(1.0), None],
            _ if id == gauge::HI => [Some(1.0), Some(1.0)],
            _ if id == gauge::CDI || id == gauge::CDI2 => [Some(1.0), None],
            _ if id == gauge::CLOCK => [None, Some(0.7)],
            _ => [None, None],
        };
        for (dx, dy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let p = Vec3::new(x + dx * q, y + dy * q, z + 0.0005);
            let kn = if dy < 0.0 { knobs[if dx < 0.0 { 0 } else { 1 }] } else { None };
            match kn {
                Some(s) => {
                    let kp = Vec3::new(x + dx * r * 0.93, y + dy * r * 0.93, F);
                    m.lathe(&CHROME, kp, Vec3::Z, &[[kr * s * 0.55, 0.0], [kr * s * 0.55, 0.004]], 10, false);
                    knob(m, &KNOB, kp + Vec3::Z * 0.004, Vec3::Z, kr * s, 0.008);
                }
                None => m.screw(&SCREW_BLACK, p, Vec3::Z, 0.0028, k as f32 * 4.0 + dx + dy * 2.0),
            }
        }
        // The attitude indicator's pitch trim knob, bottom centre.
        if id == gauge::AI {
            let kp = Vec3::new(x, y - r - 0.0045, F);
            knob(m, &KNOB, kp, Vec3::Z, 0.005, 0.007);
            m.rbox(&PAINT_WHITE, kp + Vec3::new(0.0, 0.0, 0.0071), Vec3::new(0.0006, 0.004, 0.0003), 0.0002, Quat::IDENTITY);
        }
    }
    // The CDI's source annunciator above it: GPS lit en route, NAV on an ILS.
    for (i, t) in ["NAV", "GPS"].iter().enumerate() {
        let c = Vec3::new(-0.094 + i as f32 * 0.038, 0.150, F + 0.002);
        m.rbox(&BLACK, c, Vec3::new(0.012, 0.0055, 0.002), 0.0012, Quat::IDENTITY);
        legend(m, t, c + Vec3::Z * 0.00205, Vec3::X, Vec3::Y, 0.0098, 0.0038, if i == 1 { ink::SRC_GPS } else { ink::SRC_NAV }, Vec3::splat(0.01));
    }
    // Hour recorder legend, the economy-mixture (EGT) and suction placards.
    plac(m, "HOURS", 0.365, 0.0655, 0.012, 0.0035);

    radios(m);
    lower_panel(m);

    // Glovebox (map compartment) door and latch.
    m.rbox(&PANEL_COL.pat(pat::PANEL), Vec3::new(0.42, -0.068, F + 0.003), Vec3::new(0.11, 0.045, 0.004), 0.003, Quat::IDENTITY);
    m.rbox(&CHROME, Vec3::new(0.42, -0.035, F + 0.008), Vec3::new(0.02, 0.004, 0.003), 0.002, Quat::IDENTITY);
    plac(m, "MAP", 0.42, -0.045, 0.012, 0.004);
    legend(m, "NO ACROBATIC|MANEUVERS", Vec3::new(0.30, 0.040, F + 0.0003), Vec3::X, Vec3::Y, 0.05, 0.011, ink::AUTO, Vec3::new(0.62, 0.6, 0.55));
    // Screws holding the panel's removable centre section.
    for (x, y) in [(-0.53f32, 0.135f32), (0.53, 0.135), (-0.54, -0.2415), (0.53, -0.2415), (-0.03, 0.158), (0.17, 0.158), (-0.03, -0.2415), (0.17, -0.2415)] {
        m.screw(&SCREW_BLACK, Vec3::new(x, y, F), Vec3::Z, 0.0028, x * 11.0 + y);
    }
}

/// The radio stack, top to bottom: audio panel, GPS/nav/com, nav/com,
/// transponder, autopilot, a blanking plate. Display windows are sized to
/// match the half sizes in plane.wgsl.
fn radios(m: &mut Mesh) {
    let units: [(f32, f32); 6] = [(0.152, 0.120), (0.118, 0.045), (0.043, -0.003), (-0.005, -0.045), (-0.047, -0.087), (-0.089, -0.126)];
    let fz = PANEL_Z + 0.0051;
    let cx = (STACK[0] + STACK[1]) * 0.5;
    let hx = (STACK[1] - STACK[0]) * 0.5 - 0.001;
    let disp = |m: &mut Mesh, id: f32, c: Vec2, h: Vec2| {
        m.rbox(&BLACK, Vec3::new(c.x, c.y, fz - 0.0005), Vec3::new(h.x + 0.0028, h.y + 0.0028, 0.001), 0.001, Quat::IDENTITY);
        rect(m, &mt(mat::DISPLAY, 0.0, 0.0, 0.0).x(id), Vec3::new(c.x, c.y, fz + 0.0007), Vec3::X, Vec3::Y, h.x, h.y);
    };
    let at = |x: f32, y: f32| Vec3::new(x, y, fz);
    let lab = |m: &mut Mesh, t: &str, x: f32, y: f32, w: f32, h: f32| legend(m, t, Vec3::new(x, y, fz + 0.0002), Vec3::X, Vec3::Y, w, h, ink::WHITE, BEZEL.col);
    for (k, &(y1, y0)) in units.iter().enumerate() {
        let cy = (y0 + y1) * 0.5;
        let hy = (y1 - y0) * 0.5 - 0.0012;
        m.rbox(&BEZEL, Vec3::new(cx, cy, PANEL_Z - 0.003), Vec3::new(hx, hy, 0.008), 0.0025, Quat::IDENTITY);
        for (dx, dy) in [(-1.0f32, -1.0f32), (1.0, 1.0)] {
            m.screw(&SCREW_BLACK, Vec3::new(cx + dx * (hx - 0.0035), cy + dy * (hy - 0.0028), fz), Vec3::Z, 0.0016, k as f32 * 3.0 + dx);
        }
    }
    // Audio selector: marker beacon lamps (outer, middle, inner) with their
    // sensitivity switch and test key; the receivers to listen to below, the
    // transmitter (mic) choice above; the intercom knob.
    for (i, (l, c, t)) in [(lamp::MARKER_O, Vec3::new(0.1, 0.3, 1.0), "O"), (lamp::MARKER_M, Vec3::new(1.0, 0.6, 0.08), "M"), (lamp::MARKER_I, Vec3::new(0.95, 0.95, 0.9), "I")].iter().enumerate() {
        let p = at(-0.0135 + i as f32 * 0.0095, 0.1435);
        m.lathe(&BLACK, p, Vec3::Z, &[[0.0042, 0.0], [0.0042, 0.0015]], 14, false);
        m.dome(&mt(mat::LAMP, c.x, c.y, c.z).x(*l), p + Vec3::Z * 0.0015, Vec3::Z, 0.0034, 0.0018, 14, 0.0);
        lab(m, t, p.x, 0.1375, 0.0016, 0.0016);
    }
    m.rbox(&BLACK, at(-0.0125, 0.128), Vec3::new(0.0025, 0.004, 0.001), 0.001, Quat::IDENTITY);
    m.tube(&CHROME, &[at(-0.0125, 0.128), at(-0.0125, 0.1295) + Vec3::Z * 0.006], &|t| 0.0011 + 0.0004 * t, 8, true);
    lab(m, "HI|LO", -0.0055, 0.128, 0.003, 0.0035);
    key(m, at(0.0035, 0.127), 0.0042, 0.0033, "TST", ink::WHITE);
    let rx = ["COM1", "COM2", "COM3", "NAV1", "NAV2", "MKR", "DME", "ADF"];
    let tx = ["COM1|MIC", "COM2|MIC", "COM3|MIC", "SPKR", "PILOT", "COPLT"];
    for (i, t) in rx.iter().enumerate() {
        let lit = i == 0 || i == 3;
        key(m, at(0.0175 + i as f32 * 0.0143, 0.1275), 0.0061, 0.0037, t, if lit { ink::LIT_GREEN } else { ink::WHITE });
    }
    for (i, t) in tx.iter().enumerate() {
        let lit = i == 0 || i == 3;
        key(m, at(0.0175 + i as f32 * 0.0143, 0.1435), 0.0061, 0.0037, t, if lit { ink::LIT_GREEN } else { ink::WHITE });
    }
    knob(m, &KNOB, at(0.1475, 0.1435), Vec3::Z, 0.006, 0.007);
    knob(m, &KNOB, at(0.1475, 0.1435) + Vec3::Z * 0.007, Vec3::Z, 0.0038, 0.006);
    lab(m, "ICS|VOL SQ", 0.1475, 0.1275, 0.0085, 0.0045);

    // GPS / nav / com.
    disp(m, 3.0, Vec2::new(0.070, 0.0875), Vec2::new(0.0475, 0.0215));
    knob(m, &KNOB, at(-0.0095, 0.1065), Vec3::Z, 0.0058, 0.006);
    lab(m, "COM", -0.0095, 0.0985, 0.0042, 0.0018);
    knob(m, &KNOB, at(-0.0095, 0.0885), Vec3::Z, 0.0058, 0.006);
    lab(m, "VLOC", -0.0095, 0.0805, 0.0052, 0.0018);
    key(m, at(0.0105, 0.1055), 0.0055, 0.0042, "↔", ink::WHITE);
    key(m, at(0.0105, 0.0875), 0.0055, 0.0042, "↔", ink::WHITE);
    concentric(m, at(0.0, 0.0605), 0.0095);
    lab(m, "PUSH C/V", 0.0, 0.0485, 0.0085, 0.0018);
    key(m, at(0.1405, 0.1065), 0.0105, 0.0042, "↓ RNG ↑", ink::WHITE);
    for (i, t) in ["@", "MENU", "CLR", "ENT"].iter().enumerate() {
        key(m, at(0.1300 + (i % 2) as f32 * 0.021, 0.0955 - (i / 2) as f32 * 0.0115), 0.0085, 0.0042, t, ink::WHITE);
    }
    concentric(m, at(0.1405, 0.0605), 0.0095);
    lab(m, "PUSH CRSR", 0.1405, 0.0485, 0.0095, 0.0018);
    for (i, t) in ["CDI", "OBS", "MSG", "FPL", "PROC"].iter().enumerate() {
        key(m, at(0.034 + i as f32 * 0.018, 0.0555), 0.0068, 0.0036, t, ink::WHITE);
    }
    // The database card slots in the left of the bezel.
    for y in [0.071f32, 0.1095] {
        m.rbox(&BLACK, at(-0.0195, y), Vec3::new(0.0007, 0.0065, 0.0004), 0.0002, Quat::IDENTITY);
    }

    // Nav/com: COMM active and standby, its knobs, NAV active and standby, its knobs.
    disp(m, 0.0, Vec2::new(0.024, 0.0265), Vec2::new(0.0285, 0.0062));
    disp(m, 6.0, Vec2::new(0.1035, 0.0265), Vec2::new(0.0235, 0.0062));
    for (x, t) in [(0.0035f32, "USE"), (0.0445, "STBY"), (0.0875, "USE"), (0.1195, "STBY")] {
        lab(m, t, x, 0.0375, 0.0045, 0.0018);
    }
    lab(m, "COMM", 0.024, 0.0375, 0.006, 0.0018);
    lab(m, "NAV", 0.1035, 0.0375, 0.0045, 0.0018);
    concentric(m, at(0.0655, 0.0185), 0.0095);
    lab(m, "PULL 25K", 0.0655, 0.0055, 0.0085, 0.0018);
    concentric(m, at(0.1455, 0.0185), 0.0095);
    lab(m, "PULL IDENT", 0.1455, 0.0055, 0.0095, 0.0018);
    key(m, at(0.019, 0.0115), 0.0065, 0.0038, "↔", ink::WHITE);
    key(m, at(0.0365, 0.0115), 0.0065, 0.0038, "CHAN", ink::WHITE);
    key(m, at(0.0975, 0.0115), 0.0065, 0.0038, "↔", ink::WHITE);
    key(m, at(0.115, 0.0115), 0.0065, 0.0038, "MODE", ink::WHITE);
    knob(m, &KNOB, at(-0.0125, 0.0105), Vec3::Z, 0.0055, 0.0065);
    lab(m, "OFF VOL", -0.0125, 0.0025, 0.007, 0.0018);
    knob(m, &KNOB, at(0.0815, 0.0125), Vec3::Z, 0.0045, 0.006);
    lab(m, "VOL", 0.0815, 0.0045, 0.0035, 0.0016);

    // Transponder: the mode knob (at ALT), the code window, IDT; the code keys.
    let kc = at(-0.0095, -0.0285);
    knob(m, &KNOB, kc, Vec3::Z, 0.0068, 0.0075);
    m.rbox(&PAINT_WHITE, kc + Vec3::Z * 0.0076 + Quat::from_rotation_z(-1.2) * Vec3::new(0.0, 0.0035, 0.0), Vec3::new(0.0006, 0.0032, 0.0003), 0.0002, Quat::from_rotation_z(-1.2));
    for (i, t) in ["OFF", "SBY", "TST", "ON", "ALT"].iter().enumerate() {
        let a = (-75.0 + i as f32 * 37.5f32).to_radians() * 0.9;
        let p = kc + Vec3::new(a.sin(), a.cos(), 0.0) * 0.0112;
        lab(m, t, p.x, p.y, 0.0028, 0.0013);
    }
    disp(m, 2.0, Vec2::new(0.069, -0.0175), Vec2::new(0.048, 0.0062));
    key(m, at(0.140, -0.0175), 0.0075, 0.0045, "IDT", ink::WHITE);
    for i in 0..8 {
        key(m, at(0.0255 + i as f32 * 0.0117, -0.0365), 0.0048, 0.0036, &i.to_string(), ink::WHITE);
    }
    key(m, at(0.1265, -0.0365), 0.0068, 0.0036, "CLR", ink::WHITE);
    key(m, at(0.1475, -0.0365), 0.0068, 0.0036, "VFR", ink::WHITE);

    // Autopilot: altitude window; modes along the bottom; arming, baro; the altitude knobs.
    disp(m, 1.0, Vec2::new(0.060, -0.0585), Vec2::new(0.046, 0.0062));
    for (i, t) in ["AP", "HDG", "NAV", "APR", "REV", "ALT"].iter().enumerate() {
        key(m, at(0.003 + i as f32 * 0.0175, -0.0775), 0.0068, 0.004, t, ink::WHITE);
    }
    key(m, at(0.1105, -0.0775), 0.0055, 0.004, "DN", ink::WHITE);
    key(m, at(0.1245, -0.0775), 0.0055, 0.004, "UP", ink::WHITE);
    key(m, at(0.1235, -0.0545), 0.0075, 0.0033, "ARM", ink::WHITE);
    key(m, at(0.1235, -0.0625), 0.0075, 0.0033, "BARO", ink::WHITE);
    concentric(m, at(0.1475, -0.0665), 0.0085);
}

/// The lower panel: switches, breakers and engine controls along its edge.
fn lower_panel(m: &mut Mesh) {
    let f = F;
    // Left: aux fuel pump, primer, the split master (alternator, battery),
    // ignition; then the electrical rockers; the breakers along the bottom.
    let red = mt(mat::PLASTIC, 0.38, 0.02, 0.02);
    let blk = mt(mat::PLASTIC, 0.03, 0.03, 0.032);
    let y = -0.175;
    rocker(m, -0.527, y, &blk, false, None);
    plac(m, "AUX FUEL|PUMP", -0.527, y - 0.0215, 0.0105, 0.0058);
    // Primer: a locked plunger with a knurled ring.
    let pp = Vec3::new(-0.499, y, f);
    m.lathe(&CHROME.pat(pat::KNURL), pp, Vec3::Z, &[[0.0085, 0.0], [0.0085, 0.004], [0.007, 0.005], [0.003, 0.005]], 22, false);
    m.tube(&CHROME, &[pp, pp + Vec3::Z * 0.014], &|_| 0.0028, 10, false);
    m.lathe(&CHROME, pp + Vec3::Z * 0.014, Vec3::Z, &[[0.0028, 0.0], [0.0075, 0.002], [0.0078, 0.008], [0.006, 0.01], [0.0, 0.0105]], 18, true);
    plac(m, "PRIMER", -0.499, y - 0.0215, 0.0098, 0.0035);
    rocker(m, -0.4705, y, &red, true, Some("ALT"));
    rocker(m, -0.4555, y, &red, true, Some("BAT"));
    plac(m, "MASTER", -0.463, y - 0.0215, 0.0115, 0.0035);
    // Ignition: the key turned to BOTH.
    let ig = Vec3::new(-0.421, y + 0.002, f);
    m.lathe(&CHROME, ig, Vec3::Z, &[[0.0135, 0.0], [0.0135, 0.004], [0.010, 0.007], [0.0, 0.007]], 28, false);
    let kr = Quat::from_rotation_z(-0.75);
    m.rbox(&mt(mat::STEEL, 0.6, 0.55, 0.4), ig + Vec3::Z * 0.012, Vec3::new(0.003, 0.008, 0.006), 0.0012, kr);
    m.rbox(&BLACK, ig + Vec3::Z * 0.022, kr * Vec3::new(0.0045, 0.011, 0.0085), 0.003, kr);
    for (t, a) in [("OFF", -70.0f32), ("R", -30.0), ("L", 10.0), ("BOTH", 45.0), ("START", 85.0)] {
        let a = a.to_radians();
        plac(m, t, ig.x + a.sin() * 0.021, ig.y + a.cos() * 0.0185, 0.0018 * t.len() as f32 + 0.001, 0.0021);
    }
    let sw = ["BCN", "LAND", "TAXI", "NAV", "STROBE", "PITOT|HEAT", "AVIONICS|POWER"];
    for (i, t) in sw.iter().enumerate() {
        let x = -0.380 + i as f32 * 0.0225;
        rocker(m, x, y, &blk, i == 6, None);
        plac(m, t, x, y - 0.0215, 0.0098, if t.contains('|') { 0.0058 } else { 0.0035 });
    }
    // Low-voltage warning light.
    let lv = Vec3::new(-0.428, -0.142, f);
    m.lathe(&CHROME, lv, Vec3::Z, &[[0.0065, 0.0], [0.0065, 0.003], [0.005, 0.0045]], 16, false);
    m.dome(&mt(mat::LAMP, 0.9, 0.08, 0.04).x(lamp::LOW_VOLT), lv + Vec3::Z * 0.0035, Vec3::Z, 0.0048, 0.0035, 14, 0.0);
    plac(m, "LOW|VOLTAGE", -0.428, -0.1295, 0.0095, 0.0052);
    // Circuit breakers: their ratings on the buttons, what they guard under them.
    let cbs = [("ALT FLD", "5"), ("ALT", "60"), ("INST", "5"), ("FLAP", "15"), ("GEAR", "5"), ("G PUMP", "30"), ("F PUMP", "5"), ("BCN", "5"), ("LAND", "15"), ("TAXI", "10"), ("NAV", "10"), ("STROBE", "5"), ("PITOT", "10"), ("AVN", "25"), ("COM", "10"), ("AUDIO", "5"), ("XPDR", "2"), ("A/P", "5")];
    for (i, (t, amps)) in cbs.iter().enumerate() {
        let p = Vec3::new(-0.5235 + i as f32 * 0.0213, -0.2215, f);
        m.lathe(&BLACK, p, Vec3::Z, &[[0.0062, 0.0], [0.0062, 0.002], [0.0046, 0.003], [0.0046, 0.009], [0.0039, 0.0105], [0.0, 0.0105]], 16, false);
        legend(m, amps, p + Vec3::Z * 0.0106, Vec3::X, Vec3::Y, 0.0026, 0.0018, ink::WHITE, BLACK.col);
        plac(m, t, p.x, -0.2365, 0.0095, 0.0034);
    }

    // Gear: the lever in its gated slot, the down (green) and up (amber)
    // lights above it.
    for (k, (x, l)) in [(-0.112f32, lamp::GEAR_DOWN), (-0.068, lamp::GEAR_UP)].iter().enumerate() {
        let col = if k == 0 { mt(mat::LAMP, 0.1, 0.9, 0.15) } else { mt(mat::LAMP, 0.95, 0.5, 0.05) };
        m.lathe(&CHROME.pat(pat::KNURL), Vec3::new(*x, -0.138, f), Vec3::Z, &[[0.009, 0.0], [0.009, 0.004], [0.007, 0.006]], 18, false);
        m.dome(&col.x(*l), Vec3::new(*x, -0.138, f + 0.005), Vec3::Z, 0.0068, 0.005, 16, 0.0);
        plac(m, if k == 0 { "DOWN" } else { "UP" }, *x, -0.1265, 0.0055, 0.0025);
    }
    m.rbox(&BLACK, Vec3::new(-0.09, -0.185, f + 0.0012), Vec3::new(0.0055, 0.03, 0.0012), 0.001, Quat::IDENTITY);
    m.rbox(&mt(mat::BLACK, 0.004, 0.004, 0.004), Vec3::new(-0.09, -0.185, f + 0.0016), Vec3::new(0.0022, 0.026, 0.001), 0.0006, Quat::IDENTITY);
    // (the gate: a dog-leg at each end the lever has to be pulled out past)
    for s in [-1.0f32, 1.0] {
        m.rbox(&BLACK, Vec3::new(-0.0935, -0.185 + s * 0.0245, f + 0.0016), Vec3::new(0.0035, 0.0018, 0.001), 0.0006, Quat::IDENTITY);
    }
    plac(m, "GEAR UP", -0.09, -0.151, 0.0115, 0.0028);
    plac(m, "GEAR DOWN", -0.09, -0.2195, 0.0135, 0.0028);

    // Centre: static source, carburettor heat; the light dimmers; throttle
    // (with its friction lock), propeller, mixture.
    push_pull(m, -0.045, -0.150, "STATIC ALT|AIR", &|m, p| {
        m.lathe(&mt(mat::MOULD, 0.02, 0.02, 0.022).pat(pat::GRAIN), p, Vec3::Z, &[[0.003, 0.0], [0.007, 0.002], [0.0075, 0.007], [0.006, 0.009], [0.0, 0.0095]], 18, true);
    });
    push_pull(m, -0.048, -0.195, "CARB|HEAT", &|m, p| {
        m.rbox(&mt(mat::MOULD, 0.02, 0.02, 0.022).pat(pat::GRAIN), p + Vec3::Z * 0.008, Vec3::new(0.0115, 0.0095, 0.008), 0.0035, Quat::IDENTITY);
    });
    let dim = Vec3::new(0.048, -0.155, f);
    m.lathe(&BLACK, dim, Vec3::Z, &[[0.008, 0.0], [0.008, 0.002]], 18, false);
    knob(m, &KNOB, dim + Vec3::Z * 0.002, Vec3::Z, 0.0075, 0.0055);
    knob(m, &KNOB, dim + Vec3::Z * 0.0075, Vec3::Z, 0.0048, 0.006);
    plac(m, "PANEL|RADIO LT", 0.048, -0.139, 0.0105, 0.0052);
    // Throttle friction lock: a knurled ring round the shaft at the panel.
    m.lathe(&KNOB.pat(pat::KNURL), Vec3::new(0.0, -0.195, f), Vec3::Z, &[[0.0135, 0.0], [0.0135, 0.0055], [0.012, 0.0065], [0.0065, 0.0065]], 28, false);
    plac(m, "THROTTLE", 0.0, -0.2165, 0.0125, 0.0028);
    let blue = mt(mat::MOULD, 0.02, 0.06, 0.32).pat(pat::GRAIN);
    let redk = mt(mat::MOULD, 0.42, 0.025, 0.02).pat(pat::GRAIN);
    for (x, mm, sq, t) in [(0.048f32, blue, true, "PROP"), (0.094, redk, false, "MIXTURE")] {
        let p = Vec3::new(x, -0.195, f);
        m.lathe(&BLACK, p, Vec3::Z, &[[0.009, 0.0], [0.009, 0.002], [0.0055, 0.0035]], 18, false);
        m.tube(&CHROME, &[p - Vec3::Z * 0.02, p + Vec3::Z * 0.02], &|_| 0.0045, 12, false);
        lobed(m, &mm, p + Vec3::Z * 0.02, Vec3::Z, 0.0155, 0.02, if sq { 12.0 } else { 9.0 }, if sq { 0.12 } else { 0.2 }, sq);
        // The vernier's lock button in the middle of the knob.
        m.lathe(&CHROME, p + Vec3::Z * 0.04, Vec3::Z, &[[0.0062, 0.0], [0.0062, 0.0015]], 18, false);
        m.dome(&KNOB, p + Vec3::Z * 0.0415, Vec3::Z, 0.0052, 0.0025, 16, 0.0);
        plac(m, t, x, -0.2165, 0.0035 * t.len() as f32, 0.0028);
    }
    // Flaps: the lever's stepped gate (10 and 20 degree stops) and, beside
    // it, the pointer that shows where the flaps are on its scale.
    let fx = 0.158;
    m.rbox(&BLACK, Vec3::new(fx, -0.195, f + 0.0012), Vec3::new(0.0065, 0.022, 0.0012), 0.001, Quat::IDENTITY);
    m.rbox(&mt(mat::BLACK, 0.004, 0.004, 0.004), Vec3::new(fx, -0.195, f + 0.0016), Vec3::new(0.0022, 0.0175, 0.001), 0.0006, Quat::IDENTITY);
    for k in 1..3 {
        let yy = -0.195 + 0.0154 - k as f32 * 0.0103;
        m.rbox(&BLACK, Vec3::new(fx + 0.0032, yy, f + 0.0018), Vec3::new(0.0012, 0.0012, 0.0012), 0.0004, Quat::IDENTITY);
    }
    m.rbox(&BLACK, Vec3::new(fx - 0.022, -0.195, f + 0.001), Vec3::new(0.002, 0.019, 0.001), 0.0006, Quat::IDENTITY);
    for (k, t) in ["0", "10", "20", "30"].iter().enumerate() {
        let yy = -0.195 + 0.0154 - k as f32 * 0.0103;
        plac(m, t, fx - 0.032, yy, 0.0018 * t.len() as f32 + 0.0004, 0.0021);
        m.rbox(&PAINT_WHITE, Vec3::new(fx - 0.0255, yy, f + 0.0003), Vec3::new(0.0022, 0.0004, 0.0002), 0.0001, Quat::IDENTITY);
    }
    plac(m, "FLAPS", fx - 0.012, -0.1655, 0.0085, 0.0028);
    // Right: cabin heat and air, the cigar lighter.
    for (x, t) in [(0.300f32, "CABIN|HEAT"), (0.355, "CABIN|AIR")] {
        push_pull(m, x, -0.198, t, &|m, p| {
            m.lathe(&mt(mat::MOULD, 0.02, 0.02, 0.022).pat(pat::GRAIN), p, Vec3::Z, &[[0.003, 0.0], [0.009, 0.002], [0.0095, 0.008], [0.0075, 0.0105], [0.0, 0.011]], 20, true);
        });
    }
    let cl = Vec3::new(0.415, -0.198, f);
    m.lathe(&CHROME, cl, Vec3::Z, &[[0.011, 0.0], [0.011, 0.003], [0.009, 0.004], [0.008, 0.004]], 22, false);
    m.lathe(&KNOB.pat(pat::KNURL), cl, Vec3::Z, &[[0.0075, 0.0], [0.0075, 0.009], [0.0065, 0.011], [0.0, 0.011]], 20, false);
    plac(m, "LIGHTER", 0.415, -0.219, 0.0105, 0.0028);
}

/// A carpeted box rising from the floor over an outline in (z, x): a flat top
/// and the side walls whose edges are flagged (the rest stay open). Where it
/// reaches the lining it is trimmed to lean against it.
fn cover(m: &mut Mesh, mat: &Mat, outline: &[(f32, f32)], top: f32, walls: &[bool]) {
    let base = FLOOR_Y - 0.01;
    let at = |z: f32, x: f32, y: f32| Vec3::new(x.signum() * x.abs().min(inner_x(z, y) - 0.008), y, z);
    let mut ring = Vec::new();
    for k in 0..outline.len() {
        let (a, b) = (outline[k], outline[(k + 1) % outline.len()]);
        let rows: Vec<Vec<_>> = (0..=8)
            .map(|i| {
                let t = i as f32 / 8.0;
                let (z, x) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                if i < 8 {
                    ring.push(at(z, x, top));
                }
                let (p, q) = (at(z, x, base), at(z, x, top));
                vec![(p, [z + x, p.y], 0.0), (q, [z + x, q.y], 0.0)]
            })
            .collect();
        if walls[k] {
            m.grid(mat, &rows, false, false);
        }
    }
    let c = ring.iter().copied().sum::<Vec3>() / ring.len() as f32;
    m.fan(mat, c, &ring, Vec3::Y);
}

// ---------------------------------------------------------------- seats

fn seats(m: &mut Mesh) {
    let up = UPHOLSTERY.pat(pat::SEAT);
    let side = mt(mat::FABRIC, 0.05, 0.052, 0.06).pat(pat::SEAT);
    for xs in [-0.27f32, 0.27] {
        m.rbox(&up, Vec3::new(xs, -0.36, -0.68), Vec3::new(0.19, 0.045, 0.22), 0.035, Quat::from_rotation_x(-0.06));
        for dx in [-0.205f32, 0.205] {
            m.rbox(&side, Vec3::new(xs + dx, -0.35, -0.66), Vec3::new(0.025, 0.06, 0.22), 0.022, Quat::from_rotation_x(-0.06));
        }
        let tilt = Quat::from_rotation_x(0.26);
        m.rbox(&up, Vec3::new(xs, 0.0, -0.34), Vec3::new(0.2, 0.3, 0.05), 0.04, tilt);
        m.rbox(&side, Vec3::new(xs, 0.0, -0.31), Vec3::new(0.215, 0.29, 0.035), 0.03, tilt);
        m.rbox(&up, Vec3::new(xs, 0.40, -0.21), Vec3::new(0.11, 0.07, 0.04), 0.035, tilt);
        for dx in [-0.07f32, 0.07] {
            m.tube(&CHROME, &[Vec3::new(xs + dx, 0.32, -0.235), Vec3::new(xs + dx, 0.36, -0.225)], &|_| 0.005, 8, false);
        }
        // Frame and adjuster under the cushion.
        for (dx, dz) in [(-0.15f32, -0.88f32), (0.15, -0.88), (-0.15, -0.46), (0.15, -0.46)] {
            m.tube(&ALU, &[Vec3::new(xs + dx, FLOOR_Y + 0.015, dz), Vec3::new(xs + dx, -0.40, dz + 0.02)], &|_| 0.011, 8, false);
        }
        m.tube(&ALU, &[Vec3::new(xs - 0.15, -0.41, -0.88), Vec3::new(xs + 0.15, -0.41, -0.88)], &|_| 0.01, 8, false);
        m.tube(&CHROME, &[Vec3::new(xs - 0.05, -0.43, -0.88), Vec3::new(xs - 0.05, -0.44, -0.93), Vec3::new(xs + 0.05, -0.44, -0.93), Vec3::new(xs + 0.05, -0.43, -0.88)], &|_| 0.0045, 6, false);
        // Lap belt halves lying on the cushion, and the shoulder harness stowed on the wall.
        let sx = xs.signum();
        strap(m, &STRAP, Vec3::new(xs - 0.21, -0.32, -0.50), Vec3::new(xs - 0.03, -0.312, -0.62), Vec3::Y, 0.045, 0.003);
        strap(m, &STRAP, Vec3::new(xs + 0.21, -0.32, -0.50), Vec3::new(xs + 0.04, -0.312, -0.60), Vec3::Y, 0.045, 0.003);
        m.rbox(&CHROME, Vec3::new(xs + 0.01, -0.307, -0.61), Vec3::new(0.03, 0.004, 0.022), 0.003, Quat::from_rotation_y(0.4));
        strap(m, &STRAP, Vec3::new(sx * 0.535, 0.56, -0.25), Vec3::new(sx * 0.52, -0.25, -0.43), Vec3::X, 0.045, 0.003);
        m.rbox(&CHROME, Vec3::new(sx * 0.522, -0.20, -0.42), Vec3::new(0.004, 0.025, 0.018), 0.003, Quat::IDENTITY);
    }
    // Rear bench.
    m.rbox(&up, Vec3::new(0.0, -0.37, 0.42), Vec3::new(0.46, 0.05, 0.22), 0.04, Quat::IDENTITY);
    m.rbox(&up, Vec3::new(0.0, 0.0, 0.72), Vec3::new(0.46, 0.30, 0.05), 0.045, Quat::from_rotation_x(0.2));
    m.rbox(&TRIM, Vec3::new(0.0, -0.48, 0.42), Vec3::new(0.47, 0.06, 0.2), 0.02, Quat::IDENTITY);
    for xs in [-0.24f32, 0.24] {
        strap(m, &STRAP, Vec3::new(xs - 0.18, -0.315, 0.58), Vec3::new(xs, -0.315, 0.42), Vec3::Y, 0.045, 0.003);
    }
}

// ---------------------------------------------------------------- compass, extinguisher

fn fittings(m: &mut Mesh) {
    let c = Vec3::new(0.0, 0.555, -0.965);
    m.rbox(&BLACK, c, Vec3::new(0.036, 0.03, 0.032), 0.012, Quat::IDENTITY);
    rect(m, &mt(mat::GAUGE, 0.02, 0.02, 0.02).x(gauge::COMPASS), c + Vec3::new(0.0, 0.0, 0.0322), Vec3::X, Vec3::Y, 0.026, 0.017);
    m.tube(&BLACK, &[c + Vec3::Y * 0.025, c + Vec3::new(0.0, 0.06, -0.01)], &|_| 0.006, 8, false);
    m.screw(&SCREW_BLACK, c + Vec3::new(0.026, -0.022, 0.0322), Vec3::Z, 0.0022, 1.0);
    m.screw(&SCREW_BLACK, c + Vec3::new(-0.026, -0.022, 0.0322), Vec3::Z, 0.0022, 2.0);
    // Fire extinguisher in its bracket between the front seats.
    let (a, e) = (Vec3::new(0.0, -0.535, -0.56), Vec3::new(0.0, -0.535, -0.28));
    m.tube(&mt(mat::PAINT, 0.45, 0.03, 0.02), &[a, e], &|t| if t < 0.05 || t > 0.95 { 0.03 } else { 0.034 }, 18, true);
    m.lathe(&BLACK, e, Vec3::Z, &[[0.02, 0.0], [0.015, 0.03], [0.008, 0.034]], 12, true);
    m.rbox(&BLACK, e + Vec3::new(0.0, 0.03, 0.025), Vec3::new(0.006, 0.006, 0.035), 0.003, Quat::from_rotation_x(-0.3));
    m.rbox(&mt(mat::PAINT, 0.7, 0.68, 0.6).pat(pat::PLACARD), a.lerp(e, 0.45) + Vec3::Y * 0.0342, Vec3::new(0.018, 0.0004, 0.05), 0.0002, Quat::IDENTITY);
    for t in [0.2f32, 0.8] {
        strap(m, &ALU, a.lerp(e, t) + Vec3::new(-0.04, -0.035, 0.0), a.lerp(e, t) + Vec3::new(0.04, -0.035, 0.0), Vec3::Y, 0.02, 0.002);
    }
}

// ---------------------------------------------------------------- odds and ends

/// The things that make it somebody's aeroplane: the outside air thermometer
/// poking through the windshield, the overhead console, a headset and a
/// checklist left on the right seat, the parking brake handle.
fn extras(m: &mut Mesh) {
    // Outside air thermometer: a dial on a stem through the top left of the windshield.
    let gp = Vec3::new(-0.36, fuse_top_y(-1.2, -0.36), -1.2);
    let n_in = Vec3::new(0.0, -0.89, 0.455).normalize();
    let face = (EYE - (gp + n_in * 0.03)).normalize();
    let c = gp + n_in * 0.03;
    let up = (Vec3::Y - face * face.y).normalize();
    m.tube(&CHROME, &[gp - n_in * 0.05, c - face * 0.006], &|_| 0.0035, 8, true);
    m.lathe(&CHROME, gp, n_in, &[[0.009, -0.002], [0.009, 0.004], [0.0, 0.004]], 14, false);
    m.lathe(&BLACK, c - face * 0.012, face, &[[0.004, 0.0], [0.025, 0.002], [0.026, 0.011], [0.0255, 0.0125], [0.022, 0.013]], 28, false);
    m.disc(&mt(mat::GAUGE, 0.02, 0.02, 0.02).x(gauge::OAT), c + face * 0.0005, face, up, 0.0215, 32);

    // Overhead console: speaker grille, map light, two switches, a placard.
    let (z0, z1) = (-0.88f32, -0.60f32);
    let top = inner(-0.75).top;
    let con = mt(mat::PLASTIC, 0.28, 0.27, 0.255).pat(pat::PANEL);
    m.rbox(&con, Vec3::new(0.0, top - 0.012, (z0 + z1) * 0.5), Vec3::new(0.085, 0.016, (z1 - z0) * 0.5), 0.008, Quat::IDENTITY);
    let fy = top - 0.0285;
    for i in 0..7 {
        for j in 0..5 {
            let p = Vec3::new(-0.045 + j as f32 * 0.0125 + (i % 2) as f32 * 0.006, fy, -0.70 + i as f32 * 0.011);
            m.disc(&BLACK, p, Vec3::NEG_Y, Vec3::Z, 0.0035, 8);
        }
    }
    m.lathe(&mt(mat::PLASTIC, 0.6, 0.6, 0.57), Vec3::new(0.045, fy, -0.82), Vec3::NEG_Y, &[[0.016, 0.0], [0.016, 0.004], [0.012, 0.008], [0.0, 0.009]], 18, true);
    m.lathe(&CHROME, Vec3::new(0.045, fy - 0.009, -0.82), Vec3::NEG_Y, &[[0.006, 0.0], [0.006, 0.004], [0.0, 0.005]], 10, true);
    for (k, x) in [-0.055f32, -0.03].iter().enumerate() {
        let p = Vec3::new(*x, fy, -0.82);
        m.lathe(&CHROME, p, Vec3::NEG_Y, &[[0.006, 0.0], [0.006, 0.002], [0.004, 0.003], [0.0, 0.003]], 12, false);
        let lean = if k == 0 { 0.35 } else { -0.35 };
        let d = Quat::from_rotation_x(lean) * Vec3::NEG_Y;
        m.tube(&CHROME, &[p, p + d * 0.014], &|t| 0.0022 - 0.0007 * t, 8, true);
    }
    m.rbox(&PAINT_WHITE.pat(pat::PLACARD), Vec3::new(-0.0425, fy - 0.0002, -0.795), Vec3::new(0.022, 0.0003, 0.006), 0.0002, Quat::IDENTITY);

    // A headset left on the right seat: cups face down, the band lying flat
    // between them, the mic boom forward and the cord trailing off the cushion.
    let seat_y = -0.36 + 0.045 + 0.004;
    let cup = mt(mat::PLASTIC, 0.06, 0.062, 0.068);
    let seal = mt(mat::FABRIC, 0.02, 0.02, 0.022);
    let (ca, cb) = (Vec3::new(0.19, seat_y, -0.70), Vec3::new(0.35, seat_y, -0.64));
    for c in [ca, cb] {
        m.lathe(&seal, c, Vec3::Y, &[[0.0, 0.0], [0.042, 0.0], [0.047, 0.008], [0.044, 0.016]], 22, false);
        m.lathe(&cup, c + Vec3::Y * 0.014, Vec3::Y, &[[0.043, 0.0], [0.045, 0.012], [0.04, 0.03], [0.026, 0.04], [0.0, 0.042]], 22, false);
        m.disc(&mt(mat::PAINT, 0.5, 0.5, 0.5).pat(pat::PLACARD), c + Vec3::Y * 0.0565, Vec3::Y, Vec3::Z, 0.012, 14);
    }
    let mid = (ca + cb) * 0.5;
    let side = (cb - ca).normalize();
    let bow = Vec3::Y.cross(side).normalize() * -1.0;
    let band: Vec<Vec3> = (0..=16).map(|k| {
        let t = k as f32 / 16.0;
        let a = (t - 0.5) * PI;
        mid + side * (a.sin() * 0.085) + bow * (a.cos() * 0.10) + Vec3::Y * 0.03
    }).collect();
    m.tube(&cup, &band, &|_| 0.0055, 8, true);
    m.tube(&seal, &band[4..13], &|_| 0.011, 10, true);
    let boom: Vec<Vec3> = [(0.0, 0.03, 0.0), (-0.03, 0.028, -0.04), (-0.04, 0.02, -0.10), (-0.025, 0.012, -0.14)].iter().map(|&(x, y, z)| ca + Vec3::new(x, y, z)).collect();
    m.tube(&BLACK, &boom, &|_| 0.0022, 6, true);
    m.dome(&seal, *boom.last().unwrap(), Vec3::new(0.3, 0.2, -1.0).normalize(), 0.011, 0.016, 12, 0.0);
    let cord: Vec<Vec3> = [(0.0, 0.01, 0.03), (0.03, -0.003, 0.09), (-0.05, -0.004, 0.13), (-0.10, -0.004, 0.06), (-0.16, -0.01, -0.01), (-0.17, -0.07, -0.05), (-0.165, -0.16, -0.08)]
        .iter().map(|&(x, y, z)| ca + Vec3::new(x, y, z)).collect();
    m.tube(&BLACK, &cord, &|_| 0.0028, 6, true);

    // A laminated checklist beside it.
    let card = Quat::from_rotation_y(0.35);
    let cc = Vec3::new(0.33, seat_y + 0.0015, -0.80);
    m.rbox(&mt(mat::PLASTIC, 0.75, 0.74, 0.70).pat(pat::PLACARD), cc, Vec3::new(0.055, 0.0012, 0.08), 0.001, card);
    m.rbox(&mt(mat::PLASTIC, 0.04, 0.12, 0.35), cc + card * Vec3::new(0.0, 0.0006, -0.068), Vec3::new(0.0545, 0.0008, 0.011), 0.0006, card);

    // Parking brake: a T handle under the left of the panel.
    let pb = Vec3::new(-0.40, -0.265, PANEL_Z + 0.01);
    m.tube(&CHROME, &[pb - Vec3::Z * 0.03, pb + Vec3::Z * 0.02], &|_| 0.0035, 8, false);
    m.rbox(&mt(mat::PLASTIC, 0.35, 0.03, 0.02), pb + Vec3::Z * 0.026, Vec3::new(0.028, 0.007, 0.007), 0.005, Quat::IDENTITY);
    legend(m, "PARK BRAKE", pb + Vec3::new(0.0, 0.016, -0.0085), Vec3::X, Vec3::Y, 0.02, 0.0045, ink::AUTO, Vec3::new(0.66, 0.65, 0.6));
}

// ---------------------------------------------------------------- pedestal

/// The pedestal under the middle of the panel, leaning back at the bottom:
/// its frame and a point on its face (u across, v up the face).
fn ped_frame() -> (Vec3, Quat) {
    (Vec3::new(0.0, -0.40, PANEL_Z - 0.03), Quat::from_rotation_x(-0.22))
}
fn ped_at(u: f32, v: f32, out: f32) -> Vec3 {
    let (c, rot) = ped_frame();
    c + rot * Vec3::new(u, v, 0.05 + out)
}
const PED_RGB: Vec3 = Vec3::new(0.04, 0.041, 0.044);
fn ped_legend(m: &mut Mesh, text: &str, u: f32, v: f32, hx: f32, hy: f32) {
    let (_, rot) = ped_frame();
    legend(m, text, ped_at(u, v, 0.0006), rot * Vec3::X, rot * Vec3::Y, hx, hy, ink::WHITE, PED_RGB);
}

/// The pedestal: elevator trim wheel slot and its indicator scale, the rudder
/// trim wheel, the cowl flap lever, the microphone on its hook; the fuel
/// selector on the floor behind it.
fn pedestal(m: &mut Mesh) {
    let (c, rot) = ped_frame();
    let ped = mt(mat::PLASTIC, PED_RGB.x, PED_RGB.y, PED_RGB.z).pat(pat::PANEL);
    m.rbox(&ped, c, Vec3::new(0.072, 0.17, 0.05), 0.015, rot);
    let n = rot * Vec3::Z;
    // Elevator trim: the slot the wheel stands out of, the scale beside it.
    m.rbox(&BLACK, ped_at(0.0, 0.06, 0.0), Vec3::new(0.0125, 0.052, 0.0015), 0.0012, rot);
    for (t, v) in [("NOSE|DN", 0.112f32), ("TAKE|OFF", 0.06), ("NOSE|UP", 0.008)] {
        ped_legend(m, t, 0.046, v, 0.0115, 0.0075);
        m.rbox(&PAINT_WHITE, ped_at(0.027, v, 0.0005), Vec3::new(0.0045, 0.0006, 0.0004), 0.0002, rot);
    }
    m.rbox(&BLACK, ped_at(0.022, 0.06, 0.0), Vec3::new(0.0022, 0.05, 0.001), 0.0006, rot);
    ped_legend(m, "ELEV TRIM", 0.0, 0.134, 0.022, 0.0042);
    // Rudder trim: a little wheel lying across the face, its pointer and marks.
    m.rbox(&BLACK, ped_at(0.0, -0.075, 0.0), Vec3::new(0.04, 0.0085, 0.0015), 0.0012, rot);
    let rw = ped_at(0.0, -0.075, -0.014);
    let ax = rot * Vec3::Y;
    m.lathe(&BLACK.pat(pat::KNURL), rw - ax * 0.006, ax, &[[0.0, 0.0], [0.031, 0.0], [0.0335, 0.002], [0.0335, 0.01], [0.031, 0.012], [0.0, 0.012]], 40, false);
    for k in 0..28 {
        let a = k as f32 / 28.0 * TAU;
        let d = rot * Vec3::new(a.cos(), 0.0, a.sin());
        m.rbox(&BLACK, rw + d * 0.0335, Vec3::new(0.0012, 0.0055, 0.0012), 0.0005, Quat::from_mat3(&Mat3::from_cols(d, ax, d.cross(ax))));
    }
    m.rbox(&PAINT_WHITE, ped_at(0.0, -0.059, 0.0005), Vec3::new(0.0006, 0.005, 0.0004), 0.0002, rot);
    ped_legend(m, "L", -0.05, -0.075, 0.003, 0.004);
    ped_legend(m, "R", 0.05, -0.075, 0.003, 0.004);
    ped_legend(m, "RUDDER TRIM", 0.0, -0.096, 0.026, 0.0042);
    // Cowl flaps: a lever in a gated slot, OPEN up, CLOSED down.
    let cf = ped_at(0.03, -0.138, 0.0);
    m.rbox(&BLACK, cf, Vec3::new(0.006, 0.024, 0.0015), 0.0012, rot);
    let tip = cf + rot * Vec3::new(0.0, 0.017, 0.035);
    m.tube(&CHROME, &[cf + rot * Vec3::new(0.0, 0.012, -0.01), tip], &|_| 0.0028, 8, false);
    m.rbox(&mt(mat::MOULD, 0.02, 0.02, 0.022).pat(pat::GRAIN), tip + n * 0.004, Vec3::new(0.016, 0.0055, 0.009), 0.004, rot);
    ped_legend(m, "OPEN", 0.052, -0.118, 0.0095, 0.0035);
    ped_legend(m, "CLOSED", 0.052, -0.158, 0.0125, 0.0035);
    ped_legend(m, "COWL|FLAPS", -0.03, -0.138, 0.016, 0.0085);
    // The microphone on its hook on the left of the pedestal, its cord coiled below.
    let side = -(rot * Vec3::X);
    let hook = c + rot * Vec3::new(-0.072, 0.09, 0.02);
    m.rbox(&CHROME, hook + side * 0.004, Vec3::new(0.004, 0.012, 0.006), 0.002, rot);
    let mc = hook + side * 0.019 - ax * 0.035;
    let mic = mt(mat::MOULD, 0.025, 0.025, 0.027).pat(pat::GRAIN);
    m.rbox(&mic, mc, Vec3::new(0.012, 0.034, 0.02), 0.011, rot);
    m.disc(&BLACK, mc + n * 0.0202, n, ax, 0.011, 20);
    for k in 0..5 {
        m.rbox(&mt(mat::PLASTIC, 0.06, 0.06, 0.06), mc + n * 0.0204 + ax * (-0.008 + k as f32 * 0.004), Vec3::new(0.008, 0.0006, 0.0003), 0.0002, rot);
    }
    m.rbox(&mt(mat::PLASTIC, 0.06, 0.06, 0.065), mc + side * 0.0118 + ax * 0.004, Vec3::new(0.0025, 0.014, 0.008), 0.002, rot);
    let low = mc - ax * 0.035;
    let cord: Vec<Vec3> = (0..=12).map(|k| { let t = k as f32 / 12.0; low.lerp(Vec3::new(-0.06, FLOOR_Y + 0.03, PANEL_Z + 0.06), t) + Vec3::new(0.0, -0.03 * (t * PI).sin(), 0.04 * (t * PI).sin()) }).collect();
    coil(m, &BLACK, &cord, 0.0055, 0.0045, 0.0011);
    // Fuel selector: the plate on the floor, the pointer handle turned to BOTH.
    let fs = Vec3::new(0.0, FLOOR_Y + 0.004, -0.98);
    m.disc(&mt(mat::GAUGE, 0.02, 0.02, 0.02).x(gauge::FUEL_SEL), fs, Vec3::Y, Vec3::NEG_Z, 0.06, 40);
    m.lathe(&CHROME, fs, Vec3::Y, &[[0.062, 0.0], [0.062, 0.004], [0.06, 0.005]], 40, false);
    let handle: Vec<Vec2> = [(-0.011f32, 0.034f32), (-0.0135, 0.0), (-0.0075, -0.034), (0.0, -0.05), (0.0075, -0.034), (0.0135, 0.0), (0.011, 0.034), (0.0, 0.04)].iter().map(|&(x, y)| Vec2::new(x, y)).collect();
    m.slab(&mt(mat::MOULD, 0.38, 0.03, 0.02).pat(pat::GRAIN), &handle, &[], fs + Vec3::Y * 0.021, Vec3::X, Vec3::NEG_Z, 0.016);
    m.dome(&CHROME, fs + Vec3::Y * 0.021, Vec3::Y, 0.005, 0.002, 12, 0.0);
}

/// A coiled cord along a path: coil radius, pitch, wire radius.
fn coil(m: &mut Mesh, mm: &Mat, path: &[Vec3], r: f32, pitch: f32, wire: f32) {
    let n = path.len();
    let mut pts = Vec::new();
    let mut nrm = (path[1] - path[0]).normalize().any_orthonormal_vector();
    let mut prev_t = (path[1] - path[0]).normalize();
    let mut s = 0.0f32;
    for i in 0..n - 1 {
        let (a, b) = (path[i], path[i + 1]);
        let t = (b - a).normalize();
        nrm = (Quat::from_rotation_arc(prev_t, t) * nrm).normalize();
        prev_t = t;
        let bn = t.cross(nrm);
        let len = (b - a).length();
        let steps = ((len / pitch) * 10.0).ceil() as usize;
        for k in 0..steps {
            let f = k as f32 / steps as f32;
            let ang = (s + f * len) / pitch * TAU;
            pts.push(a.lerp(b, f) + (nrm * ang.cos() + bn * ang.sin()) * r);
        }
        s += len;
    }
    m.tube(mm, &pts, &|_| wire, 5, true);
}

// ---------------------------------------------------------------- controls

/// Catmull-Rom through `p`, `n` steps a span.
fn spline(p: &[Vec2], n: usize) -> Vec<Vec2> {
    let mut out = Vec::new();
    for i in 0..p.len() - 1 {
        let (p0, p1, p2, p3) = (p[i.saturating_sub(1)], p[i], p[i + 1], p[(i + 2).min(p.len() - 1)]);
        for k in 0..n {
            let t = k as f32 / n as f32;
            let (t2, t3) = (t * t, t * t * t);
            out.push(0.5 * (2.0 * p1 + (p2 - p0) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2 + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t3));
        }
    }
    out.push(*p.last().unwrap());
    out
}
/// The same points again, evenly spaced along the curve (`n` of them).
fn even(p: &[Vec2], n: usize) -> Vec<Vec2> {
    let mut len = vec![0.0f32; p.len()];
    for i in 1..p.len() {
        len[i] = len[i - 1] + (p[i] - p[i - 1]).length();
    }
    let total = len[p.len() - 1];
    let mut j = 0;
    (0..n)
        .map(|k| {
            let s = total * k as f32 / (n - 1) as f32;
            while j + 2 < p.len() && len[j + 1] < s {
                j += 1;
            }
            let f = ((s - len[j]) / (len[j + 1] - len[j]).max(1e-9)).clamp(0.0, 1.0);
            p[j].lerp(p[j + 1], f)
        })
        .collect()
}

/// Sweep a section along a path in the wheel's plane (z = 0). `sec(t, a)`
/// gives, at t (0..1 along the path) and angle a round the section (0 toward
/// the path's left, π/2 toward the pilot), the half width in the plane, the
/// half depth, and how polished the surface is there.
fn sweep(m: &mut Mesh, mm: &Mat, path: &[Vec2], segs: usize, sec: &dyn Fn(f32, f32) -> (f32, f32, f32)) {
    let n = path.len();
    let rows: Vec<Vec<(Vec3, [f32; 2], f32)>> = (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1) as f32;
            let d = (path[(i + 1).min(n - 1)] - path[i.saturating_sub(1)]).normalize();
            let side = Vec2::new(-d.y, d.x);
            let p = path[i];
            (0..=segs)
                .map(|k| {
                    let a = k as f32 / segs as f32 * TAU;
                    let (w, h, pol) = sec(t, a);
                    let q = p + side * (w * a.cos());
                    (Vec3::new(q.x, q.y, h * a.sin()), [a * 0.015, t * 0.3], pol)
                })
                .collect()
        })
        .collect();
    m.grid(mm, &rows, true, true);
}

/// The control wheel, in its own frame (hub at the origin, facing the pilot
/// along +Z, the shaft going forward): a moulded ram's horn. Each horn is an
/// oval section swept along a curve, swelling where it leaves the padded
/// boss, narrower along the arm, fuller in the grip with finger scallops on
/// its front and a flattened thumb rest on top. The push-to-talk button is on
/// the outboard top of the left horn; `map_light` puts the map light under it.
fn control_wheel(map_light: bool) -> Mesh {
    let mut m = Mesh::default();
    let mould = mt(mat::MOULD, 0.016, 0.016, 0.017).pat(pat::GRAIN);
    let horn = even(&spline(&[Vec2::new(0.028, -0.006), Vec2::new(0.058, -0.014), Vec2::new(0.090, -0.024), Vec2::new(0.122, -0.026), Vec2::new(0.148, -0.016), Vec2::new(0.163, 0.004), Vec2::new(0.170, 0.030), Vec2::new(0.171, 0.058), Vec2::new(0.166, 0.082), Vec2::new(0.157, 0.099), Vec2::new(0.146, 0.109)], 12), 120);
    let ss = |a: f32, b: f32, x: f32| { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) };
    let sec = |t: f32, a: f32| -> (f32, f32, f32) {
        // Flare into the boss, the arm, the grip.
        let flare = 1.0 - ss(0.0, 0.3, t);
        let grip = ss(0.4, 0.56, t);
        let mut w = 0.0115 + 0.0025 * grip + 0.017 * flare;
        let mut h = 0.0148 + 0.0027 * grip + 0.009 * flare;
        // Finger scallops down the front of the grip.
        let g = ((t - 0.56) / 0.3).clamp(0.0, 1.0);
        let front = ss(0.25, 0.9, -a.sin());
        let groove = 0.5 - 0.5 * (g * 4.0 * TAU).cos();
        let k = 1.0 - 0.13 * groove * front * (g * PI).sin();
        // The thumb rest: the top inside flattened.
        let thumb = ss(0.8, 0.9, t) * a.cos().max(0.0).powi(2);
        w *= k * (1.0 - 0.3 * thumb);
        h *= k;
        // A rounded end.
        let e = ((t - 0.94) / 0.06).clamp(0.0, 1.0);
        let round = (1.0 - e * e).max(0.0).sqrt();
        // Hands have polished the grip (palm behind and outboard, fingers in
        // front) and the thumb rest.
        let pol = 0.06 + 0.7 * grip * (0.55 + 0.45 * (-a.cos()).max(0.0)) + 0.35 * thumb;
        (w * round, h * round, pol.min(1.0))
    };
    let mut r = Mesh::default();
    sweep(&mut r, &mould, &horn, 40, &sec);
    let l = r.mirror_x();
    m.append(&r);
    m.append(&l);
    // The boss: a padded box with well rounded edges (a superellipsoid).
    let sp = |x: f32, e: f32| x.signum() * x.abs().powf(e);
    let (ha, hb, hc) = (0.058f32, 0.033f32, 0.025f32);
    let rows: Vec<Vec<(Vec3, [f32; 2], f32)>> = (0..=28)
        .map(|i| {
            let ph = -FRAC_PI_2 + PI * i as f32 / 28.0;
            (0..=80)
                .map(|k| {
                    let th = k as f32 / 80.0 * TAU;
                    let (cp, s) = (sp(ph.cos(), 0.5), sp(ph.sin(), 0.5));
                    (Vec3::new(ha * sp(th.cos(), 0.42) * cp, hb * sp(th.sin(), 0.42) * cp, hc * s), [th * 0.04, ph * 0.02], 0.1)
                })
                .collect()
        })
        .collect();
    m.grid(&mould, &rows, true, true);
    // A plain embossed roundel in the middle of the boss.
    let badge = mt(mat::MOULD, 0.05, 0.05, 0.052).pat(pat::GRAIN);
    m.lathe(&badge, Vec3::Z * (hc - 0.0012), Vec3::Z, &[[0.0145, 0.0], [0.0145, 0.0022], [0.0128, 0.0032], [0.0112, 0.0026], [0.0105, 0.0022], [0.0, 0.0024]], 36, false);
    m.lathe(&mt(mat::ALU, 0.5, 0.5, 0.52), Vec3::Z * (hc + 0.0011), Vec3::Z, &[[0.0085, 0.0], [0.0085, 0.0006], [0.0, 0.0009]], 32, true);
    // The chart clip on top of the boss.
    let clip = mt(mat::SATIN, 0.03, 0.03, 0.032);
    m.rbox(&clip, Vec3::new(0.0, hb + 0.0012, 0.004), Vec3::new(0.027, 0.0009, 0.015), 0.0006, Quat::IDENTITY);
    m.tube(&clip, &[Vec3::new(-0.027, hb + 0.0024, 0.019), Vec3::new(0.027, hb + 0.0024, 0.019)], &|_| 0.0018, 10, true);
    for x in [-0.018f32, 0.018] {
        m.dome(&STEEL, Vec3::new(x, hb + 0.0021, -0.004), Vec3::Y, 0.0022, 0.001, 8, 0.0);
    }
    // Push-to-talk on the outboard top of the left horn.
    let ptt = Vec3::new(-0.176, 0.094, 0.004);
    let pn = Vec3::new(-0.75, 0.6, 0.28).normalize();
    m.lathe(&BLACK, ptt - pn * 0.002, pn, &[[0.0068, 0.0], [0.0068, 0.0025], [0.0058, 0.0032]], 18, false);
    m.dome(&mt(mat::MOULD, 0.30, 0.02, 0.02).pat(pat::GRAIN), ptt + pn * 0.0012, pn, 0.0052, 0.0028, 16, 0.0);
    if map_light {
        // The map light under the hub, its lens down, its dimmer on the side.
        m.rbox(&BLACK, Vec3::new(0.0, -hb - 0.006, 0.004), Vec3::new(0.017, 0.0065, 0.012), 0.004, Quat::IDENTITY);
        m.disc(&mt(mat::PLASTIC, 0.55, 0.55, 0.5), Vec3::new(0.0, -hb - 0.0126, 0.004), Vec3::NEG_Y, Vec3::Z, 0.0075, 20);
        knob(&mut m, &KNOB, Vec3::new(0.017, -hb - 0.006, 0.004), Vec3::X, 0.0042, 0.004);
    }
    // The shaft, polished steel, and the clamp block and universal joint behind the wheel.
    m.tube(&CHROME, &[Vec3::new(0.0, 0.0, -0.32), Vec3::new(0.0, 0.0, -0.02)], &|_| 0.0115, 20, false);
    m.rbox(&BLACK, Vec3::new(0.0, 0.0, -0.036), Vec3::new(0.017, 0.017, 0.013), 0.004, Quat::IDENTITY);
    for s in [-1.0f32, 1.0] {
        m.rbox(&BLACK, Vec3::new(s * 0.0105, 0.0, -0.058), Vec3::new(0.004, 0.012, 0.011), 0.003, Quat::IDENTITY);
        m.bolt(&STEEL, Vec3::new(s * 0.0145, 0.0, -0.058), Vec3::X * s, 0.003);
        m.bolt(&STEEL, Vec3::new(0.0, s * 0.017, -0.036), Vec3::Y * s, 0.0028);
    }
    // The coiled cord from the hub to its jack in the panel.
    let (a, b) = (Vec3::new(0.028, -0.026, -0.016), Vec3::new(0.05, -0.045, PANEL_Z + 0.004 + 1.06));
    let path: Vec<Vec3> = (0..=10).map(|k| { let t = k as f32 / 10.0; a.lerp(b, t) + Vec3::new(0.01 * (t * PI).sin(), -0.075 * (t * PI).sin(), 0.0) }).collect();
    coil(&mut m, &BLACK, &path, 0.0055, 0.0045, 0.0011);
    m
}

fn controls(b: &mut Builder) {
    // Yokes on their shafts.
    for xs in [-0.27f32, 0.27] {
        let c = Vec3::new(xs, YOKE_Y, -1.06);
        let mut y = control_wheel(xs < 0.0);
        if xs > 0.0 {
            y = y.mirror_x();
        }
        y.transform(0, glam::Mat4::from_translation(c));
        b.add("yoke", G_FUSE, y, Anim::Yoke, c, Vec3::Z, None);
        // The bushing the shaft comes through the panel by, and the cord's jack.
        let mut col = Mesh::default();
        col.lathe(&BLACK, Vec3::new(xs, YOKE_Y, PANEL_Z), Vec3::Z, &[[0.03, 0.0], [0.03, 0.004], [0.022, 0.009], [0.0135, 0.01], [0.0125, 0.008]], 28, true);
        col.lathe(&CHROME, Vec3::new(xs - 0.05 * xs.signum(), YOKE_Y - 0.045, F), Vec3::Z, &[[0.0055, 0.0], [0.0055, 0.004], [0.003, 0.004]], 14, false);
        b.fixed("yoke collar", G_FUSE, col);

        // Rudder bar: a torque tube across the floor in its bearing blocks.
        let (ty, tz) = (-0.528f32, -1.72f32);
        let mut bar = Mesh::default();
        bar.tube(&GREY, &[Vec3::new(xs - 0.13, ty, tz), Vec3::new(xs + 0.13, ty, tz)], &|_| 0.011, 14, true);
        for dx in [-0.135f32, 0.135] {
            bar.rbox(&GREY, Vec3::new(xs + dx, ty - 0.012, tz), Vec3::new(0.012, 0.02, 0.02), 0.004, Quat::IDENTITY);
        }
        b.fixed("rudder bar", G_FUSE, bar);
        // The pedals stand up from it on cast arms; each pedal is hinged at its
        // foot to the arm, the top of it the toe brake.
        for dx in [-0.085f32, 0.085] {
            let mut p = Mesh::default();
            let pv = Vec3::new(xs + dx, ty, tz);
            let cast = mt(mat::ALU, 0.5, 0.5, 0.5).pat(pat::PANEL);
            p.lathe(&cast, pv - Vec3::X * 0.015, Vec3::X, &[[0.0155, 0.0], [0.0155, 0.03]], 18, false);
            let hinge = pv + Vec3::new(0.0, 0.115, 0.045);
            p.tube(&cast, &[pv + Vec3::new(0.0, 0.01, 0.0), pv + Vec3::new(0.0, 0.06, 0.012), hinge], &|t| 0.0095 - 0.002 * t, 12, true);
            p.tube(&CHROME, &[hinge - Vec3::X * 0.03, hinge + Vec3::X * 0.03], &|_| 0.004, 10, true);
            // Top leaning forward, so the face looks up and aft at the feet.
            let up = Vec3::new(0.0, 0.45f32.cos(), -0.45f32.sin());
            let face = Vec3::X.cross(up).normalize();
            let pc = hinge + up * 0.055 + face * 0.004;
            let rr = Quat::from_mat3(&Mat3::from_cols(Vec3::X, up, face));
            p.rbox(&cast, pc, Vec3::new(0.038, 0.06, 0.004), 0.003, rr);
            // Raised border round the face, rubber-tipped ribs across it.
            for (o, h) in [(Vec2::new(0.0, 0.057), Vec2::new(0.036, 0.003)), (Vec2::new(0.0, -0.057), Vec2::new(0.036, 0.003)), (Vec2::new(0.035, 0.0), Vec2::new(0.003, 0.06)), (Vec2::new(-0.035, 0.0), Vec2::new(0.003, 0.06))] {
                p.rbox(&cast, pc + rr * Vec3::new(o.x, o.y, 0.0045), Vec3::new(h.x, h.y, 0.0022), 0.0015, rr);
            }
            for k in 0..9 {
                let v = -0.046 + k as f32 * 0.0115;
                p.rbox(&RUBBER, pc + rr * Vec3::new(0.0, v, 0.0045), Vec3::new(0.03, 0.0028, 0.0018), 0.0012, rr);
            }
            b.add("pedal", G_FUSE, p, Anim::Pedal(dx.signum()), pv, Vec3::NEG_X, None);
        }
    }
    // Throttle: a big black knob on its shaft.
    let mut t = Mesh::default();
    let knobm = mt(mat::MOULD, 0.018, 0.018, 0.02).pat(pat::GRAIN);
    t.tube(&CHROME, &[Vec3::new(0.0, -0.195, PANEL_Z - 0.09), Vec3::new(0.0, -0.195, PANEL_Z + 0.022)], &|_| 0.0052, 14, false);
    t.lathe(&knobm, Vec3::new(0.0, -0.195, PANEL_Z + 0.02), Vec3::Z, &[[0.0055, 0.0], [0.012, 0.003], [0.0175, 0.008], [0.0195, 0.015], [0.0195, 0.022], [0.017, 0.0275], [0.010, 0.0298], [0.0, 0.03]], 32, true);
    b.add("throttle", G_FUSE, t, Anim::Throttle, Vec3::ZERO, Vec3::Z, None);
    // Gear handle: a short lever ending in a knob shaped like a wheel.
    let mut g = Mesh::default();
    let gp = Vec3::new(-0.09, -0.185, PANEL_Z);
    g.rbox(&CHROME, gp + Vec3::Z * 0.02, Vec3::new(0.0022, 0.0035, 0.026), 0.0015, Quat::IDENTITY);
    let wk = gp + Vec3::Z * 0.046;
    let tyre = mt(mat::MOULD, 0.82, 0.82, 0.8).pat(pat::GRAIN);
    g.lathe(&tyre, wk, Vec3::Z, &[[0.004, 0.0], [0.0085, 0.0], [0.0125, 0.0012], [0.0142, 0.0045], [0.0142, 0.0095], [0.0125, 0.0128], [0.0085, 0.014], [0.0072, 0.0125], [0.0, 0.0115]], 32, true);
    g.lathe(&mt(mat::MOULD, 0.6, 0.6, 0.58), wk + Vec3::Z * 0.0115, Vec3::Z, &[[0.0042, 0.0], [0.0042, 0.0012], [0.0, 0.0016]], 16, true);
    b.add("gear handle", G_FUSE, g, Anim::GearHandle, gp, Vec3::X, None);
    // Flap lever with its aerofoil-shaped knob, and the pointer that shows
    // where the flaps actually are.
    let mut fl = Mesh::default();
    let fp = Vec3::new(0.158, -0.195, PANEL_Z - 0.01);
    fl.rbox(&CHROME, fp + Vec3::Z * 0.022, Vec3::new(0.002, 0.003, 0.024), 0.0014, Quat::IDENTITY);
    let foil: Vec<Vec2> = (0..28).map(|k| { let a = k as f32 / 28.0 * TAU; Vec2::new(0.017 * a.cos(), 0.0065 * a.sin() * (1.0 - 0.55 * a.cos())) }).collect();
    fl.slab(&mt(mat::MOULD, 0.8, 0.8, 0.78).pat(pat::GRAIN), &foil, &[], fp + Vec3::new(0.0, 0.0, 0.052), Vec3::X, Vec3::Y, 0.012);
    b.add("flap lever", G_FUSE, fl, Anim::FlapLever, fp, Vec3::X, None);
    let mut fpt = Mesh::default();
    let tip = Vec3::new(0.158 - 0.0265, -0.195 + 0.0154, F + 0.0025);
    fpt.slab(&PAINT_WHITE, &[Vec2::new(0.0, 0.0), Vec2::new(0.007, 0.0022), Vec2::new(0.007, -0.0022)], &[], tip, Vec3::X, Vec3::Y, 0.0015);
    b.add("flap pointer", G_FUSE, fpt, Anim::FlapPointer, Vec3::ZERO, Vec3::NEG_Y, None);
    // Elevator trim wheel, half buried in the pedestal: a ribbed rim.
    let (_, rot) = ped_frame();
    let mut w = Mesh::default();
    let wc = ped_at(0.0, 0.06, -0.03);
    let rim = mt(mat::MOULD, 0.03, 0.03, 0.032).pat(pat::GRAIN);
    w.lathe(&rim, wc - Vec3::X * 0.008, Vec3::X, &[[0.0, 0.0], [0.056, 0.0], [0.059, 0.003], [0.059, 0.013], [0.056, 0.016], [0.0, 0.016]], 64, false);
    for k in 0..56 {
        let a = k as f32 / 56.0 * TAU;
        let d = Vec3::new(0.0, a.cos(), a.sin());
        w.rbox(&rim, wc + d * 0.0595, Vec3::new(0.0075, 0.0016, 0.0016), 0.0007, Quat::from_mat3(&Mat3::from_cols(Vec3::X, d, Vec3::X.cross(d))));
    }
    // Thumbed smooth and lighter round the rim.
    for v in &mut w.v {
        if (Vec3::from(v.pos) - wc).length() > 0.054 {
            v.mat[2] = 0.75;
        }
    }
    b.add("trim wheel", G_FUSE, w, Anim::TrimWheel, wc, Vec3::X, None);
    let mut tp = Mesh::default();
    let tip = ped_at(0.022, 0.06, 0.0018);
    tp.slab(&PAINT_WHITE, &[Vec2::new(0.007, 0.0), Vec2::new(0.0, 0.0028), Vec2::new(0.0, -0.0028)], &[], tip, rot * Vec3::X, rot * Vec3::Y, 0.0012);
    b.add("trim pointer", G_FUSE, tp, Anim::TrimPointer, Vec3::ZERO, rot * Vec3::Y, None);
}

// ---------------------------------------------------------------- glass

fn glass(b: &mut Builder) {
    let (z0, z1) = (-1.80f32, 1.56f32);
    let nz = 140;
    let nt = 70;
    let rows: Vec<Vec<_>> = (0..=nz)
        .map(|i| {
            let z = z0 + (z1 - z0) * i as f32 / nz as f32;
            (0..=nt).map(|k| { let p = fuse_pt(z, k as f32 / nt as f32 * (FRAC_PI_2 + 0.4)); (p, [z, p.y], 0.0) }).collect()
        })
        .collect();
    let mut g = Mesh::default();
    g.grid(&mt(mat::GLASS, 0.0, 0.0, 0.0), &rows, false, false);
    // Keep only what lies over an opening.
    let keep: Vec<bool> = g.v.iter().map(|v| window(Vec3::from(v.pos)) < 0.02).collect();
    let idx: Vec<u32> = g.i.chunks(3).filter(|t| t.iter().any(|&i| keep[i as usize])).flatten().copied().collect();
    g.i = idx;
    let l = g.mirror_x();
    g.append(&l);
    let k = b.fixed("windows", G_FUSE, g);
    b.pieces[k].glass = true;
    b.pieces[k].occluder = false;
}

// ---------------------------------------------------------------- what the eye sees

/// The lining's half width on a grid of stations and heights, for quick tests.
struct Shell {
    z0: f32,
    y0: f32,
    nz: usize,
    ny: usize,
    half: Vec<f32>,
}
const SHELL_STEP: f32 = 0.02;
fn shell() -> &'static Shell {
    static S: std::sync::OnceLock<Shell> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        let (z0, y0) = (-2.06f32, FLOOR_Y);
        let nz = ((1.60 - z0) / SHELL_STEP) as usize + 1;
        let ny = ((0.75 - y0) / SHELL_STEP) as usize + 1;
        let mut half = vec![0.0; nz * ny];
        for i in 0..nz {
            let z = z0 + i as f32 * SHELL_STEP;
            let top = inner(z).top;
            for j in 0..ny {
                let y = y0 + j as f32 * SHELL_STEP;
                half[i * ny + j] = if y >= top { -1.0 } else { inner_x(z, y) };
            }
        }
        Shell { z0, y0, nz, ny, half }
    })
}

/// Whether a look from `eye` along `d` (body frame) ends on something in the
/// cabin (true) or goes out through the glass (false).
pub fn sees_inside(eye: Vec3, d: Vec3) -> bool {
    let s = shell();
    let mut t = 0.02;
    while t < 3.5 {
        let p = eye + d * t;
        if p.y < FLOOR_Y + 0.01 {
            return true;
        }
        // The panel, and the glareshield over it.
        if p.z < PANEL_Z + 0.01 {
            let g = ((PANEL_Z + 0.025 - p.z) / 0.46).clamp(0.0, 1.0);
            if p.y < 0.185 + 0.12 * g * g * g {
                return true;
            }
        }
        let i = ((p.z - s.z0) / SHELL_STEP).round();
        let j = ((p.y - s.y0) / SHELL_STEP).round();
        if i < 0.0 || i >= s.nz as f32 || j >= s.ny as f32 {
            return window(p) >= 0.0;
        }
        let half = s.half[i as usize * s.ny + j as usize];
        if p.x.abs() > half || p.z > 1.55 || p.z < -2.03 {
            return window(p) >= 0.0;
        }
        t += 0.015 + t * 0.01;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cabin_builds() {
        // (Every legend it asks for must be in the shader's table.)
        let mut b = Builder::default();
        build(&mut b);
        assert!(b.pieces.iter().any(|p| p.anim == Anim::FlapPointer));
    }
}
