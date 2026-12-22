use anyhow::{Result, anyhow, ensure};
use rhai::{
    AST, Dynamic, Engine, Map, Scope,
    serde::{from_dynamic, to_dynamic},
};
use serde::Deserialize;
use serde_json::Value;

pub struct Script {
    engine: Engine,
    ast: AST,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Changes {
    #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
    #[serde(default)]
    pub physics: crate::physics_scene::Commands,
    #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
    #[serde(default)]
    pub save_physics: bool,
    #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
    pub(crate) restore_physics: Option<Value>,
    pub state: Value,
    pub stream: Option<Vec<String>>,
    #[serde(default)]
    pub retain: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub release: Vec<String>,
    #[serde(default)]
    pub sprites: Vec<[i32; 6]>,
    #[serde(default)]
    pub tiles: Vec<crate::TileEdit>,
    pub tilemap_offset: Option<[i32; 2]>,
    #[serde(default)]
    pub emit_particles: Vec<crate::ParticleBurst>,
    #[serde(default)]
    pub poses: std::collections::BTreeMap<String, [f64; 4]>,
    #[serde(default)]
    pub active: std::collections::BTreeMap<String, bool>,
    pub camera: Option<[f64; 5]>,
    pub checkpoint: Option<Value>,
    pub scene: Option<String>,
    pub sound: Option<String>,
    pub spatial_sound: Option<Value>,
    #[serde(default)]
    pub services: Vec<crate::ServiceRequest>,
    #[serde(default)]
    pub(crate) present: Vec<crate::presentation_pool::PresentationCue>,
}

impl Script {
    fn engine() -> Engine {
        let mut engine = Engine::new();
        engine
            .set_max_operations(60_000)
            .set_max_expr_depths(64, 48)
            .set_max_call_levels(32)
            .set_max_string_size(65_536)
            .set_max_array_size(4096)
            .set_max_map_size(2048)
            .disable_symbol("eval")
            .on_print(|_| {})
            .on_debug(|_, _, _| {});
        engine
    }

    pub fn compile(source: &str) -> Result<Self> {
        let engine = Self::engine();
        let ast = engine.compile(source).map_err(|e| anyhow!("{e}"))?;
        ensure!(
            ast.iter_functions()
                .any(|f| f.name == "update" && f.params.len() == 2),
            "expected a Rhai update function with state and event parameters"
        );
        Ok(Self { engine, ast })
    }

    // Only JSON state crosses the boundary. A failed call cannot partially mutate a live session.
    pub fn update(&self, state: &Value, event: &Value) -> Result<Changes> {
        let state = to_dynamic(state).map_err(|e| anyhow!("{e}"))?;
        let event = to_dynamic(event).map_err(|e| anyhow!("{e}"))?;
        let output = self
            .engine
            .call_fn::<Map>(&mut Scope::new(), &self.ast, "update", (state, event))
            .map_err(|e| anyhow!("{e}"))?;
        let result: Changes = from_dynamic(&Dynamic::from(output)).map_err(|e| anyhow!("{e}"))?;
        ensure!(
            result.state.is_object(),
            "update must return an object in state"
        );
        ensure!(
            serde_json::to_vec(&result.state)?.len() <= 262144,
            "state exceeds 256 KiB"
        );
        Ok(result)
    }
}

pub fn compact_script(source: &str) -> Result<String> {
    Script::engine()
        .compact_script(source)
        .map_err(|e| anyhow!("{e}"))
}
