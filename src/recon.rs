//! Flying a reconstruction of a real accident: how the game sets a record
//! up (`plan`), and what it keeps of the flight for the debrief (`Flight`).
//!
//! Only the record goes in, and the plan says, line by line, which of the
//! settings came from it and which are the game's defaults because the
//! record had nothing (`Line`, `Src`). The weather is one observation
//! (usually from a station some miles away) spread over the whole sky; the
//! start is chosen by a fixed rule, stated on the briefing:
//! * takeoff or initial climb (or still on the ground): on the runway of the
//!   recorded airport, the recorded runway if it is on the map, else the one
//!   into the wind;
//! * approach or landing: on a 3° final to that airport;
//! * anything else, or no airport the game knows: in the air, 10 km (about
//!   three minutes) short of the accident site on the line from the nearest
//!   airport, heading for the site, 1,500 ft above the ground (lower under a
//!   lower ceiling, never under 700 ft).
//!
//! Hand-written lessons (decision gates, a better start for a particular
//! case) are not written yet; `Scenario` is the place for them: `plan`
//! consults `scenario(ntsb)` and takes its start when it has one.
use crate::accidents::{Phase, Rec};
use crate::airports;
use crate::geo;

/// Where a line of the briefing comes from.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Src {
    /// the NTSB record
    Record,
    /// the game's default, because the record has nothing
    Default,
    /// the game's choice (the start rule, a limit of the simulation)
    Game,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub what: &'static str,
    pub value: String,
    pub src: Src,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Start {
    /// on the runway of an airport (index into `airports::Db`), lined up
    Runway { apt: u32, runway: Option<String> },
    /// on a 3° final to it
    Approach { apt: u32, runway: Option<String> },
    /// in the air: where (degrees), height above the ground (m), heading (radians)
    Air { lat: f64, lon: f64, agl: f64, heading: f64 },
}

/// The weather the game sets.
#[derive(Clone, Debug, PartialEq)]
pub struct Wx {
    pub clouds: f32,
    /// cloud base above the ground (m): added to the ground's height at the site
    pub base_agl: f32,
    pub depth: f32,
    pub haze: f32,
    /// m/s, and the direction it blows from (deg)
    pub wind: f64,
    pub wind_from: f64,
    pub gusts: f64,
    pub storms: f32,
    pub alto: f32,
}

/// A hand-written lesson for one case. None are written yet: this is where
/// one goes (its own start, the decision gates along the way, notes for
/// the briefing), and `plan` takes it into account.
pub struct Scenario {
    pub ntsb: &'static str,
    pub start: Option<Start>,
    pub notes: &'static [&'static str],
}

pub const SCENARIOS: &[Scenario] = &[];

pub fn scenario(ntsb: &str) -> Option<&'static Scenario> {
    SCENARIOS.iter().find(|s| s.ntsb == ntsb)
}

pub struct Plan {
    pub idx: u32,
    /// the accident site (degrees)
    pub site: (f64, f64),
    pub utc: f64,
    pub doy: f64,
    pub moon_age: f64,
    pub wx: Wx,
    pub start: Start,
    pub lines: Vec<Line>,
    /// what the reconstruction cannot be faithful about
    pub caveats: Vec<String>,
}

/// The thickest haze the reconstruction sets: visibility about 1.5 km (the
/// weather panel itself goes to 40, about 11 km).
pub const MAX_HAZE: f32 = 300.0;
const FT: f64 = 0.3048;

/// Haze for a visibility (km), the inverse of `Weather::visibility_km`.
pub fn haze_for(vis_km: f64) -> f32 {
    (((3.912 / (vis_km * 1000.0) - 13.558e-6) / 8.396e-6) as f32).clamp(0.2, MAX_HAZE)
}

/// Days since a new moon on a date (Meeus's mean new moon of 2000-01-06
/// 18:14 UTC, and the mean synodic month).
pub fn moon_age(date: u32, utc: f64) -> f64 {
    let (y, m, d) = ((date / 10000) as i64, (date / 100 % 100) as i64, (date % 100) as i64);
    // days from the civil date (Howard Hinnant's days_from_civil)
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = (era * 146_097 + doe - 719_468) as f64 + utc / 24.0;
    let j2000_new = 10_962.0 + (18.0 + 14.0 / 60.0) / 24.0; // 2000-01-06 18:14 UTC, days since 1970
    (days - j2000_new).rem_euclid(29.530588)
}

