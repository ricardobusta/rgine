use crate::log::{Level, shorten};
use anyhow::{Result, anyhow, ensure};
use rhai::{
    AST, Array, Dynamic, Engine, EvalAltResult, ImmutableString, Map, NativeCallContext, Position,
    Scope,
    serde::{from_dynamic, to_dynamic},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use std::{cell::RefCell, fmt, rc::Rc};

pub struct Script {
    path: String,
    engine: Engine,
    ast: AST,
    output: SharedOutput,
    has_view: bool,
}

/// What one player sees and hears. A scene's `view` function returns it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ViewChanges {
    view: Value,
    camera: Option<[f64; 5]>,
    #[serde(default)]
    cameras: std::collections::BTreeMap<String, [f64; 5]>,
    #[serde(default)]
    highlight: Vec<String>,
    #[serde(default)]
    sprites: Vec<crate::Sprite>,
    #[serde(default, deserialize_with = "crate::sprite::camera")]
    sprite_camera: Option<[i32; 2]>,
    tilemap_offset: Option<[i32; 2]>,
    #[serde(default)]
    emit_particles: Vec<crate::ParticleBurst>,
    #[serde(default)]
    present: Vec<crate::presentation_pool::PresentationCue>,
    sound: Option<String>,
    spatial_sound: Option<Value>,
}

/// Event fields that depend on the screen, its clock or its language.
pub(crate) const LOCAL_EVENT: [&str; 6] = [
    "viewport",
    "calendar",
    "target",
    "aim",
    "locale",
    "local_player",
];
/// The same for `event.input`.
pub(crate) const LOCAL_INPUT: [&str; 4] = ["viewport", "calendar", "pointers", "touch"];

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
    pub retain: std::collections::BTreeMap<String, Retained>,
    #[serde(default)]
    pub release: Vec<String>,
    #[serde(default)]
    pub sprites: Vec<crate::Sprite>,
    #[serde(default, deserialize_with = "crate::sprite::camera")]
    pub sprite_camera: Option<[i32; 2]>,
    #[serde(default)]
    pub tiles: Vec<crate::TileEdit>,
    pub tilemap_offset: Option<[i32; 2]>,
    #[serde(default)]
    pub emit_particles: Vec<crate::ParticleBurst>,
    #[serde(default)]
    pub poses: std::collections::BTreeMap<String, [f64; 4]>,
    /// Mesh frames by entity ID. Entities left out show their `asset`.
    #[serde(default)]
    pub frames: std::collections::BTreeMap<String, u32>,
    #[serde(default)]
    pub crowds: std::collections::BTreeMap<String, crate::CrowdControl>,
    /// Clip selections by entity ID. Entities left out keep their clip.
    #[serde(default)]
    pub animations: std::collections::BTreeMap<String, crate::ClipPlay>,
    #[serde(default)]
    pub active: std::collections::BTreeMap<String, bool>,
    pub camera: Option<[f64; 5]>,
    /// Poses of the other cameras by ID.
    #[serde(default)]
    pub cameras: std::collections::BTreeMap<String, [f64; 5]>,
    /// Entity IDs outlined this tick, with the look of the scene's `outline`.
    #[serde(default)]
    pub highlight: Vec<String>,
    pub checkpoint: Option<Value>,
    pub scene: Option<String>,
    pub sound: Option<String>,
    pub spatial_sound: Option<Value>,
    #[serde(default)]
    pub services: Vec<crate::ServiceRequest>,
    #[serde(default)]
    pub(crate) present: Vec<crate::presentation_pool::PresentationCue>,
    /// The state of the `view` function, if it ran.
    #[serde(skip)]
    pub view_state: Option<Value>,
    /// What the native modules of the tick return.
    #[serde(skip)]
    pub(crate) modules: crate::modules::ModuleTick,
}

/// An asset ID, or a map that also says when the asset may go.
#[derive(Deserialize)]
#[serde(try_from = "Value")]
pub struct Retained {
    pub asset: String,
    pub until: crate::Retention,
}

impl TryFrom<Value> for Retained {
    type Error = String;

    fn try_from(value: Value) -> Result<Self, String> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Fields {
            asset: String,
            scenes: Option<u32>,
            #[serde(default)]
            evictable: bool,
        }
        if let Value::String(asset) = value {
            return Ok(Self {
                asset,
                until: crate::Retention::default(),
            });
        }
        let Fields {
            asset,
            scenes,
            evictable,
        } = serde_json::from_value(value).map_err(|error| format!("retain: {error}"))?;
        if scenes == Some(0) {
            return Err("retain: scenes must be at least 1".into());
        }
        let until = crate::Retention { scenes, evictable };
        Ok(Self { asset, until })
    }
}

