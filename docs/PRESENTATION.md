# Presentation publications
`render_fx::PresentedFireFx` owns receipts for one world and replay timeline.
A receipt identifies a fire cause and product, with pellet/segment identity for
tracer, impact, glass and marks. Positions, normals, surface and target are
result data. Authority replaces that data; conflicting authority is refused.
| product | prediction | authority |
|---|---|---|
| muzzle/brass | create when available | retain success or retry refusal |
| tracer/transient impact | create when available | retain success or retry using authoritative result |
| marks | defer | schedule mark emission once |
| glass | defer | evaluate authoritative segment once, including zero hits |
`execute` admits scope/verdict/budget before invoking creation. It records
success after creation returns. Dependency and allocation refusals remain
retryable; intentional tracer interval skips are terminal. Marks report
Scheduled, separately from Created: a scheduled effect can later encounter a
receiver/material refusal in the mark subsystem.
Impact effects carry Transient or Marks emission policy through runners,
emitted children, impacts, deaths and trails. Transient effects cannot emit
decals; Marks effects simulate child motion without drawing particles,
models/lights/trails or playing sounds.
Expiration runs once per presentation frame, including idle frames. Receipts and
tracer shot decisions retain a 5000 ms horizon; the receipt bound is 8192
products. Saturation refuses admission rather than evicting recent successes.
World/timeline replacement or clock rewind resets the scope; i32 wrap remains
legal. Late delivery after expiry may create a fresh product. `fx_dump` reports
scope/time, product budget refusals, receipt size/capacity and sweep costs.
`asset_material::UiImagePublication` owns material mappings, preview policy,
zone payloads and archive indices. Shell/match installation selects privately
prepared products. A late shell completion cannot replace an installed match.
HUD caches and class/loading previews adopt publication identity. Shell previews
use this publication; gameplay archive image plans begin with the first match
and remain shared. Menu overlays replace maps and caches when menus change.
Installation revisions cover relevant file metadata, following game symlinks.
Unix revisions also include inode/change time. A new load checks the revision;
there is no automatic file watcher. Archive indices retain opened readers, so
atomic file replacement preserves old readers for referenced publications.
In-place corruption is refused through archive length/CRC validation.

`EditorWeaponCatalog` exposes map-independent selection and class admission;
it cannot be installed as `PreparedWeapons`. Match admission additionally
checks prepared FPV assemblies and map-selected hands. Appearance selection
keeps NativeReady, BaseByPolicy and DeclaredUnavailable separately for view and
world models. Render consumers retain refusal reasons and do not replace a
declared unavailable model with the base weapon.

Accepted pellet impacts publish independently of FX, keyed by installation, timeline and shot/pellet/segment.
Replay reuses retained snapshot metadata; a retention gap restores the cosmetic checkpoint before applying retained occurrences.
Corpse identity includes an authority spawn sequence, and corpse equipment/team appearance is captured at death.
Cosmetic physics keeps its canonical hull and mask during recovery; incomplete collision refuses activation.
FX pieces freeze analytic spin only after supported low motion; angular torque is not simulated.

Every flyable Little Bird, Apache and Black Hawk cockpit uses the compact helmet display.
A helicopter without working weapons still receives the flight display.
A split cross marks the aim point. The upper heading tape scrolls in five-degree steps,
with fifteen-degree labels and the current heading boxed. The broken horizon moves with
view pitch and aircraft bank inside a clipped central field. Pitch uses an approximate
angular scale. Thin strokes are drawn as quads at their actual angle.
Ground speed is in MPH. Terrain clearance is in feet above the surface traced beneath
the aircraft hull. A vertical tape moves in ten-foot steps beside the clearance reading.
An unavailable surface displays `---` and hides the tape. Climb remains in FPM. The
winged circle and lower bar show horizontal ground drift relative to the view. They do
not measure aerodynamic slip or project an impact point. The amber low-clearance cue
appears below twelve feet during descent or forward motion. Chase, remote gunner and
side gun views keep their own sights. The weapons panel keeps its existing placement.

The weapons panel draws its guns and Hellfires from the loaded models: `weapon_icons.rs`
projects the parts of the model from the side, shades them and adds an outline and a
shadow, at the pixel size of the current surface. It does so the first time a panel needs
an icon and again when the surface scale changes. The rocket pods are drawn in code. Tube
counts live in `iw_sim`'s `weapon_panel.rs`, which also sets how many rockets a helicopter
carries.
