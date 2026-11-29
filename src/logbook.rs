//! Flights and how they ended, and the settings that should outlast a
//! session.
//!
//! `Watch` follows the aircraft from step to step and picks out a landing:
//! the wheels (or, gear up, the belly) meeting the ground after at least a
//! few seconds in the air, so neither a start on the ground nor a hop on the
//! take-off roll counts. It measures the touchdown there (sink rate, speed,
//! crab, where on the runway), the hardest load in the moment after, and the
//! bounces: lifting off again for a moment and coming back down is the same
//! landing, bounced. The landing is over once the aircraft has slowed to
//! taxi speed, or, a touch-and-go, when it has been flying again for a while.
//! A crash is not a landing (the caller forgets it).
//!
//! `score` grades a landing out of 100; the `Logbook` keeps the flights
//! (where from and to, how long, the landing's grade and numbers) in a JSON
//! file in the config directory, and `Settings` the sound, view and
//! anti-aliasing choices beside it. Both read a missing or damaged file as
//! empty, and write through a temporary file so a crash mid-write cannot
//! leave them half written.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The most flights the logbook keeps (the oldest go first).
pub const MAX_ENTRIES: usize = 500;
/// Slower than this over the ground (m/s, 15 kt) the landing is done.
const TAXI: f64 = 7.7;
/// In the air this long (s) before a touchdown counts as a landing.
const AIRBORNE: f64 = 5.0;
/// Off the ground this long (s) is a bounce; this long, a touch-and-go.
const BOUNCE: f64 = 0.3;
const GO_AROUND: f64 = 8.0;
/// The hardest load is looked for this long (s) after each touch, as a
/// g-meter reads it: through a lag of this long (s), so the spike of the
/// tyres' first bite does not read as the load the aircraft took.
const G_WINDOW: f64 = 1.2;
const G_LAG: f64 = 0.15;

/// Where the files live: `FABLEGAME_CONFIG_DIR` if set (scripted runs and
/// tests point it elsewhere), else the platform's config directory.
pub fn config_dir() -> Option<PathBuf> {
    std::env::var_os("FABLEGAME_CONFIG_DIR").map(PathBuf::from).or_else(|| dirs::config_dir().map(|d| d.join("fablegame")))
}

fn read_json(path: &Path) -> Value {
    std::fs::read(path).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
}

fn write_json(path: &Path, j: &Value) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(j).unwrap_or_default())?;
    std::fs::rename(&tmp, path)
}

// ---------------------------------------------------------------- landing

/// Where on a runway the wheels came down.
#[derive(Clone, Debug, PartialEq)]
pub struct OnRunway {
    /// airport and runway end identifiers
    pub apt: String,
    pub rwy: String,
    /// metres right of the centreline, past the landing threshold (negative short of it)
    pub offset: f64,
    pub beyond: f64,
    /// the runway's length and width (m), and the heading off its direction (deg)
    pub len: f64,
    pub width: f64,
    pub misalign: f64,
}

/// A landing, measured.
#[derive(Clone, Debug, PartialEq)]
pub struct Touchdown {
    /// sink rate (fpm), the hardest load just after (g), indicated and ground speed (kt)
    pub sink: f64,
    pub peak_g: f64,
    pub ias: f64,
    pub gs: f64,
    /// heading off the track over the ground (deg): the crab not kicked out
    pub crab: f64,
    pub bounces: u32,
    /// came down with the gear up; a leg of it gave way
    pub gear_up: bool,
    pub gear_broken: bool,
    pub touch_and_go: bool,
    /// on a runway of the airfield drawn there, or else the airport it was
    /// nearest (if one was near), off its runways
    pub runway: Option<OnRunway>,
    pub near: Option<String>,
    /// flight time from the take-off (or the start in the air) to the touchdown (s)
    pub flight: f64,
}

/// One physics step, as the landing watch needs it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    /// seconds since the aircraft appeared
    pub t: f64,
    /// on its wheels; scraping along on the airframe; the gear down and
    /// locked, and all of it still there
    pub wheels: bool,
    pub hull: bool,
    pub gear_down: bool,
    pub gear_whole: bool,
    /// vertical speed (m/s, + up), load (g), indicated and ground speed (m/s)
    pub vs: f64,
    pub g: f64,
    pub ias: f64,
    pub gs: f64,
    /// heading off the track over the ground (deg)
    pub crab: f64,
}

