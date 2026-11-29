//! The autopilot: a two-axis unit like the KAP 140 in the radio stack. It
//! flies by working the controls as the pilot would (the same `Controls`,
//! through the same lags), and by winding the elevator trim the way its trim
//! servo would, so the aircraft is in trim when it lets go.
//!
//! Lateral modes: ROL holds the wings level (what it engages in), HDG turns
//! to and holds the heading bug, NAV follows the course the indicator shows
//! (the GPS's, or the localizer once one is tuned and received), APR does the
//! same and arms the glideslope. Vertical modes: VS climbs or descends at the
//! rate set (engaging, it holds the rate it found), ALT holds an altitude
//! (pressing ALT holds the one it is at), GS flies down the glide path once
//! captured. Climbing or descending towards the selected altitude it arms
//! altitude capture and levels off there; set a new altitude while holding
//! one and it starts out towards it at 500 fpm.
//!
//! Bank is limited to 25°, vertical speed to 700 fpm (a glide path is flown
//! at whatever rate it takes), and the climb gives way to keep the airspeed
//! above 1.25 times the stall: it does not chase a vertical speed the engine
//! cannot give. It lets go, with the disconnect tone, at the stall, with the
//! wings, tail or control surfaces damaged, if the aircraft is upset (bank
//! past 45°, pitch past 25°), on the ground, or when the pilot puts in a firm
//! stick input; small ones (a gamepad stick touched) are added to its own.
use crate::avionics::{Nav, Src};
use crate::damage::Damage;
use crate::geo;
use crate::plane::{Controls, Plane};

const FPM: f64 = 196.850_393_7;
const KT: f64 = 1.943_844;
/// Bank and vertical speed limits (deg, fpm).
const BANK: f64 = 25.0;
const VS_MAX: f64 = 700.0;
/// The vertical speed it starts towards a newly selected altitude at (fpm).
const VS_STEP: f64 = 500.0;
/// How quickly it closes on an altitude: vertical speed per foot off (1/s).
const K_ALT: f64 = 0.15;
/// A pilot input firmer than this takes the controls back.
const FIRM: f64 = 0.5;
/// The decision height on a glide path (m above the threshold, 200 ft): the
/// autopilot lets go there and the pilot lands.
const MINIMUMS: f64 = 61.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lat {
    Rol,
    Hdg,
    Nav,
    Apr,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Vert {
    Vs,
    Alt,
    Gs,
}

/// What the autopilot asks of the aircraft this step: the controls (pitch,
/// roll, yaw) and how fast to wind the trim (rad of angle of attack a second).
#[derive(Clone, Copy, Debug, Default)]
pub struct Out {
    pub pitch: f64,
    pub roll: f64,
    pub yaw: f64,
    pub trim: f64,
}

/// What it is told: the heading bug (deg true), the selected altitude (ft),
/// and the course from the radios.
#[derive(Clone, Copy, Debug)]
pub struct Sel<'a> {
    pub bug: f64,
    pub alt: f64,
    pub nav: Option<&'a Nav>,
}

pub struct Autopilot {
    pub on: bool,
    pub lat: Lat,
    pub vert: Vert,
    /// NAV or APR pressed with no course to follow yet: waiting for one
    pub nav_arm: bool,
    /// glideslope armed (APR on an ILS, not yet on the glide path)
    pub gs_arm: bool,
    /// altitude capture armed (climbing or descending towards the selected altitude)
    pub alt_arm: bool,
    /// the vertical speed flown in VS (fpm) and the altitude held in ALT (ft)
    pub vs: f64,
    pub hold: f64,
    /// seconds left of the disconnect alert, and why it let go
    pub alert: f64,
    pub why: &'static str,
    /// when the vertical speed was last changed (the display shows it for a moment)
    pub vs_shown: f64,
    /// the selected altitude it last saw (a change while holding starts a climb or descent)
    last_sel: f64,
    /// vertical speed a step ago, for the vertical acceleration
    last_vs: Option<f64>,
}

