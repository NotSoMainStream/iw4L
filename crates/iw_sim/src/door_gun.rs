use xmodel_runtime::TagRotation;

pub const ROPE_REACH: f32 = 3.95;
pub const ROPE_SLIDE: f32 = 3.15;

pub fn rope_travel(left: f32) -> f32 {
    let t = ((ROPE_SLIDE - left) / (ROPE_SLIDE - 0.55)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

pub const REST_YAW: f32 = -90.0;
const YAW_SPAN: [f32; 2] = [-30.0, 50.0];
const PITCH_SPAN: [f32; 2] = [-12.0, 40.0];

pub fn limit([pitch, yaw, _]: [f32; 3], carrier_yaw: f32) -> [f32; 3] {
    let rest = carrier_yaw + REST_YAW;
    let [right, left] = YAW_SPAN;
    let turned = math_iw4::angle_subtract(yaw, rest).clamp(right, left);
    let [up, down] = PITCH_SPAN;
    [
        math_iw4::angle_subtract(pitch, 0.0).clamp(up, down),
        math_iw4::angle_subtract(rest + turned, 0.0),
        0.0,
    ]
}

pub fn aim(view: [f32; 3], carrier: [f32; 3]) -> [f32; 2] {
    let toward = math_iw4::angle_vectors(view).0;
    let [pitch, yaw, _] = math_iw4::vect_to_angles(
        math_iw4::angles_to_axis(carrier).map(|axis| (0..3).map(|i| axis[i] * toward[i]).sum()),
    );
    [
        math_iw4::angle_subtract(pitch, 0.0),
        math_iw4::angle_subtract(yaw, REST_YAW),
    ]
}

pub fn turned_parts([pitch, yaw]: [f32; 2]) -> [TagRotation; 2] {
    [
        TagRotation {
            tag: "tag_turret".into(),
            angles: [0.0, yaw, 0.0],
        },
        TagRotation {
            tag: "tag_barrel".into(),
            angles: [pitch, 0.0, 0.0],
        },
    ]
}
