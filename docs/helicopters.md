# Helicopters: specification and implementation plan

Status: **draft for review**. Nothing here is implemented yet. Figures marked *(to verify)* come from memory or secondary sources and must be checked against the POH / flight manual before any tuning, as `AGENTS.md` requires.

## 1. Goal

Add flyable helicopters to the aircraft picker, held to the same standard as the fixed-wing types: a real, named variant built at real scale, a clickable cockpit that supports a cold-and-dark start, liveries, sound, checklists, and a flight model validated against published performance.

Out of scope for the first version: tandem and coaxial rotors, tiltrotors, autogyros, external loads and hoists, armed helicopters, and importing FlightGear/JSBSim helicopters through the hangar (those keep their "rotors can't be flown yet" message until the model is proven on our own types).

## 2. What already exists

| Area | Where | State |
|---|---|---|
| Rotor flight step | `src/plane/heli.rs` (`Plane::step_rotor`), dispatched from `step_inner` when `Spec::rotor` is set | Works as a handling model "tuned to a light piston helicopter's published figures, not blade element theory". **No aircraft uses it**: all 17 built-in specs have `rotor: None`. |
| Rotor parameters | `aircraft::Rotor` in `src/aircraft/mod.rs` | Radius, rpm, max thrust, hub and tail rotor positions, drag area, cyclic and pedal authority, Vne. |
| Checklist | `checklist.rs` `HELI` | R44 normal procedures, cut down; selected by `spec.rotor.is_some()`. |
| Traces of an earlier R44 | `career.rs` `prune` (`"r44"`, licence `"Heli"`, work kind `"Rescue"`), `missions.rs` (`"e_heli"` checkride pass mark) | A playable R44 existed and was removed. Old saves are cleaned of it. The local history is too shallow to show when or why. |
| AI helicopters | `src/helis.rs`, `src/helis/models.rs`, `src/game/helis.rs` | Kinematic air ambulances and police (EC135/H135 shape). Not flyable; a useful reference for rotor drawing, lights and dimensions. |
| Helipads | `airports.rs` `Geo::helipads`, drawn in `airfield.rs`; `helis.rs` reads hospital pads from the vector tiles | Never used as a player start. |
| Hangar import | `hangar.rs` (`hangar.err_helicopter`, `hangar.err_rotors`), `yasim.rs` `Engine::Rotor` | Rotorcraft are recognised and refused. |
| Career | `career.rs:135` | Rotorcraft are excluded from career work. |

### Limits of the current `step_rotor`

These decide how much of the plan is flight-model work.

- **Thrust is collective times a constant**, scaled by density, rpm², translational lift, ground effect and inflow. There is no power balance, so hover ceiling, climb rate and the effect of weight and temperature do not come out of engine power; they are whatever `Rotor::thrust` implies.
- **Type-specific numbers are hard-coded**: the torque factor (`0.11`), the anti-torque offset (`0.9`), rotation direction (anticlockwise seen from above), translational-lift and ground-effect curves, the autorotation constants, cyclic tilt limits, the stability augmentation gains, skid spring rates, rollover and hard-landing limits, and the fuel-flow comment ("r44").
- **The engine is a switch**: running or not, with a governor that holds rpm. No manifold pressure or torque limit, no throttle twist grip, no clutch, no turbine (N1/N2/TOT, start sequence), no second engine.
- **Autorotation is a placeholder**: rpm follows descent rate and collective linearly; there is no rotor inertia, so no realistic flare or cushion.
- **Missing rotorcraft effects**: vortex ring state, loss of tail-rotor effectiveness, low-g mast bumping (two-bladed teetering rotors), dynamic rollover (only a tilt limit), blade flapping and coning, retreating-blade stall varying with weight and altitude (a single fixed Vne).
- **Shared systems are skipped** because `step_rotor` returns before the fixed-wing step: icing, most failures (only `fail.engine`), structural and battle damage, wake encounters, the fuel selector, carburettor heat. Gusts enter as a small fixed fraction.
- **Skids** reuse `spec.gear` legs with their own spring model, separate from `gear.rs`.

