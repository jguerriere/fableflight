//! The accident globe: real NTSB investigations on the start screen's
//! globe, with filters down the side, a timeline along the bottom, a list
//! of what is in view, and the accident card.
//!
//! What is drawn comes from the record (see accidents.rs), and the card
//! keeps the two apart: "the record" is what the NTSB recorded and
//! concluded, quoted as it stands; anything the game adds (the category,
//! the operation group, an approximate position, what it can fly) is
//! labelled as ours.
//!
//! Tens of thousands of points are drawn with the UI painter: each frame
//! the filtered records are projected, those behind the planet or off the
//! screen dropped, and the rest gathered on a grid of screen cells. A cell
//! with one record is a pin; a cell with more is a bubble with the count,
//! in the colour of its commonest cause, and it falls apart into pins as
//! the globe is zoomed in. Clicking a bubble zooms in on it.
use crate::accidents::{self, Cause, Db, Filter, Fly, Op, PhaseGroup, Rec};
use crate::menu::{self, ACCENT, DIM, TEXT};
use crate::recon::{self, Src};
use egui::{vec2, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui};
use glam::{DVec3, Mat4};

/// Aircraft offered as one click under the search box: (label, what it searches for).
pub const COMMON: &[(&str, &str)] = &[
    ("Cessna 172", "cessna 172"),
    ("Cessna 182", "cessna 182"),
    ("Piper PA-28", "piper pa28"),
    ("Beech Bonanza", "beech 35"),
    ("Cirrus SR22", "cirrus sr22"),
    ("Robinson R44", "robinson r44"),
    ("Boeing", "boeing"),
];

/// What the accident screens ask the game to do, once the UI is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// back to the ordinary start screen
    Back,
    /// open a record's card (and look at it)
    Select(u32),
    /// turn the globe to a spot and height (degrees, metres)
    LookAt(f64, f64, f64),
    /// show the briefing for a record ("Fly this")
    Brief(u32),
    /// fly the reconstruction of a record (from the briefing, or again from the debrief)
    Fly(u32),
    /// the debrief: carry on flying, or back to the accident globe
    KeepFlying,
    ToGlobe,
}

/// A bubble of records drawn last frame: centre (physical pixels), radius, where it is on the globe.
#[derive(Clone, Copy)]
struct Bubble {
    x: f32,
    y: f32,
    r: f32,
    lat: f64,
    lon: f64,
}

#[derive(Default, Clone)]
struct Counts {
    cause: [usize; 12],
    op: [usize; 4],
    fly: [usize; 3],
}

pub struct Cases {
    /// the accident globe is showing (instead of the ordinary start screen)
    pub open: bool,
    pub filter: Filter,
    /// the extra filters are unfolded
    pub more: bool,
    /// the record whose card is open
    pub card: Option<u32>,
    /// the list row under the mouse (its pin is picked out)
    pub hover: Option<u32>,
    /// the filtered set and what it was filtered with
    set: Vec<u32>,
    set_key: Option<Filter>,
    /// how many each chip would show, and the timeline's bars (all years)
    counts: Counts,
    hist: Vec<u32>,
    hist_key: Option<Filter>,
    /// the filtered records on screen last frame, newest first
    pub in_view: Vec<u32>,
    /// pins and bubbles drawn last frame (physical pixels), for clicks
    pins: Vec<(u32, f32, f32)>,
    bubbles: Vec<Bubble>,
    /// the timeline handle being dragged: 0 the start, 1 the end
    drag: Option<u8>,
    /// the briefing showing, and its plan
    pub brief: Option<recon::Plan>,
}

impl Cases {
    pub fn new() -> Self {
        Cases { open: false, filter: Filter::default(), more: false, card: None, hover: None, set: Vec::new(), set_key: None, counts: Counts::default(), hist: Vec::new(), hist_key: None, in_view: Vec::new(), pins: Vec::new(), bubbles: Vec::new(), drag: None, brief: None }
    }

    /// The records the filter lets through (filtered again only when it changes).
    pub fn set(&mut self) -> &[u32] {
        if self.set_key.as_ref() != Some(&self.filter) {
            let db = Db::get();
            self.set = db.filter(&self.filter);
            // Each chip's count: what it would show with the rest of the filter as it is.
            let mut c = Counts::default();
            let all = |f: &Filter| db.filter(f);
            for &i in &all(&Filter { causes: u16::MAX, ..self.filter.clone() }) {
                c.cause[db.recs[i as usize].cause as usize] += 1;
            }
            for &i in &all(&Filter { ops: u8::MAX, ..self.filter.clone() }) {
                c.op[db.recs[i as usize].op as usize] += 1;
            }
            for &i in &all(&Filter { fly: u8::MAX, ..self.filter.clone() }) {
                c.fly[db.recs[i as usize].fly as usize] += 1;
            }
            self.counts = c;
            // (the years' bars do not change while only the years do)
            let nd = self.filter.without_dates();
            if self.hist_key.as_ref() != Some(&nd) {
                self.hist = db.histogram(&all(&nd));
                self.hist_key = Some(nd);
            }
            self.set_key = Some(self.filter.clone());
        }
        &self.set
    }

