# First-person helicopter pilot

Use `littlebird`, `apache` or `blackhawk` in a live game with cheats enabled. Press melee (V by default) from chase view to enter the cockpit. Look down toward your lap to see the seated pilot. The Apache and Black Hawk have taller instrument panels, so the controls sit below the forward view.

* Move forward, back or sideways to tilt the cyclic between your knees. The right glove moves with the stick.
* Climb or descend to raise or lower the collective beside your left thigh. The left glove follows it.
* Release the controls to see them return to neutral. Looking around alone leaves the hands on the controls.
* Cycle the view again. The pilot disappears in chase view, the Apache thermal sight and the Black Hawk side minigun view.

## Rendering

The local renderer checks the linked pilot camera, the active helmet display and the camera position in aircraft coordinates. The cockpit variant has its own geometry cache entry. The pilot wears the player's first-person arms and gloves when available. The renderer uses the equipped viewmodel's hand selection, then tries compatible first-person arm models loaded for the map. It takes the legs from the highest detail level of a loaded soldier, preferring the uniform that shares the most words with the name of the arms, then pilots and assault uniforms. The soldier's arms also work as a fallback. Clothing and gloves can vary by map. Only available parts are drawn.

The rig uses the soldier's original materials and skin weights. It bends the hips and knees, poses individual finger joints around both grips and moves the wrists with the cyclic and collective. The forearms follow each wrist from the elbow. The left hand wraps the collective with the thumb forward, along the slope of the lever. The renderer cuts the body at the hips and leaves out loose gear such as pouches and magazines that hangs only from the waist. This adds no flight or network state.

The seat positions and control bounds in `crates/render_frontend/src/presentation_anim/occupancy/script_model/pilot.rs` correspond to the three cockpit meshes. The soldier pose lives in `pilot/soldier.rs` beside it. Recheck both after replacing cockpit art. Compare the grip against fixed panel edges while steering, then look down fully to check the knees and left hand.
