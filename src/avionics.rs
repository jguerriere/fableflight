//! The radio stack as the panel shows it: the frequencies the radios are
//! tuned to, the transponder, the GPS navigating direct to the nearest
//! airport fit to land at (there is no flight plan), the airports round about
//! for its map, the course deviation it gives the CDI, and the two hour
//! meters, with the heading bug and the altitude selected for the autopilot
//! (autopilot.rs, which flies the course given here as `Nav`). Everything
//! goes to the shader as `Globals::av` (see common.wgsl for the layout; the
//! autopilot fills in its own rows).
//!
//! The course indicator is fed by the GPS en route and by an instrument
//! landing system near a runway. Every runway end long and paved enough is
//! taken to have one: a localizer whose course runs down the centreline (its
//! antenna 300 m past the far end, the course 5° wide), and a glideslope
//! rising at 3° from the touchdown aiming point. The indicator switches over
//! by itself: once a runway end's localizer can be received (within 18 nm and
//! 35° of its course, short of the antenna) and the aircraft is heading
//! roughly down it, that ILS is tuned and the needles fly it; it stays tuned
//! while it can still be received, and the GPS takes over again once it
//! cannot. A start on final approach tunes the runway it was set up for.
use crate::airports::{self, Db};
use crate::geo;
use crate::plane::Plane;
use glam::DVec3;
use std::f64::consts::TAU;

const NM: f64 = 1852.0;
/// How many airports the map is given.
pub const MAP_APTS: usize = 8;
pub const ROWS: usize = 21;

/// Full-scale deflection of the localizer needle (deg either side: a course
/// 5° wide), and of the glideslope needle; the glide path (deg).
pub const LOC_FULL: f64 = 2.5;
pub const GS_FULL: f64 = 0.7;
pub const GLIDE: f64 = 3.0;
/// Where the signals reach: the localizer 18 nm out and 35° either side of
/// its course; the glideslope 10 nm out and 8° either side.
const LOC_RANGE: f64 = 18.0 * NM;
const LOC_SECTOR: f64 = 35.0;
const GS_RANGE: f64 = 10.0 * NM;
const GS_SECTOR: f64 = 8.0;
/// The localizer antenna stands this far past the far end of the runway.
const LOC_BEYOND: f64 = 300.0;

/// The deviations an aircraft sees from one runway end's ILS (deg; `None`
/// where that signal cannot be received, and its flag is out).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IlsDev {
    /// off the localizer course, + right of it
    pub loc: Option<f64>,
    /// off the glide path, + above it
    pub gs: Option<f64>,
}

/// What an ILS shows an aircraft at `x` m along the landing direction from
/// the threshold (negative short of it), `y` m right of the centreline and
/// `z` m above the threshold, on a runway `len` m long whose glideslope
/// antenna stands `aim` m past the threshold (the touchdown aiming point).
/// The localizer angle is seen from its antenna past the far end, the
/// glideslope's from its own beside the aiming point; behind either antenna
/// that signal is gone.
pub fn ils_dev(x: f64, y: f64, z: f64, len: f64, aim: f64) -> IlsDev {
    let lx = len + LOC_BEYOND - x;
    let range = x.hypot(y);
    let loc = y.atan2(lx).to_degrees();
    let loc = (lx > 0.0 && loc.abs() <= LOC_SECTOR && range <= LOC_RANGE).then_some(loc);
    let gx = aim - x;
    let gs = (loc.is_some() && gx > 30.0 && y.abs() <= gx * GS_SECTOR.to_radians().tan() && range <= GS_RANGE).then(|| z.atan2(gx).to_degrees() - GLIDE);
    IlsDev { loc, gs }
}

/// One runway end's ILS: where its threshold is, which way it lands, how
/// high the threshold stands.
#[derive(Clone)]
pub struct Ils {
    pub apt: u32,
    /// the runway end's identifier ("28R")
    pub ident: String,
    /// the threshold (on the sphere), the landing direction and its right there
    thr: DVec3,
    dir: DVec3,
    right: DVec3,
    /// the landing course (deg true), runway length and threshold to aiming point (m)
    pub course: f64,
    pub len: f64,
    pub aim: f64,
    /// threshold elevation (m): the airport's, until the terrain under it has loaded
    pub elev: f64,
    lat: f64,
    lon: f64,
    /// laid along the runway as drawn (once the airfield has been put together)
    fitted: bool,
}

