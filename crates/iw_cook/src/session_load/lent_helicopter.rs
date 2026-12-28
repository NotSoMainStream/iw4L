use super::*;
use crate::VehicleAssets;
use std::collections::BTreeSet;

struct Loan {
    name: &'static str,
    lender: &'static str,
    localized: Option<&'static str>,
    vehicle: Option<&'static str>,
    models: &'static [&'static str],
    weapons: &'static [&'static str],
    missiles: &'static [Missile],
    own_impacts: &'static [&'static str],
    sounds: &'static [&'static str],
    strings: &'static [(&'static str, &'static str)],
    wrecks: bool,
    animations: &'static [&'static str],
}

struct Missile {
    weapon: &'static str,
    sounds_from: &'static str,
    explosion_effect: &'static str,
    name: &'static str,
}

type Localized = (asset_audio::SoundCatalog, asset_game::LocalizeCatalog);

const LITTLE_BIRD_ARMAMENT: Loan = Loan {
    name: "Little Bird",
    lender: "boneyard",
    localized: None,
    vehicle: None,
    models: &[
        "vehicle_little_bird_minigun_left",
        "vehicle_little_bird_minigun_right",
    ],
    weapons: &[
        "minigun_littlebird_spinnup",
        "minigun_littlebird",
        "littlebird_ffar",
    ],
    missiles: &[],
    own_impacts: &[],
    sounds: &[
        "littlebird_gatling_spinup",
        "littlebird_gatling_cooldown",
        "littlebird_gatling_fire",
    ],
    strings: &[],
    wrecks: false,
    animations: &[],
};

const BLACK_HAWK: Loan = Loan {
    name: "Black Hawk",
    lender: "dcburning",
    localized: None,
    vehicle: Some("blackhawk_minigun"),
    models: &[
        "vehicle_blackhawk_minigun_hero",
        "viewhands_player_us_army",
        "fastrope_arms",
        "rope_test",
        "rope_test_ri",
    ],
    weapons: &["weapon_blackhawk_minigun"],
    missiles: &[],
    own_impacts: &["weapon_blackhawk_minigun"],
    sounds: &[
        "minigun_heli_gatling_fire",
        "minigun_heli_gatling_spin",
        "minigun_heli_gatling_spinup1",
        "minigun_heli_gatling_spinup2",
        "minigun_heli_gatling_spinup3",
        "minigun_heli_gatling_spinup4",
        "minigun_heli_gatling_spindown1",
        "minigun_heli_gatling_spindown2",
        "minigun_heli_gatling_spindown3",
        "minigun_heli_gatling_spindown4",
        "fastrope_start_npc",
        "fastrope_loop_npc",
        "fastrope_start_plr",
        "fastrope_loop_plr",
        "fastrope_end_plr",
        "fastrope_end_npc",
    ],
    strings: &[],
    wrecks: false,
    animations: &asset_core::ROPE_CLIPS,
};

const LOANS: [Loan; 3] = [
    BLACK_HAWK,
    Loan {
        vehicle: Some("littlebird"),
        models: &[
            "vehicle_little_bird_armed",
            "vehicle_little_bird_minigun_left",
            "vehicle_little_bird_minigun_right",
        ],
        ..LITTLE_BIRD_ARMAMENT
    },
    Loan {
        name: "Chopper Gunner Apache",
        lender: "common_mp",
        localized: Some("localized_common_mp"),
        vehicle: Some("cobra_minigun_mp"),
        models: &["vehicle_apache_mp"],
        weapons: &["cobra_player_minigun", "cobra_ffar", "apache_hellfire"],
        missiles: &[Missile {
            weapon: "harrier_ffar",
            sounds_from: "remotemissile_projectile",
            explosion_effect: "explosions/javelin_explosion",
            name: "apache_hellfire",
        }],
        own_impacts: &[],
        sounds: &[],
        strings: &[
            ("localized_common_mp", "AC130_HUD_WEAPON_25MM"),
            (
                "localized_code_post_gfx_mp",
                "PLATFORM_UI_AC130_TOGGLE_THERMAL",
            ),
        ],
        wrecks: false,
        animations: &[],
    },
];