/// What the watch saw this step.
#[derive(Clone, Debug, PartialEq)]
pub enum Seen {
    /// off the ground after a while on it (or a start in the air): a flight begins
    TakeOff,
    /// the first touch of a landing: the caller fills in where (`place`)
    Touch,
    /// a landing over, measured
    Landed(Touchdown),
}

#[derive(Default)]
pub struct Watch {
    /// on the ground last step
    down: bool,
    /// when it last left the ground, and when the flight began
    left: Option<f64>,
    flight_t0: Option<f64>,
    /// the vertical speed the step before (the sink rate at a touch), the
    /// load as the g-meter has it, and when the last step was
    last_vs: f64,
    g: f64,
    last_t: Option<f64>,
    /// the landing being made, when it last touched, and whether it is off the ground again
    landing: Option<Touchdown>,
    touched: f64,
    up_again: Option<f64>,
}

impl Watch {
    /// Forget everything (a respawn, a crash).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// A start on the ground at rest: nothing until it has flown.
    pub fn grounded(&mut self) {
        self.reset();
        self.down = true;
    }

    /// Set where the landing just begun came down.
    pub fn place(&mut self, runway: Option<OnRunway>, near: Option<String>) {
        if let Some(l) = self.landing.as_mut() {
            l.runway = runway;
            l.near = near;
        }
    }

    pub fn step(&mut self, s: &Sample) -> Option<Seen> {
        let down = s.wheels || s.hull;
        let was = std::mem::replace(&mut self.down, down);
        let vs_before = std::mem::replace(&mut self.last_vs, s.vs);
        let dt = self.last_t.map_or(0.0, |t| (s.t - t).max(0.0));
        self.last_t = Some(s.t);
        self.g += (s.g - self.g) * (dt / G_LAG).min(1.0);
        let g = self.g;
        let mut seen = None;
        if !down {
            if was || self.left.is_none() {
                self.left = Some(s.t);
            }
            if self.flight_t0.is_none() && self.landing.is_none() {
                self.flight_t0 = Some(s.t);
                seen = Some(Seen::TakeOff);
            }
            if let Some(l) = self.landing.as_mut() {
                let up = *self.up_again.get_or_insert(s.t);
                if s.t - up > GO_AROUND {
                    // Flying again: it was a touch-and-go, and a new flight begins.
                    let mut l = self.landing.take().unwrap();
                    l.touch_and_go = true;
                    self.up_again = None;
                    self.flight_t0 = Some(up);
                    return Some(Seen::Landed(l));
                }
                if s.t - self.touched < G_WINDOW {
                    l.peak_g = l.peak_g.max(g);
                }
            }
            return seen;
        }
        match self.landing.as_mut() {
            None => {
                let flown = self.left.is_some_and(|t| s.t - t >= AIRBORNE);
                if !was && flown {
                    self.landing = Some(Touchdown {
                        sink: (-vs_before).max(0.0) * 196.85,
                        peak_g: g,
                        ias: s.ias * 1.943_844,
                        gs: s.gs * 1.943_844,
                        crab: s.crab,
                        bounces: 0,
                        gear_up: !s.gear_down,
                        gear_broken: !s.gear_whole,
                        touch_and_go: false,
                        runway: None,
                        near: None,
                        flight: self.flight_t0.map_or(0.0, |t0| s.t - t0),
                    });
                    self.touched = s.t;
                    seen = Some(Seen::Touch);
                }
                if !was && !flown {
                    // Back on the ground too soon to have flown: no flight after all.
                    self.flight_t0 = None;
                }
            }
            Some(l) => {
                if let Some(up) = self.up_again.take() {
                    if s.t - up >= BOUNCE {
                        l.bounces += 1;
                        // The hardest of the touches is the one that counts.
                        l.sink = l.sink.max((-vs_before).max(0.0) * 196.85);
                    }
                    self.touched = s.t;
                }
                if s.t - self.touched < G_WINDOW {
                    l.peak_g = l.peak_g.max(g);
                }
                l.gear_broken |= !s.gear_whole;
                if s.gs < TAXI {
                    let l = self.landing.take().unwrap();
                    self.flight_t0 = None;
                    self.left = None;
                    return Some(Seen::Landed(l));
                }
            }
        }
        seen
    }
}