impl Ils {
    /// The ILS of end `e` of an airport's runway, if the database places both ends.
    fn of(apt: u32, rw: &airports::DbRunway, e: usize, elev: f64) -> Option<Ils> {
        let (Some(a), Some(b)) = (rw.pos[e], rw.pos[1 - e]) else { return None };
        let pa = geo::lla_to_pos(a.0.to_radians(), a.1.to_radians(), 0.0);
        let pb = geo::lla_to_pos(b.0.to_radians(), b.1.to_radians(), 0.0);
        let (east, north, up) = geo::enu(pa);
        let d = pb - pa;
        let dir = (d - up * d.dot(up)).normalize_or_zero();
        if dir == DVec3::ZERO {
            return None;
        }
        let len = d.length();
        // A displaced threshold moves the landing threshold up the runway.
        let disp = (rw.disp[e] as f64).clamp(0.0, len * 0.5);
        let thr = (pa + dir * disp).normalize() * geo::R;
        let (lat, lon, _) = geo::pos_to_lla(thr);
        let len = len - disp;
        Some(Ils {
            apt,
            ident: airports::norm_ident(&rw.ident[e]),
            thr,
            dir,
            right: dir.cross(up),
            course: dir.dot(east).atan2(dir.dot(north)).to_degrees().rem_euclid(360.0),
            len,
            aim: crate::traffic::aim_dist(len as f32) as f64,
            elev,
            lat,
            lon,
            fitted: false,
        })
    }

    /// Lay it along the same runway end as the airfield draws it (the map's
    /// centreline can sit some way from the database's), its glideslope
    /// beside the PAPI, so the needles agree with what is out of the window.
    fn fit(&mut self, g: &airports::Geo) -> bool {
        let here = g.local(self.thr);
        let pick = g.runways.iter().flat_map(|r| [(r, 0), (r, 1)]).filter(|(r, e)| {
            let (t, d) = r.end(*e);
            let course = d.x.atan2(d.y).to_degrees() as f64;
            let off = (course - self.course + 540.0).rem_euclid(360.0) - 180.0;
            airports::norm_ident(&r.ident[*e]) == self.ident || (off.abs() < 8.0 && (t - here).length() < 600.0)
        });
        let Some((r, e)) = pick.min_by(|a, b| (a.0.end(a.1).0 - here).length().total_cmp(&(b.0.end(b.1).0 - here).length())) else { return false };
        let (t, d) = r.end(e);
        self.thr = g.world(t, 0.0);
        let up = self.thr.normalize();
        let d3 = g.e * d.x as f64 + g.n * d.y as f64;
        self.dir = (d3 - up * d3.dot(up)).normalize();
        self.right = self.dir.cross(up);
        let (east, north, _) = geo::enu(self.thr);
        self.course = self.dir.dot(east).atan2(self.dir.dot(north)).to_degrees().rem_euclid(360.0);
        self.len = (r.len - r.thr[e]) as f64;
        self.aim = crate::traffic::aim_dist(r.len) as f64;
        self.elev = g.h(t) as f64;
        (self.lat, self.lon, _) = geo::pos_to_lla(self.thr);
        self.fitted = true;
        true
    }

    /// The aircraft at `pos` in this runway's frame: along, right, above (m).
    pub fn local(&self, pos: DVec3) -> (f64, f64, f64) {
        let r = pos - self.thr;
        (r.dot(self.dir), r.dot(self.right), geo::pos_to_lla(pos).2 - self.elev)
    }

    pub fn dev(&self, pos: DVec3) -> IlsDev {
        let (x, y, z) = self.local(pos);
        ils_dev(x, y, z, self.len, self.aim)
    }