pub(super) fn start(
    family: asset_core::FamilyId,
    profile: asset_core::RuntimeProfile,
    zone: &str,
) -> Vec<async_task::Task<Option<VehicleAssets>>> {
    if asset_transport::iwpack::selected_pack_active() || asset_transport::iwpack::recording() {
        return Vec::new();
    }
    let Some(load) = lane(family).and_then(|lane| lane.vehicle_loader()) else {
        return Vec::new();
    };
    let loans: &[Loan] = match profile {
        asset_core::RuntimeProfile::Campaign => &LOANS,
        asset_core::RuntimeProfile::Multiplayer if family == asset_core::FamilyId::IW4 => &[
            LITTLE_BIRD_ARMAMENT,
            Loan {
                wrecks: true,
                ..BLACK_HAWK
            },
        ],
        _ => return Vec::new(),
    };
    loans
        .iter()
        .filter(|loan| !zone.eq_ignore_ascii_case(loan.lender))
        .map(|loan| {
            let zone = zone.to_owned();
            let localized = loan
                .localized
                .map(|lender| crate::spawn_load(async move { localized(family, lender, loan) }));
            crate::spawn_load(async move { borrow(family, loan, load, localized, &zone).await })
        })
        .collect()
}

fn localized(family: asset_core::FamilyId, lender: &str, loan: &Loan) -> Result<Localized, String> {
    let (catalog, _) = asset_audio::ensure_zone_sound(&find_lender(family, lender)?);
    let mut sound = std::sync::Arc::unwrap_or_clone(catalog?);
    sound.finalize();
    let mut strings = asset_game::LocalizeCatalog::default();
    for (zone, name) in loan.strings {
        let zone = find_lender(family, zone)?;
        let spoken = asset_game::load_localize_catalog_in_lane(&zone)?;
        let text = spoken
            .raw_text(name)
            .ok_or_else(|| format!("{name} is missing"))?;
        strings.insert_bytes(name, text);
    }
    Ok((sound, strings))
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
    localized: Option<async_task::Task<Result<Localized, String>>>,
    zone: &str,
) -> Option<VehicleAssets> {
    let started = std::time::Instant::now();
    let Loan { name, lender, .. } = loan;
    let mut lent = lend(family, loan, load);
    if let Some(localized) = localized {
        let localized = localized.await;
        match (&mut lent, localized) {
            (Ok(assets), Ok((sound, strings))) => {
                assets.sound = sound;
                assets.strings = strings;
            }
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
    let mut models = BTreeSet::new();
    assets.xanims = std::mem::take(&mut assets.xanims).into_named(loan.animations);
    let mut keep = BTreeSet::new();
    let wrecks = asset_core::HELI_WRECKS
        .into_iter()
        .filter(|_| loan.wrecks)
        .flatten();
    for &name in loan.models.iter().chain(wrecks) {
        let Some(asset_world::MapXModelSceneAsset::Captured { skel, .. }) =
            assets.models.get_name(name)
        else {
            if !loan.models.contains(&name) {
                continue;
            }
            return Err(format!("{name} is missing"));
        };
        models.insert(name.to_owned());
        keep.extend(skel.surface_materials.iter().flatten().map(|id| id.get()));
    }

    assets.models.retain_names(&models);
    let weapons = &mut assets.weapons.weapons;
    for missile in loan.missiles {
        if !weapons.rework_missile(missile.weapon, missile.sounds_from, missile.name) {
            return Err(format!("{} is missing", missile.weapon));
        }
        if !weapons.set_explosion_effect(missile.name, missile.explosion_effect, &assets.fx) {
            diag::warn!(
                World,
                "{}: missing explosion effect {}",
                missile.name,
                missile.explosion_effect
            );
        }
    }
    for weapon in loan.own_impacts {
        let table = assets.impact_fx.clone().ok_or("impact table is missing")?;
        if !weapons.set_impacts(weapon, table) {
            return Err(format!("{weapon} is missing"));
        }
    }
    weapons.retain_assets(
        |name| {
            loan.weapons
                .iter()
                .any(|kept| name.eq_ignore_ascii_case(kept))
        },
        |name| {
            loan.vehicle
                .is_some_and(|vehicle| name.eq_ignore_ascii_case(vehicle))
        },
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
    let impacts = combat_fx()
        .filter_map(|fx| fx.impacts.as_deref())
        .flat_map(asset_game::OwnedFxImpactTable::effects);
    let fire = loan
        .wrecks
        .then(|| asset_game::FxName::engine("fire/firelp_med_pm_nolight"));
    assets
        .fx
        .retain_reachable(effects.chain(trails).chain(impacts).chain(fire));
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
    let (materials, order) = std::mem::take(&mut assets.materials).into_subset(&keep);
    let mut compact = vec![usize::MAX; order.last().map_or(0, |last| last + 1)];
    for (new, old) in order.into_iter().enumerate() {
        compact[old] = new;
    }
    assets.models.remap_walk_materials(&compact);
    assets.materials = materials;
    Ok(assets)
}
