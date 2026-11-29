//! Real accidents: the NTSB's aviation accident database, every
//! investigation from 1982 on, bundled (`assets/accidents.tsv.gz` and
//! `assets/accident_text.tsv.gz`, rebuilt with `assets/mkaccidents.py`,
//! which says where the data comes from and what it found in it).
//!
//! The record is the source of truth here. Every field is as the NTSB
//! recorded it (or empty where it recorded nothing), the probable cause is
//! its own words, and what this module adds is said to be ours: the cause
//! category (`Cause`, from the NTSB's occurrence and finding codes, see the
//! converter for the mapping), the operation group (`Op`, from the FAR part,
//! see `op`), whether the game can fly it (`Fly`, see `flyable`), and a
//! position approximated from the recorded airport or city where the record
//! has none (`Pos`).
//!
//! `Db::get()` loads the structured fields the first time it is asked for
//! (about 95 000 records); `Db::text()` loads the probable causes and
//! findings the first time a card needs them. `Filter` picks records out:
//! fast enough (a few milliseconds) to run again every frame a slider moves.
use crate::geo;
use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

// ---------------------------------------------------------------- categories

/// What kind of accident it was, from the NTSB's own coding of the sequence
/// of events (the converter, `assets/mkaccidents.py`, holds the mapping from
/// codes). `Uncat` is a record with no occurrence codes at all.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Hash)]
pub enum Cause {
    Loc,
    Cfit,
    Imc,
    Engine,
    Fuel,
    Takeoff,
    Landing,
    Collision,
    Weather,
    System,
    Other,
    Uncat,
}

impl Cause {
    pub const ALL: [Cause; 12] = [Cause::Loc, Cause::Cfit, Cause::Imc, Cause::Engine, Cause::Fuel, Cause::Takeoff, Cause::Landing, Cause::Collision, Cause::Weather, Cause::System, Cause::Other, Cause::Uncat];

    fn parse(s: &str) -> Cause {
        match s {
            "loc" => Cause::Loc,
            "cfit" => Cause::Cfit,
            "imc" => Cause::Imc,
            "engine" => Cause::Engine,
            "fuel" => Cause::Fuel,
            "takeoff" => Cause::Takeoff,
            "landing" => Cause::Landing,
            "collision" => Cause::Collision,
            "weather" => Cause::Weather,
            "system" => Cause::System,
            "other" => Cause::Other,
            _ => Cause::Uncat,
        }
    }

    pub fn bit(self) -> u16 {
        1 << self as u16
    }

    pub fn name(self) -> &'static str {
        match self {
            Cause::Loc => "Loss of control in flight",
            Cause::Cfit => "Controlled flight into terrain",
            Cause::Imc => "VFR into IMC / spatial disorientation",
            Cause::Engine => "Engine or powerplant failure",
            Cause::Fuel => "Fuel exhaustion / starvation",
            Cause::Takeoff => "Takeoff",
            Cause::Landing => "Landing / runway excursion",
            Cause::Collision => "Midair / collision",
            Cause::Weather => "Weather (turbulence, icing, storms)",
            Cause::System => "System / structural failure",
            Cause::Other => "Other",
            Cause::Uncat => "Uncategorised (no codes in the record)",
        }
    }

    /// A short name for chips and the legend.
    pub fn short(self) -> &'static str {
        match self {
            Cause::Loc => "Loss of control",
            Cause::Cfit => "CFIT",
            Cause::Imc => "VFR into IMC",
            Cause::Engine => "Engine",
            Cause::Fuel => "Fuel",
            Cause::Takeoff => "Takeoff",
            Cause::Landing => "Landing",
            Cause::Collision => "Collision",
            Cause::Weather => "Weather",
            Cause::System => "System / structure",
            Cause::Other => "Other",
            Cause::Uncat => "Uncategorised",
        }
    }

    /// Its colour on the globe and in the legend.
    pub fn colour(self) -> [u8; 3] {
        match self {
            Cause::Loc => [255, 92, 72],
            Cause::Cfit => [186, 120, 255],
            Cause::Imc => [80, 140, 255],
            Cause::Engine => [255, 160, 40],
            Cause::Fuel => [255, 228, 80],
            Cause::Takeoff => [170, 230, 90],
            Cause::Landing => [40, 205, 150],
            Cause::Collision => [255, 120, 205],
            Cause::Weather => [130, 225, 255],
            Cause::System => [205, 170, 130],
            Cause::Other => [185, 188, 195],
            Cause::Uncat => [115, 118, 125],
        }
    }
}

/// Who was flying it, by the FAR part it flew under. The grouping is ours,
/// for the general aviation / commercial toggle:
/// * general aviation: Part 91 (with 91F special flight operations and 91K
///   fractional ownership), 103 ultralights, 105 parachuting, 133
///   rotorcraft external load, 137 agricultural, 141 pilot schools, and
///   non-US non-commercial flights (NUSN);
/// * commercial: carrying passengers or cargo for hire under an operator's
///   certificate: Parts 121, 125, 127, 129 (foreign carriers), 135, and
///   non-US commercial flights (NUSC);
/// * public and military: public use (PUBU, PUBF, PUBL, PUBS) and armed forces (ARMF);
/// * unknown: blank, UNK, and anything else (107 small drones, say).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Op {
    Ga,
    Commercial,
    Public,
    Unknown,
}

impl Op {
    pub const ALL: [Op; 4] = [Op::Ga, Op::Commercial, Op::Public, Op::Unknown];

    pub fn bit(self) -> u8 {
        1 << self as u8
    }

    pub fn name(self) -> &'static str {
        match self {
            Op::Ga => "General aviation",
            Op::Commercial => "Commercial",
            Op::Public => "Public / military",
            Op::Unknown => "Unknown",
        }
    }
}

pub fn op(far: &str) -> Op {
    match far.trim().to_ascii_uppercase().as_str() {
        "091" | "91" | "091F" | "091K" | "103" | "105" | "133" | "137" | "141" | "NUSN" => Op::Ga,
        "121" | "125" | "127" | "129" | "135" | "NUSC" => Op::Commercial,
        "PUBU" | "PUBF" | "PUBL" | "PUBS" | "ARMF" => Op::Public,
        _ => Op::Unknown,
    }
}

/// What it says on the FAR part, for the card.
pub fn far_name(far: &str) -> String {
    match far.trim().to_ascii_uppercase().as_str() {
        "" | "UNK" => "Not recorded".into(),
        "091" => "Part 91: General aviation".into(),
        "091F" => "Part 91F: Special flight operations".into(),
        "091K" => "Part 91 subpart K: Fractional ownership".into(),
        "103" => "Part 103: Ultralight".into(),
        "105" => "Part 105: Parachute jumping".into(),
        "107" => "Part 107: Small unmanned aircraft".into(),
        "121" => "Part 121: Air carrier".into(),
        "125" => "Part 125: Large aircraft, 20+ seats".into(),
        "127" => "Part 127: Scheduled helicopter air carrier".into(),
        "129" => "Part 129: Foreign air carrier".into(),
        "133" => "Part 133: Rotorcraft external load".into(),
        "135" => "Part 135: Air taxi and commuter".into(),
        "137" => "Part 137: Agricultural".into(),
        "141" => "Part 141: Pilot school".into(),
        "NUSC" => "Non-US, commercial".into(),
        "NUSN" => "Non-US, non-commercial".into(),
        "ARMF" => "Armed forces".into(),
        p if p.starts_with("PUB") => "Public use".into(),
        p => p.to_string(),
    }
}

/// Whether the game can fly the accident: in the type itself (a Cessna 172
/// of any model, the 172RG the game has among them), in a similar
/// aircraft, or only read about.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Fly {
    InType,
    Similar,
    ReadOnly,
}

