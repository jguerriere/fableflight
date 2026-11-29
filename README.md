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

# Contributions
Please contribute anything if you want to! Improvements to flight sim realism, graphics, optimization, UI, and especially plane models are needed! (((=