/// How far past the threshold (m) a runway `len` m long has its touchdown
/// zone: the first third, or on a long one the aiming point and 300 m past it.
pub fn touchdown_zone(len: f64) -> f64 {
    (len / 3.0).max(crate::traffic::aim_dist(len as f32) as f64 + 300.0).min(len)
}

/// A landing's grade: points out of 100, the letter, a word for it, and what
/// cost the points.
#[derive(Clone, Debug, PartialEq)]
pub struct Score {
    pub points: u32,
    pub grade: char,
    pub verdict: &'static str,
    pub faults: Vec<String>,
}

/// Grade a landing. A good one comes down at 150 fpm or less (a glide flown
/// onto the runway without a flare arrives at nearer 400), under 1.8 g on
/// the g-meter, without bouncing, on the centreline, in the touchdown zone (the first
/// third of the runway, or the aiming point and 300 m past it on a long
/// one), the nose along the track. Points go for each way it falls short;
/// on its belly it scores nothing.
pub fn score(t: &Touchdown) -> Score {
    let mut pts = 100.0f64;
    let mut faults = Vec::new();
    let mut lose = |p: f64, why: String| {
        if p >= 0.5 {
            pts -= p;
            faults.push(why);
        }
    };
    if t.gear_up {
        return Score { points: 0, grade: 'F', verdict: "Gear-up landing", faults: vec!["landed on its belly".into()] };
    }
    if t.gear_broken {
        lose(50.0, "the gear gave way".into());
    }
    let s = t.sink;
    lose((s - 150.0).max(0.0) * 0.12, format!("sink {s:.0} fpm"));
    lose((t.peak_g - 1.8).max(0.0) * 20.0, format!("{:.1} g", t.peak_g));
    lose(t.bounces.min(3) as f64 * 12.0, format!("{} bounce{}", t.bounces, if t.bounces == 1 { "" } else { "s" }));
    lose((t.crab.abs() - 4.0).max(0.0) * 2.5, format!("crabbed {:.0}°", t.crab.abs()));
    lose((t.ias - 80.0).max(0.0) * 1.0, format!("fast, {:.0} kt", t.ias));
    if let Some(r) = &t.runway {
        let half = (r.width * 0.5).max(5.0);
        let off = r.offset.abs();
        if off > half {
            lose(40.0, "off the side of the runway".into());
        } else {
            lose((off / half - 0.3).max(0.0) * 30.0, format!("{off:.0} m off the centreline"));
        }
        if r.beyond < 0.0 {
            lose(30.0 + (-r.beyond * 0.05).min(20.0), format!("{:.0} m short of the threshold", -r.beyond));
        } else {
            let zone = touchdown_zone(r.len);
            lose(((r.beyond - zone) / r.len.max(1.0) * 60.0).max(0.0), format!("long, {:.0} m in", r.beyond));
        }
    }
    let points = pts.round().clamp(0.0, 100.0) as u32;
    let (grade, verdict) = match points {
        90.. => ('A', if s < 120.0 { "Greased it" } else { "Smooth landing" }),
        78..=89 => ('B', "Good landing"),
        65..=77 => ('C', "Firm landing"),
        50..=64 => ('D', "Hard landing"),
        _ => ('F', "Very hard landing"),
    };
    Score { points, grade, verdict, faults }
}

// ---------------------------------------------------------------- logbook

/// One flight in the logbook.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// when it landed, "YYYY-MM-DD HH:MMZ" (UTC)
    pub date: String,
    /// airports (identifiers, empty when not at one)
    pub from: String,
    pub to: String,
    /// runway landed on ("28R"), empty off one
    pub rwy: String,
    /// flight time (s)
    pub secs: f64,
    pub grade: char,
    pub points: u32,
    pub sink: f64,
    pub g: f64,
    pub bounces: u32,
    pub touch_and_go: bool,
    /// the NTSB case number when this was an accident reconstruction (empty for an ordinary flight)
    pub case: String,
    /// how it ended when it was not a landing: "crashed", "wrecked" or
    /// "ended" (a reconstruction ended by the pilot); empty for a landing
    pub outcome: String,
}

impl Entry {
    /// A landing, as opposed to a reconstruction that ended otherwise.
    pub fn is_landing(&self) -> bool {
        self.outcome.is_empty()
    }