impl Fly {
    pub const ALL: [Fly; 3] = [Fly::InType, Fly::Similar, Fly::ReadOnly];

    pub fn bit(self) -> u8 {
        1 << self as u8
    }

    pub fn name(self) -> &'static str {
        match self {
            Fly::InType => "Flyable in type",
            Fly::Similar => "Flyable in a similar aircraft",
            Fly::ReadOnly => "Read only",
        }
    }
}

/// The one place it is decided what the game can fly:
/// * in type: a Cessna 172 of any model: make Cessna (or Reims, who built
///   them under licence in France), model 172…, C172…, R172…, F172…, FR172…,
///   P172… (the Hawk XP, the French-built ones, the Powermatic; a model
///   written "Cessna F172N" counts too), or named Skyhawk or Cutlass;
/// * similar: any other aeroplane (category "AIR") with one piston engine
///   ("REC", reciprocating) and, where the record gives it, a maximum weight
///   of 6 000 lb or less: the other light singles, homebuilts included;
/// * read only: everything else: twins, turbines, airliners, helicopters,
///   gliders, balloons, and records that do not say what powered them.
pub fn flyable(make: &str, model: &str, category: &str, engines: Option<u8>, eng_type: &str, weight_lb: Option<f32>) -> Fly {
    let mk = make.to_ascii_uppercase();
    let md: String = model.to_ascii_uppercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let md = md.strip_prefix("CESSNA").unwrap_or(&md);
    let cessna = mk.contains("CESSNA") || mk.contains("REIMS");
    let family = ["172", "C172", "R172", "F172", "FR172", "P172"].iter().any(|p| md.starts_with(p)) || md.starts_with("SKYHAWK") || md.starts_with("CUTLASS");
    if cessna && family {
        return Fly::InType;
    }
    let light = weight_lb.is_none_or(|w| w <= 6000.0);
    if category.eq_ignore_ascii_case("AIR") && engines == Some(1) && eng_type.eq_ignore_ascii_case("REC") && light {
        return Fly::Similar;
    }
    Fly::ReadOnly
}

/// Where the position came from.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Pos {
    /// the coordinates in the record
    Recorded,
    /// the coordinates in the record, which the NTSB marks as estimated
    Estimated,
    /// none in the record (or impossible ones): the recorded airport's (ours)
    Airport,
    /// none in the record: the recorded city's (ours, US places only)
    City,
    /// nowhere to put it
    None,
}

impl Pos {
    pub fn approximate(self) -> bool {
        matches!(self, Pos::Airport | Pos::City)
    }
    pub fn note(self) -> &'static str {
        match self {
            Pos::Recorded => "position as recorded",
            Pos::Estimated => "position as recorded (estimated by the NTSB)",
            Pos::Airport => "approximate position: the record has no usable coordinates, so its airport's are used",
            Pos::City => "approximate position: the record has no coordinates, so its city's centre is used",
            Pos::None => "no position: the record has no coordinates, airport or known city",
        }
    }
}

/// Broad phase of flight of the defining event (2008 on) or of the first
/// occurrence (before).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Phase {
    Standing,
    Taxi,
    Takeoff,
    Climb,
    Enroute,
    Maneuvering,
    Approach,
    Landing,
    Descent,
    Other,
    Unknown,
}

impl Phase {
    fn parse(s: &str) -> Phase {
        match s {
            "S" => Phase::Standing,
            "X" => Phase::Taxi,
            "T" => Phase::Takeoff,
            "C" => Phase::Climb,
            "E" => Phase::Enroute,
            "M" => Phase::Maneuvering,
            "A" => Phase::Approach,
            "L" => Phase::Landing,
            "D" => Phase::Descent,
            "O" => Phase::Other,
            _ => Phase::Unknown,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Phase::Standing => "Standing",
            Phase::Taxi => "Taxi",
            Phase::Takeoff => "Takeoff",
            Phase::Climb => "Initial climb",
            Phase::Enroute => "En route",
            Phase::Maneuvering => "Manoeuvring",
            Phase::Approach => "Approach",
            Phase::Landing => "Landing",
            Phase::Descent => "Emergency or uncontrolled descent",
            Phase::Other => "Other",
            Phase::Unknown => "Unknown",
        }
    }
    /// The group the phase filter offers it in.
    pub fn group(self) -> PhaseGroup {
        match self {
            Phase::Standing | Phase::Taxi => PhaseGroup::Ground,
            Phase::Takeoff | Phase::Climb => PhaseGroup::Departure,
            Phase::Enroute | Phase::Maneuvering | Phase::Descent => PhaseGroup::Enroute,
            Phase::Approach | Phase::Landing => PhaseGroup::Arrival,
            Phase::Other | Phase::Unknown => PhaseGroup::Unknown,
        }
    }
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum PhaseGroup {
    Ground,
    Departure,
    Enroute,
    Arrival,
    Unknown,
}

impl PhaseGroup {
    pub const ALL: [PhaseGroup; 5] = [PhaseGroup::Ground, PhaseGroup::Departure, PhaseGroup::Enroute, PhaseGroup::Arrival, PhaseGroup::Unknown];
    pub fn bit(self) -> u8 {
        1 << self as u8
    }
    pub fn name(self) -> &'static str {
        match self {
            PhaseGroup::Ground => "On the ground",
            PhaseGroup::Departure => "Takeoff & climb",
            PhaseGroup::Enroute => "En route & manoeuvring",
            PhaseGroup::Arrival => "Approach & landing",
            PhaseGroup::Unknown => "Other / unknown",
        }
    }
}

/// How far the investigation has got.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Status {
    /// final, with the probable cause in the NTSB's words
    Final,
    /// final, but the dataset carries the probable cause only as codes (most of the 1980s)
    Coded,
    /// preliminary: the investigation is ongoing, there is no probable cause yet
    Prelim,
    /// a foreign authority's investigation the NTSB took part in: no NTSB probable cause
    Foreign,
    /// no probable cause in the dataset, for no recorded reason
    NoCause,
}

impl Status {
    fn parse(s: &str) -> Status {
        match s {
            "final" => Status::Final,
            "coded" => Status::Coded,
            "prelim" => Status::Prelim,
            "foreign" => Status::Foreign,
            _ => Status::NoCause,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Status::Final => "Final report",
            Status::Coded => "Final (probable cause recorded as codes only)",
            Status::Prelim => "Investigation ongoing (preliminary)",
            Status::Foreign => "Foreign investigation (NTSB assisted)",
            Status::NoCause => "No probable cause in the dataset",
        }
    }
    /// What the card says in place of a probable cause, when there is none to quote.
    pub fn no_cause(self) -> &'static str {
        match self {
            Status::Final => "",
            Status::Coded => "The NTSB dataset holds this era's probable cause only in coded form; the coded findings are listed below. The full brief is in the NTSB report.",
            Status::Prelim => "Investigation ongoing. The NTSB has not yet determined a probable cause.",
            Status::Foreign => "Investigated by a foreign authority, with the NTSB assisting. The NTSB determines no probable cause for it; see that authority's report.",
            Status::NoCause => "The NTSB dataset holds no probable cause for this record.",
        }
    }
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Injury {
    Fatal,
    Serious,
    Minor,
    None,
    Unknown,
}

impl Injury {
    fn parse(s: &str) -> Injury {
        match s {
            "FATL" => Injury::Fatal,
            "SERS" => Injury::Serious,
            "MINR" => Injury::Minor,
            "NONE" => Injury::None,
            _ => Injury::Unknown,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Injury::Fatal => "Fatal",
            Injury::Serious => "Serious",
            Injury::Minor => "Minor",
            Injury::None => "None",
            Injury::Unknown => "Not recorded",
        }
    }
}

