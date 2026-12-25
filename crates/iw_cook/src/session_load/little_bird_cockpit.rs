use asset_core::WalkLocalMaterialIndex;
use asset_iw4::size::GFX_PACKED_VERTEX;
use asset_material::{AssetRef, AuthoredImage, MaterialCatalog};
use asset_model::ModelSkel;
use asset_world::{MapXModelSceneAsset, MapXModelSceneCatalog};
use std::{collections::HashMap, io::Read, sync::Arc};

type Point = [f32; 3];
type Vertex = [u8; GFX_PACKED_VERTEX];

const MODELS: [&str; 2] = ["vehicle_little_bird_armed", "vehicle_little_bird_bench"];
const NAME: &str = "little_bird_cockpit";
const PACKED: &[u8] = include_bytes!("../../assets/little_bird_cockpit.z");
const COLOR: u8 = 2;
const NORMAL: u8 = 5;
const SPECULAR: u8 = 8;
const REPLACED: [(Point, Point); 4] = [
    ([14.0, 5.0, -61.0], [25.0, 25.0, -38.0]),
    ([14.0, -25.0, -61.0], [25.0, -5.0, -38.0]),
    ([19.0, -5.0, -79.0], [78.0, 5.0, -22.0]),
    ([20.0, -30.0, -75.0], [75.0, 30.0, -40.0]),
];

struct Cockpit {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    images: [(u8, Vec<u8>); 3],
}

pub(super) fn fit(
    models: &mut MapXModelSceneCatalog,
    materials: &mut MaterialCatalog,
) -> Result<(), String> {
    let mut cockpit = None;
    for name in MODELS {
        let Some(MapXModelSceneAsset::Captured { skel, .. }) = models.get_name(name) else {
            continue;
        };
        let Some(body) = body_surface(skel, materials) else {
            continue;
        };
        if cockpit.is_none() {
            let parts = unpack()?;
            let material = add_material(materials, body.1, &parts)?;
            cockpit = Some((parts, material));
        }
        let (parts, material) = cockpit.as_ref().unwrap();
        let skel = models.captured_mut(name).ok_or("model vanished")?;
        strip(skel, body.0);
        attach(skel, body.0, *material, parts);
    }
    Ok(())
}

fn unpack() -> Result<Cockpit, String> {
    let mut bytes = Vec::new();
    flate2::read::ZlibDecoder::new(PACKED)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    let mut rest = bytes.as_slice();
    let mut section = || {
        let (length, tail) = rest.split_first_chunk::<4>()?;
        let (body, tail) = tail.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        rest = tail;
        Some(body)
    };
    let mut next = || section().ok_or("cockpit data is cut short");
    Ok(Cockpit {
        vertices: next()?.as_chunks().0.to_vec(),
        indices: next()?
            .as_chunks()
            .0
            .iter()
            .map(|index| u32::from(u16::from_le_bytes(*index)))
            .collect(),
        images: [
            (COLOR, next()?.to_vec()),
            (NORMAL, next()?.to_vec()),
            (SPECULAR, next()?.to_vec()),
        ],
    })
}

fn body_surface(skel: &ModelSkel, materials: &MaterialCatalog) -> Option<(usize, usize)> {
    skel.surfaces_for_lod(0)
        .filter_map(|surface| {
            let material = skel.surface_materials[surface]?.get();
            materials
                .materials
                .get(material)?
                .name
                .as_str()
                .ends_with("little_bird_body")
                .then_some((surface, material))
        })
        .max_by_key(|&(surface, _)| skel.surface_index_ranges[surface].1)
}

fn add_material(
    materials: &mut MaterialCatalog,
    body: usize,
    cockpit: &Cockpit,
) -> Result<WalkLocalMaterialIndex, String> {
    let mut material = materials.materials[body].clone();
    material.name = AssetRef::from(format!("mc/mtl_{NAME}").as_str());
    for texture in &mut material.textures {
        let Some((_, bytes)) = cockpit
            .images
            .iter()
            .find(|(semantic, _)| *semantic == texture.semantic)
        else {
            continue;
        };
        let source = texture.image.ok_or("the body texture is missing")?;
        let decoded = asset_material::decode_iwi_texture(bytes, texture.sampler_state)?;
        let image = AuthoredImage {
            name: AssetRef::from(format!("{NAME}_{}", texture.semantic).as_str()),
            width: decoded.texture_descriptor.size.width as u16,
            height: decoded.texture_descriptor.size.height as u16,
            level_count: decoded.texture_descriptor.mip_level_count as u8,
            payload: Vec::new().into(),
            decoded: Some(Arc::new(decoded)),
            decoded_variant: None,
            decoded_by: None,
            pending_decode: None,
            ..materials.images[source].clone()
        };
        texture.image = Some(materials.link_image(image));
    }
    Ok(WalkLocalMaterialIndex::from_walk(
        materials.link_material(material),
    ))
}

