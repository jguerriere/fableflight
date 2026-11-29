//! The radio stack as the panel shows it: the frequencies the radios are
//! tuned to, the transponder, the GPS navigating direct to the nearest
//! airport fit to land at (there is no flight plan), the airports round about
//! for its map, the course deviation it gives the CDI, and the two hour
//! meters. There is no autopilot: it sits powered and disengaged with an
//! altitude selected. Everything goes to the shader as `Globals::av` (see
//! common.wgsl for the layout).
use crate::airports::{self, Db};
use crate::geo;
use crate::plane::Plane;
use glam::DVec3;
use std::f64::consts::TAU;

const NM: f64 = 1852.0;
/// How many airports the map is given.
pub const MAP_APTS: usize = 8;
pub const ROWS: usize = 20;

pub struct Avionics {
    /// active and standby, MHz
    pub com1: [f32; 2],
    pub nav1: [f32; 2],
    pub com2: [f32; 2],
    pub nav2: [f32; 2],
    pub squawk: u32,
    /// transponder mode: 0 off, 1 standby, 2 on, 3 altitude reporting
    pub mode: u32,
    /// the autopilot's selected altitude (ft)
    pub ap_alt: f32,
    /// the hour recorder (runs while the engine does) and the tachometer's
    /// hours (which run at a rate set by the revs)
    pub hobbs: f64,
    pub tach: f64,
    /// the second course indicator's setting, the heading bug (deg)
    pub obs2: f32,
    pub bug: f32,
    /// the GPS's waypoint (airport index) and where direct-to it was set
    wpt: Option<u32>,
    origin: DVec3,
    /// airports for the map, nearest first, and where they were looked up
    near: Vec<u32>,
    near_from: DVec3,
    last: DVec3,
}

impl Avionics {
    pub fn new() -> Avionics {
        Avionics {
            com1: [120.5, 121.8],
            nav1: [115.8, 109.55],
            com2: [118.85, 122.75],
            nav2: [113.9, 116.8],
            squawk: 1200,
            mode: 3,
            ap_alt: 4500.0,
            hobbs: 2183.4,
            tach: 1976.2,
            obs2: 90.0,
            bug: 0.0,
            wpt: None,
            origin: DVec3::ZERO,
            near: Vec::new(),
            near_from: DVec3::ZERO,
            last: DVec3::ZERO,
        }
    }

    /// A fresh start somewhere: the GPS picks its waypoint again, the heading
    /// bug is set to the heading (the hour meters keep their count).
    pub fn respawn(&mut self, p: &Plane) {
        self.wpt = None;
        self.near.clear();
        let (e, n, _) = geo::enu(p.pos);
        let f = p.forward();
        self.bug = (f.dot(e).atan2(f.dot(n)).to_degrees().rem_euclid(360.0) / 5.0).round() as f32 * 5.0;
    }

    /// The meters, each physics step.
    pub fn step(&mut self, dt: f64, p: &Plane) {
        let rpm = p.prop_rate * 60.0 / TAU;
        // The recorder's oil pressure switch closes once the engine runs; the
        // tachometer counts hours at 2400 rpm.
        if rpm > 500.0 {
            self.hobbs += dt / 3600.0;
        }
        self.tach += dt / 3600.0 * rpm / 2400.0;
    }

    /// Look up the waypoint and the airports round about when needed (a new
    /// spot, or a few miles flown since).
    pub fn refresh(&mut self, p: &Plane) {
        let jump = (p.pos - self.last).length() > 5000.0;
        self.last = p.pos;
        if jump {
            self.wpt = None;
        }
        // Standing still on the ground, the pilot sets direct-to from where it
        // sits (and keeps it once it moves off).
        if p.on_ground && p.vel.length() < 2.0 {
            self.origin = p.pos;
        }
        if self.wpt.is_some() && !self.near.is_empty() && (p.pos - self.near_from).length() < 3.0 * NM {
            return;
        }
        let (lat, lon, _) = geo::pos_to_lla(p.pos);
        let db = Db::get();
        let near = db.near(lat.to_degrees(), lon.to_degrees(), 40.0 * NM);
        self.near = near.iter().take(MAP_APTS).map(|x| x.0).collect();
        self.near_from = p.pos;
        if self.wpt.is_none() {
            // Direct to the nearest airport with a runway fit for it, not the
            // one it is sitting on.
            let fit = |i: u32| {
                let a = &db.apts[i as usize];
                a.any_paved() && a.longest() > 700.0
            };
            self.wpt = near.iter().find(|(i, d)| fit(*i) && *d > 3.0 * NM).or_else(|| near.iter().find(|(i, _)| fit(*i))).map(|x| x.0);
            self.origin = p.pos;
        }
    }

