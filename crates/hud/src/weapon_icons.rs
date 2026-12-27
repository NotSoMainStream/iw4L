use std::collections::HashMap;

use asset_model::ModelSkel;
use asset_world::MapXModelSceneAsset;
use glam::{Vec2, Vec3};
use sim::weapon_panel::{APACHE_TUBES, Gun};

use crate::images::{HUD_CHROME_NAMESPACE, HudImages};

const SAMPLES: usize = 4;
const LIGHT: Vec3 = Vec3::new(-0.5, 0.65, 0.57);
const SHADE: [f32; 2] = [0.62, 1.0];
const OUTLINE: f32 = 0.62;
const OUTLINE_ALPHA: f32 = 0.85;
const SHADOW: f32 = 0.9;
const SHADOW_ALPHA: f32 = 0.5;
const SHADOW_DROP: f32 = 0.6;
const MOUNT: [f32; 3] = [4.0, 5.8, 8.0];
const RIM: f32 = 1.35;
const MISSILE_LENGTH: f32 = 36.0;

#[derive(Clone, Copy)]
pub(crate) enum Icon {
    Gun(Gun),
    Missile,
    Pod(u8),
    Rocket(u8),
}

impl Icon {
    pub(crate) fn material(self) -> &'static str {
        match self {
            Icon::Gun(Gun::Twin) => "helicopter_weapons_twin",
            Icon::Gun(Gun::Chain) => "helicopter_weapons_chain",
            Icon::Gun(Gun::Side) => "helicopter_weapons_side",
            Icon::Missile => "helicopter_weapons_missile",
            Icon::Pod(APACHE_TUBES) => "helicopter_weapons_large_pod",
            Icon::Pod(_) => "helicopter_weapons_small_pod",
            Icon::Rocket(APACHE_TUBES) => "helicopter_weapons_large_rocket",
            Icon::Rocket(_) => "helicopter_weapons_small_rocket",
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Models<'a> {
    pub scene: Option<&'a assets::PreparedSceneModels>,
    pub projectiles: Option<&'a assets::PreparedProjectileMeshes>,
}

impl<'a> Models<'a> {
    fn find(self, names: &[&str]) -> Option<&'a ModelSkel> {
        names.iter().find_map(|name| {
            let scene = self.scene.and_then(|scene| match scene.0.get_name(name) {
                Some(MapXModelSceneAsset::Captured { skel, .. }) => Some(skel.as_ref()),
                _ => None,
            });
            scene.or_else(|| {
                let entry = self.projectiles?.0.get(HUD_CHROME_NAMESPACE, name)?;
                Some(entry.skel.as_ref())
            })
        })
    }
}

#[derive(Default)]
pub(crate) struct IconSheet {
    unit: f32,
    sizes: HashMap<&'static str, Vec2>,
}

impl IconSheet {
    fn begin(&mut self, unit: f32) {
        if self.unit != unit {
            self.unit = unit;
            self.sizes.clear();
        }
    }
}

pub(crate) fn size(
    images: &mut HudImages,
    models: Models<'_>,
    icon: Icon,
    unit: f32,
) -> Option<Vec2> {
    images.drawn_icons.begin(unit);
    if let Some(size) = images.drawn_icons.sizes.get(icon.material()) {
        return Some(*size);
    }
    let Some((width, height, rgba)) = draw(models, icon, unit) else {
        diag::warn_once!(Ui, "a helicopter weapon icon has no model to draw from");
        return None;
    };
    let size = Vec2::new(width as f32, height as f32);
    images.publish_drawn(icon.material(), width, height, rgba);
    images.drawn_icons.sizes.insert(icon.material(), size);
    Some(size)
}

pub(crate) fn margin(unit: f32) -> f32 {
    (3.0 * unit).ceil()
}

pub(crate) fn pod_radius(tubes: u8) -> f32 {
    let gun = if tubes == APACHE_TUBES {
        Gun::Chain
    } else {
        Gun::Twin
    };
    gun.pod_width() as f32 * 0.5
}

pub(crate) fn pod_center(tubes: u8, unit: f32) -> Vec2 {
    let radius = (pod_radius(tubes) * unit).ceil();
    let corner = Vec2::splat(margin(unit));
    corner + Vec2::new(radius, (MOUNT[0] * unit).round() + radius)
}