fn strip(skel: &mut ModelSkel, surface: usize) {
    let (start, count) = skel.surface_index_ranges[surface];
    let range = start..start + count;
    let mut joined = HashMap::new();
    let mut parent = Vec::new();
    let corners: Vec<usize> = skel.indices[range.clone()]
        .iter()
        .map(|&index| {
            let key = skel.positions[index as usize].map(|v| (v * 100.0).round() as i32);
            *joined.entry(key).or_insert_with(|| {
                parent.push(parent.len());
                parent.len() - 1
            })
        })
        .collect();
    fn root(parent: &mut [usize], mut node: usize) -> usize {
        while parent[node] != node {
            parent[node] = parent[parent[node]];
            node = parent[node];
        }
        node
    }
    for triangle in corners.as_chunks::<3>().0 {
        let [a, b, c] = triangle.map(|corner| root(&mut parent, corner));
        parent[b] = a;
        let c = root(&mut parent, c);
        parent[c] = root(&mut parent, a);
    }
    let mut bounds: HashMap<usize, (Point, Point)> = HashMap::new();
    for (&corner, &index) in corners.iter().zip(&skel.indices[range.clone()]) {
        let at = skel.positions[index as usize];
        let (low, high) = bounds.entry(root(&mut parent, corner)).or_insert((at, at));
        for axis in 0..3 {
            low[axis] = low[axis].min(at[axis]);
            high[axis] = high[axis].max(at[axis]);
        }
    }
    bounds.retain(|_, (low, high)| {
        REPLACED
            .iter()
            .any(|(from, to)| (0..3).all(|axis| low[axis] >= from[axis] && high[axis] <= to[axis]))
    });
    for (triangle, corner) in skel.indices[range]
        .as_chunks_mut::<3>()
        .0
        .iter_mut()
        .zip(corners.iter().step_by(3))
    {
        if bounds.contains_key(&root(&mut parent, *corner)) {
            *triangle = [triangle[0]; 3];
        }
    }
}

fn attach(skel: &mut ModelSkel, body: usize, material: WalkLocalMaterialIndex, cockpit: &Cockpit) {
    let slot = skel.surfaces_for_lod(0).end;
    let vertices = (skel.positions.len(), cockpit.vertices.len());
    let indices = (skel.indices.len(), cockpit.indices.len());
    let skin = skel.vert_skin[skel.surface_vertex_ranges[body].0];
    skel.positions.extend(cockpit.vertices.iter().map(|vertex| {
        [0, 4, 8].map(|at| f32::from_le_bytes(vertex[at..at + 4].try_into().unwrap()))
    }));
    skel.packed_vertices
        .extend(cockpit.vertices.iter().copied());
    skel.vert_skin.extend(std::iter::repeat_n(skin, vertices.1));
    skel.rigid_verts += vertices.1;
    skel.indices.extend(
        cockpit
            .indices
            .iter()
            .map(|&index| index + vertices.0 as u32),
    );
    skel.surface_vertex_ranges.insert(slot, vertices);
    skel.surface_index_ranges.insert(slot, indices);
    skel.surface_materials.insert(slot, Some(material));
    let bits = skel.surface_part_bits[body];
    skel.surface_part_bits.insert(slot, bits);
    let deformed = skel.surface_deformed[body];
    skel.surface_deformed.insert(slot, deformed);
    let lists = skel.surface_vert_list_count[body];
    skel.surface_vert_list_count.insert(slot, lists);
    skel.lod_surf_span[0].1 += 1;
    for span in &mut skel.lod_surf_span[1..] {
        if usize::from(span.0) >= slot {
            span.0 += 1;
        }
    }
}