// ---------------------------------------------------------------- records

/// One investigation, as the NTSB recorded it (empty strings and `None` for
/// what it did not record). Strings point into the decompressed file, which
/// is kept for the life of the program.
#[derive(Clone, Debug)]
pub struct Rec {
    pub ntsb: &'static str,
    /// UTC date as YYYYMMDD, and UTC time as HHMM (the dataset's ev_date and
    /// ev_time are UTC, see the converter)
    pub date: u32,
    pub time: Option<u16>,
    /// degrees; NaN without a position
    pub lat: f64,
    pub lon: f64,
    pub pos: Pos,
    pub city: &'static str,
    pub state: &'static str,
    pub country: &'static str,
    /// the airport identifier as recorded, the game's airport it matched (ICAO), its recorded name and distance (statute miles)
    pub apt_rec: &'static str,
    pub apt: &'static str,
    pub apt_name: &'static str,
    pub apt_dist: Option<f32>,
    pub incident: bool,
    pub make: &'static str,
    pub model: &'static str,
    pub category: &'static str,
    pub reg: &'static str,
    pub far: &'static str,
    pub engines: Option<u8>,
    pub eng_type: &'static str,
    pub homebuilt: bool,
    pub weight: Option<f32>,
    pub injury: Injury,
    pub fatal: u16,
    pub serious: u16,
    pub minor: u16,
    pub uninjured: u16,
    pub ground_fatal: u16,
    pub damage: &'static str,
    pub phase: Phase,
    /// "VMC", "IMC" or empty
    pub wx: &'static str,
    /// DAYL, DAWN, DUSK, NITE, NDRK (night, dark), NBRT (night, bright) or empty
    pub light: &'static str,
    /// the observation: wind (degrees, as recorded; "VRB"), knots, gusts; visibility (statute miles);
    /// ceiling (ft above the ground) and its cover (BKN, OVC, VV, OBSC, NONE);
    /// the lowest other cloud (ft) and its cover (CLER, FEW, SCAT, BKNT, OVCT, POBS);
    /// temperature and dew point (°F); altimeter (inHg); station, its distance (nm? as recorded) and time
    pub wind_dir: &'static str,
    pub wind_kt: Option<f32>,
    pub gust_kt: Option<f32>,
    pub vis_sm: Option<f32>,
    pub ceil_ft: Option<f32>,
    pub ceil_cond: &'static str,
    pub sky_ft: Option<f32>,
    pub sky_cond: &'static str,
    pub temp_f: Option<f32>,
    pub dew_f: Option<f32>,
    pub altim: Option<f32>,
    pub wx_station: &'static str,
    pub wx_dist: Option<f32>,
    pub wx_time: &'static str,
    pub status: Status,
    pub cause: Cause,
    pub n_aircraft: u8,
    pub other_aircraft: &'static str,
    /// the runway the record names, if any ("7", "28L")
    pub runway: &'static str,
    /// the probable cause looks like it names someone, and is not shown
    pub named: bool,
    // ours, worked out from the above
    pub op: Op,
    pub fly: Fly,
    /// unit vector to the position (planet frame), for the globe
    pub xyz: [f32; 3],
    /// make and model, lower case, letters and digits only (a space between
    /// them), for searching; and the registration and NTSB number the same way
    pub hay: &'static str,
    pub ids: &'static str,
    /// the video debrief of it, if any (index into `Db::videos`)
    pub video: Option<u16>,
}

impl Pt {
    fn of(r: &Rec) -> Pt {
        let flags = if r.fatal() { F_FATAL } else { 0 } | if r.imc() { F_IMC } else { 0 } | if r.night() { F_NIGHT } else { 0 } | if r.incident { F_INCIDENT } else { 0 };
        Pt { xyz: r.xyz, date: r.date, cause: r.cause as u8, op: r.op as u8, fly: r.fly as u8, phase: r.phase.group() as u8, flags, video: r.video.is_some() }
    }
}

impl Rec {
    pub fn year(&self) -> u16 {
        (self.date / 10000) as u16
    }
    pub fn has_pos(&self) -> bool {
        !self.lat.is_nan()
    }
    /// "2023-04-10"
    pub fn date_str(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.date / 10000, self.date / 100 % 100, self.date % 100)
    }
    /// "21:59 UTC", or "time not recorded"
    pub fn time_str(&self) -> String {
        self.time.map(|t| format!("{:02}:{:02} UTC", t / 100, t % 100)).unwrap_or_else(|| "time not recorded".into())
    }
    /// The UTC time of day in hours, if recorded.
    pub fn utc_hours(&self) -> Option<f64> {
        self.time.map(|t| (t / 100) as f64 + (t % 100) as f64 / 60.0)
    }
    /// Day of the year (0-based), for the sun.
    pub fn day_of_year(&self) -> f64 {
        let (y, m, d) = ((self.date / 10000) as i32, (self.date / 100 % 100) as usize, (self.date % 100) as f64);
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let before = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
        before[m.clamp(1, 12) - 1] as f64 + if leap && m > 2 { 1.0 } else { 0.0 } + d - 1.0
    }
    /// "Danbury, CT" / "Dortmund, DE"
    pub fn place(&self) -> String {
        let mut s = self.city.to_string();
        let region = if self.country == "USA" { self.state } else { self.country };
        if !region.is_empty() {
            if !s.is_empty() {
                s += ", ";
            }
            s += region;
        }
        if s.is_empty() { "Place not recorded".into() } else { s }
    }
    /// "CESSNA 152"
    pub fn aircraft(&self) -> String {
        let s = format!("{} {}", self.make, self.model);
        if s.trim().is_empty() { "Aircraft not recorded".into() } else { s.trim().to_string() }
    }
    pub fn fatal(&self) -> bool {
        self.fatal > 0 || self.injury == Injury::Fatal
    }
    pub fn imc(&self) -> bool {
        self.wx == "IMC"
    }
    pub fn night(&self) -> bool {
        matches!(self.light, "NITE" | "NDRK" | "NBRT")
    }
    pub fn light_name(&self) -> &'static str {
        match self.light {
            "DAYL" => "Day",
            "DAWN" => "Dawn",
            "DUSK" => "Dusk",
            "NITE" => "Night",
            "NDRK" => "Night, dark",
            "NBRT" => "Night, bright",
            _ => "Not recorded",
        }
    }
    pub fn damage_name(&self) -> &'static str {
        match self.damage {
            "DEST" => "Destroyed",
            "SUBS" => "Substantial",
            "MINR" => "Minor",
            "NONE" => "None",
            _ => "Not recorded",
        }
    }
    /// "1 reciprocating engine", from the record's count and type of engines.
    pub fn engines_name(&self) -> String {
        let kind = match self.eng_type {
            "REC" => "reciprocating",
            "TP" => "turboprop",
            "TF" => "turbofan",
            "TJ" => "turbojet",
            "TS" => "turboshaft",
            "ELEC" => "electric",
            _ => "",
        };
        match self.engines {
            Some(0) => "no engine".into(),
            Some(n) => format!("{n} {kind}{}engine{}", if kind.is_empty() { "" } else { " " }, if n == 1 { "" } else { "s" }),
            None if !kind.is_empty() => format!("{kind} engine"),
            None => "engines not recorded".into(),
        }
    }

    pub fn category_name(&self) -> &'static str {
        match self.category {
            "AIR" => "Airplane",
            "HELI" => "Helicopter",
            "GLI" => "Glider",
            "BALL" => "Balloon",
            "GYRO" => "Gyroplane",
            "ULTR" => "Ultralight",
            "WSFT" => "Weight-shift",
            "PPAR" => "Powered parachute",
            "BLIM" => "Blimp",
            "PLFT" => "Powered lift",
            "RCKT" => "Rocket",
            _ => "Category not recorded",
        }
    }
}