impl Changes {
    /// The first result field that belongs to `view` in a scene that has one.
    fn local_field(&self) -> Option<&'static str> {
        [
            ("camera", self.camera.is_some()),
            ("cameras", !self.cameras.is_empty()),
            ("highlight", !self.highlight.is_empty()),
            ("sprites", !self.sprites.is_empty()),
            ("sprite_camera", self.sprite_camera.is_some()),
            ("tilemap_offset", self.tilemap_offset.is_some()),
            ("emit_particles", !self.emit_particles.is_empty()),
            ("present", !self.present.is_empty()),
            ("sound", self.sound.is_some()),
            ("spatial_sound", self.spatial_sound.is_some()),
        ]
        .into_iter()
        .find_map(|(name, used)| used.then_some(name))
    }
}

/// A script failure at its source location.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptError {
    pub path: String,
    /// One-based line and column when the interpreter knows them.
    pub position: Option<(usize, usize)>,
    pub message: String,
    /// Enclosing calls from the innermost function out, with the line and
    /// column of each call.
    pub calls: Vec<(String, Option<(usize, usize)>)>,
}

impl fmt::Display for ScriptError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.path)?;
        if let Some((line, column)) = self.position {
            write!(out, ":{line}:{column}")?;
        }
        write!(out, ": {}", self.message)?;
        for (name, position) in &self.calls {
            write!(out, ", in {name}")?;
            if let Some((line, column)) = position {
                write!(out, " called at {line}:{column}")?;
            }
        }
        Ok(())
    }
}

impl std::error::Error for ScriptError {}

fn place(position: Position) -> Option<(usize, usize)> {
    Some((position.line()?, position.position().unwrap_or(1)))
}

fn innermost(mut error: &EvalAltResult) -> &EvalAltResult {
    while let EvalAltResult::ErrorInFunctionCall(_, _, inner, _) = error {
        error = inner;
    }
    error
}

impl ScriptError {
    fn runtime(path: &str, mut error: &EvalAltResult) -> Self {
        let mut calls = Vec::new();
        while let EvalAltResult::ErrorInFunctionCall(name, _, inner, position) = error {
            calls.push((name.clone(), place(*position)));
            error = inner;
        }
        calls.reverse();
        let position = error.position();
        // The position is printed next to the path instead of at the end.
        let shown = error.to_string();
        let suffix = format!(" ({position})");
        let mut message = shown.strip_suffix(&suffix).unwrap_or(&shown).to_owned();
        if let EvalAltResult::ErrorPropertyNotFound(name, _) = error {
            message = format!(
                "Property not found: {name}. Read an optional property with .get(\"{name}\")"
            );
        } else if let EvalAltResult::ErrorFunctionNotFound(signature, _) = error
            && signature.contains("()")
        {
            message += ". The () value can be a property that was never set";
        }
        Self {
            path: path.to_owned(),
            position: place(position),
            message,
            calls,
        }
    }
}

/// Text written by `print` or `debug` with the line that wrote it.
pub(crate) struct Output {
    pub level: Level,
    pub line: Option<usize>,
    pub text: String,
}

/// Output kept from one update. A loop that prints cannot grow it further.
const MAX_OUTPUT: usize = 64;

#[derive(Default)]
struct OutputBuffer {
    verbose: bool,
    lines: Vec<Output>,
    omitted: usize,
}

impl OutputBuffer {
    fn push(&mut self, level: Level, position: Position, text: &str) {
        if !self.verbose {
            return;
        }
        if self.lines.len() < MAX_OUTPUT {
            self.lines.push(Output {
                level,
                line: position.line(),
                text: shorten(text).to_owned(),
            });
        } else {
            self.omitted += 1;
        }
    }
}