pub(crate) fn tubes(count: u8, unit: f32) -> impl Iterator<Item = Vec2> {
    let rings: &'static [(u8, f32, f32)] = if count == APACHE_TUBES {
        &[(12, 0.735, 90.0), (6, 0.375, 90.0), (1, 0.0, 0.0)]
    } else {
        &[(6, 0.56, 120.0), (1, 0.0, 0.0)]
    };
    let radius = pod_radius(count) * unit;
    rings.iter().flat_map(move |&(n, from_center, start)| {
        (0..n).map(move |i| {
            let turn = (start - 360.0 * f32::from(i) / f32::from(n)).to_radians();
            (Vec2::new(turn.cos(), -turn.sin()) * from_center * radius).round()
        })
    })
}

fn tube_radius(count: u8, unit: f32) -> f32 {
    let share = if count == APACHE_TUBES { 0.157 } else { 0.238 };
    pod_radius(count) * unit * share
}

fn draw(models: Models<'_>, icon: Icon, unit: f32) -> Option<(u32, u32, Vec<u8>)> {
    let layer = match icon {
        Icon::Gun(Gun::Twin) => {
            let skel = models.find(&["vehicle_little_bird_minigun_left"])?;
            let view = View {
                right: Vec3::X,
                up: Vec3::Z,
                toward: Vec3::NEG_Y,
            };
            let length = Gun::Twin.width() as f32 / TWIN_SPREAD;
            silhouette(&triangles(skel, &[]), view, Fit::Width(length), unit)?
        }
        Icon::Gun(Gun::Chain) => {
            let skel = models.find(&["vehicle_apache_mp", "vehicle_apache"])?;
            let view = View {
                right: Vec3::X,
                up: Vec3::Z,
                toward: Vec3::NEG_Y,
            };
            let length = Fit::Width(Gun::Chain.width() as f32);
            silhouette(
                &triangles(skel, &["barrel_animate_jnt"]),
                view,
                length,
                unit,
            )?
        }
        Icon::Gun(Gun::Side) => {
            let skel = models.find(&["vehicle_blackhawk_minigun_hero"])?;
            let view = View {
                right: Vec3::NEG_Y,
                up: Vec3::Z,
                toward: Vec3::X,
            };
            let parts = ["barrel_animate_jnt", "spin_jnt", "turret_animate_jnt"];
            let length = Fit::Width(Gun::Side.width() as f32);
            silhouette(&triangles(skel, &parts), view, length, unit)?
        }
        Icon::Missile => {
            let skel = models.find(&["projectile_hellfire_missile"])?;
            let view = View {
                right: Vec3::new(0.0, -1.0, -1.0).normalize(),
                up: Vec3::X,
                toward: Vec3::new(0.0, -1.0, 1.0).normalize(),
            };
            let length = Fit::Height(MISSILE_LENGTH);
            silhouette(&triangles(skel, &[]), view, length, unit)?
        }
        Icon::Pod(count) => pod(count, unit),
        Icon::Rocket(count) => {
            let radius = tube_radius(count, unit);
            let half = radius.ceil() + 1.0;
            let side = half as usize * 2;
            let layer = Layer::sample(side, side, |at| {
                let from_center = at - Vec2::splat(half);
                (from_center.length() <= radius)
                    .then(|| 0.9 + 0.1 * round_light(from_center.x / radius * 0.5 + 0.5))
            });
            return Some((side as u32, side as u32, layer.plain()));
        }
    };
    Some((
        layer.width as u32,
        layer.height as u32,
        layer.outlined(unit),
    ))
}

pub(crate) const TWIN_SPREAD: f32 = 1.09;

fn round_light(across: f32) -> f32 {
    (-((across - 0.36) / 0.34).powi(2)).exp()
}

fn pod(count: u8, unit: f32) -> Layer {
    let radius = pod_radius(count) * unit;
    let tube = tube_radius(count, unit);
    let center = pod_center(count, unit);
    let centers: Vec<Vec2> = tubes(count, unit).collect();
    let [mount, narrow, wide] = MOUNT.map(|units| units * unit);
    let size = center + Vec2::splat(radius.ceil() + margin(unit));
    Layer::sample(size.x as usize, size.y as usize, |at| {
        let from_center = at - center;
        let across = from_center.x / radius * 0.5 + 0.5;
        if from_center.length() > radius {
            let below_top = (from_center.y + radius + mount) / (2.0 * mount);
            let half = narrow + (wide - narrow) * below_top;
            let on_mount = (0.0..=1.0).contains(&below_top) && from_center.x.abs() <= half;
            return on_mount.then(|| 0.7 + 0.25 * round_light(from_center.x / half * 0.5 + 0.5));
        }
        if from_center.length() > radius - RIM * unit {
            return Some(0.86 + 0.14 * round_light(across));
        }
        let near = centers
            .iter()
            .map(|tube| tube.distance(from_center))
            .fold(f32::MAX, f32::min);
        Some(if near > tube {
            0.09
        } else if near > tube - 0.7 * unit {
            0.38
        } else {
            0.05
        })
    })
}