/// A probable cause, the defining event and the findings of one record.
pub struct Text {
    /// verbatim (empty when there is none, or it is withheld because it seems to name someone)
    pub cause: &'static str,
    /// the defining event (2008 on) or first occurrence (before), as the NTSB codes it
    pub defining: &'static str,
    /// per aircraft: the findings as coded, with C cause, F factor, O an
    /// occurrence heading (before 2008), '-' neither
    pub findings: Vec<Vec<(char, &'static str)>>,
}

/// The findings and probable causes, loaded the first time a card is opened.
pub struct Texts {
    dict: Vec<&'static str>,
    defining: Vec<u32>,
    pc: Vec<&'static str>,
    findings: Vec<&'static str>,
}

impl Texts {
    pub fn parse(text: &'static str) -> Result<Texts, String> {
        let mut lines = text.split('\n');
        let head: Vec<&str> = lines.next().unwrap_or("").split('\t').collect();
        if head.first() != Some(&"#fableflight-accident-text") || head.get(1) != Some(&"1") {
            return Err("not an accident text file".into());
        }
        let n: usize = head.get(2).and_then(|s| s.parse().ok()).ok_or("no record count")?;
        let mut t = Texts { dict: Vec::new(), defining: Vec::new(), pc: Vec::new(), findings: Vec::new() };
        for l in lines {
            if let Some(rest) = l.strip_prefix("F\t") {
                let (i, s) = rest.split_once('\t').ok_or("bad text line")?;
                let i: usize = i.parse().map_err(|_| "bad text id")?;
                if t.dict.len() <= i {
                    t.dict.resize(i + 1, "");
                }
                t.dict[i] = s;
                continue;
            }
            let Some((name, vals)) = l.split_once('\t') else { continue };
            let v: Vec<&'static str> = vals.split('\t').collect();
            if v.len() != n {
                return Err(format!("column {name} has {} values, not {n}", v.len()));
            }
            match name {
                "pc" => t.pc = v,
                "findings" => t.findings = v,
                "defining" => t.defining = v.iter().map(|s| s.parse().unwrap_or(u32::MAX)).collect(),
                _ => {}
            }
        }
        if t.pc.len() != n || t.findings.len() != n || t.defining.len() != n {
            return Err("columns missing".into());
        }
        Ok(t)
    }

    pub fn get(&self, i: u32) -> Text {
        let i = i as usize;
        let word = |k: u32| self.dict.get(k as usize).copied().unwrap_or("");
        let findings = self.findings.get(i).copied().unwrap_or("").split('|').filter(|s| !s.is_empty()).map(|ac| {
            ac.split(' ').filter_map(|p| {
                let (id, flag) = p.split_once(':')?;
                Some((flag.chars().next().unwrap_or('-'), word(id.parse().ok()?)))
            }).collect()
        }).collect();
        Text { cause: self.pc.get(i).copied().unwrap_or(""), defining: self.defining.get(i).map_or("", |k| word(*k)), findings }
    }
}

/// A video debrief of a record (see `assets/accident_videos.tsv`).
#[derive(Clone, Debug, PartialEq)]
pub struct Video {
    pub ntsb: &'static str,
    pub id: &'static str,
    pub channel: &'static str,
    pub title: &'static str,
}

impl Video {
    pub fn url(&self) -> String {
        format!("https://www.youtube.com/watch?v={}", self.id)
    }
}

/// What the globe and the filter need of a record, packed small so all of
/// them can be gone through every frame: where it is (a unit vector; zero
/// without a position), its date, category, operation, what can fly it,
/// its phase group, and `F_` flags.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pt {
    pub xyz: [f32; 3],
    pub date: u32,
    pub cause: u8,
    pub op: u8,
    pub fly: u8,
    pub phase: u8,
    pub flags: u8,
    pub video: bool,
}

const F_FATAL: u8 = 1;
const F_IMC: u8 = 2;
const F_NIGHT: u8 = 4;
const F_INCIDENT: u8 = 8;

pub struct Db {
    pub recs: Vec<Rec>,
    /// the same records, packed for the globe
    pub pts: Vec<Pt>,
    pub videos: Vec<Video>,
    by_ntsb: HashMap<&'static str, u32>,
    grid: HashMap<(i16, i16), Vec<u32>>,
    /// first and last year in the data
    pub years: (u16, u16),
}

/// The text of a gzipped bundled file, kept for the life of the program
/// (the records point into it).
fn unpack(bytes: &[u8]) -> &'static str {
    let mut s = String::new();
    if let Err(e) = flate2::read::GzDecoder::new(bytes).read_to_string(&mut s) {
        log::error!("accident database: {e}");
        s.clear();
    }
    Box::leak(s.into_boxed_str())
}