pub fn plan(idx: u32, r: &Rec) -> Plan {
    let mut lines = Vec::new();
    let mut caveats = Vec::new();
    let mut line = |what: &'static str, value: String, src: Src| lines.push(Line { what, value, src });
    let site = (r.lat, r.lon);
    // ---- date and time
    let doy = r.day_of_year();
    line("Date", format!("{} (the sun and moon for that day)", r.date_str()), Src::Record);
    let utc = match r.utc_hours() {
        Some(h) => {
            line("Time", format!("{} (local solar time about {})", r.time_str(), crate::menu::hhmm(h + r.lon / 15.0)), Src::Record);
            h
        }
        None => {
            // Midday where it happened, or night if the record says night.
            let local = if r.night() { 22.0 } else { 12.0 };
            line("Time", format!("not recorded: {} local solar time, {}", crate::menu::hhmm(local), if r.night() { "night as the record's light condition says" } else { "midday" }), Src::Default);
            (local - r.lon / 15.0).rem_euclid(24.0)
        }
    };
    let moon = moon_age(r.date, utc);
    // ---- the weather
    let mut wx = Wx { clouds: 0.3, base_agl: 1500.0, depth: 3000.0, haze: 1.0, wind: 2.0, wind_from: 248.0, gusts: 0.1, storms: 0.0, alto: 0.15 };
    let cover = |c: &str| -> Option<(f32, &'static str)> {
        Some(match c {
            "OVC" => (0.97, "overcast"),
            "BKN" => (0.75, "broken"),
            "VV" | "OBSC" => (1.0, "sky obscured"),
            "OVCT" => (0.8, "thin overcast"),
            "BKNT" => (0.6, "thin broken"),
            "SCAT" => (0.4, "scattered"),
            "FEW" => (0.2, "few clouds"),
            "POBS" => (0.5, "partly obscured"),
            _ => return None,
        })
    };
    match (r.ceil_ft, cover(r.ceil_cond), r.sky_ft, cover(r.sky_cond)) {
        (Some(h), c, _, _) => {
            let (amt, word) = c.unwrap_or((0.85, "ceiling"));
            (wx.clouds, wx.base_agl, wx.depth) = (amt, (h as f64 * FT) as f32, 1800.0);
            line("Clouds", format!("{word} at {:.0} ft above the ground", h), Src::Record);
        }
        (None, _, Some(h), Some((amt, word))) => {
            (wx.clouds, wx.base_agl) = (amt, (h as f64 * FT) as f32);
            line("Clouds", format!("{word} at {:.0} ft, no ceiling", h), Src::Record);
        }
        (None, _, _, _) if r.sky_cond == "CLER" => {
            wx.clouds = 0.03;
            line("Clouds", "clear".into(), Src::Record);
        }
        _ if r.imc() => {
            (wx.clouds, wx.base_agl, wx.depth) = (0.97, (800.0 * FT) as f32, 1800.0);
            line("Clouds", "IMC recorded, but no cloud heights: overcast at 800 ft above the ground".into(), Src::Default);
        }
        (None, _, None, Some((amt, word))) => {
            wx.clouds = amt;
            line("Clouds", format!("{word} recorded without a height: base 1,500 m"), Src::Default);
        }
        _ if r.ceil_cond == "NONE" => line("Clouds", "no ceiling recorded, other cloud not recorded: a few clouds at 1,500 m".into(), Src::Default),
        _ => line("Clouds", "not recorded: a few clouds at 1,500 m".into(), Src::Default),
    }
    match r.vis_sm {
        Some(v) if v >= 10.0 => {
            wx.haze = 1.0;
            line("Visibility", format!("{v:.0} statute miles or more: a clear day's haze"), Src::Record);
        }
        Some(v) => {
            let km = v as f64 * 1.609;
            wx.haze = haze_for(km);
            let shown = 3.912 / (13.558e-6 + 8.396e-6 * wx.haze as f64) / 1000.0;
            if shown > km * 1.2 {
                line("Visibility", format!("{v} statute miles recorded; the thickest haze the game shows is about {:.1} km ({:.1} sm)", shown, shown / 1.609), Src::Record);
                caveats.push(format!("The recorded visibility ({v} sm) is lower than the game can show (about {:.1} sm in haze); the cloud is where it is lower still.", shown / 1.609));
            } else {
                line("Visibility", format!("{v} statute miles"), Src::Record);
            }
        }
        None if r.imc() => {
            wx.haze = haze_for(4.8);
            line("Visibility", "IMC recorded, no visibility: 3 statute miles".into(), Src::Default);
        }
        None => line("Visibility", "not recorded: a clear day's haze".into(), Src::Default),
    }
    let var = r.wind_dir == "VRB";
    match (r.wind_kt, r.wind_dir.parse::<f64>().ok().filter(|d| *d > 0.0 && *d <= 360.0)) {
        (Some(k), _) if k == 0.0 => {
            (wx.wind, wx.gusts) = (0.0, 0.0);
            line("Wind", "calm".into(), Src::Record);
        }
        (Some(k), Some(d)) => {
            (wx.wind, wx.wind_from) = (k as f64 / 1.94384, d);
            line("Wind", format!("{d:03.0}° at {k:.0} kt (taken as true north)"), Src::Record);
        }
        (Some(k), None) => {
            wx.wind = k as f64 / 1.94384;
            line("Wind", format!("{k:.0} kt, {}: from 248°", if var { "variable" } else { "direction not recorded" }), if var { Src::Record } else { Src::Default });
        }
        _ => line("Wind", "not recorded: light, from 248°".into(), Src::Default),
    }
    match r.gust_kt {
        Some(g) => {
            // The game's gusts swing about ±2.5 sigma; sigma grows with the wind.
            let spread = ((g as f64 - r.wind_kt.unwrap_or(0.0) as f64) / 1.94384).max(0.0);
            wx.gusts = (spread / 2.5 / (1.0 + 0.35 * wx.wind)).clamp(0.1, 1.0);
            line("Gusts", format!("to {g:.0} kt"), Src::Record);
        }
        None => line("Gusts", "none recorded: light gusts".into(), Src::Default),
    }
    line("Thunderstorms", "not part of the observation: none shown".into(), Src::Game);
    line("Temperature, pressure", "shown on the card; the game's air is a standard day".into(), Src::Game);
    line("Weather source", if r.wx_station.is_empty() { "the record names no station".to_string() } else { format!("one observation, {}{}, spread over the whole sky", r.wx_station, r.wx_dist.map(|d| format!(" ({d:.0} nm away)")).unwrap_or_default()) }, Src::Game);
    // ---- the start
    let db = airports::Db::get();
    let apt = (!r.apt.is_empty()).then(|| db.find(r.apt)).flatten();
    let runway = (!r.runway.is_empty()).then(|| r.runway.to_string());
    let departing = matches!(r.phase, Phase::Takeoff | Phase::Climb | Phase::Taxi | Phase::Standing);
    let arriving = matches!(r.phase, Phase::Approach | Phase::Landing);
    let rwy_note = runway.as_ref().map(|w| format!("runway {w} as recorded, if it is on the map, else the one into the wind")).unwrap_or_else(|| "the runway into the wind (the record names none)".into());
    let mut start = None;
    let mut start_note = String::new();
    if let Some(a) = apt.filter(|_| departing || arriving) {
        let ap = &db.apts[a as usize];
        if departing {
            start_note = format!("On the runway at {} {} ({}), because the accident happened in the {} phase. {rwy_note}.", ap.code(), ap.name, r.apt_rec, r.phase.name().to_lowercase());
            start = Some(Start::Runway { apt: a, runway });
        } else {
            start_note = format!("On a 3° final approach to {} {}, because the accident happened on {}. {rwy_note}.", ap.code(), ap.name, r.phase.name().to_lowercase());
            start = Some(Start::Approach { apt: a, runway });
        }
    }
    let start = match (scenario(r.ntsb).and_then(|s| s.start.clone()), start) {
        (Some(s), _) => {
            start_note = "As the case's written lesson sets it up.".into();
            s
        }
        (None, Some(s)) => s,
        (None, None) => {
            // Ten kilometres short of the site, on the line from the nearest airport.
            let near = db.near(r.lat, r.lon, 80_000.0).into_iter().find(|(i, d)| *d > 3_000.0 && db.apts[*i as usize].any_paved());
            let p = geo::lla_to_pos(r.lat.to_radians(), r.lon.to_radians(), 0.0);
            let (e, n, _) = geo::enu(p);
            let (brg, from) = match near {
                Some((i, _)) => {
                    let a = &db.apts[i as usize];
                    let to = geo::lla_to_pos(a.lat.to_radians(), a.lon.to_radians(), 0.0) - p;
                    (to.dot(e).atan2(to.dot(n)), format!("on the line from {} {}", a.code(), a.name))
                }
                None => (std::f64::consts::PI, "south of it (no airport within 80 km)".to_string()),
            };
            let d = 10_000.0;
            let q = p + (e * brg.sin() + n * brg.cos()) * d;
            let (la, lo, _) = geo::pos_to_lla(q);
            let mut agl = 1500.0 * FT;
            if wx.clouds > 0.6 && (wx.base_agl as f64) < agl + 300.0 * FT {
                agl = (wx.base_agl as f64 - 300.0 * FT).max(700.0 * FT);
            }
            let why = if apt.is_some() { format!("the accident happened {}", match r.phase { Phase::Unknown => "in an unrecorded phase".to_string(), p => format!("in the {} phase", p.name().to_lowercase()) }) } else if departing || arriving { "the record names no airport the game knows".to_string() } else { format!("the accident happened {}", match r.phase { Phase::Unknown => "in an unrecorded phase".to_string(), p => format!("in the {} phase", p.name().to_lowercase()) }) };
            start_note = format!("In the air 10 km (about 3 minutes) from the site, {from}, heading for it at {:.0} ft above the ground, because {why}.", agl / FT);
            Start::Air { lat: la.to_degrees(), lon: lo.to_degrees(), agl, heading: (brg + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) }
        }
    };
    line("Start", start_note, Src::Game);
    // ---- what cannot be faithful
    match r.fly {
        crate::accidents::Fly::InType => caveats.push(format!("The accident aircraft was a {}; the game flies a Cessna 172RG of the same family, so speeds and handling are close but not the same.", r.aircraft())),
        _ => caveats.push(format!("Flown here in a Cessna 172RG, not the accident aircraft ({}).", r.aircraft())),
    }
    if r.pos.approximate() {
        caveats.push(format!("The accident site is approximate: {}.", r.pos.note().trim_start_matches("approximate position: ")));
    }
    caveats.push("The weather is one observation spread evenly over the sky: the real conditions along the way, and their changes, are not known to the game.".into());
    caveats.push("The game starts you at a point of its choosing; the flight before it, the pilot's experience, the aircraft's loading and condition are not reconstructed.".into());
    if r.n_aircraft > 1 {
        caveats.push(format!("{} aircraft were involved; the other is not flown in the reconstruction.", r.n_aircraft));
    }
    Plan { idx, site, utc, doy, moon_age: moon, wx, start, lines, caveats }
}