    /// Set the filter from a command-line spec, for scripted screenshots:
    /// comma-separated `text=…`, `cause=fuel+loc`, `op=ga+commercial`,
    /// `fly=type+similar`, `phase=arrival`, `from=1990`, `to=2010`, and the
    /// switches `fatal`, `imc`, `night`, `video`, `no-incidents`, `more`.
    pub fn apply_spec(&mut self, spec: &str) {
        let f = &mut self.filter;
        for part in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let (k, v) = part.split_once('=').unwrap_or((part, ""));
            let words: Vec<&str> = v.split('+').map(str::trim).collect();
            match k {
                "text" => f.text = v.to_string(),
                "cause" => f.causes = Cause::ALL.iter().filter(|c| words.iter().any(|w| format!("{c:?}").eq_ignore_ascii_case(w))).fold(0, |m, c| m | c.bit()),
                "op" => f.ops = Op::ALL.iter().filter(|o| words.iter().any(|w| format!("{o:?}").eq_ignore_ascii_case(w))).fold(0, |m, o| m | o.bit()),
                "fly" => f.fly = Fly::ALL.iter().filter(|x| words.iter().any(|w| format!("{x:?}").to_lowercase().contains(&w.to_lowercase()))).fold(0, |m, x| m | x.bit()),
                "phase" => f.phases = PhaseGroup::ALL.iter().filter(|x| words.iter().any(|w| format!("{x:?}").eq_ignore_ascii_case(w))).fold(0, |m, x| m | x.bit()),
                "from" => f.from = v.parse::<u32>().map(|y| y * 10000 + 101).unwrap_or(f.from),
                "to" => f.to = v.parse::<u32>().map(|y| y * 10000 + 1231).unwrap_or(f.to),
                "fatal" => f.fatal_only = true,
                "imc" => f.imc_only = true,
                "night" => f.night_only = true,
                "video" => f.video_only = true,
                "no-incidents" => f.incidents = false,
                "more" => self.more = true,
                other => eprintln!("unknown accident filter {other}"),
            }
        }
    }

    /// What a click on the globe (physical pixels) lands on: a pin opens its
    /// card, a bubble is zoomed into.
    pub fn click(&self, x: f32, y: f32, alt: f64) -> Option<Act> {
        if let Some(p) = self.pins.iter().map(|&(i, px, py)| (i, (px - x).hypot(py - y))).filter(|p| p.1 < 11.0).min_by(|a, b| a.1.total_cmp(&b.1)) {
            return Some(Act::Select(p.0));
        }
        self.bubbles.iter().find(|b| (b.x - x).hypot(b.y - y) < b.r + 3.0).map(|b| Act::LookAt(b.lat, b.lon, (alt * 0.3).max(4_000.0)))
    }

    /// The pin nearest a screen point (physical pixels) within `r`, for the gamepad's crosshair.
    pub fn pin_near(&self, x: f32, y: f32, r: f32) -> Option<u32> {
        self.pins.iter().map(|&(i, px, py)| (i, (px - x).hypot(py - y))).filter(|p| p.1 < r).min_by(|a, b| a.1.total_cmp(&b.1)).map(|p| p.0)
    }

    /// Draw the filtered records on the globe. `vp` and `cam` are the
    /// globe camera's; `w`, `h` the screen in physical pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_globe(&mut self, p: &egui::Painter, vp: Mat4, cam: DVec3, w: f32, h: f32, ppp: f32, alt: f64, time: f64) {
        let db = Db::get();
        self.set();
        let t0 = std::time::Instant::now();
        let camf = cam.as_vec3();
        let camn = camf.normalize();
        // A record is on the near side when the camera is above its horizon.
        let horizon = (crate::geo::R / cam.length()) as f32;
        let project = |xyz: [f32; 3]| -> Option<Pos2> {
            let n = glam::Vec3::from(xyz);
            if n.dot(camn) < horizon + 0.002 {
                return None;
            }
            let c = vp * (n * crate::geo::R as f32 - camf).extend(1.0);
            if c.w <= 0.0 {
                return None;
            }
            let (x, y) = ((c.x / c.w * 0.5 + 0.5) * w, (0.5 - c.y / c.w * 0.5) * h);
            (x > -20.0 && y > -20.0 && x < w + 20.0 && y < h + 20.0).then(|| Pos2::new(x, y))
        };
        // Gather what is on screen into cells, finer as the globe comes closer.
        let cell = ppp * if alt > 3.0e6 { 34.0 } else if alt > 3.0e5 { 26.0 } else { 16.0 };
        struct Cell {
            n: usize,
            sx: f32,
            sy: f32,
            xyz: glam::Vec3,
            by: [u32; 12],
            first: u32,
            video: bool,
        }
        let mut cells: Vec<Cell> = Vec::new();
        // Which cell each screen cell is (a flat grid over the screen and a margin round it).
        let (gx, gy) = (((w + 40.0) / cell).ceil() as usize + 1, ((h + 40.0) / cell).ceil() as usize + 1);
        let mut at = vec![u32::MAX; gx * gy];
        self.in_view.clear();
        for &i in self.set.iter().rev() {
            let r = &db.pts[i as usize];
            let Some(s) = project(r.xyz) else { continue };
            self.in_view.push(i);
            let key = (((s.y + 20.0) / cell) as usize).min(gy - 1) * gx + (((s.x + 20.0) / cell) as usize).min(gx - 1);
            if at[key] == u32::MAX {
                at[key] = cells.len() as u32;
                cells.push(Cell { n: 0, sx: 0.0, sy: 0.0, xyz: glam::Vec3::ZERO, by: [0; 12], first: i, video: false });
            }
            let c = &mut cells[at[key] as usize];
            c.n += 1;
            c.sx += s.x;
            c.sy += s.y;
            c.xyz += glam::Vec3::from(r.xyz);
            c.by[r.cause as usize] += 1;
            c.video |= r.video;
        }
        self.pins.clear();
        self.bubbles.clear();
        let col = |c: Cause, a: u8| {
            let [r, g, b] = c.colour();
            Color32::from_rgba_unmultiplied(r, g, b, a)
        };
        let to_ui = |x: f32, y: f32| Pos2::new(x / ppp, y / ppp);
        let mut big: Vec<&Cell> = cells.iter().filter(|c| c.n > 1).collect();
        big.sort_by_key(|c| c.n);
        for c in big {
            let (x, y) = (c.sx / c.n as f32, c.sy / c.n as f32);
            let top = (0..12).max_by_key(|&k| c.by[k]).unwrap_or(10);
            let rad = (5.0 + 2.6 * (c.n as f32).log2()).min(cell / ppp * 0.55);
            let centre = to_ui(x, y);
            p.circle_filled(centre, rad, col(Cause::ALL[top], 150));
            p.circle_stroke(centre, rad, Stroke::new(1.2, col(Cause::ALL[top], 235)));
            if c.video {
                p.circle_stroke(centre, rad + 2.5, Stroke::new(1.0, Color32::from_white_alpha(200)));
            }
            let label = if c.n >= 10_000 { format!("{}k", c.n / 1000) } else { c.n.to_string() };
            p.text(centre, Align2::CENTER_CENTER, label, FontId::proportional(if c.n >= 1000 { 10.5 } else { 11.0 }), Color32::from_rgb(12, 14, 18));
            let n = c.xyz.normalize();
            self.bubbles.push(Bubble { x, y, r: rad * ppp, lat: n.z.asin().to_degrees() as f64, lon: n.y.atan2(n.x).to_degrees() as f64 });
        }
        for c in cells.iter().filter(|c| c.n == 1) {
            let r = &db.recs[c.first as usize];
            let centre = to_ui(c.sx, c.sy);
            self.pins.push((c.first, c.sx, c.sy));
            pin(p, centre, r, 1.0);
        }
        log::debug!("accident globe: {} filtered, {} on screen, {} bubbles, {} pins in {:.2} ms", self.set.len(), self.in_view.len(), self.bubbles.len(), self.pins.len(), t0.elapsed().as_secs_f64() * 1000.0);
        // The record under the mouse in the list, and the one whose card is open.
        let pulse = 1.0 + 0.25 * (time * 3.0).sin() as f32;
        for (i, ring) in [(self.hover, 13.0), (self.card, 11.0 * pulse)] {
            let Some(i) = i else { continue };
            let r = &db.recs[i as usize];
            if let Some(s) = r.has_pos().then(|| project(r.xyz)).flatten() {
                let c = to_ui(s.x, s.y);
                p.circle_stroke(c, ring, Stroke::new(3.0, Color32::from_black_alpha(140)));
                p.circle_stroke(c, ring, Stroke::new(1.8, ACCENT));
                pin(p, c, r, 1.3);
            }
        }
    }

    /// The panels: filters on the left, the list or the card on the right,
    /// the timeline along the bottom. Returns what was asked for.
    pub fn panels(&mut self, ctx: &egui::Context) -> Option<Act> {
        let mut act = None;
        let screen = ctx.content_rect();
        let narrow = screen.width() < 1200.0;
        let (lw, rw) = if narrow { (262.0, 300.0) } else { (300.0, 360.0) };
        let tl_h = 86.0;
        let max_h = screen.height() - tl_h - 54.0;
        self.set();
        let db = Db::get();
        // ---- filters
        egui::Area::new(egui::Id::unique("cases_filters")).anchor(Align2::LEFT_TOP, [14.0, 14.0]).show(ctx, |ui| {
            menu::panel().inner_margin(14.0).show(ui, |ui| {
                ui.set_width(lw);
                egui::ScrollArea::vertical().id_salt("cases_filters_scroll").max_height(max_h).min_scrolled_height(max_h).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("REAL ACCIDENTS").size(20.0).strong().color(Color32::WHITE));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(RichText::new("× Back").size(12.5)).on_hover_text("Back to the start screen (Esc)").clicked() {
                                act = Some(Act::Back);
                            }
                        });
                    });
                    ui.label(RichText::new("NTSB investigations, 1982 to today").size(12.5).color(ACCENT));
                    ui.add_space(4.0);
                    menu::heading(ui, "AIRCRAFT");
                    ui.add(egui::TextEdit::singleline(&mut self.filter.text).desired_width(lw - 6.0).hint_text("Make and model, N-number or NTSB no.").margin(vec2(6.0, 4.0)));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                        for (label, q) in COMMON {
                            let on = self.filter.text.trim().eq_ignore_ascii_case(q);
                            if ui.add(egui::Button::new(RichText::new(*label).size(11.5)).selected(on)).clicked() {
                                self.filter.text = if on { String::new() } else { q.to_string() };
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        menu::heading(ui, "CAUSE");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("none").clicked() {
                                self.filter.causes = 0;
                            }
                            if ui.small_button("all").clicked() {
                                self.filter.causes = u16::MAX;
                            }
                        });
                    });
                    // The legend is the filter: a colour per category, its count, click to show or hide.
                    for c in Cause::ALL {
                        let on = self.filter.causes & c.bit() != 0;
                        let n = self.counts.cause[c as usize];
                        if legend_row(ui, c, on, n).on_hover_text(c.name()).clicked() {
                            self.filter.causes ^= c.bit();
                        }
                    }
                    ui.label(RichText::new("Categories are ours, from the NTSB's coded occurrences.").size(10.5).color(DIM));
                    ui.add_space(4.0);
                    menu::heading(ui, "OPERATION");
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                        for o in Op::ALL {
                            let on = self.filter.ops & o.bit() != 0;
                            let t = format!("{} {}", o.name(), thousands(self.counts.op[o as usize]));
                            if ui.add(egui::Button::new(RichText::new(t).size(11.5)).selected(on)).on_hover_text(op_hint(o)).clicked() {
                                self.filter.ops ^= o.bit();
                            }
                        }
                    });
                    menu::heading(ui, "WHAT YOU CAN FLY");
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                        for (f, label) in [(Fly::InType, "In type (172)"), (Fly::Similar, "Similar aircraft"), (Fly::ReadOnly, "Read only")] {
                            let on = self.filter.fly & f.bit() != 0;
                            let t = format!("{label} {}", thousands(self.counts.fly[f as usize]));
                            if ui.add(egui::Button::new(RichText::new(t).size(11.5)).selected(on)).on_hover_text(f.name()).clicked() {
                                self.filter.fly ^= f.bit();
                            }
                        }
                    });
                    ui.add_space(2.0);
                    let more = egui::CollapsingHeader::new(RichText::new("More filters").size(12.5).color(TEXT)).id_salt("cases_more").open(Some(self.more)).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                            for (on, label) in [(&mut self.filter.imc_only, "IMC only"), (&mut self.filter.night_only, "Night only"), (&mut self.filter.fatal_only, "Fatal only"), (&mut self.filter.video_only, "With a video debrief")] {
                                if ui.add(egui::Button::new(RichText::new(label).size(11.5)).selected(*on)).clicked() {
                                    *on = !*on;
                                }
                            }
                        });
                        ui.label(RichText::new("Phase of flight").size(11.5).color(DIM));
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                            for g in PhaseGroup::ALL {
                                let on = self.filter.phases & g.bit() != 0;
                                if ui.add(egui::Button::new(RichText::new(g.name()).size(11.5)).selected(on)).clicked() {
                                    self.filter.phases ^= g.bit();
                                }
                            }
                        });
                        ui.checkbox(&mut self.filter.incidents, RichText::new("Include incidents").size(12.0));
                    });
                    if more.header_response.clicked() {
                        self.more = !self.more;
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new(format!("{} of {} records shown · {} in view", thousands(self.set.len()), thousands(db.recs.len()), thousands(self.in_view.len()))).size(12.0).color(TEXT));
                    if self.filter != Filter::default() && ui.small_button("Clear all filters").clicked() {
                        self.filter = Filter::default();
                    }
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new("The data is the NTSB's, so it mostly covers the United States (and foreign accidents the NTSB assisted). A pin with a hollow centre is at an approximate position: the record had no coordinates, so its airport or city is used.").size(10.5).color(DIM)).wrap());
                    padui::follow_focus(ui);
                });
            });
        });
        // ---- the list, or the card
        egui::Area::new(egui::Id::unique("cases_right")).anchor(Align2::RIGHT_TOP, [-14.0, 14.0]).show(ctx, |ui| {
            menu::panel().inner_margin(14.0).show(ui, |ui| {
                ui.set_width(rw);
                if let Some(i) = self.card {
                    if let Some(a) = card(ui, i, max_h) {
                        act = Some(a);
                    }
                    return;
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new("IN VIEW").size(11.5).strong().color(ACCENT));
                    ui.label(RichText::new(format!("{} records, newest first", thousands(self.in_view.len()))).size(11.5).color(DIM));
                });
                if self.in_view.is_empty() {
                    ui.label(RichText::new("Nothing here with these filters. Turn or zoom out the globe, or widen the filters.").size(12.5).color(DIM));
                }
                let mut hover = None;
                egui::ScrollArea::vertical().id_salt("cases_list").max_height(max_h - 30.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.set_width(rw);
                    for &i in self.in_view.iter().take(300) {
                        let r = &db.recs[i as usize];
                        let resp = list_row(ui, r, rw);
                        if resp.hovered() {
                            hover = Some(i);
                        }
                        if resp.clicked() {
                            act = Some(Act::Select(i));
                        }
                    }
                    if self.in_view.len() > 300 {
                        ui.label(RichText::new(format!("…and {} more: zoom in or filter to see them.", thousands(self.in_view.len() - 300))).size(11.5).color(DIM));
                    }
                });
                self.hover = hover;
            });
        });
        if let Some(plan) = &self.brief {
            if let Some(a) = briefing(ctx, plan) {
                act = Some(a);
            }
        }
        // ---- the timeline
        let tw = (screen.width() - 28.0).min(1400.0);
        egui::Area::new(egui::Id::unique("cases_timeline")).anchor(Align2::CENTER_BOTTOM, [0.0, -30.0]).show(ctx, |ui| {
            menu::panel().inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(tw - 24.0);
                self.timeline(ui, tw - 24.0, tl_h - 22.0);
            });
        });
        act
    }

    /// Year bars of the filtered set (all years), under a two-handled range.
    fn timeline(&mut self, ui: &mut Ui, width: f32, height: f32) {
        let db = Db::get();
        let (y0, y1) = db.years;
        let n = (y1 - y0 + 1) as f32;
        let (from, to) = ((self.filter.from / 10000).clamp(y0 as u32, y1 as u32) as f32, (self.filter.to / 10000).clamp(y0 as u32, y1 as u32) as f32);
        let label_w = 150.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
        let bars = Rect::from_min_max(rect.min + vec2(label_w, 0.0), rect.max - vec2(0.0, 14.0));
        let x_of = |y: f32| bars.left() + (y - y0 as f32) / n * bars.width();
        let year_at = |x: f32| ((x - bars.left()) / bars.width() * n + y0 as f32 - 0.5).round().clamp(y0 as f32, y1 as f32);
        let p = ui.painter_at(rect);
        let max = self.hist.iter().copied().max().unwrap_or(1).max(1) as f32;
        let bw = bars.width() / n;
        for (k, &c) in self.hist.iter().enumerate() {
            let y = y0 as f32 + k as f32;
            let hgt = (c as f32 / max).sqrt() * bars.height();
            let inside = y >= from && y <= to;
            let r = Rect::from_min_max(Pos2::new(x_of(y) + bw * 0.12, bars.bottom() - hgt.max(if c > 0 { 1.5 } else { 0.0 })), Pos2::new(x_of(y) + bw * 0.88, bars.bottom()));
            p.rect_filled(r, 1.0, if inside { ACCENT.gamma_multiply(0.85) } else { Color32::from_white_alpha(40) });
            if (y as u16).is_multiple_of(5) || y as u16 == y0 {
                p.text(Pos2::new(x_of(y) + bw * 0.5, bars.bottom() + 7.0), Align2::CENTER_CENTER, format!("{}", y as u16), FontId::proportional(10.0), DIM);
            }
        }
        // The handles: at the start of the first year and the end of the last.
        let hx = [x_of(from), x_of(to + 1.0)];
        for (k, x) in hx.iter().enumerate() {
            let hot = self.drag == Some(k as u8);
            p.line_segment([Pos2::new(*x, bars.top() - 2.0), Pos2::new(*x, bars.bottom() + 2.0)], Stroke::new(if hot { 3.0 } else { 2.0 }, Color32::WHITE));
            p.rect_filled(Rect::from_center_size(Pos2::new(*x, bars.top() + 6.0), vec2(9.0, 14.0)), 3.0, if hot { ACCENT } else { Color32::WHITE });
        }
        p.rect_filled(Rect::from_min_max(Pos2::new(hx[0], bars.top()), Pos2::new(hx[1], bars.bottom())), 0.0, ACCENT.gamma_multiply(0.06));
        let shown = self.set.len();
        p.text(rect.left_top() + vec2(0.0, 6.0), Align2::LEFT_TOP, "TIMELINE", FontId::proportional(11.0), ACCENT);
        p.text(rect.left_top() + vec2(0.0, 22.0), Align2::LEFT_TOP, format!("{:.0} – {:.0}", from, to), FontId::proportional(17.0), Color32::WHITE);
        p.text(rect.left_top() + vec2(0.0, 44.0), Align2::LEFT_TOP, format!("{} records", thousands(shown)), FontId::proportional(12.0), DIM);
        // Dragging the nearer handle; a click puts the nearer handle on that year.
        if let Some(pos) = resp.interact_pointer_pos() {
            if resp.drag_started() || resp.clicked() {
                self.drag = Some(if (pos.x - hx[0]).abs() <= (pos.x - hx[1]).abs() { 0 } else { 1 });
            }
            if resp.dragged() || resp.clicked() {
                if let Some(k) = self.drag {
                    let y = year_at(if k == 0 { pos.x + bw * 0.5 } else { pos.x - bw * 0.5 }) as u32;
                    if k == 0 {
                        self.filter.from = y.min(to as u32) * 10000 + 101;
                    } else {
                        self.filter.to = y.max(from as u32) * 10000 + 1231;
                    }
                }
            }
        }
        if resp.double_clicked() {
            (self.filter.from, self.filter.to) = (0, 99_999_999);
        }
        if resp.drag_stopped() || resp.clicked() {
            self.drag = None;
        }
        resp.on_hover_text("Drag the handles to choose the years; double-click for all of them.");
    }
}