    fn to_json(&self) -> Value {
        json!({
            "date": self.date, "from": self.from, "to": self.to, "runway": self.rwy, "seconds": self.secs,
            "grade": self.grade.to_string(), "points": self.points, "sink_fpm": self.sink, "peak_g": self.g,
            "bounces": self.bounces, "touch_and_go": self.touch_and_go, "ntsb_case": self.case, "outcome": self.outcome,
        })
    }
    fn from_json(j: &Value) -> Option<Entry> {
        let s = |k: &str| j[k].as_str().unwrap_or("").to_string();
        Some(Entry {
            date: j["date"].as_str()?.to_string(),
            from: s("from"),
            to: s("to"),
            rwy: s("runway"),
            secs: j["seconds"].as_f64()?.max(0.0),
            grade: j["grade"].as_str().and_then(|g| g.chars().next()).unwrap_or('?'),
            points: j["points"].as_u64().unwrap_or(0).min(100) as u32,
            sink: j["sink_fpm"].as_f64().unwrap_or(0.0),
            g: j["peak_g"].as_f64().unwrap_or(1.0),
            bounces: j["bounces"].as_u64().unwrap_or(0) as u32,
            touch_and_go: j["touch_and_go"].as_bool().unwrap_or(false),
            case: s("ntsb_case"),
            outcome: s("outcome"),
        })
    }
}

pub struct Logbook {
    /// oldest first
    pub entries: Vec<Entry>,
    path: Option<PathBuf>,
}

impl Logbook {
    /// The logbook in `path` (a missing or damaged file is an empty logbook,
    /// and entries it cannot read are skipped).
    pub fn load(path: Option<PathBuf>) -> Logbook {
        let j = path.as_deref().map(read_json).unwrap_or_default();
        let mut entries: Vec<Entry> = j["flights"].as_array().map(|a| a.iter().filter_map(Entry::from_json).collect()).unwrap_or_default();
        let n = entries.len();
        entries.drain(..n.saturating_sub(MAX_ENTRIES));
        Logbook { entries, path }
    }

    pub fn path_in(dir: Option<PathBuf>) -> Option<PathBuf> {
        dir.map(|d| d.join("logbook.json"))
    }

    pub fn add(&mut self, e: Entry) {
        self.entries.push(e);
        let n = self.entries.len();
        self.entries.drain(..n.saturating_sub(MAX_ENTRIES));
    }

    pub fn save(&self) {
        let Some(path) = &self.path else { return };
        let j = json!({ "version": 1, "flights": self.entries.iter().map(Entry::to_json).collect::<Vec<_>>() });
        if let Err(e) = write_json(path, &j) {
            log::warn!("logbook: could not save {}: {e}", path.display());
        }
    }

    /// Hours flown, landings made, and the best of them (a reconstruction
    /// that ended in a crash is flight time, not a landing).
    pub fn totals(&self) -> (f64, usize, Option<&Entry>) {
        let hours = self.entries.iter().map(|e| e.secs).sum::<f64>() / 3600.0;
        let landings = self.entries.iter().filter(|e| e.is_landing());
        let best = landings.clone().max_by(|a, b| a.points.cmp(&b.points).then(b.sink.total_cmp(&a.sink)));
        (hours, landings.count(), best)
    }
}

/// "YYYY-MM-DD HH:MMZ" for unix seconds.
pub fn stamp(secs: u64) -> String {
    // civil-from-days, Howard Hinnant (as gmaps.rs)
    let z = (secs / 86400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let sod = secs % 86400;
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}Z", sod / 3600, sod % 3600 / 60)
}

pub fn now_stamp() -> String {
    stamp(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0))
}

/// "1:05" for a time in seconds.
pub fn hmm(secs: f64) -> String {
    let m = (secs / 60.0).round() as u64;
    format!("{}:{:02}", m / 60, m % 60)
}

// ---------------------------------------------------------------- settings

/// The choices on the settings page that outlast a session.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub sound_on: bool,
    pub volume: f32,
    /// mouse-look speed (1 = default) and the cockpit's vertical field of view (deg)
    pub look_sens: f64,
    pub cockpit_fov: f32,
    pub cockpit: bool,
    pub show_hud: bool,
    pub taa: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { sound_on: true, volume: 1.0, look_sens: 1.0, cockpit_fov: crate::cockpit::FOV, cockpit: false, show_hud: true, taa: true }
    }
}

impl Settings {
    pub fn path_in(dir: Option<PathBuf>) -> Option<PathBuf> {
        dir.map(|d| d.join("settings.json"))
    }

