# First-person helicopter pilot

Use `littlebird`, `apache` or `blackhawk` in a live game with cheats enabled. Press melee (V by default) from chase view to enter the cockpit. Look down toward your lap to see the seated pilot. The Apache and Black Hawk have taller instrument panels, so the controls sit below the forward view.

* Move forward, back or sideways to tilt the cyclic between your knees. The right glove moves with the stick.
* Climb or descend to raise or lower the collective beside your left thigh. The left glove follows it.
* Release the controls to see them return to neutral. Looking around alone leaves the hands on the controls.
* Cycle the view again. The pilot disappears in chase view, the Apache thermal sight and the Black Hawk side minigun view.

## Rendering

The local renderer checks the linked pilot camera, the active helmet display and the camera position in aircraft coordinates. The cockpit variant has its own geometry cache entry. The renderer builds the limbs from rings and uses the cockpit material for lighting. It assigns the cyclic and collective their own transforms, blends the sleeves toward the wrists and updates the two transforms from local movement commands each frame. This adds no flight or network state.

The seat positions, control bounds and material samples in `crates/render_frontend/src/presentation_anim/occupancy/script_model/pilot.rs` correspond to the three cockpit meshes. Recheck them after replacing cockpit art. Compare the grip against fixed panel edges while steering, then look down fully to check the knees and left hand.