struct View {
    right: Vec3,
    up: Vec3,
    toward: Vec3,
}

enum Fit {
    Width(f32),
    Height(f32),
}

fn triangles(skel: &ModelSkel, parts: &[&str]) -> Vec<[Vec3; 3]> {
    let wanted = |vertex: usize| {
        parts.is_empty()
            || skel
                .vert_skin
                .get(vertex)
                .and_then(|skin| skel.bone_names.get(usize::from(skin.bones[0])))
                .is_some_and(|bone| parts.contains(&bone.as_str()))
    };
    skel.surfaces_for_lod(0)
        .filter_map(|surface| skel.surface_index_ranges.get(surface))
        .filter_map(|&(start, count)| skel.indices.get(start..start + count))
        .flat_map(|indices| indices.as_chunks::<3>().0)
        .map(|corners| corners.map(|index| index as usize))
        .filter(|corners| corners.iter().all(|&vertex| wanted(vertex)))
        .filter_map(|[a, b, c]| {
            let corner = |vertex: usize| skel.positions.get(vertex).copied().map(Vec3::from_array);
            Some([corner(a)?, corner(b)?, corner(c)?])
        })
        .collect()
}

fn silhouette(triangles: &[[Vec3; 3]], view: View, fit: Fit, unit: f32) -> Option<Layer> {
    let seen: Vec<[Vec3; 3]> = triangles
        .iter()
        .map(|corners| {
            corners.map(|at| Vec3::new(at.dot(view.right), at.dot(view.up), at.dot(view.toward)))
        })
        .collect();
    let low = seen.iter().flatten().copied().reduce(Vec3::min)?;
    let high = seen.iter().flatten().copied().reduce(Vec3::max)?;
    let extent = high - low;
    let scale = match fit {
        Fit::Width(units) => units * unit / extent.x,
        Fit::Height(units) => units * unit / extent.y,
    };
    if !scale.is_finite() {
        return None;
    }
    let edge = margin(unit);
    let width = ((extent.x * scale).round() + 2.0 * edge) as usize;
    let height = ((extent.y * scale).round() + 2.0 * edge) as usize;
    let (columns, rows) = (width * SAMPLES, height * SAMPLES);
    let mut nearest = vec![f32::MIN; columns * rows];
    let mut light = vec![0.0f32; columns * rows];
    let sun = LIGHT.normalize();
    for corners in &seen {
        let normal = (corners[1] - corners[0])
            .cross(corners[2] - corners[0])
            .normalize_or_zero();
        let facing = if normal.z < 0.0 { -normal } else { normal };
        let lit = (facing.dot(sun).max(0.0) * 1.25).min(1.0);
        let [a, b, c] = corners.map(|at| {
            let x = (at.x - low.x) * scale + edge;
            let y = (high.y - at.y) * scale + edge;
            Vec3::new(x * SAMPLES as f32, y * SAMPLES as f32, at.z)
        });
        let area = (b - a).truncate().perp_dot((c - a).truncate());
        if area.abs() < 1e-6 {
            continue;
        }
        let from = a.min(b).min(c).max(Vec3::ZERO);
        let to = a.max(b).max(c);
        for row in from.y as usize..(to.y.ceil() as usize + 1).min(rows) {
            for column in from.x as usize..(to.x.ceil() as usize + 1).min(columns) {
                let at = Vec2::new(column as f32 + 0.5, row as f32 + 0.5);
                let to_c = (at - a.truncate()).perp_dot((c - a).truncate()) / area;
                let to_b = (b - a).truncate().perp_dot(at - a.truncate()) / area;
                if to_c < 0.0 || to_b < 0.0 || to_c + to_b > 1.0 {
                    continue;
                }
                let depth = a.z + (b.z - a.z) * to_c + (c.z - a.z) * to_b;
                let cell = row * columns + column;
                if depth > nearest[cell] {
                    nearest[cell] = depth;
                    light[cell] = SHADE[0] + (SHADE[1] - SHADE[0]) * lit;
                }
            }
        }
    }
    Some(Layer::sample(width, height, |at| {
        let cell = (at.y * SAMPLES as f32) as usize * columns + (at.x * SAMPLES as f32) as usize;
        (nearest[cell] > f32::MIN).then(|| light[cell])
    }))
}