    /// The block the shader reads (`G.av`), for altimeter reading `alt_ft`
    /// and game time `t`.
    pub fn block(&self, p: &Plane, alt_ft: f32, t: f64) -> [[f32; 4]; ROWS] {
        let mut b = [[0.0f32; 4]; ROWS];
        let db = Db::get();
        let (e, n, u) = geo::enu(p.pos);
        // East and north of the aircraft, nm, on the plane tangent to it.
        let en = |q: DVec3| {
            let d = q - p.pos;
            [d.dot(e) / NM, d.dot(n) / NM]
        };
        let apt_pos = |i: u32| {
            let a = &db.apts[i as usize];
            geo::lla_to_pos(a.lat.to_radians(), a.lon.to_radians(), 0.0)
        };
        // Track and ground speed from the motion over the ground.
        let v = p.vel - u * p.vel.dot(u);
        let gs = v.length() * 1.94384;
        let f = p.forward();
        let dir = if gs > 3.0 { v } else { f };
        let trk = dir.dot(e).atan2(dir.dot(n)).to_degrees().rem_euclid(360.0);
        let mut range = 10.0f32;
        if let Some(w) = self.wpt {
            let wp = en(apt_pos(w));
            let o = en(self.origin);
            let dist = (wp[0] * wp[0] + wp[1] * wp[1]).sqrt();
            let brg = wp[0].atan2(wp[1]).to_degrees().rem_euclid(360.0);
            // The desired track from where direct-to was set; the deviation
            // from it (+ right of course).
            let (cx, cy) = (wp[0] - o[0], wp[1] - o[1]);
            let cl = (cx * cx + cy * cy).sqrt().max(1e-6);
            let (ux, uy) = (cx / cl, cy / cl);
            let dtk = if cl > 0.05 { ux.atan2(uy).to_degrees().rem_euclid(360.0) } else { brg };
            let xtk = if cl > 0.05 { -(ux * -o[1] - uy * -o[0]) } else { 0.0 };
            // Terminal mode (1 nm full scale) within 30 nm of it, else en route (5 nm).
            let term = dist < 30.0;
            b[1] = [brg as f32, dist as f32, dtk as f32, pack_ident(&db.apts[w as usize].ident)];
            b[2] = [xtk as f32, if term { 1.0 } else { 5.0 }, if term { 1.0 } else { 0.0 }, 0.0];
            b[7][0] = dtk as f32;
            b[16] = [wp[0] as f32, wp[1] as f32, o[0] as f32, o[1] as f32];
            for r in [5.0f32, 10.0, 15.0, 20.0, 35.0, 50.0, 100.0] {
                range = r;
                if (dist as f32) < r * 0.9 {
                    break;
                }
            }
        }
        b[0] = [trk as f32, gs as f32, range, 1.0];
        b[3] = [self.com1[0], self.com1[1], self.nav1[0], self.nav1[1]];
        b[4] = [self.com2[0], self.com2[1], self.nav2[0], self.nav2[1]];
        // Interrogated every few seconds by the radars about: the reply light blinks.
        let reply = if t.rem_euclid(4.6) < 0.75 { 1.0 } else { 0.0 };
        b[5] = [self.squawk as f32, self.mode as f32, alt_ft, reply];
        b[6] = [self.ap_alt, self.hobbs as f32, self.tach as f32, 0.0];
        b[7] = [b[7][0], self.obs2, 0.0, self.bug];
        for (k, &i) in self.near.iter().take(MAP_APTS).enumerate() {
            let a = &db.apts[i as usize];
            let q = en(apt_pos(i));
            b[8 + k] = [q[0] as f32, q[1] as f32, runway_heading(a), pack_ident(&a.ident)];
        }
        b
    }
}

/// An identifier as the shader unpacks it (`ident_str`): up to four glyphs,
/// each its index + 1 in six bits (small enough to be exact in an f32).
pub fn pack_ident(s: &str) -> f32 {
    let mut v = 0u32;
    let mut k = 0;
    for c in s.chars().map(|c| c.to_ascii_uppercase()) {
        if k == 4 {
            break;
        }
        if crate::glyphs::CHARS.contains(c) && c != ' ' {
            v |= (crate::glyphs::index(c) + 1) << (6 * k);
            k += 1;
        }
    }
    v as f32
}

/// True heading of an airport's longest runway (-1 if it has none known).
fn runway_heading(a: &airports::Apt) -> f32 {
    let Some(r) = a.rwys.iter().max_by(|x, y| x.len.total_cmp(&y.len)) else { return -1.0 };
    if let [Some(p), Some(q)] = r.pos {
        let (pa, pb) = (geo::lla_to_pos(p.0.to_radians(), p.1.to_radians(), 0.0), geo::lla_to_pos(q.0.to_radians(), q.1.to_radians(), 0.0));
        let (e, n, _) = geo::enu(pa);
        let d = pb - pa;
        return d.dot(e).atan2(d.dot(n)).to_degrees().rem_euclid(180.0) as f32;
    }
    airports::ident_heading(&r.ident[0]).map(|h| h % 180.0).unwrap_or(-1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idents_pack_exactly() {
        let v = pack_ident("KSFO");
        assert!(v < (1u32 << 24) as f32 && v.fract() == 0.0);
        let u = v as u32;
        let g: Vec<u32> = (0..4).map(|k| ((u >> (6 * k)) & 63) - 1).collect();
        assert_eq!(g, "KSFO".chars().map(crate::glyphs::index).collect::<Vec<_>>());
    }
}
