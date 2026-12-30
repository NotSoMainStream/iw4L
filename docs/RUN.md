# Run and poke the live game

How to touch the live process. Observation is [`PERF.md`](PERF.md).
Two players through the dev master: `make approved SCENARIO=master_duo_chaos`
([scenario and setup](../crates/approved_tests/README.md#two-clients-through-the-dev-master)).

```bash
set -a; . ./.env; set +a          # IW4L_GAMES; DISPLAY=:0 if the session has none
make map mp_boneyard CMDS='spawn 0; wait 2s; quit'
cargo run --profile play -p launcher -- map iw5:mp_overwatch --cmds '…'
```

`make` passes no foreign flags through: in the `Makefile` it is `CMDS`, on the
binary `--cmds`. The colon is a GNU make pattern, so `make map iw5:…` fails —
write `make map ZONE=iw5:mp_overwatch` or use `cargo run`. Recipes: `make
scenario`, `chaos`, `bench` ([`BENCH.md`](BENCH.md)), `bench-live`, `lifecycle-*`
(`*_CMDS` in the `Makefile`). Live recipes use `[profile.play]`.

Linux startup creates `iw4`, `iw5`, `t5` and `t6` symlinks in `IW4L_GAMES` for missing games with exactly one valid Steam installation. Existing entries are preserved.

`menu` opens the main menu immediately while the shared weapon catalog prepares
in the background. Opening Classes before it is ready shows Loading Classes;
Escape returns to the menu, and readiness opens the editor for unlocked accounts. In `--cmds`,
`wait progression` holds until then.

The top `SINGLEPLAYER (WIP)` menu groups campaign, Spec Ops, Survival and Zombies
by game, with mission/map lists in the middle and previews on the right. The IW4 campaign and IW4 Spec Ops launch missions;
the other modes show `Unavailable` and allow browsing their lists. Leave any
multiplayer lobby before starting a campaign mission.
Start a mission directly with `make map ZONE=iw4:trainer` (S.S.D.D.),
`make map ZONE=iw4:roadkill` (Team Player), or
`make map ZONE=iw4:cliffhanger` (Cliffhanger).
Spec Ops missions use their zone names, such as `make map ZONE=iw4:so_killspree_trainer`.
They load the add-on zone on top of the campaign map it is named after and are played alone.
Their scripts are not fully supported, so timers, stars and mission ends may not work.
Map names are exact: `iw4:favela` loads the campaign mission;
`iw4:mp_favela` loads the multiplayer map. No `mp_` prefix is added.
`skipvideo` skips the current briefing or cinematic and reports when none is playing.

**Cheats are on by default.** The host accepts the debug
actions: `move`, `look`, `tp`, `nudge`, `god`, `kill`, `damage`, `force_spawn`,
`force_match_start`, `rotatevelocity` and the `give` supply commands. `--no-cheats`
turns them off for `map`, `serve` and `menu`; a lobby host toggles them in the
game setup.

**GSC controls the start freeze.** `freezecontrols` constrains authority movement;
snapshots carry the same constraints into client prediction and command replay.
Wait for the loaded mode's countdown, or use the debug command:
`wait world; spawn 0; force_match_start; wait 1s; …`.
Firing, hit and decal probes must start after the countdown releases the player.

**Sync by default.** Ritual `wait`s are unnecessary: a command holds the FIFO
until its own fact — `map`/`demo`/`play` until the swap plus GPU-ready
`WorldScene::spawned`, `spawn` until `AppScreen::InGame`, `move`/`look`/`tp`
until a matching presented pose, `force_match_start` until `Playing`,
`disconnect` until the hold is torn down. `wait Ns` uses real elapsed time for
pacing and observation windows, including slow frames and paused simulation.
The `&` suffix is a loud refusal to wait (`map mp_rust &`),
`!` jumps the queue (in bash write `disconnect !`, or history expansion bites).
The 120 s gate timeout aborts the rest with an echo; parsing is
`crates/console/src/`. Hand-typed `dump`/`clip`/`screenshot` pass through any
wait while preserving the queue, which inside `--cmds` takes an explicit `!`.
A hand-typed `skipvideo` also passes through a wait without releasing it.
A hand-typed `quit`/`exit`/`disconnect` goes further: it jumps **every** hold,
`wait 60s` included, and releases it. A `quit` written into `--cmds` does not —
it is part of the script and waits its turn.

Public chat is **T**, team chat is **Y**. Multiplayer settings and Controls →
Actions can rebind both;
`bind T chatmodepublic` / `bind Y chatmodeteam` also persist. Enter sends,
Escape cancels; arrows, Home/End, Backspace/Delete edit the message.
`say <message>` and `say_team <message>` send from the console. Chat lasts
eight seconds, shows five recent messages, and uses team colors for names with white
message text. Lines contain only `nickname: message`, without status prefixes.

## Verbs and traps

`map spawn class give attach name god kill damage move tp look nudge press hold
release bind bot wait mark record stoprecord clip demo dump screenshot ui disconnect quit
finish_run`
plus the debug `force_match_start` / `showpos`. `quit` leaves now and abandons
whatever screenshot was queued or half-written; `finish_run` is the scripted
ending that waits for those files first. `disconnect` leaves the session, not
just the world — it also leaves the room, or closes it when hosting, and works
with no map installed. `bot` is
`add | dummy | hold | tp | give | fire`; `dump [name]` writes the current snapshot into
`dumps/`. `clip` writes the last available 45 s into `clips/<ULID>/` (demo + dump)
on host and clients — the host records authority, a client the snapshots it
received plus its own presented state; `demo LATEST` plays it back. Each clip also
writes `usercmds.json`: recent locally generated commands (all UserCmd fields and
canonical bytes), shot-sample provenance and snapshot ACK anchors. Commands run
from just after the first acknowledged demo snapshot through the last snapshot
ACK; the sidecar identifies that baseline tick in the demo. `complete` reports whether this sequence range
is fully retained. This is a local input reference, not proof that authority
consumed each command. Dedicated hosts and replay without local input report
`no_local_commands`. The window is still 45 seconds; save overlapping clips during
a longer route to retain all inputs.

* `noclip` toggles player flight through walls: WASD moves in the view direction, jump rises, crouch/prone descends, sprint speeds up. Repeat to restore gravity and collision. Requires a live player and cheats.
* `littlebird` spawns a Little Bird over a live player and puts them in the pilot seat; repeat to remove it and return to the ground, or to where you boarded if there is no room beside it. Requires cheats. It appears a fixed 300 units above your feet, so stand in a clear area; indoors it reports that there is no room. Look turns, WASD flies, jump climbs, crouch/prone descends, sprint speeds up from 100 to 150 mph by default, use gets out when landed and back in when standing beside it. The nose dips with speed, and it also follows the crosshair once you aim more than 5 degrees below the horizon, up to 30 degrees down; near the ground and in the Apache's gunner camera it stays level. The Little Bird pairs two wingman speeds from Of Their Own Accord with the campaign fast turn preset and independent climb. Use `helifeel littlebird on` for the previous Hind-style handling or `helifeel littlebird stock` to switch back. The Apache defaults to Chopper Gunner movement and the Black Hawk to the movement of its campaign and Spec Ops flights. Use `helifeel apache on` or `helifeel blackhawk on` for the custom Hind-style handling. Running it on foot replaces a helicopter you left parked. Only models the level loads can fly: `littlebird list` names them and `littlebird <model>` picks one. An armed model is chosen first. Campaign and Spec Ops levels borrow the armed one and its weapons from the installed `boneyard` zone while they load, and keep whatever part of it they already have. On a Little Bird, melee (V) switches between the chase camera and the cockpit. Hold fire (`+attack`) for about two seconds to spin up both miniguns and keep holding to shoot. Hold aim (`+toggleads_throw` or `+speed_throw`) to launch rockets. Both weapons aim at the center of the screen. Standard IW4 multiplayer maps keep their own Little Bird and load its miniguns and rockets from the installed `boneyard` campaign zone. Without that zone the aircraft can still fly unarmed. Campaign and Spec Ops helicopters remain invulnerable. For S.S.D.D.: `make map ZONE=iw4:trainer`.
* On standard IW4 multiplayer maps, the flyable Little Bird, Apache and Black Hawk each have 1,500 health. Bullets deal 30% damage. White smoke starts at 33% damage and black smoke at 66%. Friendly fire follows the match setting. Your weapons cannot hurt your own aircraft. While seated, the aircraft shields you and `god` protects both of you.
* At zero health the controls and guns cut out. The helicopter burns, spins and falls until it hits something or five seconds pass. Stinger, Javelin, Predator and AC-130 40 or 105 mm hits blow it up immediately. An empty helicopter explodes in place. Stay clear of the blast. A seated pilot lands nearby with at most 15 health, or dies from the fall if there is no safe ground. You can call another helicopter as usual.
* In multiplayer the four most recent wrecks stay until the round ends. The Little Bird and Apache break into separate pieces. The Black Hawk leaves one damaged hull. Wreckage is visual only and does not block movement or provide cover. Fire burns for up to ten seconds and smoke thins out over thirty. Pieces that fall out of the map disappear. Wreck models and fire come from the installed campaign zone `dcburning`.
* In The Gulag (`make map ZONE=iw4:gulag`), `littlebird` and `apache` also work from the seat in the mission's own helicopter, from the first moment of the mission. Your seat stays reserved while you fly: removing your helicopter in the air puts you back in it, and the mission moves on when that helicopter reaches its triggers. The same holds wherever a mission ties you to something, such as the car at the start of Wolverines! (`iw4:invasion`): it cannot pull you out of the helicopter, and you return to that place when you remove it. Once the team has landed, land in the yard and get out on foot. The formation waits at the prison. For the faster 200 mph sprint in the Apache use `helifeel apache on`. The last two soldiers there stand behind a covered launcher, so use a missile on them.
* `helifeel` shows how the Little Bird, the Apache or the Black Hawk leans and swings, and changes it while you fly. Requires cheats. In the custom mode the nose follows your view like a weight on a spring and swings a little past it, sidestepping banks the helicopter, speeding up dips the nose and braking lifts it, and it sways while it hovers. The dip and the lift add to the angle at which the nose follows a crosshair below the horizon, up to 30 degrees down. The cockpit view rolls with the helicopter; the chase camera trails behind and takes part of the roll. `helifeel <setting> <value>` changes one setting, `helifeel off` flies the older, stiffer way, `helifeel on` returns and `helifeel reset` restores the defaults. Each helicopter keeps its own values. The command means the one you got into last, or the one you name: `helifeel apache lean 20`. These custom flight settings apply with `helifeel littlebird on`, `helifeel apache on` and `helifeel blackhawk on`. The Apache's default mode, `helifeel apache stock`, uses Chopper Gunner movement. The Black Hawk's default mode, `helifeel blackhawk stock`, uses the movement of its campaign flight in the chase and cockpit views and of Big Brother's Black Hawk in the side gun seat. In the stock modes only the camera settings `shake`, `trail` and `tilt` apply. Use `helifeel littlebird reset`, `helifeel apache reset` or `helifeel blackhawk reset` to restore stock movement and the original camera settings. In the Black Hawk's gunner seat the helicopter leans around you while your view stays level, and Q and E turn at their own pace. Changes last until you close the game.
  | Setting | Range | Meaning |
  |---|---|---|
  | `follow` | 1 to 10 | how quickly the helicopter follows your view and its own lean |
  | `settle` | 0.2 to 1.5 | how soon it stops swinging; lower swings further past |
  | `lean` | 0 to 60 | most degrees it banks in a sidestep |
  | `nose` | 0 to 45 | most degrees the nose dips when you speed up; braking lifts it less than half as far |
  | `bank` | 0 to 0.5 | bank in a turn at speed, in degrees for each degree a second |
  | `sway` | 0 to 5 | hover sway in degrees |
  | `shake` | 0 to 1 | camera shake while the guns fire, in degrees; the Apache's gunner camera and the Black Hawk's side gun have their own |
  | `trail` | 0 to 200 | how far the chase camera trails, in units |
  | `tilt` | 0 to 1 | share of the bank the chase camera takes |
  | `thrust` | 0.3 to 2 | how fast it gathers and loses speed; 1 is the Little Bird |
* While you fly, a weapons display at the bottom right shows what the helicopter carries as white silhouettes, with the keys that fire it: two miniguns and 14 rockets on the Little Bird, the chain gun, 38 rockets and four Hellfires on the Apache, the side gun and the same rockets and Hellfires on the Black Hawk. The rockets sit in two pods seen from the front, with as many tubes as the pods on the helicopter have: 7 each on the Little Bird, 19 each on the Apache and the Black Hawk. The gun turns yellow while you hold fire. Every rocket you fire empties one tube, left and right pod in turn, from the outer ring inward; a fired Hellfire fades, from the outside in. Empty racks refill by themselves: after 1.2 seconds a rocket returns every half second, a Hellfire every second, and you can fire them as they come. Racks that still hold a missile do not refill. Unselected missiles are dimmed, and so are the Black Hawk's side gun away from the gunner seat and its missiles in it. The display takes the place of the soldier's ammunition counter until you get out.
* `apache` spawns the Chopper Gunner Apache. Your movement keys steer it in three dimensions using the same movement routine as the killstreak. The killstreak varies its speed by waypoint. Normal flight uses its starting settings of 60 mph and 25 mph per second for acceleration and braking. Sprint uses its departure settings of 100 mph and 45 mph per second. Climbing and strafing share the speed limit with forward flight. The nose turns at up to 75 degrees per second with 45 degrees per second squared for acceleration and braking. Pitch and bank respond to acceleration and drag with targets up to 30 degrees. You retain manual altitude control and the extra nose dip when aiming down. Campaign and Spec Ops levels borrow it from the installed `common_mp` zone and its sounds from `localized_common_mp`. Melee (V) steps through three views: chase camera, cockpit, and the thermal gunner camera. You fly it in all three; in the gunner camera the helicopter holds its heading while you look and shoot in any direction, and use switches between white and black hot instead of getting out. The gunner camera wears the Chopper Gunner's own overlay from `common_mp`, with the aircraft's position and view angles in the two sideways lines at the left. Fire (`+attack`) shoots the chain gun and holding aim (`+toggleads_throw` or `+speed_throw`) launches missiles. The switch weapon keys (`weapnext`, `weapprev`) swap between rockets and Hellfires. Rockets fly straight; Hellfires in flight steer to whatever the reticle is on until they hit, with the launch, flight and explosion sounds of the Predator missile and the Harrier missile's own blast. That blast reaches 256 units and spares you while you fly. Killing friendlies fails the mission. The reticle stays at the center of the screen in every view, with the selected missile named under it.
* All three helicopter cockpits use the compact green helmet display. The upper tape shows heading with the current bearing boxed. The broken horizon follows pitch and bank, with a split cross marking the aim point. Ground speed is in MPH on the left, terrain clearance in feet with a moving vertical tape on the right, and climb in FPM below. The small winged circle and lower bar indicate ground drift. Clearance reads --- when no ground is found. An amber LOW CLEARANCE warning appears close to the surface during descent or forward motion. Switch out of cockpit view to restore that view's normal sight.
* With cheats enabled, type `blackhawk` in the console to spawn in the Black Hawk. Repeat the command to remove it. Campaign, Spec Ops and standard IW4 multiplayer maps use the aircraft and its right-side minigun from the installed `dcburning` campaign zone. Press melee (V by default) to cycle from chase to cockpit to side gunner and back. In chase and cockpit views, the mouse turns the helicopter and use (E) lets you get out after landing. There, holding aim launches the rockets and Hellfires on its wings at the crosshair, and the switch weapon keys swap between them. They are the Apache's own weapons, with the same count, damage, guidance and refill. A level without the Chopper Gunner's weapons leaves the Black Hawk with its side gun only. In those views its default stock flight uses the campaign Black Hawk's movement: 75 mph normally and 100 mph with sprint, 18.75 and 25 mph per second acceleration and braking, up to 25 degrees of pitch and bank, and a small 32-unit hover circle with 5-degree pitch and 10-degree bank limits. Manual climb and descent keep their own speed and acceleration. The stock hover pauses while the crew is on the ropes.
* The Black Hawk wears stub wings like the Army's armed versions: rocket pods on the inner pylons and four Hellfires on each outer one. The wings, struts and pylons are this project's own model. The pods and missiles are copied from the installed game's Apache while a level loads, so a level without that Apache shows the wings empty and logs a warning. In the Black Hawk you fly they are loaded: see the weapons below. Every Black Hawk with that body gets them, including the ones in the missions `iw4:dcburning` and `iw4:so_chopper_invasion`.
* In the Black Hawk's gunner seat, aim with the mouse and hold fire to shoot the minigun; holding aim spins the barrels without firing. The seat follows the Spec Ops mission Big Brother (`iw4:so_chopper_invasion`): the same eye position and turning limits (50 degrees toward the nose, 30 toward the tail, 12 up and 40 down), ten rounds a second, the staged spin-up and spin-down sounds, shell cases and screen shake. Its rounds explode where they hit, with that mission's blast: 128 units, 375 damage at the center falling to 225 at the edge, drawn with the explosion effects of `dcburning` on every map. The blast spares you while you fly. Q (change zoom) turns the helicopter left and E (use) turns it right. WASD moves relative to the nose, so W flies forward even while you look out the side. Jump climbs, crouch or prone descends, and sprint boosts speed. In the stock mode the seat follows Big Brother's following flight: 20 mph normally, 10 mph while you hold aim to spin the barrels, and 30 mph while sprinting, with 20 mph per second acceleration and braking, 20-degree pitch and bank limits, and a 50-unit hover circle. To get out, switch back to chase or cockpit first. Other helicopter models outside these three loadouts fly unarmed.
* In campaign and Spec Ops levels, six friendly soldiers of the level's own types ride in the Black Hawk's cabin. Press the frag grenade key (`+frag`) in any view to rope them out: the helicopter stops, climbs or descends to rope height by itself, both ropes drop, and three men slide down each side. You can look around and shoot meanwhile, and you get the controls back when the ropes have fallen. The spot needs solid ground without steps higher than 120 units under the men; over water, steep slopes, house edges or from more than 1200 units too high, a message says why nobody goes. A level holds 32 soldiers at once, so in a full one only as many men go down as there is room for, and the rest stay aboard. The poses, slides, ropes and sounds are the game's own, borrowed from `dcburning`. On the ropes the men cannot be hurt; on the ground they become ordinary friendly soldiers: they guard the place where they landed and fight enemies they see, unless the mission tells everyone to hold fire. To go down with them, switch to the side gun and press H (`+fastrope`, also under Options → Controls → Actions). You wait at the gun while the men in front go. In first person your hands reach for the rope in turn. Both gloves close and take your weight before the camera drops and the rope slides through them. Your grip tightens as you slow down and releases at the ground. You keep facing out of the door for the first part of the slide, then turn once around the rope and dip on landing. You can look around a little. Your weapon rises back into view on foot. In first person the close-up braid moves up through the gloves by the distance you descend. Switching to third person hides both and shows the ordinary rope. In a mission it works only from the side gun, with soldiers aboard, outside a seat the mission put you in, and where there is room for you to stand. Settings saved before this key existed get H on the next start if it is free. The empty helicopter holds its height while you are below it and lands once you walk away. When the cabin is empty, land and press the key again for six more. The cabin stays empty in multiplayer and in levels without ordinary friendly soldiers, and the log says why. On Modern Warfare 2 multiplayer maps H in the side gun takes you down the rope alone, without the wait for soldiers and in US Army gloves; the frag grenade key does nothing there. If the helicopter is shot down while you are on the rope, you end up on foot with 15 health, as from the seat.
* `god` toggles invincibility for a live player; repeat it to turn protection off. It blocks damage while cheats are enabled; `kill` still forces death.
* ADS is `hold +speed_throw`, not `+speed`;
* Hold Shift (`+breath_sprint`) or bind `+holdbreath` to steady eligible sights
  at full ADS. Breath lasts 4.5 seconds; releasing or exhausting it requires recovery.
* Variable scopes: at full ADS, press `+changezoom` to cycle magnification. Fresh defaults bind Q; `bind Q +changezoom` adds it to existing settings. Options → Controls → Actions also exposes Change zoom. `+melee_zoom` changes zoom while scoped and melees otherwise; controller layouts use the melee button.
* Aim binding: `bind MOUSE2 +speed_throw` aims only while held;
  `bind MOUSE2 +toggleads_throw` toggles aim on each press. Both are available
  under Options → Controls → Actions, and the chosen bind is saved in settings.
* bolt action (`fire_type=1`): `hold +attack` is **one** shot, and a full
  magazine will not reload itself (`press +attack` ×N, then `press +reload`);
* `look` without `LookState` only writes `ps.viewangles` — no aiming;
* Use (`+activate` or `+usereload`) retrieves your settled C4, claymores and
  deployable gadgets when there is room in their equipment ammo slot.
* `give` searches one completion list: `give ammo`, `give killstreak/uav`, or `give weapon/iw5:msr [attachment...]`. Search by any part of the name, then accept the suggested item.
* `give killstreak/care_package` and `give killstreak/pave_low` acquire rewards without activating them. Available familiar names appear alongside script names in autocomplete.
* In a local multiplayer match with cheats, typing a killstreak's name calls it in without choosing it in the loadout: `uav`, `care_package` (`airdrop`), `counter_uav` (`counter-uav`, `counteruav`), `sentry_gun` (`sentry`), `predator_missile` (`predator`), `precision_airstrike`, `harrier_strike` (`harrier`, `harrier_airstrike`), `attack_helicopter` (`helicopter`), `emergency_airdrop` (`airdrop_mega`), `pave_low` (`pavelow`, `helicopter_flares`), `stealth_bomber` (`stealth_airstrike`), `chopper_gunner` (`helicopter_minigun`), `ac130` (`ac_130`, `ac-130`), `emp` and `nuke` (`tactical_nuke`). It works like pressing the reward's action slot: the reward is granted and its weapon is selected, and the loaded killstreak scripts call it in. Location and marker rewards still need their normal target, firing or placement input. Only the local host can use these commands, in a multiplayer match; campaign and remote clients refuse them. A reward that is not ready yet stays pending for up to five seconds.
* `give visuals t5:l96a1` uses that weapon’s first-person model and scope on the held weapon. Its firing, animations and sounds still come from the held weapon. The appearance follows the player into recordings and killcams. Use `give visuals none` to clear it.
* `anim play <weapon> <animation>` plays one first-person clip on the weapon in your hands. With a KSG equipped, type `anim play psg1 reload` and press Tab to find a PSG1 reload clip. Running `anim play psg1` lists its available clip names. Foreign clips can move the gun up to two game units farther from the camera than its current native pose. Starting another clip blends from the current hand and weapon pose. When playback finishes, they ease back to the live pose over 160 ms. Playback is local and leaves ammo and reload timing alone.
* `give camo <name>` changes the held weapon’s camouflage without changing its attachments or ammo. Autocomplete offers its catalog camos; `give camo none` clears it.
* `give ammo` refills carried reserves and equipment; reload magazines normally. Supply commands require a live player and a host allowing debug actions.
* `bot` hints follow the subcommand: counts, on/off, current bot IDs, weapons, and `tp … above`.
* custom classes live in `iw4l-artifacts/profile/classes.txt` (one tab-separated
  row per class); `spawn 0` selects the first slot. Delete the file to generate
  five available classes again. Random presets use a pool of 20: five each for
  IW4, IW5, T5 and T6, with IW4 equipment. Players and bots select only
  presets supported by the loaded weapons, attachments and equipment.

In the class editor, choose Camouflage for the primary or secondary weapon.
IW5 weapons use their installed camo names and previews, including Gold, Marine
and Winter where models are available. The selection is saved with the class and
applies to first-person and world weapons. Console equip also accepts
`give weapon/iw5:acr reflex camo=gold`.

Callsign on the main menu selects a title and emblem. Killstreaks selects three
rewards with different kill requirements; Apply saves the selection for the next
loadout. Both persist in `iw4l-artifacts/profile/barracks.txt`. Titles, emblems and
rewards are available without progression requirements.

Video settings include brightness (50–150%, neutral 100%) and FOV (65–120°)
sliders and a saved First person / Third person camera selector. Use
`thirdperson` to toggle, `thirdperson 0|1` to select, or `set cg_thirdPerson 0|1`.
Death, killcam and remote missile cameras take priority. Drag with the mouse
or use Left/Right on the focused slider; the value
appears to its right. Windowed, Resolution sizes the window; fullscreen covers
the display, and a resolution shorter than the display renders the match at
that many rows (the window's aspect) and scales it up. Multiplayer settings
contain the player-name field (Enter to edit and accept, Escape to cancel). These settings persist across
launches in `$XDG_CONFIG_HOME/iw4l/settings.cfg` or `~/.config/iw4l/settings.cfg`
on Linux; `IW4L_SETTINGS_PATH` selects a separate settings file for probes.
Listen hosts also persist the local player profile fields in `profile.cfg`
beside that file. `IW4L_PROFILE_PATH` overrides the completion-profile path.

Listen hosts and clients store a signing key and derived account ID in
`account.dat` beside `settings.cfg`; `IW4L_ACCOUNT_PATH` overrides that path.
The file can also hold schema-stamped player-data snapshots. Listen imports them
before match scripts start and saves authority changes. New Listen buffers receive
the authored schema stamp, ten localized class names and captured stat defaults
before level entry scripts start. Player-data methods read and write the bound schema buffer;
external scripts block persistent-data writes. IW4 remote admission exchanges a
signed profile before gameplay; host updates save locally before acknowledgement.
Installed multiplayer validation and schema migration remain incomplete.

At the main menu, `unlock all` saves the maximum shared level and completes the
native challenges, including all Pro perk requirements. `unlock reset` saves
level 1, clears prestige, and restores initial challenge progress. Both preserve
account identity, custom classes and other statistics. Disconnect before using
these commands; active matches, loading and replay refuse progression edits.
The console offers `all` and `reset` as argument completions. Unlocking progression
does not supply missing weapon assets or enable unsupported content.

Older account files upgrade while retaining stats;
conflicting disk revisions refuse save instead of overwriting another writer.

On a local match host with cheats, `round_restart` runs the script round restart
while retaining prepared map content and round-persistent state. `map_restart`
creates a new match on the current map.

For console scripts that edit progression as the menu starts, use
`wait progression; unlock all` to wait for native account content.
