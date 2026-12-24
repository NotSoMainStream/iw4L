use super::*;
use crate::VehicleAssets;
use std::collections::BTreeSet;

const LENDERS: [(&str, &str); 1] = [("trainer", "boneyard")];
const MODELS: [&str; 3] = [
    "vehicle_little_bird_armed",
    "vehicle_little_bird_minigun_left",
    "vehicle_little_bird_minigun_right",
];
const WEAPONS: [&str; 3] = [
    "minigun_littlebird_spinnup",
    "minigun_littlebird",
    "littlebird_ffar",
];
const SOUNDS: [&str; 3] = [
    "littlebird_gatling_spinup",
    "littlebird_gatling_cooldown",
    "littlebird_gatling_fire",
];
const VEHICLE: &str = "littlebird";

pub(super) fn start(
    family: asset_core::FamilyId,
    profile: asset_core::RuntimeProfile,
    zone: &str,
) -> Option<async_task::Task<Option<VehicleAssets>>> {
    if profile != asset_core::RuntimeProfile::Campaign
        || asset_transport::iwpack::selected_pack_active()
        || asset_transport::iwpack::recording()
    {
        return None;
    }
    let (_, lender) = LENDERS
        .into_iter()
        .find(|(borrower, _)| zone.eq_ignore_ascii_case(borrower))?;
    let load = lane(family)?.vehicle_loader()?;
    let zone = zone.to_owned();
    Some(crate::spawn_load(async move {
        let started = std::time::Instant::now();
        match lend(family, lender, load) {
            Ok(assets) => {
                diag::info!(
                    World,
                    "{zone}: borrowed the Little Bird from {lender} in {} ms — {} materials, {} images, {} effects, {} sounds",
                    started.elapsed().as_millis(),
                    assets.materials.materials.len(),
                    assets.materials.images.len(),
                    assets.fx.len(),
                    assets.sound.sounds().len()
                );
                Some(assets)
            }
            Err(error) => {
                diag::warn!(World, "{zone}: no Little Bird from {lender}: {error}");
                None
            }
        }
    }))
}

fn lend(
    family: asset_core::FamilyId,
    lender: &str,
    load: crate::VehicleLoader,
) -> Result<VehicleAssets, String> {
    let version = asset_transport::zone_version(family).ok_or("zone version missing")?;
    let found = asset_transport::find_zone_file_version(&games_root()?, lender, version)?;
    let image = open_zone_shared(&found.path).map_err(|error| error.to_string())?;
    if image.game != family {
        return Err("zone belongs to another game".into());
    }
    trim(family, load(&found.path, &image)?)
}

fn trim(family: asset_core::FamilyId, mut assets: VehicleAssets) -> Result<VehicleAssets, String> {
    let models: BTreeSet<_> = MODELS.map(str::to_owned).into();
    assets.models.retain_names(&models);
    let mut keep = BTreeSet::new();
    for name in MODELS {
        let Some(asset_world::MapXModelSceneAsset::Captured { skel, .. }) =
            assets.models.get_name(name)
        else {
            return Err(format!("{name} is missing"));
        };
        keep.extend(skel.surface_materials.iter().flatten().map(|id| id.get()));
    }

    let weapons = &mut assets.weapons.weapons;
    weapons.retain_assets(
        |name| WEAPONS.iter().any(|kept| name.eq_ignore_ascii_case(kept)),
        |name| name.eq_ignore_ascii_case(VEHICLE),
    );
    let weapons = &*weapons;
    let ids = || 1..=weapons.len() as u32;
    let combat_fx = || ids().filter_map(|id| weapons.combat_fx_of(id));
    let effects = combat_fx().flat_map(|fx| {
        [
            &fx.view_flash_hint,
            &fx.world_flash_hint,
            &fx.view_shell_eject_hint,
            &fx.world_shell_eject_hint,
            &fx.view_last_shot_eject_hint,
            &fx.world_last_shot_eject_hint,
            &fx.explosion_hint,
        ]
        .into_iter()
        .flatten()
        .map(|name| asset_game::FxName::new(fx.namespace, name))
    });
    let trails = ids().flat_map(|id| {
        [
            weapons.proj_trail_of(id),
            weapons.proj_beacon_of(id),
            weapons.proj_ignition_of(id),
        ]
        .into_iter()
        .flatten()
    });
    assets.fx.retain_reachable(effects.chain(trails));
    assets.fx_models.keep_referenced(&assets.fx.model_hints());
    assets.weapons.tracers.retain_named(
        &combat_fx()
            .filter_map(|fx| fx.tracer_hint.clone())
            .collect(),
    );
    assets.weapons.projectiles.keep_referenced(
        &ids()
            .filter_map(|id| weapons.projectile_model_of(id))
            .map(|name| asset_model::ProjectileMeshKey::new(family, name))
            .collect(),
    );

    let sounds: Vec<&str> = SOUNDS
        .into_iter()
        .chain(
            ids()
                .filter_map(|id| weapons.sounds_of(id))
                .flat_map(|sounds| sounds.reachable_aliases()),
        )
        .chain(weapons.vehicle_engine().flat_map(|(_, engine)| {
            [
                &engine.idle_low,
                &engine.idle_high,
                &engine.engine_low,
                &engine.engine_high,
                &engine.startup,
                &engine.shutdown,
                &engine.idle,
                &engine.sustain,
                &engine.ramp_up,
                &engine.ramp_down,
            ]
            .into_iter()
            .filter_map(|name| name.as_deref())
        }))
        .chain(assets.fx.unique_type10_sound_hints())
        .collect();
    assets.sound = std::mem::take(&mut assets.sound).into_reachable(family, sounds);

    let projectile_keys = assets
        .weapons
        .projectiles
        .iter()
        .flat_map(|(_, entry)| entry.material_keys.iter().flatten());
    keep.extend(
        assets
            .fx
            .unique_material_keys()
            .into_iter()
            .chain(assets.weapons.tracers.material_keys())
            .chain(assets.fx_models.material_keys().cloned())
            .chain(projectile_keys.cloned())
            .filter_map(|key| {
                assets
                    .materials
                    .material_index_by_ns(key.namespace, &key.name)
            })
            .map(|index| index.order()),
    );
    let (materials, order) = std::mem::take(&mut assets.materials).into_subset(&keep);
    let mut compact = vec![usize::MAX; order.last().map_or(0, |last| last + 1)];
    for (new, old) in order.into_iter().enumerate() {
        compact[old] = new;
    }
    assets.models.remap_walk_materials(&compact);
    assets.materials = materials;
    Ok(assets)
}
