# Rgine Cargo patch

Rhai 1.27.0 is licensed under MIT OR Apache-2.0. The upstream package lists `smartstring` as a nonoptional dependency even when the `compact_str` backend is selected. Rgine makes `smartstring` optional, keeps it in upstream default features, and changes its `std` propagation to conditional. Rgine disables Rhai default features and explicitly selects the same `std` and random-hash features plus `compact_str`. This keeps the smartstring MPL dependency out of Rgine's resolved license graph while preserving Rhai's upstream default behavior for consumers who select that feature set. The engine test suite exercises the selected script configuration.

Rgine selects the `internals` feature to read token positions for release line maps. One internal method is unused in that configuration, so it carries `#[allow(dead_code)]`.

A closure stored in a value that it captures forms a reference cycle, which Rhai never frees. `src/types/captures.rs` is an addition that remembers each captured variable during a call. `release_captures` clears those that are still alive afterward and names the first one, so the engine can reject the script. The capture statement in `src/eval/stmt.rs` calls it. The bytecode interpreter in `src/grain` does not, and Rgine does not use it.

The standard library takes functions such as `sin` and `pow` from each platform, and their last bits differ between macOS, Linux and Wasm. `src/func/float_math.rs` is an addition. With the new `portable-math` feature, which Rgine selects, script math comes from the `libm` crate on every platform. `src/packages/math_basic.rs` and the power operator in `src/func/builtin.rs` call it.