/// How a reconstruction flight ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// landed, where (airport identifier, or empty off one)
    Landed(String),
    Crashed,
    /// came to rest broken, without the crash
    Wrecked,
    /// the pilot ended it in flight (or on the ground)
    Ended,
}

impl Outcome {
    pub fn text(&self) -> String {
        match self {
            Outcome::Landed(a) if a.is_empty() => "Landed, off an airport".into(),
            Outcome::Landed(a) => format!("Landed at {a}"),
            Outcome::Crashed => "Crashed".into(),
            Outcome::Wrecked => "Came to rest, wrecked".into(),
            Outcome::Ended => "Ended by the pilot".into(),
        }
    }
    /// how the logbook writes it
    pub fn word(&self) -> &'static str {
        match self {
            Outcome::Landed(_) => "",
            Outcome::Crashed => "crashed",
            Outcome::Wrecked => "wrecked",
            Outcome::Ended => "ended",
        }
    }
}

/// A reconstruction being flown, for the site marker and the debrief.
pub struct Flight {
    pub plan: Plan,
    /// seconds flown since the start
    pub t: f64,
    /// closest the aircraft came to the site, over the ground (m)
    pub closest: f64,
    /// how it ended, the landing's score (if it landed), and when the debrief went up (`Game::real`)
    pub outcome: Option<Outcome>,
    pub landing: Option<(crate::logbook::Touchdown, crate::logbook::Score)>,
    pub shown: Option<f64>,
    /// the ground's height at the site (m), once known
    pub site_h: f64,
}