/// A record's pin: a dot in its cause's colour; hollow where its position
/// is approximate; a white ring round it when there is a video debrief.
fn pin(p: &egui::Painter, c: Pos2, r: &Rec, scale: f32) {
    let [cr, cg, cb] = r.cause.colour();
    let col = Color32::from_rgb(cr, cg, cb);
    let rad = 4.2 * scale;
    p.circle_filled(c, rad + 1.2, Color32::from_black_alpha(170));
    if r.pos.approximate() {
        p.circle_stroke(c, rad - 0.6, Stroke::new(2.0, col));
    } else {
        p.circle_filled(c, rad, col);
    }
    if r.video.is_some() {
        p.circle_stroke(c, rad + 3.0, Stroke::new(1.6, Color32::WHITE));
    }
}

fn op_hint(o: Op) -> &'static str {
    match o {
        Op::Ga => "Part 91 (with 91F, 91K), 103, 105, 133, 137, 141, and non-US non-commercial",
        Op::Commercial => "Parts 121, 125, 127, 129, 135, and non-US commercial",
        Op::Public => "Public use and armed forces",
        Op::Unknown => "No FAR part in the record",
    }
}

/// "12,345"
pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (k, ch) in s.chars().enumerate() {
        if k > 0 && (s.len() - k).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// One line of the legend: the colour, the name, the count; dimmed when hidden.
fn legend_row(ui: &mut Ui, c: Cause, on: bool, n: usize) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 18.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 4.0, Color32::from_white_alpha(10));
    }
    let [r, g, b] = c.colour();
    let col = Color32::from_rgb(r, g, b);
    let dot = rect.left_center() + vec2(8.0, 0.0);
    if on {
        p.circle_filled(dot, 5.0, col);
    } else {
        p.circle_stroke(dot, 4.5, Stroke::new(1.2, col.gamma_multiply(0.6)));
    }
    let tc = if on { TEXT } else { DIM.gamma_multiply(0.8) };
    p.text(rect.left_center() + vec2(20.0, 0.0), Align2::LEFT_CENTER, c.short(), FontId::proportional(12.5), tc);
    p.text(rect.right_center() - vec2(4.0, 0.0), Align2::RIGHT_CENTER, thousands(n), FontId::monospace(11.5), tc);
    resp
}