struct Layer {
    width: usize,
    height: usize,
    cover: Vec<f32>,
    light: Vec<f32>,
}

impl Layer {
    fn sample(width: usize, height: usize, shade: impl Fn(Vec2) -> Option<f32>) -> Self {
        let mut cover = Vec::with_capacity(width * height);
        let mut light = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let (mut hits, mut sum) = (0, 0.0);
                for cell in 0..SAMPLES * SAMPLES {
                    let inside = Vec2::new((cell % SAMPLES) as f32, (cell / SAMPLES) as f32);
                    let at = Vec2::new(x as f32, y as f32)
                        + (inside + Vec2::splat(0.5)) / SAMPLES as f32;
                    if let Some(shade) = shade(at) {
                        hits += 1;
                        sum += shade;
                    }
                }
                cover.push(hits as f32 / (SAMPLES * SAMPLES) as f32);
                light.push(sum / hits.max(1) as f32);
            }
        }
        Self {
            width,
            height,
            cover,
            light,
        }
    }

    fn plain(&self) -> Vec<u8> {
        self.cover
            .iter()
            .zip(&self.light)
            .flat_map(|(&cover, &light)| pixel(light, cover))
            .collect()
    }

    fn outlined(&self, unit: f32) -> Vec<u8> {
        let reach = (OUTLINE * unit).max(1.0);
        let edged: Vec<f32> = (0..self.cover.len())
            .map(|cell| {
                let cover = self.cover[cell];
                cover + (1.0 - cover) * self.nearby(cell, reach) * OUTLINE_ALPHA
            })
            .collect();
        let shadow = self.shadow(&edged, unit);
        edged
            .iter()
            .zip(shadow)
            .zip(self.cover.iter().zip(&self.light))
            .flat_map(|((&edged, shadow), (&cover, &light))| {
                let alpha = edged + (1.0 - edged) * shadow * SHADOW_ALPHA;
                pixel(light * cover / alpha.max(1e-3), alpha)
            })
            .collect()
    }

    fn nearby(&self, cell: usize, reach: f32) -> f32 {
        let (x, y) = ((cell % self.width) as i32, (cell / self.width) as i32);
        let span = reach.ceil() as i32;
        let mut most = 0.0f32;
        for (dy, dx) in (-span..=span).flat_map(|dy| (-span..=span).map(move |dx| (dy, dx))) {
            let fade = (reach + 0.5 - ((dx * dx + dy * dy) as f32).sqrt()).clamp(0.0, 1.0);
            most = most.max(fade * at(&self.cover, self.width, x + dx, y + dy));
        }
        most
    }

    fn shadow(&self, edged: &[f32], unit: f32) -> Vec<f32> {
        let soft = SHADOW * unit;
        let drop = (SHADOW_DROP * unit).round() as i32;
        let span = (soft * 2.0).ceil() as i32;
        let weights: Vec<f32> = (-span..=span)
            .map(|step| (-0.5 * (step as f32 / soft).powi(2)).exp())
            .collect();
        let total: f32 = weights.iter().sum();
        let blur = |from: &[f32], step: [i32; 2], shift: i32| -> Vec<f32> {
            (0..from.len())
                .map(|cell| {
                    let x = (cell % self.width) as i32 - shift;
                    let y = (cell / self.width) as i32 - shift;
                    (-span..=span)
                        .zip(&weights)
                        .map(|(k, weight)| {
                            weight * at(from, self.width, x + k * step[0], y + k * step[1])
                        })
                        .sum::<f32>()
                        / total
                })
                .collect()
        };
        blur(&blur(edged, [1, 0], drop), [0, 1], 0)
    }
}

fn at(cells: &[f32], width: usize, x: i32, y: i32) -> f32 {
    if x < 0 || y < 0 || x as usize >= width {
        return 0.0;
    }
    let cell = y as usize * width + x as usize;
    cells.get(cell).copied().unwrap_or(0.0)
}

fn pixel(light: f32, alpha: f32) -> [u8; 4] {
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    let light = byte(light);
    [light, light, light, byte(alpha)]
}