    /// The saved settings, each one missing or out of range taking its default.
    pub fn load(path: Option<&Path>) -> Settings {
        let d = Settings::default();
        let j = path.map(read_json).unwrap_or_default();
        let f = |k: &str, lo: f64, hi: f64| j[k].as_f64().filter(|v| v.is_finite()).map(|v| v.clamp(lo, hi));
        let b = |k: &str| j[k].as_bool();
        Settings {
            sound_on: b("sound").unwrap_or(d.sound_on),
            volume: f("volume", 0.0, 1.0).map_or(d.volume, |v| v as f32),
            look_sens: f("look_speed", 0.25, 3.0).unwrap_or(d.look_sens),
            cockpit_fov: f("cockpit_fov", 35.0, 85.0).map_or(d.cockpit_fov, |v| v as f32),
            cockpit: b("cockpit").unwrap_or(d.cockpit),
            show_hud: b("hud").unwrap_or(d.show_hud),
            taa: b("taa").unwrap_or(d.taa),
        }
    }

    /// What to write: each setting as it is now where it has changed since
    /// the session began (`start`, with the command line's in it), else as
    /// the file had it (`file`), so a value given on the command line for
    /// one session is not kept.
    pub fn over(&self, start: &Settings, file: &Settings) -> Settings {
        fn pick<T: PartialEq + Copy>(now: T, start: T, file: T) -> T {
            if now == start { file } else { now }
        }
        Settings {
            sound_on: pick(self.sound_on, start.sound_on, file.sound_on),
            volume: pick(self.volume, start.volume, file.volume),
            look_sens: pick(self.look_sens, start.look_sens, file.look_sens),
            cockpit_fov: pick(self.cockpit_fov, start.cockpit_fov, file.cockpit_fov),
            cockpit: pick(self.cockpit, start.cockpit, file.cockpit),
            show_hud: pick(self.show_hud, start.show_hud, file.show_hud),
            taa: pick(self.taa, start.taa, file.taa),
        }
    }