## 3. Proposed aircraft

One type first, to prove the model and the pipeline; then two more that exercise what the first does not.

| Order | Type | Why | Key figures |
|---|---|---|---|
| 1 | **Robinson R44 Raven II** | The existing model, checklist and career traces were written for it. Piston, two-bladed teetering rotor, simple cockpit: the smallest step. | Main rotor 33 ft (10.06 m), 2 blades; Lycoming IO-540-AE1A5 derated to 245 hp take-off (5 min), 205 hp continuous; cruise about 109 kt. *(to verify)*: max gross 2,500 lb (1,134 kg); Vne 130 KIAS to 2,200 lb, 120 above; rotor 400 rpm at 100 %, governed at 102 %; usable fuel about 47 US gal. |
| 2 | **Airbus H125 (AS350 B3e)** | Single turbine, three-bladed rotor turning **clockwise** seen from above (pedals reversed against the R44), strong mountain performance to fly in the terrain. Needs the turbine engine and the VEMD display. | Arriel 2D, 952 shp take-off; hover ceiling out of ground effect 12,700 ft. *(to verify)*: MTOW 2,250 kg; main rotor 10.69 m; Vne 155 kt. |
| 3 | **Airbus H135** | Light twin with a fenestron: one-engine-inoperative flying, stability augmentation and autopilot, and it matches the AI air ambulances. Opens hospital-pad missions. | MTOW 2,980 kg; main rotor 10.40 m, 4 blades; 2 × Arrius 2B2Plus (or PW206B3). Vne 140 kt on Airbus's US page, 252 km/h (136 kt) on the international one: resolve from the flight manual. Rotor 395 rpm *(to verify; used in `helis.rs`)*. Note `helis/models.rs` uses the EC135 T2+/P2+ 10.20 m rotor; the H135 is a different variant. |

Sources so far:

- R44 II: <https://www.robinsonheli.com/helicopters/r44-ii>, POH <https://shop.robinsonheli.com/wp-content/uploads/2024/04/r44ii_poh_1.pdf>, EASA type certificate data sheet <https://www.easa.europa.eu/hu/downloads/7929/en>
- H125: <https://www.airbus.com/en/products-services/helicopters/civil-helicopters/h125/h125-technical-information>, EASA TCDS <https://www.easa.europa.eu/hr/downloads/7945/en>
- H135: <https://www.airbus.com/en/products-services/helicopters/civil-helicopters/h135/h135-technical-information>, <https://us.airbus.com/en/helicopters/products-and-services/civil-helicopters/h135/h135-technical-information>

Each aircraft's module must record its own sources and figures, with units and configuration, as the other types do.

## 4. Flight model specification

Target: **momentum theory with a power balance and tuned handling**, not blade-element simulation. Performance should come out of weight, density altitude and engine power; handling qualities stay as tuned gains per type.

### 4.1 Parameters move into the spec

Extend `aircraft::Rotor` (or split it into main rotor, tail rotor and helicopter handling) so `heli.rs` contains no type-specific constant:

- Main rotor: radius, blade count, chord, rotation direction, governed rpm and its green/red ranges, polar inertia, hub type (teetering / articulated / bearingless), cyclic tilt limits.
- Tail rotor or fenestron: position, radius, maximum thrust, share of power.
- Fuselage: drag areas for forward, sideways and vertical flow; fin and stabiliser areas for weathervaning and pitch stability.
- Handling: cyclic and pedal authority, rate damping, stability augmentation gains (zero on the R44, real on the H135).
- Limits: Vne as a table over weight and density altitude; hard-landing sink rate; rollover angle.

### 4.2 Power and thrust

- Induced velocity from momentum theory in hover, climb and forward flight; power required = induced + profile + parasite + tail rotor.
- Thrust from collective pitch and inflow, limited by power available. Ground effect as a function of height over rotor diameter; translational lift then falls out of the induced-power term instead of a fixed curve.
- Expected results, checked against each manual's charts: hover ceiling in and out of ground effect versus weight and temperature, best rate of climb and its speed, maximum level speed, fuel flow.