/// Where the aircraft is pointing and going, as the autopilot's sensors see it.
struct State {
    bank: f64,
    pitch: f64,
    /// roll rate (rad/s, + right)
    roll_rate: f64,
    hdg: f64,
    trk: f64,
    /// altitude (ft), vertical speed (m/s), indicated airspeed (m/s), ground speed (m/s)
    alt: f64,
    vs: f64,
    ias: f64,
    gs: f64,
    /// sideslip (rad, + nose left of the airflow)
    beta: f64,
}

fn state(p: &Plane) -> State {
    let (e, n, u) = geo::enu(p.pos);
    let (_, _, h) = geo::pos_to_lla(p.pos);
    let f = p.forward();
    let gv = p.vel - u * p.vel.dot(u);
    let dir = if gv.length() > 3.0 { gv } else { f };
    let vb = p.rot.inverse() * p.airspeed();
    let v = vb.length().max(1.0);
    State {
        bank: (-p.right().dot(u)).atan2(p.up().dot(u)).to_degrees(),
        pitch: f.dot(u).clamp(-1.0, 1.0).asin().to_degrees(),
        roll_rate: -p.omega.z,
        hdg: f.dot(e).atan2(f.dot(n)).to_degrees().rem_euclid(360.0),
        trk: dir.dot(e).atan2(dir.dot(n)).to_degrees().rem_euclid(360.0),
        alt: h * 3.28084,
        vs: p.vel.dot(u),
        ias: p.ias(),
        gs: gv.length(),
        beta: (vb.x / v).clamp(-1.0, 1.0).asin(),
    }
}

/// An angle (deg) brought into -180..180: the shortest way round.
fn wrap(a: f64) -> f64 {
    (a + 540.0).rem_euclid(360.0) - 180.0
}

/// Damage the autopilot cannot fly with: a wing, the tail, a control surface.
pub fn crippled(d: &Damage) -> bool {
    d.wing.iter().any(|&w| w < crate::airframe::SPAN - 0.3) || d.fold.iter().any(|f| f.on) || d.tail.is_some() || d.aileron.iter().any(|&a| a < 1.0) || d.elevator.iter().any(|&a| a < 1.0) || d.stab.iter().any(|&a| a < 1.0) || d.fin < 0.7 || d.rudder < 0.5 || d.flap[0] != d.flap[1]
}

impl Autopilot {
    pub fn new() -> Self {
        Self { on: false, lat: Lat::Rol, vert: Vert::Vs, nav_arm: false, gs_arm: false, alt_arm: false, vs: 0.0, hold: 0.0, alert: 0.0, why: "", vs_shown: -10.0, last_sel: f64::NAN, last_vs: None }
    }