/// One record in the list: the colour, date, place, aircraft, the toll.
fn list_row(ui: &mut Ui, r: &Rec, w: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(w - 10.0, 36.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 5.0, Color32::from_white_alpha(14));
    }
    let [cr, cg, cb] = r.cause.colour();
    p.circle_filled(rect.left_top() + vec2(7.0, 11.0), 4.5, Color32::from_rgb(cr, cg, cb));
    let x = rect.left() + 18.0;
    let place: String = r.place().chars().take(30).collect();
    p.text(Pos2::new(x, rect.top() + 3.0), Align2::LEFT_TOP, format!("{}  {}", r.date_str(), place), FontId::proportional(12.5), Color32::WHITE);
    let ac: String = r.aircraft().chars().take(if r.video.is_some() { 22 } else { 30 }).collect();
    p.text(Pos2::new(x, rect.top() + 19.0), Align2::LEFT_TOP, format!("{ac}  ·  {}", r.cause.short()), FontId::proportional(11.0), DIM);
    let toll = if r.fatal > 0 { format!("{} killed", r.fatal) } else { r.injury.name().to_string() };
    let tc = if r.fatal() { Color32::from_rgb(255, 120, 100) } else { DIM };
    p.text(Pos2::new(rect.right() - 2.0, rect.top() + 3.0), Align2::RIGHT_TOP, toll, FontId::proportional(11.0), tc);
    if r.video.is_some() {
        p.text(Pos2::new(rect.right() - 2.0, rect.top() + 19.0), Align2::RIGHT_TOP, "▶ video", FontId::proportional(10.5), Color32::WHITE);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A field of the record: name, value (wrapped).
fn field(ui: &mut Ui, k: &str, v: impl Into<String>) {
    ui.label(RichText::new(k).size(12.0).color(DIM));
    ui.add(egui::Label::new(RichText::new(v.into()).size(12.5).color(TEXT)).wrap());
    ui.end_row();
}

/// The conditions as the record has them, line by line ("not recorded" where it has nothing).
pub fn conditions(r: &Rec) -> Vec<(&'static str, String)> {
    let nr = || "not recorded".to_string();
    let wind = match (r.wind_dir, r.wind_kt) {
        (_, Some(k)) if k == 0.0 => "calm".to_string(),
        ("VRB", Some(k)) => format!("variable at {k:.0} kt"),
        ("VRB", None) => "variable".to_string(),
        (d, Some(k)) if !d.is_empty() => format!("{:03}° at {k:.0} kt", d.parse::<u32>().unwrap_or(0)),
        ("", Some(k)) => format!("{k:.0} kt, direction not recorded"),
        (d, None) if !d.is_empty() => format!("from {:03}°, speed not recorded", d.parse::<u32>().unwrap_or(0)),
        _ => nr(),
    } + &r.gust_kt.map(|g| format!(", gusting {g:.0} kt")).unwrap_or_default();
    let cover = |c: &str| match c {
        "BKN" => "Broken",
        "OVC" => "Overcast",
        "VV" => "Sky obscured (vertical visibility)",
        "OBSC" => "Obscured",
        "FEW" => "Few",
        "SCAT" => "Scattered",
        "BKNT" => "Thin broken",
        "OVCT" => "Thin overcast",
        "POBS" => "Partly obscured",
        "CLER" => "Clear",
        "NONE" => "None",
        _ => "",
    };
    let ceiling = match (r.ceil_ft, cover(r.ceil_cond)) {
        (Some(h), c) => format!("{} at {} ft above the ground", if c.is_empty() { "Ceiling" } else { c }, thousands(h as usize)),
        (None, "None") => "no ceiling".into(),
        (None, c) if !c.is_empty() => c.to_string(),
        _ => nr(),
    };
    let sky = match (r.sky_ft, cover(r.sky_cond)) {
        (Some(h), c) => format!("{} at {} ft", if c.is_empty() { "Cloud" } else { c }, thousands(h as usize)),
        (None, c) if !c.is_empty() => c.to_string(),
        _ => nr(),
    };
    let c_of = |f: f32| (f - 32.0) * 5.0 / 9.0;
    let temp = match (r.temp_f, r.dew_f) {
        (Some(t), Some(d)) => format!("{t:.0} °F ({:.0} °C), dew point {d:.0} °F ({:.0} °C)", c_of(t), c_of(d)),
        (Some(t), None) => format!("{t:.0} °F ({:.0} °C)", c_of(t)),
        _ => nr(),
    };
    let station = if r.wx_station.is_empty() {
        nr()
    } else {
        let mut s = r.wx_station.to_string();
        if let Some(d) = r.wx_dist {
            s += &format!(", {d:.0} nm away");
        }
        if !r.wx_time.is_empty() {
            s += &format!(", observed at {}", r.wx_time);
        }
        s
    };
    vec![
        ("Conditions", match r.wx { "VMC" => "VMC (visual)".into(), "IMC" => "IMC (instrument)".into(), _ => nr() }),
        ("Light", r.light_name().to_string()),
        ("Wind", wind),
        ("Visibility", r.vis_sm.map(|v| format!("{} statute miles", if v < 1.0 { format!("{v:.2}").trim_end_matches('0').to_string() } else { format!("{v:.0}") })).unwrap_or_else(nr)),
        ("Ceiling", ceiling),
        ("Other cloud", sky),
        ("Temperature", temp),
        ("Altimeter", r.altim.map(|a| format!("{a:.2} inHg")).unwrap_or_else(nr)),
        ("Observed at", station),
    ]
}

/// What the game can do with a record, in a sentence.
pub fn fly_note(r: &Rec) -> &'static str {
    match r.fly {
        Fly::InType => "Flyable in type: the game's aircraft is a Cessna 172RG, of the same family as the accident aircraft.",
        Fly::Similar => "Flyable in a similar aircraft: flown here in a Cessna 172RG, not the accident aircraft.",
        Fly::ReadOnly => "Read only: the game flies only a Cessna 172RG, and this aircraft is not a light single-engine piston aeroplane.",
    }
}

