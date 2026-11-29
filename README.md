Open world flight simulator in pure rust created by Claude Fable 5.2 and Opus 5.5

# Demo
[Demo](https://github.com/user-attachments/assets/4f8833da-13c0-4d20-a50b-c0acf2d88df1)



# Compiling
* Install rust
```
cargo build --release
```

running
```
cargo run --release
```

# Flying a whole flight
* **ILS approaches**: every paved runway has a localizer and a 3° glideslope. Near a runway, heading down it, the course indicator switches from the GPS to the ILS by itself (the NAV lamp lights): the needles show the centreline and the glide path, and the GPS and the HUD show the runway and the distance to it. A start on final approach tunes its runway.
* **Autopilot** (the KAP 140 in the radio stack): `Z` on / off (Y + d-pad right on a gamepad), `X` heading, `J` nav (GPS course or localizer), `I` approach (localizer and glideslope, flown down to 200 ft), `O` altitude hold; `[` `]` heading bug, `-` `=` selected altitude (it climbs or descends to it and levels off), `,` `.` vertical speed. A firm stick input, a stall or damage takes it off with a disconnect tone. `Home` / `End` trim the elevator.
* **Landings are graded**: sink rate, load, speed, bounces, crab, and on a runway the distance from the centreline and the threshold. The result shows once you have slowed down (`Enter` closes it) and goes in the **logbook** (Tab, Logbook page: flight time, landings, your best).
* **Settings stick**: sound, volume, camera, field of view, mouse-look speed, HUD and anti-aliasing are saved (with the logbook, in the `fablegame` folder of your config directory). Command-line options still win for that session.

# Learning from real accidents
The start screen has an **accident globe**: every aviation accident and incident the US National Transportation Safety Board (NTSB) investigated from 1982 on, about 94,000 of them, on the planet. It is also in the pause menu ("Real accidents (NTSB)"), and the flight panel's Places page lists the ones near you.
* **Pick one**: pins are coloured by the kind of accident (from the NTSB's own coding of what happened), bunched into numbered bubbles until you zoom in. Filter by aircraft (make and model, N-number or NTSB number), cause, general aviation or commercial, what the game can fly, IMC, night, phase of flight, fatal, and with a video debrief; drag the timeline's handles to choose the years. A hollow pin is at an approximate position (the record had no coordinates, so its airport or city is used).
* **Read the record**: the card quotes the NTSB's probable cause word for word ("investigation ongoing" while it is preliminary; most 1980s records hold it only as codes, which are listed), with the date, place, aircraft, operation, injuries, damage and the conditions as recorded. "Read the NTSB report" opens the case on the NTSB's site; the case number is on the card. What the game adds (the category, whether it can fly it) is kept apart and labelled.
* **Fly it**: for a Cessna 172 (in type) or another light single-engine piston aeroplane (flown here in the game's 172RG, and the briefing says so), "Fly this" shows a briefing from the record and how the game sets the flight up: the date and time, the weather from the recorded observation (and which values are defaults because the record had none), and where you start: on the runway for a takeoff accident, on final for an approach or landing one, otherwise in the air a few minutes short of the site. The site is marked on the screen.
* **Debrief**: when you land, crash, or end the flight (`F4`, or the pause menu), the debrief shows the NTSB's probable cause and findings first, then what you did: time flown, how close you came to the site, how it ended, the landing's score. Reconstructions go in the logbook with their NTSB number. Where a YouTube debrief by Pilot Debrief or blancolirio has been matched to the case, the card and the debrief link to it.

The data is the NTSB's (https://data.ntsb.gov/avdata), as of its November 2026 release, so it mostly covers the United States. To refresh it, download `avall.zip` and `Pre2008.zip` from that page, OurAirports' `airports.csv` and the US Census places gazetteer, and run `python3 assets/mkaccidents.py avall.mdb Pre2008.mdb airports.csv 2023_Gaz_place_national.txt assets/` (it needs `mdb-export` from mdbtools; the top of the script has the exact URLs). The video matches are rebuilt with `python3 assets/mkvideos.py CACHE_DIR assets/`, which writes the matches it is sure of (an NTSB number or a registration in the video's description) to `assets/accident_videos.tsv` and the rest to `CACHE_DIR/needs_review.tsv` for a person to check.

# Contributions
Please contribute anything if you want to! Improvements to flight sim realism, graphics, optimization, UI, and especially plane models are needed! (((=