impl Db {
    pub fn get() -> &'static Db {
        static DB: OnceLock<Db> = OnceLock::new();
        DB.get_or_init(|| {
            let t0 = std::time::Instant::now();
            let db = Db::parse(unpack(include_bytes!("../assets/accidents.tsv.gz")), include_str!("../assets/accident_videos.tsv")).unwrap_or_else(|e| {
                log::error!("accident database: {e}");
                Db::empty()
            });
            log::info!("accident database: {} records in {:.0} ms", db.recs.len(), t0.elapsed().as_secs_f64() * 1000.0);
            db
        })
    }

    /// The probable causes and findings, loaded on first use.
    pub fn text(&self, i: u32) -> Text {
        static T: OnceLock<Option<Texts>> = OnceLock::new();
        let t = T.get_or_init(|| Texts::parse(unpack(include_bytes!("../assets/accident_text.tsv.gz"))).map_err(|e| log::error!("accident text: {e}")).ok());
        match t {
            Some(t) if t.pc.len() == self.recs.len() => t.get(i),
            _ => Text { cause: "", defining: "", findings: Vec::new() },
        }
    }

    fn empty() -> Db {
        Db { recs: Vec::new(), pts: Vec::new(), videos: Vec::new(), by_ntsb: HashMap::new(), grid: HashMap::new(), years: (1982, 2026) }
    }

    /// Records from the column-by-column file the converter writes, and the
    /// video table (`ntsb_no TAB video id TAB channel TAB title` lines, "#" comments).
    pub fn parse(index: &'static str, videos: &'static str) -> Result<Db, String> {
        let mut lines = index.split('\n');
        let head: Vec<&str> = lines.next().unwrap_or("").split('\t').collect();
        if head.first() != Some(&"#fableflight-accidents") || head.get(1) != Some(&"1") {
            return Err("not an accident index".into());
        }
        let n: usize = head.get(2).and_then(|s| s.parse().ok()).ok_or("no record count")?;
        let mut cols: HashMap<&str, Vec<&'static str>> = HashMap::new();
        for l in lines {
            let Some((name, vals)) = l.split_once('\t') else { continue };
            let v: Vec<&'static str> = vals.split('\t').collect();
            if v.len() != n {
                return Err(format!("column {name} has {} values, not {n}", v.len()));
            }
            cols.insert(name, v);
        }
        let empty = vec![""; n];
        let col = |k: &str| cols.get(k).unwrap_or(&empty);
        for k in ["ntsb_no", "date", "lat", "lon", "make", "model", "cause", "status"] {
            if !cols.contains_key(k) {
                return Err(format!("no {k} column"));
            }
        }
        let f = |k: &str, i: usize| -> Option<f32> { col(k)[i].parse().ok() };
        let u = |k: &str, i: usize| -> u16 { col(k)[i].parse().unwrap_or(0) };
        // The search text of every record, in one string.
        let mut hay = String::new();
        let mut spans = Vec::with_capacity(n);
        for i in 0..n {
            let s0 = hay.len();
            for k in ["make", "model"] {
                hay.extend(col(k)[i].chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()));
                hay.push(' ');
            }
            let s1 = hay.len();
            for k in ["reg", "ntsb_no"] {
                hay.extend(col(k)[i].chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()));
                hay.push(' ');
            }
            spans.push((s0, s1, hay.len()));
        }
        let hay: &'static str = Box::leak(hay.into_boxed_str());
        let mut recs = Vec::with_capacity(n);
        for i in 0..n {
            let s = |k: &str| col(k)[i];
            let lat: f64 = s("lat").parse().unwrap_or(f64::NAN);
            let lon: f64 = s("lon").parse().unwrap_or(f64::NAN);
            let (lat, lon) = if lat.is_nan() || lon.is_nan() { (f64::NAN, f64::NAN) } else { (lat, lon) };
            let pos = if lat.is_nan() {
                Pos::None
            } else {
                match s("pos") {
                    "E" => Pos::Estimated,
                    "A" => Pos::Airport,
                    "C" => Pos::City,
                    _ => Pos::Recorded,
                }
            };
            let xyz = if lat.is_nan() { [0.0; 3] } else { geo::lla_to_pos(lat.to_radians(), lon.to_radians(), 0.0).normalize().as_vec3().to_array() };
            let engines = s("engines").parse::<f32>().ok().map(|e| e.clamp(0.0, 255.0) as u8);
            let weight = f("weight", i);
            let (make, model, category, eng_type) = (s("make"), s("model"), s("category"), s("eng_type"));
            recs.push(Rec {
                ntsb: s("ntsb_no"),
                date: s("date").parse().unwrap_or(0),
                time: s("time").parse().ok(),
                lat,
                lon,
                pos,
                city: s("city"),
                state: s("state"),
                country: s("country"),
                apt_rec: s("apt_rec"),
                apt: s("apt"),
                apt_name: s("apt_name"),
                apt_dist: f("apt_dist", i),
                incident: s("type") == "INC",
                make,
                model,
                category,
                reg: s("reg"),
                far: s("far"),
                engines,
                eng_type,
                homebuilt: s("homebuilt") == "Y",
                weight,
                injury: Injury::parse(s("injury")),
                fatal: u("fatal", i),
                serious: u("serious", i),
                minor: u("minor", i),
                uninjured: u("uninjured", i),
                ground_fatal: u("ground_fatal", i),
                damage: s("damage"),
                phase: Phase::parse(s("phase")),
                wx: s("wx"),
                light: s("light"),
                wind_dir: s("wind_dir"),
                wind_kt: f("wind_kt", i),
                gust_kt: f("gust_kt", i),
                vis_sm: f("vis_sm", i),
                ceil_ft: f("ceil_ft", i),
                ceil_cond: s("ceil_cond"),
                sky_ft: f("sky_ft", i),
                sky_cond: s("sky_cond"),
                temp_f: f("temp_f", i),
                dew_f: f("dew_f", i),
                altim: f("altim", i),
                wx_station: s("wx_station"),
                wx_dist: f("wx_dist", i),
                wx_time: s("wx_time"),
                status: Status::parse(s("status")),
                cause: Cause::parse(s("cause")),
                n_aircraft: s("n_aircraft").parse().unwrap_or(1),
                other_aircraft: s("other_aircraft"),
                runway: s("runway"),
                named: s("flags").contains('N'),
                op: op(s("far")),
                fly: flyable(make, model, category, engines, eng_type, weight),
                xyz,
                hay: &hay[spans[i].0..spans[i].1],
                ids: &hay[spans[i].1..spans[i].2],
                video: None,
            });
        }
        let mut by_ntsb = HashMap::with_capacity(n);
        let mut grid: HashMap<(i16, i16), Vec<u32>> = HashMap::new();
        for (i, r) in recs.iter().enumerate() {
            by_ntsb.entry(r.ntsb).or_insert(i as u32);
            if r.has_pos() {
                grid.entry((r.lat.floor() as i16, r.lon.floor() as i16)).or_default().push(i as u32);
            }
        }
        let mut list = Vec::new();
        for l in videos.lines() {
            let f: Vec<&'static str> = l.split('\t').collect();
            if l.starts_with('#') || f.len() < 4 {
                continue;
            }
            let v = Video { ntsb: f[0].trim(), id: f[1].trim(), channel: f[2].trim(), title: f[3].trim() };
            if let Some(&i) = by_ntsb.get(v.ntsb) {
                if recs[i as usize].video.is_none() {
                    recs[i as usize].video = Some(list.len() as u16);
                }
                list.push(v);
            }
        }
        let years = (recs.iter().map(|r| r.year()).filter(|y| *y >= 1900).min().unwrap_or(1982).max(1982), recs.iter().map(|r| r.year()).max().unwrap_or(2026));
        let pts = recs.iter().map(Pt::of).collect();
        Ok(Db { recs, pts, videos: list, by_ntsb, grid, years })
    }

    /// The record with this NTSB number (any case, with or without spaces).
    pub fn find(&self, ntsb: &str) -> Option<u32> {
        let k: String = ntsb.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_ascii_uppercase();
        self.by_ntsb.get(k.as_str()).copied()
    }

    /// The video debriefs of a record.
    pub fn videos_of(&self, i: u32) -> Vec<&Video> {
        let r = &self.recs[i as usize];
        self.videos.iter().filter(|v| v.ntsb == r.ntsb).collect()
    }

    /// The records within `radius` metres of a spot (degrees), nearest first.
    pub fn near(&self, lat: f64, lon: f64, radius: f64) -> Vec<(u32, f64)> {
        let p = geo::lla_to_pos(lat.to_radians(), lon.to_radians(), 0.0);
        let dlat = (radius / 111_000.0).ceil() as i32 + 1;
        let dlon = (radius / (111_000.0 * lat.to_radians().cos().max(0.05))).ceil().min(180.0) as i32 + 1;
        let mut out = Vec::new();
        for y in -dlat..=dlat {
            for x in -dlon..=dlon {
                let key = ((lat.floor() as i32 + y) as i16, (lon.floor() as i32 + x + 180).rem_euclid(360) as i16 - 180);
                for &i in self.grid.get(&key).map(|v| &v[..]).unwrap_or(&[]) {
                    let r = &self.recs[i as usize];
                    let d = (geo::lla_to_pos(r.lat.to_radians(), r.lon.to_radians(), 0.0) - p).length();
                    if d <= radius {
                        out.push((i, d));
                    }
                }
            }
        }
        out.sort_by(|a, b| a.1.total_cmp(&b.1));
        out.dedup_by_key(|a| a.0);
        out
    }

    /// The records the filter lets through, in date order.
    pub fn filter(&self, f: &Filter) -> Vec<u32> {
        let q = f.query();
        self.pts.iter().enumerate().filter(|(i, p)| f.matches_pt(p) && (q.is_empty() || f.matches_q(&self.recs[*i], &q))).map(|(i, _)| i as u32).collect()
    }

    /// Records per year (from `years.0`), of a set.
    pub fn histogram(&self, set: &[u32]) -> Vec<u32> {
        let (y0, y1) = self.years;
        let mut h = vec![0u32; (y1 - y0 + 1) as usize];
        for &i in set {
            let y = self.recs[i as usize].year();
            if y >= y0 && y <= y1 {
                h[(y - y0) as usize] += 1;
            }
        }
        h
    }
}