/// The accident card. Returns what was asked for (`Back` closes the card).
pub fn card(ui: &mut Ui, i: u32, max_h: f32) -> Option<Act> {
    let db = Db::get();
    let r = &db.recs[i as usize];
    let mut act = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new(r.date_str()).size(18.0).strong().color(Color32::WHITE));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(RichText::new("×").size(13.0)).on_hover_text("Close the card (Esc)").clicked() {
                act = Some(Act::Back);
            }
        });
    });
    ui.label(RichText::new(r.place()).size(14.0).color(ACCENT));
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(format!("NTSB {}", r.ntsb)).monospace().size(13.0).color(Color32::WHITE));
        if ui.small_button("copy").on_hover_text("Copy the case number").clicked() {
            ui.ctx().copy_text(r.ntsb.to_string());
        }
        ui.label(RichText::new(if r.incident { "Incident" } else { "Accident" }).size(12.0).color(DIM));
    });
    let t = db.text(i);
    egui::ScrollArea::vertical().id_salt(("card", i)).max_height((max_h - 235.0 - 40.0 * db.videos_of(i).len() as f32).max(100.0)).show(ui, |ui| {
        // ---- the record
        egui::Frame::new().fill(Color32::from_rgb(236, 232, 222)).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let ink = Color32::from_rgb(28, 26, 22);
            ui.label(RichText::new("PROBABLE CAUSE · NTSB, VERBATIM").size(10.5).strong().color(Color32::from_rgb(120, 70, 20)));
            if !t.cause.is_empty() {
                ui.add(egui::Label::new(RichText::new(format!("“{}”", t.cause)).size(13.0).color(ink)).wrap());
            } else if r.named {
                ui.add(egui::Label::new(RichText::new("The probable cause in this record appears to name a person, so the game does not show it. It is in the NTSB report.").size(12.5).italics().color(ink)).wrap());
            } else {
                ui.add(egui::Label::new(RichText::new(r.status.no_cause()).size(12.5).italics().color(ink)).wrap());
            }
            ui.label(RichText::new(r.status.name()).size(11.0).color(Color32::from_rgb(90, 84, 74)));
        });
        ui.add_space(6.0);
        menu::heading(ui, "THE RECORD");
        egui::Grid::new(("card_rec", i)).num_columns(2).spacing([10.0, 3.0]).min_col_width(78.0).show(ui, |ui| {
            field(ui, "When", format!("{}, {}", r.date_str(), r.time_str()));
            field(ui, "Where", r.place());
            if !r.apt_rec.is_empty() || !r.apt_name.is_empty() {
                let mut a = format!("{} {}", r.apt_rec, r.apt_name).trim().to_string();
                if let Some(d) = r.apt_dist {
                    a += &format!(", {d:.1} mi away");
                }
                field(ui, "Airport", a);
            }
            field(ui, "Aircraft", r.aircraft());
            field(ui, "Type", format!("{}, {}{}{}", r.category_name(), r.engines_name(), r.weight.map(|w| format!(", {} lb max", thousands(w as usize))).unwrap_or_default(), if r.homebuilt { ", amateur-built" } else { "" }));
            field(ui, "Registration", if r.reg.is_empty() { "not recorded" } else { r.reg });
            if r.n_aircraft > 1 {
                field(ui, "Also involved", if r.other_aircraft.is_empty() { format!("{} other aircraft", r.n_aircraft - 1) } else { r.other_aircraft.to_string() });
            }
            field(ui, "Operation", accidents::far_name(r.far));
            let mut inj = format!("{} fatal, {} serious, {} minor, {} uninjured", r.fatal, r.serious, r.minor, r.uninjured);
            if r.ground_fatal > 0 {
                inj += &format!("; {} killed on the ground", r.ground_fatal);
            }
            field(ui, "Injuries", format!("{} · {inj}", r.injury.name()));
            field(ui, "Damage", r.damage_name());
            if !t.defining.is_empty() {
                field(ui, "Defining event", t.defining);
            }
        });
        ui.add_space(4.0);
        menu::heading(ui, "CONDITIONS AS RECORDED");
        egui::Grid::new(("card_wx", i)).num_columns(2).spacing([10.0, 3.0]).min_col_width(78.0).show(ui, |ui| {
            for (k, v) in conditions(r) {
                field(ui, k, v);
            }
        });
        if !t.findings.is_empty() {
            ui.add_space(4.0);
            let n: usize = t.findings.iter().map(|f| f.iter().filter(|x| x.0 != 'O').count()).sum();
            egui::CollapsingHeader::new(RichText::new(format!("Findings as the NTSB coded them ({n})")).size(12.5).color(TEXT)).id_salt(("card_find", i)).show(ui, |ui| {
                findings(ui, &t.findings);
            });
        }
        ui.add_space(6.0);
        // ---- ours
        egui::Frame::new().fill(Color32::from_white_alpha(8)).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("THE GAME'S NOTES (NOT PART OF THE RECORD)").size(10.5).strong().color(DIM));
            let [cr, cg, cb] = r.cause.colour();
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("●").color(Color32::from_rgb(cr, cg, cb)));
                ui.label(RichText::new(format!("Category: {}, from the NTSB's codes", r.cause.name())).size(11.5).color(TEXT));
            });
            ui.add(egui::Label::new(RichText::new(format!("Operation group: {}. {}", r.op.name(), r.pos.note())).size(11.5).color(TEXT)).wrap());
            ui.add(egui::Label::new(RichText::new(fly_note(r)).size(11.5).color(if r.fly == Fly::ReadOnly { DIM } else { ACCENT })).wrap());
        });
    });
    ui.add_space(6.0);
    let flyable = r.fly != Fly::ReadOnly && r.has_pos();
    let fly = menu::wide_button(ui, "Fly this", padui::Hint::of("", "A"), true, flyable).on_disabled_hover_text(if r.has_pos() { "Read only: the game cannot fly this kind of aircraft" } else { "The record has no position to fly to" });
    if fly.clicked() {
        act = Some(Act::Brief(i));
    }
    video_buttons(ui, i);
    if menu::wide_button(ui, "Read the NTSB report", padui::Hint::Text("opens the browser"), false, true).on_hover_text(accidents::report_url(r.ntsb)).clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(accidents::report_url(r.ntsb)));
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.label(RichText::new(format!("If the page does not show the case, search NTSB {} in", r.ntsb)).size(10.5).color(DIM));
        ui.hyperlink_to(RichText::new("CAROL").size(10.5), accidents::CAROL);
    });
    act
}