    pub fn save(&self, path: &Path) {
        let j = json!({
            "sound": self.sound_on, "volume": self.volume, "look_speed": self.look_sens, "cockpit_fov": self.cockpit_fov,
            "cockpit": self.cockpit, "hud": self.show_hud, "taa": self.taa,
        });
        if let Err(e) = write_json(path, &j) {
            log::warn!("settings: could not save {}: {e}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fablegame-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A sample: in the air or on the wheels, sinking or not, at a ground speed.
    fn at(t: f64, wheels: bool, vs: f64, gs: f64) -> Sample {
        Sample { t, wheels, hull: false, gear_down: true, gear_whole: true, vs, g: if wheels { 1.2 } else { 1.0 }, ias: gs, gs, crab: 1.0 }
    }

    /// Run samples 0.1 s apart from `t0` through the watch, collecting what it saw.
    fn feed(w: &mut Watch, seen: &mut Vec<Seen>, t0: f64, secs: f64, f: impl Fn(f64) -> Sample) -> f64 {
        let mut t = t0;
        while t < t0 + secs {
            seen.extend(w.step(&f(t)));
            t += 0.1;
        }
        t
    }

    fn landings(seen: &[Seen]) -> Vec<&Touchdown> {
        seen.iter().filter_map(|s| if let Seen::Landed(l) = s { Some(l) } else { None }).collect()
    }

    #[test]
    fn a_landing_with_a_bounce_is_one_landing() {
        let mut w = Watch::default();
        let mut seen = Vec::new();
        // Started in the air, a minute of flying, a firm touch, up again for
        // a second, down again, rolling out to a stop.
        let t = feed(&mut w, &mut seen, 0.0, 60.0, |t| at(t, false, -2.0, 35.0));
        let t = feed(&mut w, &mut seen, t, 0.5, |t| at(t, true, 0.0, 34.0));
        let t = feed(&mut w, &mut seen, t, 1.0, |t| at(t, false, -1.0, 33.0));
        let _ = feed(&mut w, &mut seen, t, 30.0, |t| at(t, true, 0.0, (32.0 - (t - 61.5) * 2.0).max(0.0)));
        assert_eq!(seen.first(), Some(&Seen::TakeOff));
        assert_eq!(seen.iter().filter(|s| **s == Seen::Touch).count(), 1);
        let l = landings(&seen);
        assert_eq!(l.len(), 1, "{seen:?}");
        assert_eq!(l[0].bounces, 1);
        assert!((l[0].sink - 2.0 * 196.85).abs() < 1.0, "{}", l[0].sink);
        assert!((l[0].flight - 60.0).abs() < 0.2 && !l[0].touch_and_go && !l[0].gear_up);
    }

    #[test]
    fn a_ground_start_and_hops_on_the_roll_are_not_landings() {
        let mut w = Watch::default();
        w.grounded();
        let mut seen = Vec::new();
        // Sitting, then a take-off roll with a hop off a bump, slowing again.
        let t = feed(&mut w, &mut seen, 0.0, 10.0, |t| at(t, true, 0.0, 0.0));
        let t = feed(&mut w, &mut seen, t, 10.0, |t| at(t, true, 0.0, t - 10.0));
        let t = feed(&mut w, &mut seen, t, 1.0, |t| at(t, false, 0.5, 10.0));
        let _ = feed(&mut w, &mut seen, t, 20.0, |t| at(t, true, 0.0, (10.0 - (t - 21.0)).max(0.0)));
        assert!(landings(&seen).is_empty(), "{seen:?}");
        assert!(!seen.contains(&Seen::Touch));
    }

    #[test]
    fn a_touch_and_go_then_a_full_stop() {
        let mut w = Watch::default();
        w.grounded();
        let mut seen = Vec::new();
        let t = feed(&mut w, &mut seen, 0.0, 30.0, |t| at(t, true, 0.0, t));
        let t = feed(&mut w, &mut seen, t, 120.0, |t| at(t, false, 0.0, 35.0));
        let t = feed(&mut w, &mut seen, t, 6.0, |t| at(t, true, 0.0, 32.0));
        let t = feed(&mut w, &mut seen, t, 200.0, |t| at(t, false, -1.5, 35.0));
        let _ = feed(&mut w, &mut seen, t, 30.0, |t| at(t, true, 0.0, (30.0 - (t - 356.0) * 2.0).max(0.0)));
        let l = landings(&seen);
        assert_eq!(l.len(), 2, "{seen:?}");
        assert!(l[0].touch_and_go && !l[1].touch_and_go);
        assert_eq!(l[0].bounces, 0);
        // The second flight is timed from the lift-off after the touch-and-go.
        assert!((l[1].flight - 200.0).abs() < 0.3, "{}", l[1].flight);
    }

    fn good() -> Touchdown {
        Touchdown {
            sink: 150.0,
            peak_g: 1.2,
            ias: 62.0,
            gs: 58.0,
            crab: 1.0,
            bounces: 0,
            gear_up: false,
            gear_broken: false,
            touch_and_go: false,
            runway: Some(OnRunway { apt: "KSFO".into(), rwy: "28R".into(), offset: 1.5, beyond: 380.0, len: 3500.0, width: 60.0, misalign: 1.0 }),
            near: None,
            flight: 600.0,
        }
    }

    #[test]
    fn scoring() {
        let s = score(&good());
        assert_eq!((s.grade, s.points), ('A', 100), "{s:?}");
        let hard = score(&Touchdown { sink: 750.0, peak_g: 2.2, ..good() });
        assert!(hard.grade == 'F' || hard.grade == 'D', "{hard:?}");
        assert!(hard.points < 60);
        let fair = score(&Touchdown { sink: 250.0, ..good() });
        assert_eq!((fair.grade, fair.points), ('B', 88), "{fair:?}");
        let firm = score(&Touchdown { sink: 380.0, peak_g: 1.7, ..good() });
        assert_eq!(firm.grade, 'C', "{firm:?}");
        let bounced = score(&Touchdown { bounces: 2, ..good() });
        assert_eq!(bounced.points, 76);
        assert!(bounced.faults.iter().any(|f| f.contains("bounces")));
        let belly = score(&Touchdown { gear_up: true, ..good() });
        assert_eq!((belly.grade, belly.points), ('F', 0));
        let mut wide = good();
        wide.runway.as_mut().unwrap().offset = -25.0;
        assert!(score(&wide).points < 90);
        wide.runway.as_mut().unwrap().offset = 35.0;
        assert!(score(&wide).faults.iter().any(|f| f.contains("off the side")));
        let mut short = good();
        short.runway.as_mut().unwrap().beyond = -40.0;
        assert!(score(&short).points <= 68, "{:?}", score(&short));
        let mut long = good();
        long.runway.as_mut().unwrap().beyond = 2200.0;
        assert!(score(&long).points < 95 && score(&long).faults[0].starts_with("long"));
        // Off-airport: graded on the touchdown alone.
        assert_eq!(score(&Touchdown { runway: None, ..good() }).points, 100);
    }

    fn entry(k: u32) -> Entry {
        Entry { date: stamp(1_790_000_000 + k as u64 * 3600), from: "KSQL".into(), to: "KSFO".into(), rwy: "28R".into(), secs: 900.0 + k as f64, grade: 'B', points: 80 + k % 20, sink: 210.5, g: 1.31, bounces: k % 2, touch_and_go: k % 3 == 0, case: String::new(), outcome: String::new() }
    }

    #[test]
    fn logbook_round_trips_and_survives_a_bad_file() {
        let dir = temp_dir("logbook");
        let path = Logbook::path_in(Some(dir.clone()));
        let mut lb = Logbook::load(path.clone());
        assert!(lb.entries.is_empty());
        for k in 0..3 {
            lb.add(entry(k));
        }
        lb.save();
        let back = Logbook::load(path.clone());
        assert_eq!(back.entries, lb.entries);
        let (hours, n, best) = back.totals();
        assert_eq!(n, 3);
        assert!((hours - (2703.0 / 3600.0)).abs() < 1e-9);
        assert_eq!(best.unwrap().points, 82);
        // Damaged, or not what it should be: an empty logbook, not a failure.
        let p = path.clone().unwrap();
        std::fs::write(&p, b"{ \"flights\": [ {\"date\": ").unwrap();
        assert!(Logbook::load(path.clone()).entries.is_empty());
        std::fs::write(&p, br#"{"flights": [{"date": "x", "seconds": 60}, {"nonsense": true}, 7]}"#).unwrap();
        assert_eq!(Logbook::load(path.clone()).entries.len(), 1);
        assert!(Logbook::load(Some(dir.join("missing.json"))).entries.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reconstructions_are_logged_apart() {
        let dir = temp_dir("logbook-case");
        let path = Logbook::path_in(Some(dir.clone()));
        let mut lb = Logbook::load(path.clone());
        lb.add(entry(1));
        lb.add(Entry { case: "ERA23LA191".into(), outcome: "crashed".into(), grade: '-', points: 0, ..entry(2) });
        lb.add(Entry { case: "ERA23LA191".into(), ..entry(3) });
        lb.save();
        let back = Logbook::load(path);
        assert_eq!(back.entries, lb.entries);
        assert_eq!((back.entries[1].case.as_str(), back.entries[1].outcome.as_str(), back.entries[1].is_landing()), ("ERA23LA191", "crashed", false));
        // The crash is flight time, not a landing.
        let (hours, n, best) = back.totals();
        assert_eq!(n, 2);
        assert!((hours - (2706.0 / 3600.0)).abs() < 1e-9);
        assert_eq!(best.unwrap().points, 83);
        // A logbook from before reconstructions reads as ordinary flights.
        let old = serde_json::json!({"flights": [{"date": "2026-01-01 10:00Z", "seconds": 60}]});
        std::fs::write(dir.join("old.json"), old.to_string()).unwrap();
        let e = &Logbook::load(Some(dir.join("old.json"))).entries[0];
        assert!(e.case.is_empty() && e.is_landing());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn logbook_keeps_the_latest() {
        let dir = temp_dir("logbook-cap");
        let mut lb = Logbook::load(Logbook::path_in(Some(dir.clone())));
        for k in 0..(MAX_ENTRIES as u32 + 25) {
            lb.add(entry(k));
        }
        assert_eq!(lb.entries.len(), MAX_ENTRIES);
        assert_eq!(lb.entries[0], entry(25));
        lb.save();
        assert_eq!(Logbook::load(Logbook::path_in(Some(dir.clone()))).entries.len(), MAX_ENTRIES);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_round_trip_and_fall_back_to_defaults() {
        let dir = temp_dir("settings");
        let path = Settings::path_in(Some(dir.clone())).unwrap();
        assert_eq!(Settings::load(Some(&path)), Settings::default());
        let s = Settings { sound_on: false, volume: 0.35, look_sens: 1.8, cockpit_fov: 47.0, cockpit: true, show_hud: false, taa: false };
        s.save(&path);
        assert_eq!(Settings::load(Some(&path)), s);
        // Out of range or the wrong kind: that one takes its default.
        std::fs::write(&path, br#"{"volume": 7, "cockpit_fov": "wide", "taa": false}"#).unwrap();
        let t = Settings::load(Some(&path));
        assert_eq!((t.volume, t.cockpit_fov, t.taa), (1.0, crate::cockpit::FOV, false));
        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(Settings::load(Some(&path)), Settings::default());
        // A field of view given on the command line for one session is not
        // written back; the volume changed during it is.
        let file = Settings { cockpit_fov: 50.0, ..Settings::default() };
        let start = Settings { cockpit_fov: 30.0, ..file };
        let now = Settings { volume: 0.5, ..start };
        assert_eq!(now.over(&start, &file), Settings { volume: 0.5, ..file });
        let now = Settings { cockpit_fov: 60.0, ..start };
        assert_eq!(now.over(&start, &file).cockpit_fov, 60.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dates() {
        assert_eq!(stamp(0), "1970-01-01 00:00Z");
        assert_eq!(stamp(1_709_210_096), "2024-02-29 12:34Z");
        assert_eq!(hmm(3900.0), "1:05");
    }

    /// The flight model brought down onto flat ground from a short final,
    /// trimmed down a 3° glide at 70 kt: hands off all the way (`flare`
    /// false), or flared from 25 ft to a gentle sink with the power off.
    /// Once down the throttle is closed and the brakes go on.
    fn land(flare: bool) -> Vec<Seen> {
        use crate::plane::{Controls, Plane};
        use std::sync::Arc;
        let dir = std::env::temp_dir().join("fablegame-test-cache");
        let src = Arc::new(crate::sources::Sources::new(crate::fetch::Fetcher::new(dir, true), String::new()));
        let mut world = crate::world::World::new(crate::sources::Loader::new(src, 0), 14);
        world.flat = Some(0.0);
        let mut p = Plane::spawn(0.6, -2.1, 45.0, 0.0, 36.0);
        p.configure(2, true, 36.0 * 3f64.to_radians().sin());
        let mut w = Watch::default();
        let mut seen = Vec::new();
        let dt = 1.0 / 180.0;
        let mut down = false;
        for k in 0..(90.0 / dt) as usize {
            let up = p.pos.normalize();
            let h = crate::geo::pos_to_lla(p.pos).2;
            let vs = p.vel.dot(up);
            down |= p.on_ground;
            let c = if down {
                Controls { throttle: -1.0, brake: true, ..Default::default() }
            } else if flare && h < 7.5 + 1.5 {
                Controls { pitch: ((-0.5 - vs) * 0.3).clamp(-0.2, 0.6), throttle: -1.0, ..Default::default() }
            } else {
                Controls::default()
            };
            assert!(p.step(dt, &c, &world).is_none());
            let gv = p.vel - up * vs;
            let s = Sample { t: k as f64 * dt, wheels: p.on_ground, hull: p.on_hull, gear_down: p.gear >= 1.0, gear_whole: p.dmg.gear.iter().all(|&g| g), vs: p.vel.dot(up), g: p.g_load, ias: p.ias(), gs: gv.length(), crab: 0.0 };
            seen.extend(w.step(&s));
        }
        seen
    }

    #[test]
    fn the_flight_model_lands_and_is_scored() {
        let plain = land(false);
        let flared = land(true);
        let (a, b) = (landings(&plain), landings(&flared));
        assert!(a.len() == 1 && b.len() == 1, "{plain:?} {flared:?}");
        let (sa, sb) = (score(a[0]), score(b[0]));
        println!("no flare: {:?}: {sa:?}", a[0]);
        println!("flared: {:?}: {sb:?}", b[0]);
        assert!(a[0].sink > 250.0 && a[0].sink < 600.0, "{}", a[0].sink);
        assert!(a[0].peak_g > 1.0 && a[0].peak_g < 2.5 && !a[0].gear_up && a[0].bounces == 0);
        assert!(a[0].ias > 55.0 && a[0].ias < 80.0);
        assert!(sa.grade != 'F');
        // The flare pays.
        assert!(b[0].sink < a[0].sink && sb.points > sa.points, "{} {}", b[0].sink, a[0].sink);
        assert!(sb.grade == 'A' || sb.grade == 'B', "{sb:?}");
    }
}
