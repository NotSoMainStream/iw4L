use super::*;
use crate::VehicleAssets;
use std::collections::BTreeSet;

struct Loan {
    name: &'static str,
    lender: &'static str,
    sound_lender: Option<&'static str>,
    borrowers: &'static [&'static str],
    vehicle: &'static str,
    models: &'static [&'static str],
    weapons: &'static [&'static str],
    missile_sounds: &'static [(&'static str, &'static str)],
    sounds: &'static [&'static str],
    overlays: &'static [&'static str],
}

const LOANS: [Loan; 3] = [
    Loan {
        name: "Little Bird",
        lender: "boneyard",
        sound_lender: None,
        borrowers: &["trainer"],
        vehicle: "littlebird",
        models: &[
            "vehicle_little_bird_armed",
            "vehicle_little_bird_minigun_left",
            "vehicle_little_bird_minigun_right",
        ],
        weapons: &[
            "minigun_littlebird_spinnup",
            "minigun_littlebird",
            "littlebird_ffar",
        ],
        missile_sounds: &[],
        sounds: &[
            "littlebird_gatling_spinup",
            "littlebird_gatling_cooldown",
            "littlebird_gatling_fire",
        ],
        overlays: &[],
    },
    Loan {
        name: "Little Bird rockets",
        lender: "boneyard",
        sound_lender: None,
        borrowers: &["gulag"],
        vehicle: "",
        models: &[],
        weapons: &["littlebird_ffar"],
        missile_sounds: &[],
        sounds: &[],
        overlays: &[],
    },
    Loan {
        name: "Chopper Gunner Apache",
        lender: "common_mp",
        sound_lender: Some("localized_common_mp"),
        borrowers: &["trainer", "boneyard", "roadkill", "gulag"],
        vehicle: "cobra_minigun_mp",
        models: &["vehicle_apache_mp"],
        weapons: &["cobra_player_minigun", "cobra_ffar", "harrier_ffar"],
        missile_sounds: &[("remotemissile_projectile", "harrier_ffar")],
        sounds: &[],
        overlays: &["ac130_overlay_105mm", "ac130_overlay_grain"],
    },
];

pub(super) fn start(
    family: asset_core::FamilyId,
    profile: asset_core::RuntimeProfile,
    zone: &str,
) -> Vec<async_task::Task<Option<VehicleAssets>>> {
    if profile != asset_core::RuntimeProfile::Campaign
        || asset_transport::iwpack::selected_pack_active()
        || asset_transport::iwpack::recording()
    {
        return Vec::new();
    }
    let Some(load) = lane(family).and_then(|lane| lane.vehicle_loader()) else {
        return Vec::new();
    };
    LOANS
        .iter()
        .filter(|loan| {
            loan.borrowers
                .iter()
                .any(|borrower| zone.eq_ignore_ascii_case(borrower))
        })
        .map(|loan| {
            let zone = zone.to_owned();
            let sound = loan
                .sound_lender
                .map(|lender| crate::spawn_load(async move { lent_sound(family, lender) }));
            crate::spawn_load(async move { borrow(family, loan, load, sound, &zone).await })
        })
        .collect()
}

fn lent_sound(
    family: asset_core::FamilyId,
    lender: &str,
) -> Result<asset_audio::SoundCatalog, String> {
    let (catalog, _) = asset_audio::ensure_zone_sound(&find_lender(family, lender)?);
    let mut catalog = std::sync::Arc::unwrap_or_clone(catalog?);
    catalog.finalize();
    Ok(catalog)
}

fn find_lender(family: asset_core::FamilyId, lender: &str) -> Result<std::path::PathBuf, String> {
    let version = asset_transport::zone_version(family).ok_or("zone version missing")?;
    let found = asset_transport::find_zone_file_version(&games_root()?, lender, version)?;
    Ok(found.path)
}

async fn borrow(
    family: asset_core::FamilyId,
    loan: &Loan,
    load: crate::VehicleLoader,
    sound: Option<async_task::Task<Result<asset_audio::SoundCatalog, String>>>,
    zone: &str,
) -> Option<VehicleAssets> {
    let started = std::time::Instant::now();
    let Loan { name, lender, .. } = loan;
    let mut lent = lend(family, loan, load);
    if let Some(sound) = sound {
        let sound = sound.await;
        match (&mut lent, sound) {
            (Ok(assets), Ok(sound)) => assets.sound = sound,
            (_, Err(error)) => diag::warn!(World, "{zone}: the {name} is silent: {error}"),
            _ => {}
        }
    }
    match lent.and_then(|assets| trim(family, loan, assets)) {
        Ok(assets) => {
            diag::info!(
                World,
                "{zone}: borrowed the {name} from {lender} in {} ms — {} materials, {} images, {} effects, {} sounds",
                started.elapsed().as_millis(),
                assets.materials.materials.len(),
                assets.materials.images.len(),
                assets.fx.len(),
                assets.sound.sounds().len()
            );
            Some(assets)
        }
        Err(error) => {
            diag::warn!(World, "{zone}: no {name} from {lender}: {error}");
            None
        }
    }
}

fn lend(
    family: asset_core::FamilyId,
    loan: &Loan,
    load: crate::VehicleLoader,
) -> Result<VehicleAssets, String> {
    let path = find_lender(family, loan.lender)?;
    let image = open_zone_shared(&path).map_err(|error| error.to_string())?;
    if image.game != family {
        return Err("zone belongs to another game".into());
    }
    load(&path, &image)
}

fn trim(
    family: asset_core::FamilyId,
    loan: &Loan,
    mut assets: VehicleAssets,
) -> Result<VehicleAssets, String> {
    let models: BTreeSet<_> = loan.models.iter().map(|name| (*name).to_owned()).collect();
    assets.models.retain_names(&models);
    let mut keep = BTreeSet::new();
    for &name in loan.models {
        let Some(asset_world::MapXModelSceneAsset::Captured { skel, .. }) =
            assets.models.get_name(name)
        else {
            return Err(format!("{name} is missing"));
        };
        keep.extend(skel.surface_materials.iter().flatten().map(|id| id.get()));
    }

    let weapons = &mut assets.weapons.weapons;
    for (donor, missile) in loan.missile_sounds {
        if !weapons.copy_missile_sounds(donor, missile) {
            return Err(format!("no {donor} sounds for {missile}"));
        }
    }
    weapons.retain_assets(
        |name| {
            loan.weapons
                .iter()
                .any(|kept| name.eq_ignore_ascii_case(kept))
        },
        |name| name.eq_ignore_ascii_case(loan.vehicle),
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

    let sounds: Vec<&str> = loan
        .sounds
        .iter()
        .copied()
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
    for overlay in loan.overlays {
        let index = assets
            .materials
            .material_index_by_ns(family, overlay)
            .ok_or_else(|| format!("{overlay} is missing"))?;
        keep.insert(index.order());
    }
    let (materials, order) = std::mem::take(&mut assets.materials).into_subset(&keep);
    let mut compact = vec![usize::MAX; order.last().map_or(0, |last| last + 1)];
    for (new, old) in order.into_iter().enumerate() {
        compact[old] = new;
    }
    assets.models.remap_walk_materials(&compact);
    assets.materials = materials;
    Ok(assets)
}