impl Flight {
    pub fn new(plan: Plan, site_h: f64) -> Flight {
        Flight { plan, t: 0.0, closest: f64::INFINITY, outcome: None, landing: None, shown: None, site_h }
    }

    /// The aircraft is at `pos`: note how close it came to the site.
    pub fn track(&mut self, pos: glam::DVec3, dt: f64) {
        self.t += dt;
        let (la, lo) = self.plan.site;
        let site = geo::lla_to_pos(la.to_radians(), lo.to_radians(), 0.0);
        let d = (pos.normalize() * geo::R - site).length();
        self.closest = self.closest.min(d);
    }

    /// End the flight (the first ending counts).
    pub fn end(&mut self, o: Outcome) {
        if self.outcome.is_none() {
            self.outcome = Some(o);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accidents::{Db, Fly};

    #[test]
    fn haze_and_moon() {
        let w = crate::weather::Weather::new(0.3);
        for km in [12.0, 20.0, 60.0] {
            let mut x = crate::weather::Weather::new(0.3);
            x.haze = haze_for(km);
            assert!((x.visibility_km() - km).abs() < 0.01 * km, "{km} km");
        }
        assert_eq!(haze_for(0.1), MAX_HAZE);
        assert_eq!(haze_for(1000.0), 0.2);
        let _ = w;
        // A new moon (2024-01-11 11:57 UTC) and a full moon (2024-01-25 17:54 UTC).
        assert!(moon_age(20240111, 12.0) < 0.8 || moon_age(20240111, 12.0) > 29.0);
        assert!((moon_age(20240125, 18.0) - 14.77).abs() < 1.2);
    }

    #[test]
    fn plans_from_records() {
        let db = Db::get();
        // ERA23LA191: approach phase, near DXR (Danbury), visibility 10 sm,
        // clear, no wind recorded, 21:59 UTC.
        let i = db.find("ERA23LA191").unwrap();
        let p = plan(i, &db.recs[i as usize]);
        match &p.start {
            Start::Approach { apt, .. } => assert_eq!(airports::Db::get().apts[*apt as usize].ident, "KDXR"),
            s => panic!("{s:?}"),
        }
        assert!((p.utc - (21.0 + 59.0 / 60.0)).abs() < 1e-9);
        assert_eq!((p.wx.clouds, p.wx.haze), (0.03, 1.0));
        let src = |what: &str| p.lines.iter().find(|l| l.what == what).map(|l| l.src);
        assert_eq!((src("Time"), src("Clouds"), src("Visibility"), src("Wind"), src("Start")), (Some(Src::Record), Some(Src::Record), Some(Src::Record), Some(Src::Default), Some(Src::Game)));
        assert!(p.caveats.iter().any(|c| c.contains("not the accident aircraft")));
        // LAX97FA143: en route, IMC at night, broken at 6000 ft, 10 sm: in the
        // air 10 km from the site, heading for it.
        let i = db.find("LAX97FA143").unwrap();
        let r = &db.recs[i as usize];
        let p = plan(i, r);
        let Start::Air { lat, lon, agl, heading } = p.start else { panic!("{:?}", p.start) };
        let a = geo::lla_to_pos(lat.to_radians(), lon.to_radians(), 0.0);
        let s = geo::lla_to_pos(r.lat.to_radians(), r.lon.to_radians(), 0.0);
        assert!(((a - s).length() - 10_000.0).abs() < 50.0);
        let (e, n, _) = geo::enu(a);
        let to = s - a;
        let brg = to.dot(e).atan2(to.dot(n)).rem_euclid(std::f64::consts::TAU);
        assert!((brg - heading).abs() < 0.02, "heading {heading} to the site {brg}");
        assert!((agl - 1500.0 * FT).abs() < 1.0);
        assert_eq!((p.wx.clouds, (p.wx.base_agl as f64 / FT).round()), (0.75, 6000.0));
        assert!((p.utc - (3.0 + 16.0 / 60.0)).abs() < 1e-9);
        // A takeoff accident at an airport the game knows starts on its runway.
        let (j, t) = db.recs.iter().enumerate().find(|(_, r)| r.phase == Phase::Takeoff && !r.apt.is_empty() && r.fly == Fly::InType && r.has_pos()).unwrap();
        let p = plan(j as u32, t);
        assert!(matches!(p.start, Start::Runway { .. }), "{}: {:?}", t.ntsb, p.start);
        // No lesson is written yet.
        assert!(scenario(t.ntsb).is_none());
    }

    #[test]
    fn a_flight_keeps_the_closest_approach() {
        let db = Db::get();
        let i = db.find("ERA23LA191").unwrap();
        let r = &db.recs[i as usize];
        let mut f = Flight::new(plan(i, r), 0.0);
        let at = |d: f64| geo::lla_to_pos(r.lat.to_radians() + d / geo::R, r.lon.to_radians(), 300.0);
        for d in [5000.0, 1200.0, 300.0, 2000.0] {
            f.track(at(d), 1.0);
        }
        assert!((f.closest - 300.0).abs() < 1.0 && f.t == 4.0);
        f.end(Outcome::Crashed);
        f.end(Outcome::Ended);
        assert_eq!(f.outcome, Some(Outcome::Crashed));
    }
}
