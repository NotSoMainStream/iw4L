use super::*;

const NAME: &str = "black_hawk_wings";
const CARRIER: (&str, &str) = ("vehicle_blackhawk_minigun_hero", "blackhawk_body_low");
const ARMORIES: [&str; 2] = ["vehicle_apache_mp", "vehicle_apache"];
const ARMORY_SKIN: &str = "vehicle_apache";
const PACKED: &[u8] = include_bytes!("../../../assets/black_hawk_wings.z");

struct Store {
    space: Bounds,
    lug: Point,
    scale: f32,
    pylon: Point,
}

const STORES: [Store; 2] = [
    Store {
        space: ([-73.0, -109.0, -128.0], [44.0, -80.0, -99.9]),
        lug: [-14.33, -94.33, -100.06],
        scale: 0.66,
        pylon: [34.0, 80.0, -79.35],
    },
    Store {
        space: ([-33.7, -73.4, -118.7], [47.9, -51.9, -100.6]),
        lug: [7.1, -62.75, -102.16],
        scale: 0.88,
        pylon: [34.0, 110.0, -79.3],
    },
];

struct Payload {
    mesh: Mesh,
    material: WalkLocalMaterialIndex,
}

pub(in crate::session_load) fn arm(
    scenes: &mut [&mut MapXModelSceneCatalog],
    materials: &mut MaterialCatalog,
) {
    let payload = scenes.iter().find_map(|models| lift(models, materials));
    for models in scenes {
        match fit_wings(models, materials, payload.as_ref()) {
            Ok(true) if payload.is_none() => {
                diag::warn!(World, "{NAME} are empty: no Apache to take weapons from");
            }
            Ok(_) => {}
            Err(error) => diag::warn!(World, "{NAME} were not fitted: {error}"),
        }
    }
}

fn lift(models: &MapXModelSceneCatalog, materials: &MaterialCatalog) -> Option<Payload> {
    ARMORIES.iter().find_map(|name| {
        let MapXModelSceneAsset::Captured { skel, .. } = models.get_name(name)? else {
            return None;
        };
        let (surface, material) = surface_wearing(skel, materials, ARMORY_SKIN)?;
        let mut mesh = Mesh {
            vertices: Vec::new(),
            indices: Vec::new(),
        };
        for store in &STORES {
            for side in [1.0, -1.0] {
                copy_store(skel, surface, store, side, &mut mesh)?;
            }
        }
        Some(Payload {
            mesh,
            material: WalkLocalMaterialIndex::from_walk(material),
        })
    })
}

fn copy_store(
    skel: &ModelSkel,
    surface: usize,
    store: &Store,
    side: f32,
    mesh: &mut Mesh,
) -> Option<()> {
    let (start, count) = skel.surface_index_ranges[surface];
    let mut moved = HashMap::new();
    for triangle in skel.indices[start..start + count].as_chunks::<3>().0 {
        if !triangle
            .iter()
            .all(|&at| holds(&store.space, &skel.positions[at as usize]))
        {
            continue;
        }
        for &at in triangle {
            mesh.indices.push(*moved.entry(at).or_insert_with(|| {
                let mut vertex = skel.packed_vertices[at as usize];
                for axis in 0..3 {
                    let from = skel.positions[at as usize][axis] - store.lug[axis];
                    let pylon = store.pylon[axis] * if axis == 1 { side } else { 1.0 };
                    vertex[axis * 4..][..4]
                        .copy_from_slice(&(pylon + from * store.scale).to_le_bytes());
                }
                mesh.vertices.push(vertex);
                mesh.vertices.len() as u32 - 1
            }));
        }
    }
    (!moved.is_empty()).then_some(())
}

fn fit_wings(
    models: &mut MapXModelSceneCatalog,
    materials: &mut MaterialCatalog,
    payload: Option<&Payload>,
) -> Result<bool, String> {
    let Some(MapXModelSceneAsset::Captured { skel, .. }) = models.get_name(CARRIER.0) else {
        return Ok(false);
    };
    let (body, skin) = surface_wearing(skel, materials, CARRIER.1).ok_or("the body is missing")?;
    let wings = unpack(PACKED)?;
    let material = add_material(materials, skin, &wings, NAME)?;
    let skel = models.captured_mut(CARRIER.0).ok_or("model vanished")?;
    let slot = attach(skel, body, Some(material), &wings.mesh);
    show_from_afar(skel, slot);
    if let Some(payload) = payload {
        let slot = attach(skel, body, Some(payload.material), &payload.mesh);
        show_from_afar(skel, slot);
    }
    Ok(true)
}

fn show_from_afar(skel: &mut ModelSkel, shown: usize) {
    fn repeat<T: Clone>(rows: &mut Vec<T>, from: usize, to: usize) {
        rows.insert(to, rows[from].clone());
    }
    for lod in 1..skel.lod_surf_span.len() {
        let (first, count) = skel.lod_surf_span[lod];
        if count == 0 {
            continue;
        }
        let slot = usize::from(first + count);
        repeat(&mut skel.surface_vertex_ranges, shown, slot);
        repeat(&mut skel.surface_index_ranges, shown, slot);
        repeat(&mut skel.surface_materials, shown, slot);
        repeat(&mut skel.surface_part_bits, shown, slot);
        repeat(&mut skel.surface_deformed, shown, slot);
        repeat(&mut skel.surface_vert_list_count, shown, slot);
        skel.lod_surf_span[lod].1 += 1;
        for span in &mut skel.lod_surf_span[lod + 1..] {
            if usize::from(span.0) >= slot {
                span.0 += 1;
            }
        }
    }
}
