use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const MAX_CELLS: usize = 65_536;
const MAX_CHUNKS: usize = 512;
const MAX_COORDINATE: i32 = 1_000_000;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Tilemap {
    pub tile_size: [u32; 2],
    pub cell_size: [u32; 2],
    pub chunk_size: u32,
    pub layers: Vec<TileLayer>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TilePhase {
    #[default]
    Background,
    Foreground,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TileLayer {
    pub id: String,
    #[serde(default)]
    pub phase: TilePhase,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lit: bool,
    pub chunks: Vec<TileChunk>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TileChunk {
    pub at: [i32; 2],
    pub tiles: Vec<u32>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TileEdit {
    layer: String,
    cell: [i32; 2],
    tile: u32,
}

impl Tilemap {
    fn count(&self, atlas: [u32; 2]) -> u32 {
        (atlas[0] / self.tile_size[0]) * (atlas[1] / self.tile_size[1])
    }

    pub(crate) fn validate(&self, atlas: [u32; 2]) -> Result<()> {
        ensure!(
            atlas.into_iter().all(|axis| axis > 0),
            "tilemap requires a scene atlas"
        );
        ensure!(
            (1..=32).contains(&self.chunk_size)
                && (1..=16).contains(&self.layers.len())
                && self
                    .tile_size
                    .into_iter()
                    .zip(atlas)
                    .all(|(tile, size)| (1..=size).contains(&tile))
                && self
                    .cell_size
                    .into_iter()
                    .all(|size| (1..=2048).contains(&size)),
            "invalid tilemap size"
        );
        let mut ids = BTreeSet::new();
        ensure!(
            self.layers
                .iter()
                .map(|layer| layer.chunks.len())
                .sum::<usize>()
                <= MAX_CHUNKS,
            "tilemap exceeds its chunk limit"
        );
        let area = self.chunk_size.pow(2) as usize;
        let mut total = 0;
        for layer in &self.layers {
            ensure!(
                crate::project::valid_id(&layer.id) && ids.insert(&layer.id),
                "invalid or duplicate tile layer {}",
                layer.id
            );
            let mut coords = BTreeSet::new();
            for chunk in &layer.chunks {
                total += area;
                ensure!(total <= MAX_CELLS, "tilemap exceeds its cell limit");
                ensure!(
                    chunk
                        .at
                        .into_iter()
                        .all(|n| (-MAX_COORDINATE..=MAX_COORDINATE).contains(&n))
                        && coords.insert(chunk.at)
                        && chunk.tiles.len() == area,
                    "invalid or duplicate tile chunk"
                );
                ensure!(
                    chunk.tiles.iter().all(|&tile| tile <= self.count(atlas)),
                    "tile ID outside the tile atlas"
                );
            }
        }
        Ok(())
    }
}

#[derive(Clone)]
struct Chunk {
    tiles: Vec<u32>,
    revision: u64,
    active: usize,
}

#[derive(Clone)]
struct Layer {
    chunks: Vec<Chunk>,
    coords: BTreeMap<[i32; 2], usize>,
}

#[derive(Clone)]
pub struct TilemapState {
    offset: [i32; 2],
    layers: Vec<Layer>,
    signature: (u64, u64),
}

pub(crate) struct TilePatch {
    cells: Vec<(usize, usize, usize, u32)>,
    offset: Option<[i32; 2]>,
}

impl TilemapState {
    /// Tiles by layer and chunk, without the offset that belongs to one screen.
    pub(crate) fn cells(&self) -> Vec<Vec<&[u32]>> {
        self.layers
            .iter()
            .map(|layer| layer.chunks.iter().map(|chunk| &chunk.tiles[..]).collect())
            .collect()
    }

    pub(crate) fn new(map: &Tilemap, tick: u64) -> Self {
        let layers = map
            .layers
            .iter()
            .map(|layer| Layer {
                coords: layer
                    .chunks
                    .iter()
                    .enumerate()
                    .map(|(index, chunk)| ([chunk.at[1], chunk.at[0]], index))
                    .collect(),
                chunks: layer
                    .chunks
                    .iter()
                    .map(|chunk| Chunk {
                        tiles: chunk.tiles.clone(),
                        revision: 0,
                        active: chunk.tiles.iter().filter(|&&tile| tile != 0).count(),
                    })
                    .collect(),
            })
            .collect();
        Self {
            offset: [0; 2],
            layers,
            signature: (tick, 0),
        }
    }

    pub fn signature(&self) -> (u64, u64) {
        self.signature
    }

    pub fn offset(&self) -> [i32; 2] {
        self.offset
    }

    pub(crate) fn plan(
        state: Option<&Self>,
        map: Option<&Tilemap>,
        atlas: [u32; 2],
        edits: &[TileEdit],
        offset: Option<[i32; 2]>,
    ) -> Result<Option<TilePatch>> {
        if edits.is_empty() && offset.is_none() {
            return Ok(None);
        }
        let (Some(state), Some(map)) = (state, map) else {
            anyhow::bail!("tile updates require a scene tilemap");
        };
        ensure!(edits.len() <= 256, "too many tile edits in one tick");
        ensure!(
            offset.is_none_or(|p| p
                .into_iter()
                .all(|n| (-MAX_COORDINATE..=MAX_COORDINATE).contains(&n))),
            "invalid tilemap offset"
        );
        let size = map.chunk_size as i32;
        let mut cells = Vec::with_capacity(edits.len());
        let mut seen = BTreeSet::new();
        for edit in edits {
            ensure!(
                edit.tile <= map.count(atlas),
                "tile ID outside the tile atlas"
            );
            let layer = map
                .layers
                .iter()
                .position(|layer| layer.id == edit.layer)
                .with_context(|| format!("unknown tile layer {}", edit.layer))?;
            let [x, y] = edit.cell;
            let chunk = *state.layers[layer]
                .coords
                .get(&[y.div_euclid(size), x.div_euclid(size)])
                .context("undeclared tile chunk")?;
            let cell = (y.rem_euclid(size) * size + x.rem_euclid(size)) as usize;
            ensure!(
                seen.insert((layer, chunk, cell)),
                "duplicate tile cell edit"
            );
            cells.push((layer, chunk, cell, edit.tile));
        }
        Ok(Some(TilePatch { cells, offset }))
    }

    pub(crate) fn apply(&mut self, patch: TilePatch) {
        let mut changed = BTreeSet::new();
        for (layer, index, cell, tile) in patch.cells {
            let chunk = &mut self.layers[layer].chunks[index];
            let old = std::mem::replace(&mut chunk.tiles[cell], tile);
            if old != tile {
                chunk.active = chunk.active + usize::from(tile != 0) - usize::from(old != 0);
                changed.insert((layer, index));
            }
        }
        let offset = patch.offset.unwrap_or(self.offset);
        if !changed.is_empty() || offset != self.offset {
            self.signature.1 += 1;
            self.offset = offset;
            for (layer, index) in changed {
                self.layers[layer].chunks[index].revision += 1;
            }
        }
    }

    pub(crate) fn report(&self, map: &Tilemap) -> Value {
        let layers = map
            .layers
            .iter()
            .zip(&self.layers)
            .map(|(config, layer)| {
                let chunks: Vec<_> = config.chunks.iter().zip(&layer.chunks).map(|(spec, chunk)| {
                json!({"at":spec.at, "revision":chunk.revision, "activeTiles":chunk.active})
            }).collect();
                (
                    config.id.clone(),
                    json!({"phase":config.phase, "chunks":chunks}),
                )
            })
            .collect::<serde_json::Map<_, _>>();
        json!({"offset":self.offset, "layers":layers})
    }

    /// Visit visible quads in layer order, with source and destination pixel rectangles.
    pub fn visible(
        &self,
        map: &Tilemap,
        phase: TilePhase,
        atlas: [u32; 2],
        viewport: [u32; 2],
        mut tile: impl FnMut([i32; 4], [i32; 4], bool),
    ) {
        let size = map.chunk_size as i64;
        let [width, height] = map.cell_size.map(i64::from);
        let [ox, oy] = self.offset.map(i64::from);
        let [vw, vh] = viewport.map(i64::from);
        let [tw, th] = map.tile_size.map(|n| n as i32);
        let columns = atlas[0] / map.tile_size[0];
        let x_range = (-ox).div_euclid(width * size)..=(vw - 1 - ox).div_euclid(width * size);
        let y_range = (
            (-oy).div_euclid(height * size) as i32,
            ((vh - 1 - oy).div_euclid(height * size)) as i32,
        );
        for (config, layer) in map
            .layers
            .iter()
            .zip(&self.layers)
            .filter(|(config, _)| config.phase == phase)
        {
            for (&[cy, cx], &index) in layer
                .coords
                .range([y_range.0, i32::MIN]..=[y_range.1, i32::MAX])
            {
                let chunk = &layer.chunks[index];
                if chunk.active == 0 || !x_range.contains(&i64::from(cx)) {
                    continue;
                }
                let left = i64::from(cx) * width * size + ox;
                let top = i64::from(cy) * height * size + oy;
                let first_x = (-left).div_euclid(width).clamp(0, size);
                let last_x = ((vw - 1 - left).div_euclid(width) + 1).clamp(0, size);
                let first_y = (-top).div_euclid(height).clamp(0, size);
                let last_y = ((vh - 1 - top).div_euclid(height) + 1).clamp(0, size);
                for y in first_y..last_y {
                    for x in first_x..last_x {
                        if let Some(id) = chunk.tiles[(y * size + x) as usize].checked_sub(1) {
                            tile(
                                [
                                    (id % columns) as i32 * tw,
                                    (id / columns) as i32 * th,
                                    tw,
                                    th,
                                ],
                                [
                                    (left + x * width) as i32,
                                    (top + y * height) as i32,
                                    width as i32,
                                    height as i32,
                                ],
                                config.lit,
                            );
                        }
                    }
                }
            }
        }
    }
}
