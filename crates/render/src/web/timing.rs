use super::Renderer;
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, PartialEq)]
enum State {
    Free,
    Pending,
    Ready,
    Failed,
}

struct Slot {
    buffer: wgpu::Buffer,
    state: Rc<Cell<State>>,
}

// Queue order permits reusing one query pair and resolve buffer. Only the
// mapped destinations need separate storage while JS promises are in flight.
pub(super) struct GpuTimer {
    resolve: wgpu::Buffer,
    slots: [Slot; 4],
    period_ms: f64,
    samples: Vec<f64>,
    skipped: u32,
    invalid: u32,
    zero: u32,
}

impl GpuTimer {
    pub fn new(renderer: &mut Renderer) -> Option<Self> {
        let device = &renderer.device;
        if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return None;
        }
        renderer.timestamps = Some(device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("browser frame"),
            ty: wgpu::QueryType::Timestamp,
            count: 2,
        }));
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("browser timestamp pair"),
                size: 16,
                usage,
                mapped_at_creation: false,
            })
        };
        use wgpu::BufferUsages as Usage;
        Some(Self {
            resolve: buffer(Usage::QUERY_RESOLVE | Usage::COPY_SRC),
            slots: std::array::from_fn(|_| Slot {
                buffer: buffer(Usage::COPY_DST | Usage::MAP_READ),
                state: Rc::new(Cell::new(State::Free)),
            }),
            period_ms: f64::from(renderer.queue.get_timestamp_period()) / 1_000_000.,
            samples: Vec::new(),
            skipped: 0,
            invalid: 0,
            zero: 0,
        })
    }

    fn collect(&mut self) {
        for slot in &self.slots {
            match slot.state.get() {
                State::Ready => {
                    let data = slot.buffer.slice(..).get_mapped_range();
                    let [start, end] = bytemuck::pod_read_unaligned::<[u64; 2]>(&data);
                    if start == 0 || end == u64::MAX || end < start {
                        self.invalid += 1;
                    } else if start == end {
                        // Browser precision can be coarser than a small render pass.
                        self.zero += 1;
                    } else {
                        self.samples.push((end - start) as f64 * self.period_ms);
                    }
                }
                State::Failed => self.invalid += 1,
                _ => continue,
            }
            slot.buffer.unmap();
            slot.state.set(State::Free);
        }
    }

    pub fn reserve(&mut self) -> Option<usize> {
        self.collect();
        // Bound storage even if the host stops collecting results.
        if self.samples.len() < 1024
            && let Some(index) = self.slots.iter().position(|s| s.state.get() == State::Free)
        {
            return Some(index);
        }
        self.skipped += 1;
        None
    }

    pub fn submit(&self, index: usize, renderer: &Renderer, mut encoder: wgpu::CommandEncoder) {
        let slot = &self.slots[index];
        let queries = renderer.timestamps.as_ref().expect("timer owns query pair");
        encoder.resolve_query_set(queries, 0..2, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &slot.buffer, 0, 16);
        renderer.queue.submit([encoder.finish()]);
        let state = slot.state.clone();
        state.set(State::Pending);
        slot.buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                state.set(if result.is_ok() {
                    State::Ready
                } else {
                    State::Failed
                });
            });
    }

    pub fn take(&mut self) -> String {
        self.collect();
        let pending = self
            .slots
            .iter()
            .filter(|s| s.state.get() == State::Pending)
            .count();
        let report = serde_json::json!({
            "positiveMs": self.samples,
            "zero": std::mem::take(&mut self.zero),
            "invalid": std::mem::take(&mut self.invalid),
            "skipped": std::mem::take(&mut self.skipped),
            "pending": pending,
        });
        self.samples.clear();
        report.to_string()
    }
}