/// "Watch the debrief — <channel>" for each video matched to the record
/// (assets/accident_videos.tsv): it opens YouTube in the browser. Only the
/// channel is named here; the game shows nothing of the video itself.
fn video_buttons(ui: &mut Ui, i: u32) {
    for v in Db::get().videos_of(i) {
        if menu::wide_button(ui, &format!("Watch the debrief — {}", v.channel), padui::Hint::Text("YouTube"), false, true).on_hover_text(v.url()).clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(v.url()));
        }
    }
}

/// The findings, aircraft by aircraft: C cause, F factor; before 2008 under
/// each occurrence's heading.
pub fn findings(ui: &mut Ui, f: &[Vec<(char, &str)>]) {
    for (k, ac) in f.iter().enumerate() {
        if f.len() > 1 {
            ui.label(RichText::new(format!("Aircraft {}", k + 1)).size(11.5).strong().color(TEXT));
        }
        for (flag, s) in ac {
            match flag {
                'O' => {
                    ui.add(egui::Label::new(RichText::new(*s).size(11.5).strong().color(TEXT)).wrap());
                }
                _ => {
                    let tag = match flag {
                        'C' => "cause",
                        'F' => "factor",
                        _ => "",
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if !tag.is_empty() {
                            ui.label(RichText::new(tag).size(10.5).strong().color(if *flag == 'C' { Color32::from_rgb(255, 140, 110) } else { ACCENT }));
                        }
                        ui.add(egui::Label::new(RichText::new(*s).size(11.5).color(DIM)).wrap());
                    });
                }
            }
        }
    }
}