    /// The course to fly on it, while its localizer can be received.
    pub fn nav(&self, pos: DVec3) -> Option<Nav> {
        let d = self.dev(pos);
        let (x, y, z) = self.local(pos);
        let above = z - (self.aim - x) * GLIDE.to_radians().tan();
        Some(Nav { src: Src::Ils, dtk: self.course, xtk: y, loc: Some(d.loc?), gs: d.gs, above, height: z, dist: (-x).max(0.0) })
    }

    /// A runway of `len` m whose threshold is at a latitude and longitude
    /// (radians) and `elev` m up, landing on a course (deg true): for tests.
    #[cfg(test)]
    pub fn test_runway(lat: f64, lon: f64, elev: f64, course: f64, len: f64) -> Ils {
        let thr = geo::lla_to_pos(lat, lon, 0.0);
        let (east, north, up) = geo::enu(thr);
        let dir = north * course.to_radians().cos() + east * course.to_radians().sin();
        Ils { apt: 0, ident: "TST".into(), thr, dir, right: dir.cross(up), course, len, aim: crate::traffic::aim_dist(len as f32) as f64, elev, lat, lon, fitted: true }
    }
}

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
    /// the ILS tuned, if any, and those of the runway ends round about
    pub ils: Option<Ils>,
    cands: Vec<Ils>,
    /// a runway end to tune ahead of any other (airport, ident), and whether
    /// its airport is the GPS's waypoint too (a start on final approach)
    pin: Option<(u32, String)>,
    pin_wpt: bool,
}

/// Which source drives the course indicator.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Src {
    Gps,
    Ils,
}