type SharedOutput = Rc<RefCell<OutputBuffer>>;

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
            // A misspelled key is an error. `map.get("key")` reads an optional one.
            .set_fail_on_invalid_map_property(true)
            .disable_symbol("eval")
            .on_print(|_| {})
            .on_debug(|_, _, _| {});
        engine
    }

    fn capture(engine: &mut Engine, output: &SharedOutput) {
        // Rhai builds the text before it calls these callbacks, and its print
        // callback gets no position. The overloads below record both instead.
        // They leave the callbacks only the types that have no overload.
        fn record<T: Clone + 'static>(engine: &mut Engine, output: &SharedOutput) {
            for (name, level) in [("print", Level::Info), ("debug", Level::Debug)] {
                let buffer = output.clone();
                // Shared, so that a release game allocates nothing here.
                let empty = ImmutableString::new();
                engine.register_fn(name, move |context: NativeCallContext, value: T| {
                    let mut buffer = buffer.borrow_mut();
                    if buffer.verbose {
                        let value = Dynamic::from(value);
                        let text = match level {
                            Level::Debug => format!("{value:?}"),
                            _ => value.to_string(),
                        };
                        buffer.push(level, context.call_position(), &text);
                    }
                    empty.clone()
                });
            }
        }
        record::<ImmutableString>(engine, output);
        record::<i64>(engine, output);
        record::<f64>(engine, output);
        record::<bool>(engine, output);
        record::<char>(engine, output);
        record::<()>(engine, output);
        record::<Map>(engine, output);
        record::<Array>(engine, output);
        record::<Dynamic>(engine, output);
        let buffer = output.clone();
        engine.on_print(move |text| {
            if !text.is_empty() {
                buffer.borrow_mut().push(Level::Info, Position::NONE, text);
            }
        });
        let buffer = output.clone();
        engine.on_debug(move |text, _, position| {
            if !text.is_empty() {
                buffer.borrow_mut().push(Level::Debug, position, text);
            }
        });
    }

    pub fn compile(path: &str, source: &str) -> Result<Self> {
        let mut engine = Self::engine();
        let output = SharedOutput::default();
        Self::capture(&mut engine, &output);
        let ast = engine.compile(source).map_err(|error| ScriptError {
            path: path.to_owned(),
            position: error
                .position()
                .line()
                .map(|line| (line, error.position().position().unwrap_or(1))),
            message: error.err_type().to_string(),
            calls: Vec::new(),
        })?;
        ensure!(
            ast.iter_functions()
                .any(|f| f.name == "update" && f.params.len() == 2),
            "{path}: expected a Rhai update function with state and event parameters"
        );
        let has_view = ast
            .iter_functions()
            .any(|f| f.name == "view" && f.params.len() == 3);
        Ok(Self {
            path: path.to_owned(),
            engine,
            ast,
            output,
            has_view,
        })
    }

    /// Whether the scene separates shared state from what one player sees.
    pub fn has_view(&self) -> bool {
        self.has_view
    }

    /// Call a script function and read its result. No script value outlives this.
    fn call<T: DeserializeOwned>(&self, name: &str, args: &[&Value]) -> Result<T> {
        let (result, captured) = rhai::release_captures(|| {
            let args = args
                .iter()
                .map(to_dynamic)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| anyhow!("{}: {error}", self.path))?;
            let output = self
                .engine
                .call_fn::<Map>(&mut Scope::new(), &self.ast, name, args)
                .map_err(|error| self.failure(name, &error))?;
            from_dynamic(&Dynamic::from(output))
                .map_err(|error| anyhow!("{}: invalid {name} result: {error}", self.path))
        });
        // An error of the call itself is the more useful one.
        let result = result?;
        if let Some((variable, position)) = captured {
            return Err(ScriptError {
                path: self.path.clone(),
                position: place(position),
                message: format!(
                    "{variable} holds a closure that captures it, so its memory would never be freed. Pass {variable} to the closure as an argument"
                ),
                calls: Vec::new(),
            }
            .into());
        }
        Ok(result)
    }

    fn failure(&self, name: &str, error: &EvalAltResult) -> ScriptError {
        let mut failure = ScriptError::runtime(&self.path, error);
        if self.has_view
            && name == "update"
            && let EvalAltResult::ErrorPropertyNotFound(property, _) = innermost(error)
            && LOCAL_EVENT
                .iter()
                .chain(&LOCAL_INPUT)
                .any(|local| property == local)
        {
            failure.message = format!(
                "Property not found: {property}. In a scene with a view function, only view can read {property}, because it differs between players"
            );
        }
        failure
    }

    /// Run `view` after `update` and add its results to `changes`. It gets a
    /// copy of the shared state and has no way to return one.
    pub fn view(&self, changes: &mut Changes, view: &Value, event: &Value) -> Result<()> {
        if let Some(name) = changes.local_field() {
            return Err(anyhow!(
                "{}: update returned {name}. In a scene with a view function, return it from view",
                self.path
            ));
        }
        let result: ViewChanges = self.call("view", &[&changes.state, view, event])?;
        ensure!(
            result.view.is_object(),
            "{}: view must return an object in view",
            self.path
        );
        ensure!(
            serde_json::to_vec(&result.view)?.len() <= 262144,
            "{}: view state exceeds 256 KiB",
            self.path
        );
        changes.view_state = Some(result.view);
        changes.camera = result.camera;
        changes.cameras = result.cameras;
        changes.highlight = result.highlight;
        changes.sprites = result.sprites;
        changes.sprite_camera = result.sprite_camera;
        changes.tilemap_offset = result.tilemap_offset;
        changes.emit_particles = result.emit_particles;
        changes.present = result.present;
        changes.sound = result.sound;
        changes.spatial_sound = result.spatial_sound;
        Ok(())
    }

    // Only JSON state crosses the boundary. A failed call cannot partially mutate a live session.
    pub fn update(&self, state: &Value, event: &Value, verbose: bool) -> Result<Changes> {
        self.output.borrow_mut().verbose = verbose;
        let result: Changes = self.call("update", &[state, event])?;
        ensure!(
            result.state.is_object(),
            "{}: update must return an object in state",
            self.path
        );
        ensure!(
            serde_json::to_vec(&result.state)?.len() <= 262144,
            "{}: state exceeds 256 KiB",
            self.path
        );
        Ok(result)
    }

    /// Take what the last update printed, including an update that failed.
    pub(crate) fn take_output(&self) -> Vec<Output> {
        let mut output = self.output.borrow_mut();
        if output.omitted > 0 {
            let text = format!("{} more lines in the same update", output.omitted);
            output.omitted = 0;
            output.lines.push(Output {
                level: Level::Warning,
                line: None,
                text,
            });
        }
        std::mem::take(&mut output.lines)
    }
}