use crate::padui;

/// A briefing or debrief line in the two looks: the record's on paper, the game's on glass.
fn paper(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    egui::Frame::new().fill(Color32::from_rgb(236, 232, 222)).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(title).size(10.5).strong().color(Color32::from_rgb(120, 70, 20)));
        body(ui);
    });
}
const INK: Color32 = Color32::from_rgb(28, 26, 22);

fn glass(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    egui::Frame::new().fill(Color32::from_white_alpha(8)).stroke(Stroke::new(1.0, Color32::from_white_alpha(16))).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(title).size(10.5).strong().color(ACCENT));
        body(ui);
    });
}

/// The briefing before a reconstruction: what happened, from the record
/// only, then how the game sets it up, line by line with where each setting
/// came from, and what it cannot reproduce.
pub fn briefing(ctx: &egui::Context, plan: &recon::Plan) -> Option<Act> {
    let db = Db::get();
    let r = &db.recs[plan.idx as usize];
    let mut act = None;
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("brief_dim")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        ui.allocate_response(screen.size(), Sense::click());
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(150));
    });
    let w = (screen.width() - 60.0).min(640.0);
    egui::Area::new(egui::Id::unique("brief")).order(egui::Order::Foreground).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        menu::panel().inner_margin(16.0).show(ui, |ui| {
            ui.set_width(w);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("BRIEFING").size(11.5).strong().color(ACCENT));
                    ui.label(RichText::new(format!("{} · {}", r.aircraft(), r.place())).size(19.0).strong().color(Color32::WHITE));
                    ui.label(RichText::new(format!("{}, {} · NTSB {}", r.date_str(), r.time_str(), r.ntsb)).size(12.5).color(DIM));
                });
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical().id_salt("brief_scroll").max_height((screen.height() - 230.0).max(150.0)).show(ui, |ui| {
                paper(ui, "WHAT HAPPENED · FROM THE NTSB RECORD", |ui| {
                    let mut s = format!("On {} at {}, a {} ({}{}), {}, ", r.date_str(), r.time_str(), r.aircraft(), if r.reg.is_empty() { "registration not recorded" } else { r.reg }, if r.n_aircraft > 1 { format!(", one of {} aircraft involved", r.n_aircraft) } else { String::new() }, accidents::far_name(r.far).to_lowercase());
                    s += &format!("was in an {} near {}. ", if r.incident { "incident" } else { "accident" }, r.place());
                    let t = db.text(plan.idx);
                    if !t.defining.is_empty() {
                        s += &format!("The NTSB's defining event: {}. ", t.defining);
                    }
                    s += &format!("Injuries: {} fatal, {} serious, {} minor, {} uninjured. Damage: {}.", r.fatal, r.serious, r.minor, r.uninjured, r.damage_name().to_lowercase());
                    ui.add(egui::Label::new(RichText::new(s).size(12.5).color(INK)).wrap());
                    let wx: Vec<String> = conditions(r).into_iter().filter(|(_, v)| v != "not recorded").map(|(k, v)| format!("{}: {v}", k.to_lowercase())).collect();
                    ui.add(egui::Label::new(RichText::new(format!("Conditions as recorded: {}.", if wx.is_empty() { "none recorded".to_string() } else { wx.join("; ") })).size(12.0).color(INK)).wrap());
                    ui.label(RichText::new("The probable cause and findings are in the debrief, after the flight.").size(11.0).italics().color(Color32::from_rgb(90, 84, 74)));
                });
                ui.add_space(6.0);
                glass(ui, "THE RECONSTRUCTION · HOW THE GAME SETS IT UP", |ui| {
                    egui::Grid::new("brief_lines").num_columns(3).spacing([8.0, 3.0]).show(ui, |ui| {
                        for l in &plan.lines {
                            ui.label(RichText::new(l.what).size(12.0).color(DIM));
                            let (tag, col) = match l.src {
                                Src::Record => ("record", Color32::from_rgb(120, 230, 140)),
                                Src::Default => ("default", Color32::from_rgb(255, 170, 60)),
                                Src::Game => ("game", Color32::from_rgb(150, 180, 255)),
                            };
                            ui.label(RichText::new(tag).size(10.5).strong().color(col));
                            ui.add(egui::Label::new(RichText::new(&l.value).size(12.0).color(TEXT)).wrap());
                            ui.end_row();
                        }
                    });
                    ui.label(RichText::new("record: from the NTSB's record · default: the record has nothing, so the game chose · game: the game's own rule or limit").size(10.5).color(DIM));
                });
                ui.add_space(6.0);
                if let Some(sc) = recon::scenario(r.ntsb) {
                    glass(ui, "THIS CASE'S LESSON", |ui| {
                        for n in sc.notes {
                            ui.add(egui::Label::new(RichText::new(*n).size(12.0).color(TEXT)).wrap());
                        }
                    });
                    ui.add_space(6.0);
                }
                glass(ui, "WHAT IT CANNOT REPRODUCE", |ui| {
                    for c in &plan.caveats {
                        ui.add(egui::Label::new(RichText::new(format!("• {c}")).size(12.0).color(TEXT)).wrap());
                    }
                });
                ui.add_space(4.0);
                ui.label(RichText::new("The accident site is marked ahead of you on the screen. End the flight any time from the pause menu (or F4) for the debrief.").size(11.5).color(DIM));
            });
            ui.add_space(8.0);
            ui.columns(2, |c| {
                if menu::wide_button(&mut c[0], "Back to the card", padui::Hint::of("Esc", "B"), false, true).clicked() {
                    act = Some(Act::Back);
                }
                if menu::wide_button(&mut c[1], "FLY", padui::Hint::of("Enter", "A"), true, true).clicked() {
                    act = Some(Act::Fly(plan.idx));
                }
            });
        });
    });
    act
}