/// Where the course is, for the autopilot (and the HUD): the desired track
/// and how far off it the aircraft is, from the GPS or the localizer; the
/// glide path when there is one.
#[derive(Clone, Copy, Debug)]
pub struct Nav {
    pub src: Src,
    /// desired track (deg true), and the aircraft's distance right of it (m)
    pub dtk: f64,
    pub xtk: f64,
    /// on an ILS: the localizer angle (deg, + right of course) and the
    /// glideslope's (deg, + above), the height above the glide path and
    /// above the threshold (m)
    pub loc: Option<f64>,
    pub gs: Option<f64>,
    pub above: f64,
    pub height: f64,
    /// distance to go: to the threshold on an ILS, the waypoint by GPS (m)
    pub dist: f64,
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
            ils: None,
            cands: Vec::new(),
            pin: None,
            pin_wpt: false,
        }
    }

    /// A fresh start somewhere: the GPS picks its waypoint again, the heading
    /// bug is set to the heading (the hour meters keep their count).
    pub fn respawn(&mut self, p: &Plane) {
        self.wpt = None;
        self.near.clear();
        self.ils = None;
        self.pin = None;
        self.pin_wpt = false;
        let (e, n, _) = geo::enu(p.pos);
        let f = p.forward();
        self.bug = (f.dot(e).atan2(f.dot(n)).to_degrees().rem_euclid(360.0) / 5.0).round() as f32 * 5.0;
    }

    /// Tune this runway end's ILS whenever it can be received (a start on
    /// final approach to it), and with `wpt` make its airport the waypoint.
    pub fn prefer(&mut self, apt: u32, ident: &str, wpt: bool) {
        self.pin = Some((apt, airports::norm_ident(ident)));
        self.pin_wpt = wpt;
        self.wpt = None;
        self.near.clear();
    }

    /// The aircraft's track over the ground (deg true), or its heading when
    /// it is barely moving.
    fn track(p: &Plane) -> f64 {
        let (e, n, u) = geo::enu(p.pos);
        let v = p.vel - u * p.vel.dot(u);
        let dir = if v.length() > 1.5 { v } else { p.forward() };
        dir.dot(e).atan2(dir.dot(n)).to_degrees().rem_euclid(360.0)
    }

    /// Choose the ILS to tune (see the module comment): the pinned runway end
    /// if it can be received; else keep the one tuned while it can; else the
    /// end ahead whose course the aircraft is heading down most nearly, and
    /// is closest to. A tuned one gives way only to one clearly better lined
    /// up, so the needles do not flick between parallel runways.
    fn tune(&mut self, p: &Plane) {
        let trk = Self::track(p);
        if let Some((a, id)) = &self.pin {
            if let Some(c) = self.cands.iter().find(|c| c.apt == *a && c.ident == *id) {
                if c.dev(p.pos).loc.is_some() {
                    if self.ils.as_ref().is_none_or(|i| i.apt != c.apt || i.ident != c.ident) {
                        self.ils = Some(c.clone());
                    }
                    return;
                }
            }
        }
        let score = |c: &Ils| -> Option<f64> {
            let (x, _, _) = c.local(p.pos);
            let loc = c.dev(p.pos).loc?;
            let off = (trk - c.course + 540.0).rem_euclid(360.0) - 180.0;
            (x < 0.0 && off.abs() < 60.0).then_some(off.abs() + 2.0 * loc.abs())
        };
        let kept = self.ils.as_ref().filter(|i| i.dev(p.pos).loc.is_some()).map(|i| score(i).unwrap_or(f64::INFINITY));
        let best = self.cands.iter().filter_map(|c| score(c).map(|s| (c, s))).min_by(|a, b| a.1.total_cmp(&b.1));
        match (kept, best) {
            (Some(k), Some((c, s))) if s < k - 5.0 && self.ils.as_ref().is_some_and(|i| i.apt != c.apt || i.ident != c.ident) => self.ils = Some(c.clone()),
            (Some(_), _) => {}
            (None, b) => self.ils = b.map(|(c, _)| c.clone()),
        }
    }

    /// The airport the GPS is navigating direct to.
    pub fn waypoint(&self) -> Option<u32> {
        self.wpt
    }

    /// The course the indicator shows and the autopilot follows (see `Nav`):
    /// the ILS while its localizer can be received, else the GPS's.
    pub fn nav(&self, p: &Plane) -> Option<Nav> {
        if let Some(n) = self.ils.as_ref().and_then(|i| i.nav(p.pos)) {
            return Some(n);
        }
        let w = self.wpt?;
        let a = &Db::get().apts[w as usize];
        let (e, n, _) = geo::enu(p.pos);
        let en = |q: DVec3| {
            let d = q - p.pos;
            (d.dot(e), d.dot(n))
        };
        let wp = en(geo::lla_to_pos(a.lat.to_radians(), a.lon.to_radians(), 0.0));
        let o = en(self.origin);
        let (cx, cy) = (wp.0 - o.0, wp.1 - o.1);
        let cl = cx.hypot(cy);
        let dist = wp.0.hypot(wp.1);
        // Within a few hundred metres of where direct-to was set the course is
        // the bearing itself.
        let (dtk, xtk) = if cl > 0.05 * NM { (cx.atan2(cy).to_degrees().rem_euclid(360.0), -(cx * -o.1 - cy * -o.0) / cl) } else { (wp.0.atan2(wp.1).to_degrees().rem_euclid(360.0), 0.0) };
        Some(Nav { src: Src::Gps, dtk, xtk, loc: None, gs: None, above: 0.0, height: f64::INFINITY, dist })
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
    /// spot, or a few miles flown since), and tune the ILS: laid along the
    /// runway as drawn once its airfield is ready, else on the database's
    /// with the threshold at the height of the terrain under it.
    pub fn refresh(&mut self, p: &Plane, world: &crate::world::World) {
        let jump = (p.pos - self.last).length() > 5000.0;
        self.last = p.pos;
        if jump {
            self.wpt = None;
            self.ils = None;
        }
        // Standing still on the ground, the pilot sets direct-to from where it
        // sits (and keeps it once it moves off).
        if p.on_ground && p.vel.length() < 2.0 {
            self.origin = p.pos;
        }
        if self.wpt.is_none() || self.near.is_empty() || (p.pos - self.near_from).length() >= 3.0 * NM {
            self.look_up(p);
        }
        self.tune(p);
        if let Some(i) = self.ils.as_mut().filter(|i| !i.fitted) {
            let fitted = world.airfield(i.apt).is_some_and(|f| i.fit(&f.geo));
            if let Some(g) = world.ground(i.lat, i.lon).filter(|_| !fitted) {
                i.elev = g.h;
            }
        }
    }

    fn look_up(&mut self, p: &Plane) {
        let (lat, lon, _) = geo::pos_to_lla(p.pos);
        let db = Db::get();
        let near = db.near(lat.to_degrees(), lon.to_degrees(), 40.0 * NM);
        self.near = near.iter().take(MAP_APTS).map(|x| x.0).collect();
        self.near_from = p.pos;
        // Every paved runway end within reach of its localizer, and a little more.
        self.cands.clear();
        for &(i, d) in &near {
            let a = &db.apts[i as usize];
            if d > LOC_RANGE + 4.0 * NM && self.pin.as_ref().is_none_or(|(pa, _)| *pa != i) {
                continue;
            }
            for rw in a.rwys.iter().filter(|r| r.paved && r.len >= 600.0) {
                for e in 0..2 {
                    self.cands.extend(Ils::of(i, rw, e, a.elev as f64));
                }
            }
        }
        if self.wpt.is_none() {
            // Direct to the nearest airport with a runway fit for it, not the
            // one it is sitting on (or to the one a final approach is flown to).
            let fit = |i: u32| {
                let a = &db.apts[i as usize];
                a.any_paved() && a.longest() > 700.0
            };
            let pinned = self.pin.as_ref().filter(|_| self.pin_wpt).map(|(a, _)| *a);
            self.wpt = pinned.or_else(|| near.iter().find(|(i, d)| fit(*i) && *d > 3.0 * NM).or_else(|| near.iter().find(|(i, _)| fit(*i))).map(|x| x.0));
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
        // On an ILS the needles fly it, and the GPS shows the runway: its
        // identifier, course and distance, and the extended centreline on the
        // map from 10 nm out.
        let tuned = self.ils.as_ref().map(|i| (i, i.dev(p.pos)));
        if let Some((i, d)) = tuned.filter(|(_, d)| d.loc.is_some()) {
            let (x, _, _) = i.local(p.pos);
            let dist = (-x).max(0.0) / NM;
            let t = en(i.thr);
            let far = en(i.thr - i.dir * 10.0 * NM);
            b[1] = [i.course as f32, dist as f32, i.course as f32, pack_ident(&i.ident)];
            b[7][0] = i.course as f32;
            b[16] = [t[0] as f32, t[1] as f32, far[0] as f32, far[1] as f32];
            b[17] = [(d.loc.unwrap_or(0.0) / LOC_FULL) as f32, (d.gs.unwrap_or(0.0) / GS_FULL) as f32, if d.gs.is_some() { 3.0 } else { 1.0 }, 1.0];
            range = if dist < 4.0 { 5.0 } else if dist < 9.0 { 10.0 } else { 20.0 };
        }
        if let Some((i, _)) = tuned {
            let (x, _, _) = i.local(p.pos);
            b[18] = [i.course as f32, ((-x).max(0.0) / NM) as f32, pack_ident(&i.ident), pack_ident(&db.apts[i.apt as usize].ident)];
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
    const DOT_LOC: f64 = LOC_FULL / 5.0;
    const DOT_GS: f64 = GS_FULL / 5.0;
    /// A 3000 m runway, its glideslope antenna 400 m in: (along, right, up) on
    /// final `d` m short of the threshold, `gs` degrees up from the antenna.
    fn on_final(d: f64, right_deg: f64, gs_deg: f64) -> IlsDev {
        let (len, aim) = (3000.0, 400.0);
        let lx = len + LOC_BEYOND + d;
        ils_dev(-d, lx * right_deg.to_radians().tan(), (d + aim) * gs_deg.to_radians().tan(), len, aim)
    }

    #[test]
    fn ils_centred_on_the_centreline_and_glide_path() {
        let d = on_final(8000.0, 0.0, GLIDE);
        assert!(d.loc.unwrap().abs() < 1e-9, "{d:?}");
        assert!(d.gs.unwrap().abs() < 1e-9, "{d:?}");
        // Right on the threshold, still on the localizer; the glideslope too until the antenna.
        let d = ils_dev(0.0, 0.0, 400.0 * GLIDE.to_radians().tan(), 3000.0, 400.0);
        assert!(d.loc.unwrap().abs() < 1e-9 && d.gs.unwrap().abs() < 1e-6, "{d:?}");
    }

    #[test]
    fn ils_one_dot_each_way() {
        let r = on_final(6000.0, DOT_LOC, GLIDE);
        assert!((r.loc.unwrap() / DOT_LOC - 1.0).abs() < 1e-6, "{r:?}");
        let l = on_final(6000.0, -DOT_LOC, GLIDE);
        assert!((l.loc.unwrap() / DOT_LOC + 1.0).abs() < 1e-6, "{l:?}");
        let hi = on_final(6000.0, 0.0, GLIDE + DOT_GS);
        assert!((hi.gs.unwrap() / DOT_GS - 1.0).abs() < 1e-6, "{hi:?}");
        let lo = on_final(6000.0, 0.0, GLIDE - DOT_GS);
        assert!((lo.gs.unwrap() / DOT_GS + 1.0).abs() < 1e-6, "{lo:?}");
        // Pegged far off, but still received.
        let far = on_final(6000.0, 20.0, GLIDE);
        assert!(far.loc.unwrap() > LOC_FULL && far.gs.is_none(), "{far:?}");
    }

    #[test]
    fn ils_gone_behind_its_antennas_and_out_of_range() {
        // Past the far end, behind the localizer antenna.
        assert_eq!(ils_dev(3500.0, 0.0, 50.0, 3000.0, 400.0), IlsDev { loc: None, gs: None });
        // Rolling out past the glideslope antenna: the localizer only.
        let d = ils_dev(1200.0, 3.0, 0.0, 3000.0, 400.0);
        assert!(d.loc.is_some() && d.gs.is_none(), "{d:?}");
        // Out beyond the glideslope's reach, then the localizer's.
        let d = on_final(12.0 * NM, 0.0, GLIDE);
        assert!(d.loc.is_some() && d.gs.is_none(), "{d:?}");
        assert!(on_final(19.0 * NM, 0.0, GLIDE).loc.is_none());
        // Abeam the runway, well outside the localizer's sector.
        assert!(ils_dev(-500.0, 4000.0, 300.0, 3000.0, 400.0).loc.is_none());
    }

    #[test]
    fn ils_of_a_real_runway_lands_the_right_way() {
        // San Francisco 28R lands west-north-west (about 298° true).
        let db = Db::get();
        let i = db.find("KSFO").unwrap();
        let a = &db.apts[i as usize];
        let rw = a.rwys.iter().find(|r| r.ident.iter().any(|x| x == "28R")).unwrap();
        let e = rw.ident.iter().position(|x| x == "28R").unwrap();
        let ils = Ils::of(i, rw, e, 4.0).unwrap();
        assert!((ils.course - 298.0).abs() < 3.0, "{}", ils.course);
        // 5 nm out on the extended centreline, on the glide path: centred needles.
        let up = ils.thr.normalize();
        let h = ils.elev + (5.0 * NM + ils.aim) * GLIDE.to_radians().tan();
        let pos = (ils.thr - ils.dir * 5.0 * NM).normalize() * (geo::R + h) + up * 0.0;
        let d = ils.dev(pos);
        assert!(d.loc.unwrap().abs() < 0.05 && d.gs.unwrap().abs() < 0.05, "{d:?}");
    }

    #[test]
    fn idents_pack_exactly() {
        let v = pack_ident("KSFO");
        assert!(v < (1u32 << 24) as f32 && v.fract() == 0.0);
        let u = v as u32;
        let g: Vec<u32> = (0..4).map(|k| ((u >> (6 * k)) & 63) - 1).collect();
        assert_eq!(g, "KSFO".chars().map(crate::glyphs::index).collect::<Vec<_>>());
    }
}