/// The official page of an investigation: the address the NTSB's own search
/// (CAROL) links each case to (a general aviation case's page, found from
/// its number, at web.ntsb.gov). The major investigations with a board
/// report also have a page at www.ntsb.gov/investigations/Pages/<number>.aspx,
/// which the database cannot tell apart, so every case gets the CAROL link.
pub fn report_url(ntsb: &str) -> String {
    format!("https://web.ntsb.gov/investigations/?ntsbnumber={}", ntsb.trim())
}

/// CAROL, the NTSB's case search, to look a case up by its number by hand.
pub const CAROL: &str = "https://data.ntsb.gov/carol-main-public/basic-search";

// ---------------------------------------------------------------- filter

/// What the accident globe shows. Everything let through by default.
#[derive(Clone, PartialEq, Debug)]
pub struct Filter {
    /// UTC dates, YYYYMMDD, both ends included
    pub from: u32,
    pub to: u32,
    /// words to find in the make and model; a word that is the whole
    /// registration or NTSB number finds that too
    pub text: String,
    /// `Cause::bit`s, `Op::bit`s, `Fly::bit`s, `PhaseGroup::bit`s let through
    pub causes: u16,
    pub ops: u8,
    pub fly: u8,
    pub phases: u8,
    pub fatal_only: bool,
    pub imc_only: bool,
    pub night_only: bool,
    pub video_only: bool,
    pub incidents: bool,
}

impl Default for Filter {
    fn default() -> Self {
        Filter { from: 0, to: 99_999_999, text: String::new(), causes: u16::MAX, ops: u8::MAX, fly: u8::MAX, phases: u8::MAX, fatal_only: false, imc_only: false, night_only: false, video_only: false, incidents: true }
    }
}

impl Filter {
    /// The words searched for, as the search text holds them.
    fn query(&self) -> Vec<String> {
        self.text.split_whitespace().map(|w| w.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect::<String>()).filter(|w| !w.is_empty()).collect()
    }

    #[cfg(test)]
    pub fn matches(&self, r: &Rec) -> bool {
        self.matches_q(r, &self.query())
    }

    /// The same as `matches` without the words, on the packed record.
    fn matches_pt(&self, p: &Pt) -> bool {
        let need = if self.fatal_only { F_FATAL } else { 0 } | if self.imc_only { F_IMC } else { 0 } | if self.night_only { F_NIGHT } else { 0 };
        p.date >= self.from
            && p.date <= self.to
            && self.causes & (1 << p.cause) != 0
            && self.ops & (1 << p.op) != 0
            && self.fly & (1 << p.fly) != 0
            && self.phases & (1 << p.phase) != 0
            && p.flags & need == need
            && (!self.video_only || p.video)
            && (self.incidents || p.flags & F_INCIDENT == 0)
    }

    fn matches_q(&self, r: &Rec, q: &[String]) -> bool {
        r.date >= self.from
            && r.date <= self.to
            && self.causes & r.cause.bit() != 0
            && self.ops & r.op.bit() != 0
            && self.fly & r.fly.bit() != 0
            && self.phases & r.phase.group().bit() != 0
            && (!self.fatal_only || r.fatal())
            && (!self.imc_only || r.imc())
            && (!self.night_only || r.night())
            && (!self.video_only || r.video.is_some())
            && (self.incidents || !r.incident)
            && q.iter().all(|w| r.hay.contains(w.as_str()) || r.ids.split(' ').any(|id| id == w))
    }