/// The debrief at the end of a reconstruction: the NTSB's probable cause
/// and findings first, as they stand, then what this flight did, kept apart.
pub fn debrief(ctx: &egui::Context, f: &recon::Flight, crashed: bool) -> Option<Act> {
    let db = Db::get();
    let i = f.plan.idx;
    let r = &db.recs[i as usize];
    let t = db.text(i);
    let mut act = None;
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("debrief_dim")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        ui.allocate_response(screen.size(), Sense::click());
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(120));
    });
    let w = (screen.width() - 60.0).min(640.0);
    egui::Area::new(egui::Id::unique("debrief")).order(egui::Order::Foreground).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        menu::panel().inner_margin(16.0).show(ui, |ui| {
            ui.set_width(w);
            ui.label(RichText::new("DEBRIEF").size(11.5).strong().color(ACCENT));
            ui.label(RichText::new(format!("{} · {} · {}", r.aircraft(), r.place(), r.date_str())).size(18.0).strong().color(Color32::WHITE));
            ui.label(RichText::new(format!("NTSB {}", r.ntsb)).monospace().size(12.5).color(DIM));
            ui.add_space(6.0);
            egui::ScrollArea::vertical().id_salt("debrief_scroll").max_height((screen.height() - 220.0 - 40.0 * db.videos_of(i).len() as f32).max(120.0)).show(ui, |ui| {
                paper(ui, "WHAT THE NTSB FOUND · VERBATIM", |ui| {
                    if !t.cause.is_empty() {
                        ui.label(RichText::new("Probable cause").size(11.0).strong().color(INK));
                        ui.add(egui::Label::new(RichText::new(format!("“{}”", t.cause)).size(13.0).color(INK)).wrap());
                    } else if r.named {
                        ui.add(egui::Label::new(RichText::new("The probable cause in this record appears to name a person, so the game does not show it. It is in the NTSB report.").size(12.5).italics().color(INK)).wrap());
                    } else {
                        ui.add(egui::Label::new(RichText::new(r.status.no_cause()).size(12.5).italics().color(INK)).wrap());
                    }
                    let cited: Vec<&(char, &str)> = t.findings.iter().flatten().filter(|x| x.0 == 'C' || x.0 == 'F').collect();
                    if !cited.is_empty() {
                        ui.add_space(4.0);
                        ui.label(RichText::new("Findings cited (C cause, F factor)").size(11.0).strong().color(INK));
                        for (flag, s) in cited {
                            ui.add(egui::Label::new(RichText::new(format!("{flag}  {s}")).size(11.5).color(INK)).wrap());
                        }
                    }
                    ui.label(RichText::new(r.status.name()).size(10.5).color(Color32::from_rgb(90, 84, 74)));
                });
                ui.add_space(6.0);
                glass(ui, "YOUR FLIGHT · THE RECONSTRUCTION", |ui| {
                    egui::Grid::new("debrief_flight").num_columns(2).spacing([12.0, 3.0]).show(ui, |ui| {
                        let row = |ui: &mut Ui, k: &str, v: String| {
                            ui.label(RichText::new(k).size(12.0).color(DIM));
                            ui.label(RichText::new(v).size(12.5).color(TEXT));
                            ui.end_row();
                        };
                        row(ui, "Outcome", f.outcome.as_ref().map(|o| o.text()).unwrap_or_else(|| if crashed { "Crashed".into() } else { "In flight".into() }));
                        row(ui, "Time flown", if f.t < 3600.0 { format!("{} min {:02} s", (f.t / 60.0) as u32, (f.t % 60.0) as u32) } else { crate::logbook::hmm(f.t) });
                        let nm = f.closest / 1852.0;
                        row(ui, "Closest to the site", if f.closest.is_finite() { format!("{:.1} nm ({:.0} m){}", nm, f.closest, if r.pos.approximate() { ", to an approximate site" } else { "" }) } else { "—".into() });
                        if let Some((td, sc)) = &f.landing {
                            row(ui, "Landing", format!("{} ({}/100) · {:.0} fpm · {:.2} g", sc.verdict, sc.points, td.sink, td.peak_g));
                        }
                    });
                    ui.add(egui::Label::new(RichText::new(format!("Flown in a Cessna 172RG{}; weather from one observation; start chosen by the game. Your flight is not the accident flight.", if r.fly == Fly::InType { "" } else { ", not the accident aircraft" })).size(11.0).color(DIM)).wrap());
                });
            });
            ui.add_space(8.0);
            video_buttons(ui, i);
            if menu::wide_button(ui, "Read the NTSB report", padui::Hint::Text("opens the browser"), false, true).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(accidents::report_url(r.ntsb)));
            }
            ui.columns(3, |c| {
                if menu::wide_button(&mut c[0], "Fly it again", padui::Hint::None, false, true).clicked() {
                    act = Some(Act::Fly(i));
                }
                if menu::wide_button(&mut c[1], "Accident globe", padui::Hint::None, false, true).clicked() {
                    act = Some(Act::ToGlobe);
                }
                let go_on = if crashed { "Close" } else { "Keep flying" };
                if menu::wide_button(&mut c[2], go_on, padui::Hint::of("Enter", "B"), true, true).clicked() {
                    act = Some(Act::KeepFlying);
                }
            });
        });
    });
    act
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_specs() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(94454), "94,454");
        assert_eq!(thousands(1234567), "1,234,567");
        let mut c = Cases::new();
        c.apply_spec("text=cessna 172,cause=fuel+loc,op=ga,fly=type+similar,phase=arrival,from=1990,to=2010,fatal,imc,night,video,no-incidents,more");
        let f = &c.filter;
        assert_eq!(f.text, "cessna 172");
        assert_eq!(f.causes, Cause::Fuel.bit() | Cause::Loc.bit());
        assert_eq!(f.ops, Op::Ga.bit());
        assert_eq!(f.fly, Fly::InType.bit() | Fly::Similar.bit());
        assert_eq!(f.phases, PhaseGroup::Arrival.bit());
        assert_eq!((f.from, f.to), (19900101, 20101231));
        assert!(f.fatal_only && f.imc_only && f.night_only && f.video_only && !f.incidents && c.more);
    }
}