### 4.3 Engine and rotor speed

- Rotor rpm integrates engine torque minus rotor torque over rotor inertia. Overpitching droops the rotor; low rpm sounds the horn and light.
- Piston (R44): manifold pressure limit by altitude, governor with the twist-grip throttle as override, belt clutch and its engagement time, magnetos, carburettor/induction icing as applicable to the fuel-injected Raven II (none; verify), fuel flow from power.
- Turbine (H125, H135): gas generator and free turbine speeds, torque, exhaust temperature, start sequence and FADEC; first-limit indication. New `Engine` variant or a `Turboshaft` struct beside `Piston` and `Fan`.
- Twin (H135): each engine fails separately; one-engine-inoperative ratings.

### 4.4 Autorotation

- With the engine out, rpm is driven by the airflow up through the disc and by collective; entry needs the collective lowered within about a second or two at cruise (per the manual).
- Steady descent rate and best-glide speeds match the manual; a flare trades speed for rpm; the final collective pull spends rotor energy to cushion the touchdown.

### 4.5 Rotorcraft hazards

- Vortex ring state: steep, slow descent with power; loss of thrust and buffeting until flown out of.
- Retreating-blade stall past Vne (already hinted), dependent on weight and altitude.
- Loss of tail-rotor effectiveness in the critical wind azimuths; tail-rotor failure.
- Dynamic rollover on the skids; mast bumping below about 0.5 g on the R44's teetering rotor.
- Rotor, tail and skid strikes (present) plus obstacles the game already has: power lines, wind turbines, balloons, buildings.

### 4.6 Shared systems

Bring into the rotor step what it now skips, by calling the shared code rather than copying it: gusts and wind shear at the disc and the tail, wake encounters, icing, the failures page, damage groups (blades, tail boom, skids), electrical loads. Shared physics must not change for fixed-wing types; run the existing flight-model tests after any touch to `plane.rs`.

### 4.7 Ground contact

Skids as `Leg`s with high `roll_mu` (the X-15 skid convention in `ground_tests.rs`), moved onto `gear.rs` if it can carry them, so slopes, surfaces and wet ground behave as for everything else. Wheeled helicopters later.

## 5. Controls

- **Cyclic**: pitch and roll axes, as now. Cyclic trim (force trim) on the trim actions.
- **Collective**: the throttle axis and keys, as now (the lever stays where it is put). Labelled "Collective" in the UI, the bindings page and the hover label for rotorcraft.
- **Pedals**: the rudder axis; no self-centring assumption in hover.
- **Throttle twist grip, governor, clutch, rotor brake, fuel cut-off, hydraulics**: new actions in `bind::ACTIONS` with `action.<id>` keys in `eng.lng` and `fr.lng` and their `hot_state`.
- **Assistance**: an optional hover-assist setting (attitude hold and pedal coordination) for keyboard and gamepad players, off by default with a joystick; `--arcade` should stay meaningful.
- Brakes and flaps actions do nothing on skids; the bindings help should hide them.

## 6. Per-aircraft work (R44 first)

Follows `AGENTS.md`; the closest references are `c172/` and `dr400/` (Rust-built airframe and cabin).

- **Exterior** at real scale: cabin, mast fairing, tail cone, stabilisers, skids with cross tubes; main rotor blades with coning and disc tilt following the cyclic, tail rotor on its own shaft ratio; blur discs at speed. Needs new animation `Input`s (disc tilt, coning, tail rotor angle, collective lever, pedals) since only `Input::Prop` exists.
- **Cockpit**: T-bar cyclic, collective with twist grip, pedals, the instrument console (dual rotor/engine tachometer, manifold pressure, airspeed, altimeter, vertical speed, attitude and heading where fitted, engine gauges, fuel), warning lights and the low-rpm horn, all driven from the simulated state.
- **Clickable cockpit**: collective (wheel), throttle grip (wheel), governor, clutch, master, alternator, key (click and hold to start), mixture, fuel valve, rotor brake, lights, pitot heat, radios. Blockers added to `cockpit::blockers`. `hotspot_tests` currently require throttle and gear targets; adapt them for a skid helicopter.
- **Liveries**: generic and fictional schemes, registered in `aircraft::liveries`, shader function gated with `livery_ours()`; stills via `stills.sh`.
- **Sound**: a new `Sound::Helicopter`: blade-passing thump (2 per revolution, about 13 Hz on the R44), engine, tail rotor, low-rpm horn, blade slap in descent.
- **Checklists**: extend `HELI` with real checks tied to state (`Is::` conditions for clutch, governor, rotor rpm) instead of `Is::Hand`.