/// A place in a compact script and the same place in its source, as one-based
/// lines and columns: `[compact line, compact column, line, column]`.
pub type ScriptPlace = [usize; 4];

/// Match every token of a compact script with its source position. Compacting
/// removes only comments and spaces, so both scripts have the same tokens.
pub fn script_line_map(source: &str, compact: &str) -> Result<Vec<ScriptPlace>> {
    let positions = |text: &str| -> Result<Vec<(usize, usize)>> {
        let found = Rc::new(RefCell::new(Vec::new()));
        let tokens = found.clone();
        let mut engine = Script::engine();
        #[allow(deprecated, reason = "the vendored interpreter keeps this API stable")]
        engine.on_parse_token(move |token, position, _| {
            tokens.borrow_mut().extend(place(position));
            token
        });
        engine.compile(text).map_err(|error| anyhow!("{error}"))?;
        drop(engine);
        Ok(found.take())
    };
    let (from, to) = (positions(compact)?, positions(source)?);
    ensure!(
        from.len() == to.len(),
        "compact script has different tokens"
    );
    Ok(from
        .into_iter()
        .zip(to)
        .map(|((a, b), (c, d))| [a, b, c, d])
        .collect())
}

pub fn compact_script(source: &str) -> Result<String> {
    Script::engine()
        .compact_script(source)
        .map_err(|e| anyhow!("{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(body: &str) -> Result<Changes> {
        let source = format!("fn update(state, event) {{\n{body}\n}}");
        Script::compile("game.rhai", &source)?.update(&json!({"n":2}), &json!({}), true)
    }

    fn rejected(body: &str, message: &str) {
        let error = run(body).err().expect("a cyclic script").to_string();
        assert!(error.contains(message), "{body}: {error}");
    }

    #[test]
    fn math_gives_the_same_bits_on_every_platform() -> Result<()> {
        // The libraries of Linux, macOS or Wasm round some of these otherwise.
        let changes = run("let power = 0.16; power **= 1.7;
            #{state: #{sin: sin(0.48), cos: cos(0.24), atan: atan(0.05, 3.0),
                power: 0.12 ** 1.7, assigned: power}}")?;
        assert_eq!(
            changes.state,
            json!({"sin":0.46177917554148284, "cos":0.9713379748520296,
                "atan":0.016665123713940747, "power":0.027202456111493405,
                "assigned":0.04436126996192938})
        );
        assert_eq!(crate::math::sin_cos(0.029722959).0, 0.029718582);
        Ok(())
    }

    #[test]
    fn closures_that_end_with_the_call_may_capture_variables() -> Result<()> {
        let changes = run("let limit = state.n;
            let kept = [1, 2, 3].filter(|v| v >= limit);
            let count = 0;
            let add = |v| { count += v; };
            for v in kept { add.call(v); }
            #{state: #{kept: kept, count: count}}")?;
        assert_eq!(changes.state, json!({"kept":[2, 3], "count":5}));
        Ok(())
    }

    #[test]
    fn reference_cycles_are_rejected_where_they_capture() {
        rejected(
            "let node = #{};\nnode.next = || node;\n#{state: #{}}",
            "game.rhai:3:16: node holds a closure",
        );
        rejected(
            "let list = [0];\nlist[0] = || list.len();\n#{state: #{}}",
            "list holds a closure",
        );
        rejected(
            "let a = #{}; let b = #{};\na.f = || b; b.f = || a;\n#{state: #{}}",
            "holds a closure",
        );
        // The first error is the one to report. The memory test in
        // `tests/memory.rs` covers the cycle behind it.
        rejected("let a = #{};\na.f = || a;\nthrow \"stop\";", "stop");
    }
}
