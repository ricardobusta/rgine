//! The rendering tier of a device and the limits to request for it.
use rgine_runtime::{CookTarget, Tier, TierRange};

fn base(tier: Tier) -> wgpu::Limits {
    match tier {
        Tier::Portable => wgpu::Limits::downlevel_webgl2_defaults(),
        Tier::Standard => wgpu::Limits::downlevel_defaults(),
        Tier::Advanced => wgpu::Limits::default(),
    }
}

fn supported(adapter: &wgpu::Adapter) -> Tier {
    let flags = adapter.get_downlevel_capabilities().flags;
    // WebGL2 and OpenGL stay on the lowest tier, whatever the driver adds.
    let compute = adapter.get_info().backend != wgpu::Backend::Gl
        && flags.contains(wgpu::DownlevelFlags::COMPUTE_SHADERS);
    let limits = adapter.limits();
    let has =
        |tier| compute && tier <= CookTarget::current().tier() && base(tier).check_limits(&limits);
    let tiers = [Tier::Advanced, Tier::Standard];
    tiers
        .into_iter()
        .find(|tier| has(*tier))
        .unwrap_or_default()
}

pub(crate) fn select(adapter: &wgpu::Adapter, range: &TierRange) -> anyhow::Result<Tier> {
    range.select(supported(adapter), CookTarget::current())
}

/// Ask for no more than the tier, so that a game cannot depend by accident on
/// the computer it was made on.
pub(crate) fn limits(tier: Tier, adapter: &wgpu::Adapter) -> wgpu::Limits {
    base(tier).using_resolution(adapter.limits())
}
