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
    pub state: Value,
    pub stream: Option<Vec<String>>,
    #[serde(default)]
    pub retain: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub release: Vec<String>,
    #[serde(default)]
    pub sprites: Vec<[i32; 6]>,
    #[serde(default)]
    pub poses: std::collections::BTreeMap<String, [f64; 4]>,
    pub camera: Option<[f64; 5]>,
    pub checkpoint: Option<Value>,
    pub scene: Option<String>,
    pub sound: Option<String>,
}

impl Script {
    pub fn compile(source: &str) -> Result<Self> {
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
        let ast = engine.compile(source).map_err(|e| anyhow!("{e}"))?;
        ensure!(
            ast.iter_functions()
                .any(|f| f.name == "update" && f.params.len() == 2),
            "expected fn update(state, event)"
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
