//! Shaders that only some scenes need. A player reads them from its package,
//! so that a game ships no shader its scenes never draw with.
use anyhow::{Context, Result};
use rgine_runtime::{Material, Project, Scene};
use std::collections::BTreeSet;

pub(crate) const SOLID: &str = "solid";
pub(crate) const OUTLINE: &str = "outline";
pub(crate) const WATER: &str = "water";
pub(crate) const WATER_PATTERN: &str = "water_pattern";
pub(crate) const SKY: &str = "sky";
pub(crate) const SKY_IMAGE: &str = "sky_image";
pub(crate) const VIEW_EFFECT: &str = "view_effect";
/// The part of a game shader that the engine supplies.
pub(crate) const MATERIAL: &str = "material";
pub(crate) const SCENE_COPY: &str = "scene_copy";

/// The source of one shader. Only tools and tests contain it.
#[cfg(any(test, feature = "embedded-shaders"))]
pub fn embedded(name: &str) -> Option<&'static str> {
    Some(match name {
        SOLID => concat!(include_str!("shadow.wgsl"), include_str!("solid.wgsl")),
        OUTLINE => include_str!("outline.wgsl"),
        WATER => concat!(
            include_str!("shadow.wgsl"),
            include_str!("atmosphere.wgsl"),
            include_str!("water.wgsl")
        ),
        WATER_PATTERN => include_str!("water_pattern.wgsl"),
        SKY => concat!(include_str!("atmosphere.wgsl"), include_str!("sky.wgsl")),
        SKY_IMAGE => include_str!("sky_image.wgsl"),
        VIEW_EFFECT => include_str!("view_effect.wgsl"),
        MATERIAL => include_str!("material.wgsl"),
        SCENE_COPY => include_str!("scene_copy.wgsl"),
        _ => return None,
    })
}

#[cfg(not(any(test, feature = "embedded-shaders")))]
fn embedded(_name: &str) -> Option<&'static str> {
    None
}

/// The shaders that the cameras of one scene draw with. A scene that only
/// shows sprites needs none.
pub fn needed(scene: &Scene) -> BTreeSet<&'static str> {
    let mut names = BTreeSet::new();
    if !scene.views.iter().any(|view| view.world) {
        return names;
    }
    for entity in &scene.entities {
        let look = &entity.components;
        if look.custom_material.is_some() {
            names.extend([MATERIAL, SCENE_COPY]);
            continue;
        }
        if look.water.is_some() {
            names.insert(WATER_PATTERN);
        }
        if entity.movable {
            names.insert(SOLID);
        } else if look.water.is_none() {
            if look.asset.is_some() && look.material == Material::Water {
                names.insert(WATER);
                if scene.water_reflection_y.is_some() {
                    names.insert(SOLID);
                }
            } else if look.asset.is_some() || (look.bounds.is_some() && look.color.is_some()) {
                names.insert(SOLID);
            }
        }
    }
    // A script can highlight solid entities in any scene.
    if names.contains(SOLID) {
        names.insert(OUTLINE);
    }
    if scene.sky.is_some() {
        names.insert(SKY);
        if scene.sky_image.is_some() {
            names.insert(SKY_IMAGE);
        }
    }
    if !scene.view_volumes.is_empty() {
        names.insert(VIEW_EFFECT);
    }
    names
}

pub(crate) fn source<'a>(project: &'a Project, name: &str) -> Result<&'a str> {
    project
        .shader(name)
        .or_else(|| embedded(name))
        .with_context(|| format!("the package has no {name} shader"))
}

pub(crate) fn module(
    device: &wgpu::Device,
    project: &Project,
    name: &str,
) -> Result<wgpu::ShaderModule> {
    let source = source(project, name)?;
    Ok(device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(name),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    }))
}