    /// Engage in ROL and VS, holding the wings level and the vertical speed
    /// it finds (to the nearest 100 fpm). Not on the ground, nor stalled.
    pub fn engage(&mut self, p: &Plane, sel_alt: f64) -> Result<(), &'static str> {
        if p.on_ground {
            return Err("on the ground");
        }
        if let Some(why) = self.trouble(p) {
            return Err(why);
        }
        let s = state(p);
        *self = Self { on: true, vs: ((s.vs * FPM / 100.0).round() * 100.0).clamp(-VS_MAX, VS_MAX), hold: s.alt, last_sel: sel_alt, ..Self::new() };
        Ok(())
    }

    /// Let go. `alert` sounds the tone and flashes the display.
    pub fn disengage(&mut self, why: &'static str, alert: bool) {
        if self.on {
            self.on = false;
            self.why = why;
            self.alert = if alert { 5.0 } else { 0.0 };
        }
        self.nav_arm = false;
        self.gs_arm = false;
        self.alt_arm = false;
        self.last_vs = None;
    }

    /// The mode keys. HDG, NAV and APR toggle back to ROL; ALT toggles back to VS.
    pub fn press_hdg(&mut self) {
        if self.on {
            self.lat = if self.lat == Lat::Hdg { Lat::Rol } else { Lat::Hdg };
            self.nav_arm = false;
            self.gs_arm = false;
        }
    }
    pub fn press_nav(&mut self, apr: bool) {
        if !self.on {
            return;
        }
        let want = if apr { Lat::Apr } else { Lat::Nav };
        if self.lat == want || (self.nav_arm && self.gs_arm == apr) {
            self.lat = Lat::Rol;
            self.nav_arm = false;
            self.gs_arm = false;
            if self.vert == Vert::Gs {
                self.vert = Vert::Vs;
            }
            return;
        }
        self.nav_arm = true;
        self.gs_arm = apr;
        if self.vert == Vert::Gs && !apr {
            self.vert = Vert::Vs;
        }
    }
    pub fn press_alt(&mut self, p: &Plane) {
        if !self.on {
            return;
        }
        let s = state(p);
        if self.vert == Vert::Alt {
            self.vert = Vert::Vs;
            self.vs = 0.0;
        } else {
            self.vert = Vert::Alt;
            self.hold = s.alt;
            self.gs_arm = false;
        }
        self.alt_arm = false;
    }
    /// The vertical speed wheel: in ALT it starts a climb or descent from level.
    pub fn nudge_vs(&mut self, fpm: f64, now: f64) {
        if !self.on {
            return;
        }
        if self.vert != Vert::Vs {
            self.vert = Vert::Vs;
            self.vs = 0.0;
        }
        self.vs = (self.vs + fpm).clamp(-VS_MAX, VS_MAX);
        self.vs_shown = now;
    }

    /// Why it would have to let go now, if it would.
    fn trouble(&self, p: &Plane) -> Option<&'static str> {
        if p.stalled || p.alpha > p.stall_alpha() - 0.03 {
            return Some("STALL");
        }
        if crippled(&p.dmg) || p.wrecked() {
            return Some("DAMAGE");
        }
        let s = state(p);
        if s.bank.abs() > 45.0 || s.pitch.abs() > 25.0 {
            return Some("UPSET");
        }
        None
    }

    /// Check it can carry on, with the pilot's own inputs `c`: a reason it
    /// has let go (with the alert), if it just did.
    pub fn watch(&mut self, p: &Plane, c: &Controls) -> Option<&'static str> {
        if !self.on {
            return None;
        }
        let why = if c.pitch.abs() > FIRM || c.roll.abs() > FIRM {
            Some("PILOT")
        } else if p.on_ground {
            Some("ON GROUND")
        } else {
            self.trouble(p)
        };
        if let Some(w) = why {
            self.disengage(w, true);
        }
        why
    }

    /// Fly one step. The pilot's inputs (small ones; firm ones disengage it,
    /// see `watch`) are added to what it puts in.
    pub fn fly(&mut self, dt: f64, p: &Plane, sel: Sel) -> Option<Out> {
        if !self.on {
            return None;
        }
        let s = state(p);
        // A new altitude selected while holding one: off towards it.
        if self.last_sel.is_finite() && (sel.alt - self.last_sel).abs() > 1.0 && self.vert == Vert::Alt && (sel.alt - s.alt).abs() > 60.0 {
            self.vert = Vert::Vs;
            self.vs = VS_STEP.copysign(sel.alt - s.alt);
        }
        self.last_sel = sel.alt;

        // Lateral: a bank angle to turn by.
        let nav = sel.nav;
        if self.nav_arm && nav.is_some() {
            self.nav_arm = false;
            self.lat = if self.gs_arm { Lat::Apr } else { Lat::Nav };
        }
        let lat = if matches!(self.lat, Lat::Nav | Lat::Apr) && nav.is_none() { Lat::Rol } else { self.lat };
        let bank_cmd = match (lat, nav) {
            (Lat::Hdg, _) => (wrap(sel.bug - s.hdg) * 1.2).clamp(-BANK, BANK),
            (Lat::Nav | Lat::Apr, Some(n)) => {
                // Steer for the course, cutting in at up to 45° (30° to a
                // localizer) the further off it the aircraft is; the lead
                // looks further ahead the faster it goes.
                let (look, cut) = if n.src == Src::Ils { ((s.gs * 14.0).max(250.0), 30.0) } else { ((s.gs * 25.0).max(600.0), 45.0) };
                let trk_cmd = n.dtk - (n.xtk / look).atan().to_degrees().clamp(-cut, cut);
                (wrap(trk_cmd - s.trk) * 1.4).clamp(-BANK, BANK)
            }
            _ => 0.0,
        };
        // Roll at up to 6°/s towards it.
        let rate_cmd = ((bank_cmd - s.bank) * 0.6).clamp(-6.0, 6.0).to_radians();
        let roll = ((rate_cmd - s.roll_rate) * 1.6 + (bank_cmd - s.bank).to_radians() * 0.25).clamp(-0.6, 0.6);
        // The rudder keeps the ball in the middle.
        let yaw = (s.beta * 4.0).clamp(-0.4, 0.4);

        // Vertical: a vertical speed to fly.
        if self.gs_arm && self.lat == Lat::Apr {
            if let Some(g) = nav.and_then(|n| n.gs) {
                // Captured from below as the path comes down to it, or once on it.
                if g > -0.12 && g < 0.15 {
                    self.vert = Vert::Gs;
                    self.gs_arm = false;
                    self.alt_arm = false;
                }
            }
        }
        // Down the glide path to the decision height, where the pilot lands it.
        if self.vert == Vert::Gs && nav.is_some_and(|n| n.height < MINIMUMS) {
            self.disengage("MINIMUMS", true);
            return None;
        }
        if self.vert == Vert::Gs && nav.is_none_or(|n| n.gs.is_none()) {
            // The glideslope is lost: hold what height it has.
            self.vert = Vert::Alt;
            self.hold = s.alt;
        }
        let to_sel = sel.alt - s.alt;
        if self.vert == Vert::Vs {
            // Heading for the selected altitude: arm, and capture once close
            // enough that closing on it exponentially takes no step in rate.
            self.alt_arm = self.vs * to_sel > 0.0 && to_sel.abs() > 20.0 || self.alt_arm && to_sel.abs() <= 20.0;
            let vs_ft = s.vs * 3.28084;
            if self.alt_arm && vs_ft * to_sel > 0.0 && to_sel.abs() * K_ALT <= vs_ft.abs().max(2.0) {
                self.vert = Vert::Alt;
                self.hold = sel.alt;
                self.alt_arm = false;
            }
        } else {
            self.alt_arm = false;
        }
        let mut vs_cmd = match self.vert {
            Vert::Vs => self.vs.clamp(-VS_MAX, VS_MAX) / FPM,
            Vert::Alt => ((self.hold - s.alt) * K_ALT * 60.0).clamp(-VS_MAX, VS_MAX) / FPM,
            Vert::Gs => {
                let n = nav.expect("glideslope");
                // Down the 3° path at the speed it closes on the runway, and back to the path.
                -s.gs * crate::avionics::GLIDE.to_radians().tan() - n.above * 0.15
            }
        };
        // Keep the airspeed: not below 1.25 times the stall (lower with flaps),
        // nor past the cruise limit or the flaps' (diving).
        let vmin = (50.0 - 8.0 * p.flaps) * 1.25 / KT;
        let vmax = if p.flaps > 0.05 { p.vfe() - 3.0 } else { crate::plane::VNE - 15.0 / KT };
        if s.ias < vmin + 3.0 {
            vs_cmd = vs_cmd.min(s.vs - (vmin + 3.0 - s.ias) * 0.6);
        }
        if s.ias > vmax {
            vs_cmd = vs_cmd.max(s.vs + (s.ias - vmax) * 0.6);
        }
        // The pitch servo: elevator for the vertical speed error, damped by the
        // vertical acceleration; the trim servo winds away what the elevator
        // has to hold, so it is the integral and the aircraft stays in trim.
        let acc = self.last_vs.map(|v| (s.vs - v) / dt.max(1e-4)).unwrap_or(0.0);
        self.last_vs = Some(s.vs);
        let qr = (s.ias / 50.0).powi(2).clamp(0.3, 3.0);
        let err = vs_cmd - s.vs;
        let pitch = ((err * 0.06 - acc * 0.03) / qr).clamp(-0.3, 0.3);
        let trim = ((err * 0.004 + pitch * 0.05) / qr).clamp(-0.01, 0.01);
        Some(Out { pitch, roll, yaw, trim })
    }

    /// Count down the disconnect alert.
    pub fn tick(&mut self, dt: f64) {
        self.alert = (self.alert - dt).max(0.0);
    }

    /// Its two rows of the shader's radio block (`G.av` 19 and 20, see
    /// common.wgsl) at game time `now`.
    pub fn rows(&self, now: f64) -> [[f32; 4]; 2] {
        let lat = match self.lat {
            Lat::Rol => 1.0,
            Lat::Hdg => 2.0,
            Lat::Nav => 3.0,
            Lat::Apr => 4.0,
        };
        let vert = match self.vert {
            Vert::Vs => 1.0,
            Vert::Alt => 2.0,
            Vert::Gs => 3.0,
        };
        let armed = (self.nav_arm && !self.gs_arm) as u32 | ((self.nav_arm && self.gs_arm) as u32) << 1 | ((self.gs_arm && !self.nav_arm) as u32) << 2 | (self.alt_arm as u32) << 3;
        let st = if self.on { 1.0 } else if self.alert > 0.0 { 2.0 } else { 0.0 };
        let showing = self.on && self.vert == Vert::Vs && now - self.vs_shown < 3.0;
        [[if self.on { lat } else { 0.0 }, if self.on { vert } else { 0.0 }, armed as f32, st], [self.vs as f32, if showing { 1.0 } else { 0.0 }, 0.0, 0.0]]
    }

    /// The annunciations, as the HUD shows them: active modes, then armed.
    pub fn modes(&self) -> (String, String) {
        if !self.on {
            return (String::new(), String::new());
        }
        let lat = match self.lat {
            Lat::Rol => "ROL",
            Lat::Hdg => "HDG",
            Lat::Nav => "NAV",
            Lat::Apr => "APR",
        };
        let vert = match self.vert {
            Vert::Vs => format!("VS {:+.0}", self.vs),
            Vert::Alt => format!("ALT {:.0}", self.hold),
            Vert::Gs => "GS".to_string(),
        };
        let mut armed = Vec::new();
        if self.nav_arm {
            armed.push(if self.gs_arm { "APR" } else { "NAV" });
        }
        if self.gs_arm && !self.nav_arm {
            armed.push("GS");
        }
        if self.alt_arm {
            armed.push("ALT");
        }
        (format!("{lat}  {vert}"), armed.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avionics::Ils;
    use crate::weather::Air;
    use crate::world::World;
    use std::sync::Arc;

    fn empty_world() -> World {
        let dir = std::env::temp_dir().join("fablegame-test-cache");
        let src = Arc::new(crate::sources::Sources::new(crate::fetch::Fetcher::new(dir, true), String::new()));
        World::new(crate::sources::Loader::new(src, 0), 14)
    }

    const DT: f64 = 1.0 / 180.0;

    /// Let the autopilot fly for `secs` (the pilot's hands off, the throttle
    /// left where it is), calling `each` every step with the time.
    fn fly(p: &mut Plane, ap: &mut Autopilot, w: &World, secs: f64, bug: f64, alt: f64, course: impl Fn(&Plane) -> Option<Nav>, mut each: impl FnMut(f64, &Plane, &Autopilot)) {
        let hands_off = Controls::default();
        for k in 0..(secs / DT) as usize {
            let nav = course(p);
            // (Stops when it lets go of its own accord.)
            let Some(o) = ap.fly(DT, p, Sel { bug, alt, nav: nav.as_ref() }) else { return };
            p.trim = (p.trim + o.trim * DT).clamp(-0.05, 0.24);
            let c = Controls { pitch: o.pitch, roll: o.roll, yaw: o.yaw, ..hands_off };
            assert!(p.step(DT, &c, w).is_none());
            assert_eq!(ap.watch(p, &hands_off), None, "let go at {:.1} s", k as f64 * DT);
            each(k as f64 * DT, p, ap);
        }
    }

    fn alt_ft(p: &Plane) -> f64 {
        geo::pos_to_lla(p.pos).2 * 3.28084
    }

    #[test]
    fn turns_to_the_heading_bug_and_holds_it() {
        let w = empty_world();
        for bug in [90.0, 300.0] {
            let mut p = Plane::spawn(0.6, -2.1, 1500.0, 0.0, 55.0);
            let mut ap = Autopilot::new();
            ap.engage(&p, 4921.0).unwrap();
            ap.press_hdg();
            ap.press_alt(&p);
            let (mut bank, mut worst) = (0.0f64, 0.0f64);
            fly(&mut p, &mut ap, &w, 120.0, bug, 4921.0, |_| None, |t, p, _| {
                let s = state(p);
                bank = bank.max(s.bank.abs());
                if t > 75.0 {
                    worst = worst.max(wrap(s.hdg - bug).abs());
                }
            });
            assert!(ap.on);
            let s = state(&p);
            println!("bug {bug}: heading {:.1}, worst {worst:.2} over the last 45 s, steepest bank {bank:.1}, altitude {:.0} ft", s.hdg, s.alt);
            assert!(worst < 2.0, "{worst}");
            assert!(bank < BANK + 2.0, "{bank}");
            assert!((s.alt - 4921.0).abs() < 60.0);
        }
    }

    #[test]
    fn climbs_to_the_selected_altitude_and_captures_it() {
        let w = empty_world();
        let mut p = Plane::spawn(0.6, -2.1, 1000.0, 0.0, 50.0);
        p.throttle = 1.0;
        let mut ap = Autopilot::new();
        ap.engage(&p, alt_ft(&p)).unwrap();
        ap.press_alt(&p);
        assert_eq!(ap.vert, Vert::Alt);
        let target = 4500.0;
        let (mut peak, mut low, mut captured, mut worst, mut vs_max) = (0.0f64, f64::MAX, None, 0.0f64, 0.0f64);
        fly(&mut p, &mut ap, &w, 300.0, 0.0, target, |_| None, |t, p, ap| {
            let a = alt_ft(p);
            vs_max = vs_max.max(state(p).vs * FPM);
            low = low.min(state(p).ias * KT);
            if ap.vert == Vert::Alt && captured.is_none() && (a - target).abs() < 200.0 {
                captured = Some(t);
            }
            if captured.is_some() {
                peak = peak.max(a);
            }
            if t > 240.0 {
                worst = worst.max((a - target).abs());
            }
        });
        assert!(ap.on);
        println!("captured at {captured:?} s, peak {peak:.0} ft, worst {worst:.1} ft over the last minute, climbing at up to {vs_max:.0} fpm, slowest {low:.0} kt");
        assert!(captured.is_some());
        assert!(peak - target < 50.0, "overshot to {peak}");
        assert!(worst < 50.0, "{worst}");
        assert!(vs_max < VS_MAX + 60.0, "{vs_max}");
    }

    #[test]
    fn holds_wings_level_and_altitude_in_rough_air() {
        let w = empty_world();
        // Moderate turbulence, then stronger (the weather's gusty days).
        for sigma in [1.5, 3.0] {
            let mut p = Plane::spawn(0.6, -2.1, 1200.0, 0.0, 55.0);
            p.air = Air { sigma_w: sigma, sigma_h: sigma, len_w: 300.0, len_h: 300.0, draft: 0.0 };
            let mut ap = Autopilot::new();
            ap.engage(&p, alt_ft(&p)).unwrap();
            ap.press_alt(&p);
            let target = ap.hold;
            let (mut bank, mut worst, mut sum, mut n) = (0.0f64, 0.0f64, 0.0, 0.0);
            fly(&mut p, &mut ap, &w, 180.0, 0.0, target, |_| None, |t, p, _| {
                if t > 20.0 {
                    let s = state(p);
                    bank = bank.max(s.bank.abs());
                    worst = worst.max((s.alt - target).abs());
                    sum += (s.alt - target).abs();
                    n += 1.0;
                }
            });
            assert!(ap.on);
            println!("rough air (sigma {sigma} m/s): worst bank {bank:.1}, altitude off by {:.1} ft on average, {worst:.0} at worst", sum / n);
            assert!(bank < 15.0, "{bank}");
            assert!(sum / n < 30.0 && worst < 100.0, "{} {worst}", sum / n);
        }
    }

    #[test]
    fn flies_the_localizer_and_glideslope_down() {
        let w = empty_world();
        // A runway 2 km north-north-east, landing 020°; start 6 nm out, a
        // little to the side and below the path, heading to cut the course.
        let (lat0, lon0) = (0.6f64, -2.1f64);
        let ils = Ils::test_runway(lat0, lon0, 30.0, 20.0, 3000.0);
        let out = geo::lla_to_pos(lat0, lon0, 0.0);
        let (e, n, _) = geo::enu(out);
        let back = -(n * 20f64.to_radians().cos() + e * 20f64.to_radians().sin());
        let right = n * (-70f64).to_radians().cos() * -1.0 + e * (-70f64).to_radians().sin() * -1.0;
        let start = out + back * (6.0 * 1852.0) + right * 600.0;
        let (la, lo, _) = geo::pos_to_lla(start);
        let mut p = Plane::spawn(la, lo, 30.0 + 6.0 * 1852.0 * 3f64.to_radians().tan() - 60.0, 360f64.to_radians(), 40.0);
        p.configure(1, true, 0.0);
        let mut ap = Autopilot::new();
        ap.engage(&p, alt_ft(&p)).unwrap();
        ap.press_alt(&p);
        ap.press_nav(true);
        let (mut loc_worst, mut gs_worst, mut gs_at) = (0.0f64, 0.0f64, None);
        fly(&mut p, &mut ap, &w, 400.0, 0.0, 3000.0, |p| ils.nav(p.pos), |t, p, ap| {
            let (x, _, _) = ils.local(p.pos);
            let d = ils.dev(p.pos);
            if ap.vert == Vert::Gs && gs_at.is_none() {
                gs_at = Some(t);
            }
            // Once established (two miles in), within half a dot.
            if x > -4.0 * 1852.0 {
                loc_worst = loc_worst.max(d.loc.unwrap().abs() / crate::avionics::LOC_FULL * 5.0);
                gs_worst = gs_worst.max(d.gs.map(|g| g.abs() / crate::avionics::GS_FULL * 5.0).unwrap_or(9.0));
            }
        });
        let (x, y, z) = ils.local(p.pos);
        println!("ILS: glideslope captured at {gs_at:?} s, worst {loc_worst:.2} dots off the localizer and {gs_worst:.2} off the glideslope; let go ({}) {x:.0} m along, {y:.1} m right, {z:.0} m up", ap.why);
        assert_eq!(ap.lat, Lat::Apr);
        assert!(gs_at.is_some());
        assert!(loc_worst < 0.5 && gs_worst < 0.5, "{loc_worst} {gs_worst}");
        // Handed back at the decision height, lined up on the glide path.
        assert!(!ap.on && ap.why == "MINIMUMS" && ap.alert > 0.0);
        assert!((z - MINIMUMS).abs() < 5.0 && y.abs() < 10.0, "{z} {y}");
    }

    #[test]
    fn intercepts_and_tracks_a_gps_course() {
        let w = empty_world();
        // A course of 045° passing 2 km to the right of the start, flown at
        // first on heading 000 (a 45° cut).
        let mut p = Plane::spawn(0.6, -2.1, 1500.0, 0.0, 55.0);
        let (e, n, _) = geo::enu(p.pos);
        let dir = (n + e).normalize();
        let right = (e - n).normalize();
        let origin = p.pos + right * 2000.0;
        let course = |p: &Plane| Some(Nav { src: Src::Gps, dtk: 45.0, xtk: (p.pos - origin).dot(right), loc: None, gs: None, above: 0.0, height: f64::INFINITY, dist: 50_000.0 - (p.pos - origin).dot(dir) });
        let mut ap = Autopilot::new();
        ap.engage(&p, 4921.0).unwrap();
        ap.press_alt(&p);
        ap.press_nav(false);
        let mut worst = 0.0f64;
        fly(&mut p, &mut ap, &w, 240.0, 0.0, 4921.0, course, |t, p, _| {
            if t > 150.0 {
                worst = worst.max((p.pos - origin).dot(right).abs());
            }
        });
        assert!(ap.on);
        println!("GPS course: {:.0} m off at the end, {worst:.0} at worst over the last 90 s, track {:.1}", (p.pos - origin).dot(right), state(&p).trk);
        assert_eq!(ap.lat, Lat::Nav);
        assert!(worst < 60.0, "{worst}");
        assert!(wrap(state(&p).trk - 45.0).abs() < 3.0);
    }

    #[test]
    fn will_not_climb_into_a_stall() {
        let w = empty_world();
        let mut p = Plane::spawn(0.6, -2.1, 1000.0, 0.0, 45.0);
        p.throttle = 0.25;
        let mut ap = Autopilot::new();
        ap.engage(&p, 9000.0).unwrap();
        for _ in 0..7 {
            ap.nudge_vs(100.0, 0.0);
        }
        let mut slow = f64::MAX;
        fly(&mut p, &mut ap, &w, 120.0, 0.0, 9000.0, |_| None, |_, p, _| slow = slow.min(state(p).ias * KT));
        println!("700 fpm asked on a quarter throttle: slowest {slow:.1} kt, now {:.0} fpm", state(&p).vs * FPM);
        assert!(slow > 58.0, "{slow}");
        assert!(ap.on);
    }

    #[test]
    fn lets_go_for_the_pilot_and_for_damage() {
        let p = Plane::spawn(0.6, -2.1, 1000.0, 0.0, 55.0);
        let mut ap = Autopilot::new();
        ap.engage(&p, 3000.0).unwrap();
        assert_eq!(ap.watch(&p, &Controls { roll: 0.2, ..Default::default() }), None);
        assert_eq!(ap.watch(&p, &Controls { pitch: -1.0, ..Default::default() }), Some("PILOT"));
        assert!(!ap.on && ap.alert > 0.0);
        let mut p = Plane::spawn(0.6, -2.1, 1000.0, 0.0, 55.0);
        ap.engage(&p, 3000.0).unwrap();
        p.dmg.aileron[0] = 0.5;
        assert_eq!(ap.watch(&p, &Controls::default()), Some("DAMAGE"));
        assert!(ap.engage(&p, 3000.0).is_err());
        let g = Plane::spawn_ground(0.6, -2.1, 0.0, 0.0, 0.0);
        assert!(ap.engage(&g, 3000.0).is_err());
    }
}