    /// The same, without the date range (the timeline's histogram shows all years).
    pub fn without_dates(&self) -> Filter {
        Filter { from: 0, to: 99_999_999, ..self.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three made-up records in the converter's format, one field each way.
    const SAMPLE: &str = concat!(
        "#fableflight-accidents\t1\t3\n",
        "ntsb_no\tAAA01FA001\tBBB15LA002\tCCC24WA003\n",
        "date\t19850704\t20150212\t20240101\n",
        "time\t1730\t\t0005\n",
        "lat\t37.5\t\t51.5\n",
        "lon\t-122.25\t\t7.6\n",
        "pos\tM\t\tA\n",
        "city\tSAN CARLOS\tNowhere\tDortmund\n",
        "state\tCA\tKS\t\n",
        "country\tUSA\tUSA\tDE\n",
        "apt_rec\tSQL\t\tEDLW\n",
        "apt\tKSQL\t\tEDLW\n",
        "apt_name\tSAN CARLOS\t\tDortmund\n",
        "apt_dist\t1.5\t\t\n",
        "type\tACC\tACC\tINC\n",
        "make\tCESSNA\tPiper\tBOEING\n",
        "model\t172N\tPA-28-181\t737\n",
        "category\tAIR\tAIR\tAIR\n",
        "reg\tN12345\tN4321P\tD-ABCD\n",
        "far\t091\t091\tNUSC\n",
        "engines\t1\t1\t2\n",
        "eng_type\tREC\tREC\tTF\n",
        "homebuilt\tN\tN\tN\n",
        "weight\t2300\t2550\t\n",
        "injury\tFATL\tNONE\t\n",
        "fatal\t2\t0\t0\n",
        "serious\t0\t0\t0\n",
        "minor\t0\t0\t0\n",
        "uninjured\t0\t2\t150\n",
        "ground_fatal\t0\t0\t0\n",
        "damage\tDEST\tSUBS\tMINR\n",
        "phase\tE\tL\tU\n",
        "wx\tIMC\tVMC\t\n",
        "light\tNDRK\tDAYL\t\n",
        "wind_dir\t270\tVRB\t\n",
        "wind_kt\t12\t3\t\n",
        "gust_kt\t20\t\t\n",
        "vis_sm\t0.5\t10\t\n",
        "ceil_ft\t300\t\t\n",
        "ceil_cond\tOVC\tNONE\t\n",
        "sky_ft\t\t\t\n",
        "sky_cond\t\tCLER\t\n",
        "temp_f\t48\t\t\n",
        "dew_f\t47\t\t\n",
        "altim\t29.92\t\t\n",
        "wx_station\tSQL\t\t\n",
        "wx_dist\t1\t\t\n",
        "wx_time\t1745\t\t\n",
        "status\tcoded\tfinal\tforeign\n",
        "cause\timc\tlanding\tuncat\n",
        "n_aircraft\t1\t1\t1\n",
        "other_aircraft\t\t\t\n",
        "runway\t\t27\t\n",
        "elev_ft\t5\t\t425\n",
        "flags\t\t\t\n",
    );

    fn sample() -> Db {
        Db::parse(SAMPLE, "# ntsb\tvideo\tchannel\ttitle\nBBB15LA002\tabcdefghijk\tSome Channel\tA title\nZZZ99XX999\tnope\tX\tNot in the data\n").unwrap()
    }

    #[test]
    fn parses_every_field() {
        let db = sample();
        assert_eq!(db.recs.len(), 3);
        let a = &db.recs[0];
        assert_eq!((a.ntsb, a.date, a.time, a.year()), ("AAA01FA001", 19850704, Some(1730), 1985));
        assert_eq!((a.lat, a.lon, a.pos), (37.5, -122.25, Pos::Recorded));
        assert_eq!((a.city, a.state, a.country, a.place()), ("SAN CARLOS", "CA", "USA", "SAN CARLOS, CA".to_string()));
        assert_eq!((a.apt_rec, a.apt, a.apt_dist), ("SQL", "KSQL", Some(1.5)));
        assert_eq!((a.aircraft(), a.category, a.reg, a.engines, a.weight), ("CESSNA 172N".to_string(), "AIR", "N12345", Some(1), Some(2300.0)));
        assert_eq!((a.injury, a.fatal, a.damage_name(), a.phase, a.status, a.cause), (Injury::Fatal, 2, "Destroyed", Phase::Enroute, Status::Coded, Cause::Imc));
        assert_eq!((a.wx, a.light, a.night(), a.imc()), ("IMC", "NDRK", true, true));
        assert_eq!((a.wind_dir, a.wind_kt, a.gust_kt, a.vis_sm, a.ceil_ft, a.ceil_cond), ("270", Some(12.0), Some(20.0), Some(0.5), Some(300.0), "OVC"));
        assert_eq!((a.temp_f, a.dew_f, a.altim, a.wx_station, a.wx_time), (Some(48.0), Some(47.0), Some(29.92), "SQL", "1745"));
        assert_eq!((a.op, a.fly), (Op::Ga, Fly::InType));
        assert_eq!(a.time_str(), "17:30 UTC");
        assert_eq!(a.day_of_year(), 184.0);
        let b = &db.recs[1];
        assert!(!b.has_pos() && b.pos == Pos::None && b.time.is_none());
        assert_eq!(b.time_str(), "time not recorded");
        assert_eq!((b.fly, b.runway, b.wind_dir, b.temp_f), (Fly::Similar, "27", "VRB", None));
        let c = &db.recs[2];
        assert!(c.incident && c.pos.approximate());
        assert_eq!((c.op, c.fly, c.injury, c.status, c.place()), (Op::Commercial, Fly::ReadOnly, Injury::Unknown, Status::Foreign, "Dortmund, DE".to_string()));
        // A record's unit vector is where its pin goes.
        let p = glam::Vec3::from(a.xyz);
        assert!((p.length() - 1.0).abs() < 1e-5);
        assert_eq!(db.find("aaa01fa001"), Some(0));
        assert_eq!(db.find("CCC24 WA003"), Some(2));
        assert_eq!(db.find("nope"), None);
        // Only videos of records in the data are kept.
        assert_eq!(db.videos.len(), 1);
        assert_eq!(db.recs[1].video, Some(0));
        assert_eq!(db.videos_of(1)[0].url(), "https://www.youtube.com/watch?v=abcdefghijk");
        assert!(Db::parse("garbage", "").is_err());
        assert!(Db::parse("#fableflight-accidents\t1\t2\nntsb_no\tA\n", "").is_err());
    }

    #[test]
    fn each_filter() {
        let db = sample();
        let all = |f: &Filter| db.filter(f);
        assert_eq!(all(&Filter::default()), vec![0, 1, 2]);
        assert_eq!(all(&Filter { from: 20000101, ..Default::default() }), vec![1, 2]);
        assert_eq!(all(&Filter { to: 20151231, ..Default::default() }), vec![0, 1]);
        assert_eq!(all(&Filter { text: "cessna 172".into(), ..Default::default() }), vec![0]);
        assert_eq!(all(&Filter { text: "pa28".into(), ..Default::default() }), vec![1]);
        assert_eq!(all(&Filter { text: "PA-28".into(), ..Default::default() }), vec![1]);
        assert_eq!(all(&Filter { text: "n4321p".into(), ..Default::default() }), vec![1]);
        assert_eq!(all(&Filter { text: "CCC24WA003".into(), ..Default::default() }), vec![2]);
        assert_eq!(all(&Filter { text: "cessna piper".into(), ..Default::default() }), Vec::<u32>::new());
        assert_eq!(all(&Filter { causes: Cause::Imc.bit() | Cause::Uncat.bit(), ..Default::default() }), vec![0, 2]);
        assert_eq!(all(&Filter { ops: Op::Ga.bit(), ..Default::default() }), vec![0, 1]);
        assert_eq!(all(&Filter { ops: Op::Commercial.bit(), ..Default::default() }), vec![2]);
        assert_eq!(all(&Filter { fly: Fly::InType.bit() | Fly::Similar.bit(), ..Default::default() }), vec![0, 1]);
        assert_eq!(all(&Filter { phases: PhaseGroup::Arrival.bit(), ..Default::default() }), vec![1]);
        assert_eq!(all(&Filter { fatal_only: true, ..Default::default() }), vec![0]);
        assert_eq!(all(&Filter { imc_only: true, ..Default::default() }), vec![0]);
        assert_eq!(all(&Filter { night_only: true, ..Default::default() }), vec![0]);
        assert_eq!(all(&Filter { video_only: true, ..Default::default() }), vec![1]);
        assert_eq!(all(&Filter { incidents: false, ..Default::default() }), vec![0, 1]);
        let f = Filter { from: 20000101, fatal_only: true, ..Default::default() };
        assert_eq!(all(&f.without_dates()), vec![0]);
        let h = db.histogram(&all(&Filter::default()));
        assert_eq!((db.years, h.len(), h[0], h[2015 - 1985], h.iter().sum::<u32>()), ((1985, 2024), 2024 - 1985 + 1, 1, 1, 3));
        assert_eq!(db.near(37.5, -122.3, 10_000.0).iter().map(|x| x.0).collect::<Vec<_>>(), vec![0]);
        assert!(db.near(0.0, 0.0, 100_000.0).is_empty());
    }

    #[test]
    fn what_can_be_flown() {
        use Fly::*;
        let f = |mk: &str, md: &str, cat: &str, e: Option<u8>, t: &str, w: Option<f32>| flyable(mk, md, cat, e, t, w);
        for (mk, md) in [("CESSNA", "172"), ("Cessna", "172N"), ("CESSNA", "C-172M"), ("Reims", "Cessna FR172F"), ("CESSNA", "172 - S"), ("CESSNA", "172RG"), ("CESSNA", "R172K"), ("REIMS AVIATION", "F172M"), ("CESSNA", "FR172J"), ("Cessna", "P172D"), ("CESSNA", "Skyhawk")] {
            assert_eq!(f(mk, md, "AIR", Some(1), "REC", Some(2300.0)), InType, "{mk} {md}");
        }
        // A 172 is a 172 whatever else the record leaves out.
        assert_eq!(f("CESSNA", "172P", "", None, "", None), InType);
        // Not the 172 family, though the number is in the name.
        assert_eq!(f("CESSNA", "TR182", "AIR", Some(1), "REC", Some(3100.0)), Similar);
        assert_eq!(f("PIPER", "172", "AIR", Some(1), "REC", None), Similar);
        assert_eq!(f("PIPER", "PA-28-181", "AIR", Some(1), "REC", Some(2550.0)), Similar);
        assert_eq!(f("VANS", "RV-7", "AIR", Some(1), "REC", None), Similar);
        assert_eq!(f("CIRRUS DESIGN CORP", "SR22", "AIR", Some(1), "rec", Some(3400.0)), Similar);
        assert_eq!(f("BEECH", "58", "AIR", Some(2), "REC", Some(5500.0)), ReadOnly);
        assert_eq!(f("CESSNA", "208B", "AIR", Some(1), "TP", Some(8750.0)), ReadOnly);
        assert_eq!(f("GRUMMAN", "G-164B", "AIR", Some(1), "REC", Some(7020.0)), ReadOnly);
        assert_eq!(f("BOEING", "737", "AIR", Some(2), "TF", None), ReadOnly);
        assert_eq!(f("ROBINSON", "R44", "HELI", Some(1), "REC", Some(2400.0)), ReadOnly);
        assert_eq!(f("SCHWEIZER", "SGS 2-33A", "GLI", Some(0), "", None), ReadOnly);
        assert_eq!(f("PIPER", "PA-18", "AIR", None, "", None), ReadOnly);
        assert_eq!(f("PIPER", "PA-18", "AIR", Some(1), "", None), ReadOnly);
    }

    #[test]
    fn operations() {
        for p in ["091", "091K", "091F", "137", "133", "141", "103", "NUSN"] {
            assert_eq!(op(p), Op::Ga, "{p}");
        }
        for p in ["121", "135", "129", "125", "NUSC"] {
            assert_eq!(op(p), Op::Commercial, "{p}");
        }
        for p in ["PUBU", "ARMF"] {
            assert_eq!(op(p), Op::Public, "{p}");
        }
        for p in ["", "UNK", "107"] {
            assert_eq!(op(p), Op::Unknown, "{p}");
        }
        assert_eq!(report_url("ERA23LA191"), "https://web.ntsb.gov/investigations/?ntsbnumber=ERA23LA191");
    }

    #[test]
    fn texts_parse() {
        let t = Texts::parse("#fableflight-accident-text\t1\t2\nF\t0\tFuel exhaustion\nF\t1\tPersonnel issues-Pilot\nF\t2\tApproach Fuel exhaustion\ndefining\t2\t\npc\tThe pilot's inadequate fuel planning.\t\nfindings\t0:C 1:F|1:-\t\n").unwrap();
        let a = t.get(0);
        assert_eq!((a.cause, a.defining), ("The pilot's inadequate fuel planning.", "Approach Fuel exhaustion"));
        assert_eq!(a.findings, vec![vec![('C', "Fuel exhaustion"), ('F', "Personnel issues-Pilot")], vec![('-', "Personnel issues-Pilot")]]);
        let b = t.get(1);
        assert!(b.cause.is_empty() && b.defining.is_empty() && b.findings.is_empty());
        assert!(Texts::parse("#fableflight-accident-text\t1\t2\npc\tone\n").is_err());
    }

    /// The bundled data, checked against values read straight out of the
    /// NTSB's Access files (avall.mdb and Pre2008.mdb, November 2026) with mdb-export.
    #[test]
    fn the_bundled_database() {
        let db = Db::get();
        assert!(db.recs.len() > 90_000, "{} records", db.recs.len());
        assert_eq!(db.years.0, 1982);
        // In date order.
        assert!(db.recs.windows(2).all(|w| w[0].date <= w[1].date));
        // ERA23LA191 (avall.mdb): ev_date 04/10/23, ev_time 2159 (UTC), Danbury CT,
        // 41.380237 -73.455784, near DXR; CESSNA 152 N757YM, Part 091, SUBS;
        // highest injury MINR, no one killed; VMC, day; the probable cause below.
        let i = db.find("ERA23LA191").expect("ERA23LA191");
        let r = &db.recs[i as usize];
        assert_eq!((r.date, r.time, r.city, r.state, r.apt_rec), (20230410, Some(2159), "Danbury", "CT", "DXR"));
        assert!((r.lat - 41.3802).abs() < 1e-3 && (r.lon + 73.4558).abs() < 1e-3);
        assert_eq!((r.make, r.model, r.reg, r.far, r.damage, r.injury, r.fatal), ("CESSNA", "152", "N757YM", "091", "SUBS", Injury::Minor, 0));
        assert_eq!((r.wx, r.light, r.status, r.cause, r.fly), ("VMC", "DAYL", Status::Final, Cause::Fuel, Fly::Similar));
        let t = db.text(i);
        assert_eq!(t.cause, "The flight instructor’s inadequate preflight fuel planning and oversight of the preflight inspection, which resulted in a total loss of engine power due to fuel exhaustion.");
        assert_eq!(t.defining, "Approach Fuel exhaustion");
        assert!(!t.findings.is_empty());
        // SEA08LA057 (avall.mdb): a midair, two aircraft: PIPER PA 28-180 N8037W
        // and a Barnard/Stancil Glastar; 2230 UTC on 01/01/08, Sonoma CA; wind 080 at 10, visibility 10.
        let r = &db.recs[db.find("SEA08LA057").unwrap() as usize];
        assert_eq!((r.date, r.time, r.reg, r.model, r.n_aircraft, r.other_aircraft), (20080101, Some(2230), "N8037W", "PA 28-180", 2, "Barnard/Stancil Glastar"));
        assert_eq!((r.wind_dir, r.wind_kt, r.vis_sm, r.cause), ("80", Some(10.0), Some(10.0), Cause::Collision));
        assert_eq!(db.text(db.find("SEA08LA057").unwrap()).cause, "The departing pilot's inadequate visual lookout.");
        // LAX97FA143 (Pre2008.mdb): Cessna T210N N6172C, 0316 UTC on 04/03/97, Grand
        // Canyon AZ, two killed, destroyed, IMC, night (dark), ceiling broken at 6000 ft.
        let i = db.find("LAX97FA143").unwrap();
        let r = &db.recs[i as usize];
        assert_eq!((r.date, r.time, r.make, r.model, r.fatal, r.damage, r.wx, r.light), (19970403, Some(316), "Cessna", "T210N", 2, "DEST", "IMC", "NDRK"));
        assert_eq!((r.ceil_ft, r.ceil_cond, r.status), (Some(6000.0), "BKN", Status::Final));
        assert!(db.text(i).cause.starts_with("The pilot's failure to maintain aircraft control due to spatial disorientation"));
        // FTW88DRD18 (Pre2008.mdb): no probable cause text in the 1980s data, only the
        // codes: first occurrence IN FLIGHT COLLISION WITH OBJECT (220), a static wire.
        let i = db.find("FTW88DRD18").unwrap();
        let r = &db.recs[i as usize];
        assert_eq!((r.make, r.model, r.far, r.status, r.cause, r.op), ("GRUMMAN", "G-164A", "137", Status::Coded, Cause::Collision, Op::Ga));
        let t = db.text(i);
        assert!(t.cause.is_empty());
        assert!(t.defining.starts_with("IN FLIGHT COLLISION WITH OBJECT"));
        assert!(t.findings[0].iter().any(|(c, s)| *c == 'F' && s.contains("WIRE,STATIC")), "{:?}", t.findings);
        // The video table (assets/accident_videos.tsv) is read and joined to its records.
        assert!(db.videos.len() >= 200, "{} videos", db.videos.len());
        let i = db.find("ERA13FA088").unwrap();
        assert!(db.recs[i as usize].video.is_some());
        assert_eq!(db.videos_of(i)[0].channel, "Pilot Debrief");
        assert_eq!(db.filter(&Filter { video_only: true, ..Default::default() }).len(), db.recs.iter().filter(|r| r.video.is_some()).count());
        // Filtering all of it is quick enough to do every frame a slider moves.
        let t0 = std::time::Instant::now();
        let f = Filter { text: "cessna 172".into(), fatal_only: true, ..Default::default() };
        let hits = db.filter(&f);
        let all = db.filter(&Filter::default());
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(all.len(), db.recs.len());
        // The packed records filter as the full ones do.
        for f in [Filter { fatal_only: true, imc_only: true, ..Default::default() }, Filter { night_only: true, incidents: false, causes: Cause::Fuel.bit(), ..Default::default() }, Filter { from: 19950101, to: 19991231, ops: Op::Commercial.bit(), fly: Fly::ReadOnly.bit(), phases: PhaseGroup::Arrival.bit(), ..Default::default() }] {
            let full: Vec<u32> = db.recs.iter().enumerate().filter(|(_, r)| f.matches(r)).map(|(i, _)| i as u32).collect();
            assert_eq!(db.filter(&f), full, "{f:?}");
        }
        let odd: Vec<String> = hits.iter().map(|&i| &db.recs[i as usize]).filter(|r| r.fly != Fly::InType).map(|r| r.aircraft()).collect();
        // (a typo in the record, "K172R", stays a similar aircraft)
        assert!(hits.len() > 500 && odd.len() <= 1, "{} hits, not 172s: {odd:?}", hits.len());
        println!("two filters over {} records: {ms:.1} ms", db.recs.len());
        assert!(ms < 400.0, "two filters took {ms:.0} ms");
    }
}