## 7. Game integration

| Area | Change |
|---|---|
| Registry | New module under `src/aircraft/`, entry in `BUILTIN`, shader id in `plane.wgsl`. |
| Starting a flight | Start on a helipad where the airport has one (`Geo::helipads`), else a stand; allow hospital pads and any map point; air starts in a hover or at cruise. `--airport`, `--stand`, `--approach` semantics for rotorcraft. |
| HUD and panels | Rotor rpm, torque or manifold pressure, hover cues (ground speed vector, radar height); stall warnings off. |
| Autopilot | Off for the R44. Stability augmentation and basic modes for the H135 later; `autopilot.rs` assumes a fixed-wing. |
| ATC | Helicopter phraseology and direct-to-pad clearances later; first version uses existing calls or stays silent. |
| Career and missions | Decide whether the `Heli` licence, `e_heli` checkride and `Rescue` work come back; `prune` currently strips them from saves. |
| Challenges | Candidates: hospital roof pad, confined area, pinnacle, slope landing, practice autorotation. |
| Multiplayer, replay, MCP | Rotor rpm and disc state in the wire and replay formats; MCP tools report collective and rotor rpm. |
| Effects | Downwash on water, dust, snow and grass, later. |
| Dev tools | `--fly-check` assumes a runway take-off roll: add a rotorcraft path (hover in and out of ground effect, hover ceiling, climb, level speed, autorotation descent rate, fuel flow). |
| Tests | Hover trim at several weights and altitudes, pedal turn, climb and speed against references, engine-out autorotation to a survivable touchdown, standing still on skids, strikes. `ground_tests.rs` `wheeled()` will pick up a skid helicopter: exclude or satisfy. |
| Docs and locale | This file kept current; `docs/translating.md` process for new keys. |

## 8. Phases

1. **Decisions** (section 9) and source gathering for the R44: POH limits and performance charts, three-view drawing, cockpit photographs.
2. **Flight model**: parameters into the spec, power balance, rotor rpm dynamics, autorotation, piston engine and governor, shared systems, rotorcraft `--fly-check` and tests. Verified with a placeholder airframe before any art.
3. **R44 airframe and cockpit**: exterior, rotor animation, cockpit, hotspots, sound, checklist, liveries, still.
4. **Game integration**: helipad starts, HUD, controls labels and new actions, hover assist, multiplayer/replay, challenges.
5. **Validation and release of the R44**: measured results against the reference table, limitations documented.
6. **H125**: turboshaft engine, clockwise rotor, VEMD.
7. **H135**: twin engine, fenestron, stability augmentation and autopilot, hospital-pad missions.

Phases 2 to 4 are substantial work under `AGENTS.md` (flight-model tuning, aircraft creation) and need a model that meets its requirement.

## 9. Open questions for review

1. Is the line-up right (R44 II, then H125, then H135), or is another type wanted, such as a Bell 206, an R22 trainer, or a military type?
2. Why was the earlier R44 removed, and is any of it (airframe, cockpit, tuning) worth recovering from history?
3. Is the fidelity target in section 4 right, or should the first version ship on the existing handling model with parameters cleaned up?
4. Rust-built airframe (like the C172 and DR400) or Blender (like the F/A-18)?
5. Should the helicopter licence and rescue work return to the career?
6. Is hover assist acceptable as a default for keyboard and gamepad players?
7. Should the hangar accept downloaded helicopters once the model is in, or stay closed?
