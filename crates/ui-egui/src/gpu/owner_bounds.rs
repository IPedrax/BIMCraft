//! Bounds of the visible pixels of selected owners, reduced from the card's settled picture.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, OnceLock};

use bimcraft_core::geom::P2;
use bimcraft_core::model::Id;
use bimcraft_core::view3d::gpu::Owner;

use super::{Gpu, caught, entry, scopes, wgpu};

type Bounds = BTreeMap<Id, (P2, P2)>;

/// A pending map of one small record per watched owner.
pub(crate) struct Read {
    buffer: wgpu::Buffer,
    ids: Vec<Id>,
    mapped: Arc<OnceLock<Result<(), wgpu::BufferAsyncError>>>,
}

impl Read {
    pub(crate) fn poll(&self, gpu: &Gpu) -> Result<Option<Bounds>, String> {
        gpu.loss.alive()?;
        gpu.device.poll(wgpu::PollType::Poll).map_err(|e| e.to_string())?;
        let Some(mapped) = self.mapped.get() else { return Ok(None) };
        mapped.as_ref().map_err(|e| e.to_string())?;
        let bytes = self.buffer.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
        let mut bounds = Bounds::new();
        for (&id, record) in self.ids.iter().zip(bytes.as_chunks::<20>().0.iter().skip(1)) {
            let [_, left, top, right, bottom] = std::array::from_fn(|i| {
                let at = i * 4;
                u32::from_le_bytes(record[at..at + 4].try_into().unwrap_or_default())
            });
            if left < right {
                let (lo, hi) = (P2(f64::from(left), f64::from(top)), P2(f64::from(right), f64::from(bottom)));
                let (a, b) = bounds.entry(id).or_insert((lo, hi));
                (*a, *b) = (P2(a.0.min(lo.0), a.1.min(lo.1)), P2(b.0.max(hi.0), b.1.max(hi.1)));
            }
        }
        drop(bytes);
        self.buffer.unmap();
        Ok(Some(bounds))
    }
}

impl Gpu {
    /// Ask for the bounds in the latest exact picture. The caller waits for the camera to settle before calling this.
    pub(crate) fn visible_owner_bounds(&mut self, ctx: &egui::Context, ids: &HashSet<Id>) -> Result<Option<Read>, String> {
        self.loss.alive()?;
        let targets = self.targets.as_ref().ok_or("nothing has been drawn")?;
        let mesh = &self.mesh.as_ref().ok_or("nothing has been drawn")?.mesh;
        let patch = self.patch.as_ref().filter(|p| Arc::ptr_eq(&p.patched.base, mesh));
        let patch_owners = patch.map_or(&[] as &[Owner], |p| &p.patched.patch.owners);
        // The shader searches a sorted list of the mesh's one-based owner numbers. A model element may have several owner
        // numbers (such as opaque and transparent parts), whose bounds are combined when the result comes back.
        let mut watched = Vec::new();
        let mut data = Vec::new();
        let mut record = |owner: u32| {
            for value in [owner, u32::MAX, u32::MAX, 0, 0] {
                data.extend_from_slice(&value.to_le_bytes());
            }
        };
        // The first record says whether the transparent target was used for this picture.
        record(u32::from(self.has_seen_through));
        for (i, owner) in mesh.owners.iter().chain(patch_owners).enumerate() {
            if ids.contains(&owner.id) {
                record(u32::try_from(i + 1).map_err(|e| e.to_string())?);
                watched.push(owner.id);
            }
        }
        if watched.is_empty() {
            return Ok(None);
        }
        let count = data.len() as u64;
        if count > self.device.limits().max_storage_buffer_binding_size {
            return Err("the visible bounds don't fit on the card".into());
        }
        let pipeline = self.owner_bounds.get_or_insert_with(|| {
            let guard = scopes(&self.device);
            let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("bimcraft-visible-owner-bounds"),
                source: wgpu::ShaderSource::Wgsl(include_str!("owner_bounds.wgsl").into()),
            });
            let pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("bimcraft-visible-owner-bounds"),
                layout: None,
                module: &shader,
                entry_point: Some("bounds"),
                compilation_options: Default::default(),
                cache: None,
            });
            caught(guard).map(|()| pipeline)
        });
        let pipeline = pipeline.as_ref().map_err(Clone::clone)?;
        let guard = scopes(&self.device);
        let buffer = |usage| {
            self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("bimcraft-visible-owner-bounds"),
                size: count,
                usage,
                mapped_at_creation: false,
            })
        };
        let slots = buffer(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST);
        let read = buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
        let texture = |binding, view| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) };
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bimcraft-visible-owner-bounds"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[texture(0, &targets.ids), texture(1, &targets.clear_ids), entry(2, &slots)],
        });
        self.queue.write_buffer(&slots, 0, &data);
        let mut encoder =
            self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("bimcraft-visible-owner-bounds") });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("owner bounds"), timestamp_writes: None });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups(targets.size.0.div_ceil(64), targets.size.1.div_ceil(8), 1);
        }
        encoder.copy_buffer_to_buffer(&slots, 0, &read, 0, count);
        self.queue.submit([encoder.finish()]);
        caught(guard)?;
        let mapped = Arc::new(OnceLock::new());
        let ready = Arc::clone(&mapped);
        let ctx = ctx.clone();
        read.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            let _ = ready.set(result);
            ctx.request_repaint();
        });
        Ok(Some(Read { buffer: read, ids: watched, mapped }))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_visible_bounds_shader_validates_without_a_card() {
        use super::wgpu::naga;
        let source = include_str!("owner_bounds.wgsl");
        let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::default())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{e:?}"));
    }
}
