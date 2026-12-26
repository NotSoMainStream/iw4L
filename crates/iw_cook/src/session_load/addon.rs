use super::*;

pub(super) struct Addon {
    pub path: PathBuf,
    pub base: PathBuf,
}

pub(super) fn find(path: &Path) -> Option<Addon> {
    let name = path.file_stem()?.to_str()?.to_ascii_lowercase();
    let mission = name.strip_prefix("so_")?;
    let version = asset_transport::zone_version(asset_core::FamilyId::IW4)?;
    if peek_zone_version(path) != Some(version) {
        return None;
    }
    let base = mission
        .match_indices('_')
        .find_map(|(at, _)| find_zone_for_tree(path, &mission[at + 1..]).ok())?
        .path;
    Some(Addon {
        path: path.to_owned(),
        base,
    })
}

pub(super) fn merge(
    loaded: &mut LoadedWorld,
    addon: &Addon,
    progress: &LoadProgress,
    visions: &crate::FilmVisionCatalog,
) -> Result<(), String> {
    let image = open_zone_shared(&addon.path).map_err(|error| error.to_string())?;
    let mut extra = super::region::load_scene_world(
        &addon.path,
        &image,
        progress,
        std::mem::take(&mut loaded.materials),
        visions,
        None,
        true,
    )?;
    let clip = loaded
        .collision
        .as_mut()
        .ok_or("the map has no collision")?;
    if !loaded
        .scripts
        .add_entities(&mut extra.scripts, clip.trigger_models.len())
    {
        return Err(format!("{} adds nothing to the map", addon.path.display()));
    }
    if let Some(added) = extra.collision {
        clip.trigger_models.extend(added.trigger_models);
    }
    loaded.scripts.overlay(extra.scripts);
    loaded.materials = extra.materials;

    let assets = extra.weapon_assets;
    loaded
        .weapon_assets
        .weapons
        .overlay_authored(assets.weapons);
    loaded
        .weapon_assets
        .world_models
        .absorb(assets.world_models);
    loaded.weapon_assets.projectiles.absorb(assets.projectiles);
    loaded
        .weapon_assets
        .tracers
        .absorb_definitions(assets.tracers);
    loaded.bodies.absorb(extra.bodies);
    loaded.fpv_meshes.absorb(extra.fpv_meshes);
    loaded.xanims.absorb(extra.xanims);

    let world = &mut loaded.world;
    world
        .map_xmodel_scene_assets
        .absorb_captured(extra.world.map_xmodel_scene_assets);
    world.fx.absorb_missing(extra.world.fx);
    world.fx_models.absorb(extra.world.fx_models);
    world.film_visions.extend(extra.world.film_visions);
    if let (Some(Ok(sound)), Some(Ok(added))) = (&mut loaded.sound, extra.sound) {
        sound.absorb_missing_aliases_unresolved(added);
    }
    loaded.arena_bytes += extra.arena_bytes;
    Ok(())
}
