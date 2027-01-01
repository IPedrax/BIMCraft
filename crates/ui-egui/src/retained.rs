//! The 2D canvas's triangles kept on the card: made once by egui's own tessellator from the shapes `canvas::paint` makes, and drawn
//! by the sums and blending of egui's own shader, so a frame that changes nothing costs a draw call, and the pixels are the ones
//! egui would have drawn. Pictures under all
//! the rest are painted before them, a quad each. A window with no card, and a drawing with a picture over something else, stay on
//! `canvas::paint`.
//!
//! A sheet's are made of the whole paper ([`Retained::paint_sheet`]): panned they are only moved, and zoomed they are drawn scaled until
//! the zoom stops.
//!
//! While a view moves they are drawn moved, whole, until a worker's exact drawing and triangles replace them ([`make`], [`Retained::adopt`]).
use crate::canvas::{self, Place};
use bimcraft_core::model::Id;
use bimcraft_core::render::{Drawing, Prim};
use eframe::egui_wgpu::{self, wgpu};
use egui::epaint::{self, TessellationOptions, Tessellator};
use egui::{Context, Painter, TextureId};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// eframe's own default, which the app doesn't change: what egui's renderer draws with beside these.
const DITHERING: bool = true;
/// A vertex as epaint lays it out: position, texture position (unused) and colour.
const STRIDE: u64 = 20;
/// The shader's `Locals`.
const LOCALS: u64 = 32;

/// How the card draws what is kept: one for the window.
pub(crate) struct Pipeline {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    /// What draws a drawing while its view zooms: lines that stay sharp (`motion.rs`).
    motion: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
}

impl Pipeline {
    /// For a window drawing to `format`, as egui's renderer is made there.
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Pipeline {
        let shader = device.create_shader_module(wgpu::include_wgsl!("retained.wgsl"));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("canvas locals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(LOCALS),
                },
                count: None,
            }],
        });
        let shared = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("canvas"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let exact = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 0 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32, offset: 16, shader_location: 2 },
        ];
        let moving = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 0 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 8, shader_location: 1 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32, offset: 16, shader_location: 2 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32, offset: 20, shader_location: 3 },
        ];
        let linear = format.is_srgb();
        let make = |label, vs, fs, stride, attributes: &[wgpu::VertexAttribute]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&shared),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: stride,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes,
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    unclipped_depth: false,
                    conservative: false,
                    cull_mode: None,
                    front_face: wgpu::FrontFace::default(),
                    polygon_mode: wgpu::PolygonMode::default(),
                    strip_index_format: None,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState { alpha_to_coverage_enabled: false, count: 1, mask: !0 },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::OneMinusDstAlpha,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline =
            make("canvas", "vs_main", if linear { "fs_main_linear_framebuffer" } else { "fs_main_gamma_framebuffer" }, STRIDE, &exact);
        let motion = make(
            "canvas moving",
            "vs_motion",
            if linear { "fs_motion_linear_framebuffer" } else { "fs_motion_gamma_framebuffer" },
            crate::motion::STRIDE,
            &moving,
        );
        Pipeline { device: device.clone(), queue: queue.clone(), pipeline, motion, layout }
    }
}

/// Triangles on the card: a drawing's, as runs of its primitives' ([`Run`]), so a drawing that differs in a few keeps the rest.
pub(crate) struct Mesh {
    runs: Vec<Arc<Run>>,
    /// Each run's first primitive in the drawing.
    starts: Vec<u32>,
    locals: wgpu::Buffer,
    group: wgpu::BindGroup,
    /// Whether every run that draws has the motion shader's mesh: what is drawn while its view zooms; else the triangles, scaled.
    motion: bool,
}

/// The triangles of a run of a drawing's primitives, cut where a primitive's hash says, so that an edit's primitives change only
/// the runs they are in and the next drawing keeps the rest ([`cuts`]).
struct Run {
    /// Its primitives', owners' and parts' hash, and how many.
    hash: u64,
    len: u32,
    /// Its vertices, indices and their count; none, it draws nothing.
    triangles: Option<(wgpu::Buffer, wgpu::Buffer, u32)>,
    /// The same as the motion shader draws them while the view zooms.
    motion: Option<(wgpu::Buffer, wgpu::Buffer, u32)>,
    /// Each primitive that drew anything, of its element: its index from the run's first, its first vertex, its vertices and
    /// its indices.
    pieces: Vec<(Id, Piece)>,
}

/// Primitives a run holds at the least, on average and at the most: runs are cut after a primitive whose hash is a multiple of
/// `CUT`, so where they are cut moves with what is drawn, not with where it is in the drawing.
const LEAST: usize = 256;
const CUT: u64 = 1024;
const MOST: usize = 4096;

/// The buffers of `vertices` and `indices` on the card: none where there are none, or they are more than a buffer holds.
fn buffers<V: bytemuck::Pod>(
    pipeline: &Pipeline,
    label: &str,
    vertices: &[V],
    stride: u64,
    indices: &[u32],
) -> Option<(wgpu::Buffer, wgpu::Buffer, u32)> {
    let device = &pipeline.device;
    let limit = device.limits().max_buffer_size;
    let count = u32::try_from(indices.len()).ok()?;
    if indices.is_empty() || (vertices.len() as u64 * stride).max(indices.len() as u64 * 4) > limit {
        return None;
    }
    let buffer = |what: &str, size, usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(&format!("{label} {what}")),
            size,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    };
    let v = buffer("vertices", vertices.len() as u64 * stride, wgpu::BufferUsages::VERTEX);
    let i = buffer("indices", indices.len() as u64 * 4, wgpu::BufferUsages::INDEX);
    pipeline.queue.write_buffer(&v, 0, bytemuck::cast_slice(vertices));
    pipeline.queue.write_buffer(&i, 0, bytemuck::cast_slice(indices));
    Some((v, i, count))
}

impl Mesh {
    /// `runs`, one after another, from primitive `starts` of the drawing, drawn with the window's locals.
    fn new(pipeline: &Pipeline, runs: Vec<Arc<Run>>, starts: Vec<u32>) -> Mesh {
        let locals = pipeline.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("canvas locals"),
            size: LOCALS,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = pipeline.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("canvas locals"),
            layout: &pipeline.layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: locals.as_entire_binding() }],
        });
        let motion = runs.iter().all(|r| r.triangles.is_none() || r.motion.is_some());
        Mesh { runs, starts, locals, group, motion }
    }
}

struct Draw {
    pipeline: Arc<Pipeline>,
    mesh: Arc<Mesh>,
    /// How far they are scaled and then moved from where they were made, points.
    k: f32,
    moved: egui::Vec2,
    /// A sheet fades behind a view being edited without changing its stored colours.
    opacity: f32,
}

impl egui_wgpu::CallbackTrait for Draw {
    fn prepare(
        &self,
        _: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &egui_wgpu::ScreenDescriptor,
        _: &mut wgpu::CommandEncoder,
        _: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        // As egui's renderer works out its own.
        let (w, h) = (screen.size_in_pixels[0] as f32 / screen.pixels_per_point, screen.size_in_pixels[1] as f32 / screen.pixels_per_point);
        let mut locals = [0u8; LOCALS as usize];
        locals[0..4].copy_from_slice(&w.to_ne_bytes());
        locals[4..8].copy_from_slice(&h.to_ne_bytes());
        locals[8..12].copy_from_slice(&u32::from(DITHERING).to_ne_bytes());
        locals[12..16].copy_from_slice(&self.k.to_ne_bytes());
        locals[16..20].copy_from_slice(&self.moved.x.to_ne_bytes());
        locals[20..24].copy_from_slice(&self.moved.y.to_ne_bytes());
        locals[24..28].copy_from_slice(&screen.pixels_per_point.to_ne_bytes());
        locals[28..32].copy_from_slice(&self.opacity.to_ne_bytes());
        queue.write_buffer(&self.mesh.locals, 0, &locals);
        Vec::new()
    }

    fn paint(&self, info: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, _: &egui_wgpu::CallbackResources) {
        // egui narrows the viewport to the callback's rect; the vertices are of the whole screen, and its scissor is the clip.
        pass.set_viewport(0.0, 0.0, info.screen_size_px[0] as f32, info.screen_size_px[1] as f32, 0.0, 1.0);
        pass.set_bind_group(0, &self.mesh.group, &[]);
        // Zoomed, the lines that stay sharp; else (still, or panned by whole points) egui's own triangles, exact. Run after run, in
        // the drawing's order: what a draw call draws is blended in order, and so are the draw calls.
        let zoomed = self.mesh.motion && self.k != 1.0;
        pass.set_pipeline(if zoomed { &self.pipeline.motion } else { &self.pipeline.pipeline });
        for run in &self.mesh.runs {
            let Some((vertices, indices, count)) = (if zoomed { &run.motion } else { &run.triangles }) else { continue };
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..*count, 0, 0..1);
        }
    }
}

/// All but the drawing that the triangles depend on: what a frame or a worker makes them for.
#[derive(Clone, Copy)]
pub(crate) struct Look {
    origin: egui::Pos2,
    clip: egui::Rect,
    pixels_per_point: f32,
    options: TessellationOptions,
    dark: bool,
    /// The paper's colour the user picked, which `canvas::color` paints the drawing's white in.
    ground: Option<egui::Color32>,
    thin: bool,
    hide: Option<Id>,
    /// A sheet's: how many times its drawing's size its triangles are made, all of the paper's and in the paper's colours. None, a
    /// plan's or a section's, made as they are shown.
    paper: Option<f32>,
    /// That paper is drawn dark (Dark Sheets), in the canvas's colours.
    paper_dark: bool,
}

impl Look {
    /// A canvas whose top left is `origin`, painted through `p`.
    pub(crate) fn now(ctx: &Context, p: &Painter, origin: egui::Pos2, hide: Option<Id>, thin: bool) -> Look {
        Look {
            origin,
            clip: p.clip_rect(),
            pixels_per_point: ctx.pixels_per_point(),
            options: ctx.tessellation_options(|o| *o),
            dark: crate::style::canvas_dark(),
            ground: crate::style::canvas_ground(),
            thin,
            hide,
            paper: None,
            paper_dark: false,
        }
    }

    /// A sheet's, where `at` puts it on a canvas painted through `p`.
    pub(crate) fn sheet(ctx: &Context, p: &Painter, at: Place, thin: bool) -> Look {
        Look { paper: Some(at.k), paper_dark: at.dark, ..Look::now(ctx, p, at.origin, at.hide, thin) }
    }

    /// Whether triangles of this look, wherever they were made, are those of `o`.
    fn same_ink(&self, o: &Look) -> bool {
        self.pixels_per_point == o.pixels_per_point
            && self.options == o.options
            && (self.dark, self.ground, self.thin, self.hide) == (o.dark, o.ground, o.thin, o.hide)
            && (self.paper.is_some(), self.paper_dark) == (o.paper.is_some(), o.paper_dark)
    }

    /// Whether they are in the same place: a sheet's, made whole, whatever of it shows.
    fn same_place(&self, o: &Look) -> bool {
        self.origin == o.origin && self.paper == o.paper && (self.paper.is_some() || self.clip == o.clip)
    }

    fn place(&self) -> Place {
        Place { origin: self.origin, k: self.paper.unwrap_or(1.0), paper: self.paper.is_some(), dark: self.paper_dark, hide: self.hide }
    }

    /// How far round the canvas triangles are made: half of it again each way, so a pan shows what is there before the exact drawing
    /// comes. What lies past the clip is cut by the scissor, so the pixels on the canvas don't change. A sheet's are made of all of it.
    fn reach(&self) -> egui::Rect {
        if self.paper.is_some() { egui::Rect::EVERYTHING } else { self.clip.expand2(self.clip.size() / 2.0) }
    }
}

/// All that what is kept depends on.
struct Key {
    drawing: Arc<Drawing>,
    look: Look,
}

impl Key {
    /// [`Look::reach`], and all the drawing covers: one framed wider than the canvas (a drafting view's) is made whole.
    fn reach(&self) -> egui::Rect {
        let v = &self.drawing.view;
        self.look.reach().union(egui::Rect::from_min_size(self.look.origin, egui::vec2(v.width as f32, v.height as f32)))
    }
}

enum Kept {
    /// It draws nothing.
    Nothing,
    Mesh(Arc<Mesh>, Tinted),
    /// More than the card's buffers hold: today's path.
    TooBig,
}

/// Each element's place among what is kept, and how it is tinted now: a change of tint writes its vertices where they are, so it stays
/// in its place in the drawing's order and costs its own triangles.
struct Tinted {
    /// Each primitive that drew anything, of its element: its first vertex, its vertices and its indices.
    pieces: Vec<(Id, Piece)>,
    /// `pieces` by element, once a few tints have asked: a drawing panned past is never tinted.
    owned: Option<HashMap<Id, Vec<Piece>>>,
    /// How many tints have asked.
    asked: u32,
    selected: Vec<Id>,
    hovered: Option<Id>,
}

#[derive(Clone, Copy)]
struct Piece {
    /// Its primitive in the drawing (in a [`Run`], from the run's first).
    prim: u32,
    /// The run it is in, and its first vertex there.
    run: u32,
    first: u32,
    vertices: u32,
    indices: u32,
}

/// How [`Retained::paint_sheet`] drew a sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Shown {
    /// Nothing was drawn: [`canvas::paint`] draws it.
    Not,
    /// From triangles made for another zoom, this many times smaller, or for other tints.
    Stale(f32),
    Exact,
}

/// How many times what is kept of a sheet may be scaled and still pass for it while it zooms.
pub(crate) const NEAR: std::ops::RangeInclusive<f32> = 0.5..=2.0;

/// One canvas's kept triangles, of the last frame that drew it.
#[derive(Default)]
pub(crate) struct Retained {
    kept: Option<(Key, Kept)>,
    #[cfg(test)]
    pub(crate) built: u64,
    #[cfg(test)]
    pub(crate) retinted: u64,
    /// How many runs the last drawing made kept of the one before.
    #[cfg(test)]
    pub(crate) runs_kept: usize,
}

/// A copy of a canvas makes its own: tints are written into the buffers, which two canvases can't share.
impl Clone for Retained {
    fn clone(&self) -> Self {
        Retained::default()
    }
}

impl Retained {
    /// Draws `d` through `p`, where `at` puts it, on a canvas whose top left is `base`, as [`canvas::paint`] would, from what is kept.
    /// Put anywhere else than its own place, what is kept of `d` is drawn moved rather than made again. False where it can't, and nothing is drawn.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint(
        &mut self,
        ctx: &Context,
        pipeline: &Arc<Pipeline>,
        p: &Painter,
        at: Place,
        base: egui::Pos2,
        d: &Arc<Drawing>,
        selected: &[Id],
        hovered: Option<Id>,
        thin: bool,
        pictures: &[TextureId],
    ) -> bool {
        // What the shapes' own painter would do to them, and what needs a texture between them, is left to it.
        let Some(under) = under(d).filter(|n| *n <= pictures.len() && !at.paper && p.opacity() == 1.0) else { return false };
        let look = Look::now(ctx, p, base, at.hide, thin);
        let moved = at.k != 1.0 || at.origin != base;
        self.keep(pipeline, d, look, moved, selected, hovered);
        // The pictures the rest is drawn over: each a quad.
        if under > 0 && !matches!(self.kept, Some((_, Kept::TooBig)) | None) {
            let set: HashSet<Id> = selected.iter().copied().collect();
            let mut pictures = pictures.iter();
            for ((prim, owner), part) in d.prims.iter().zip(&d.owners).zip(&d.parts).take(under) {
                let mut out = |shape| {
                    p.add(shape);
                };
                canvas::paint_prim(&mut out, p.clip_rect(), at, (prim, *owner, *part), &set, hovered, thin, &mut pictures);
            }
        }
        let Some((old, _)) = &self.kept else { return false };
        let moved = if moved { at.origin - old.look.origin * at.k } else { egui::Vec2::ZERO };
        self.draw(pipeline, p, at.k, moved)
    }

    /// Draws a sheet's `d`, or a part of it, through `p`, where `at` puts it, as [`canvas::paint`] would, from what is kept: made of the
    /// whole paper, so a pan draws it moved. At another zoom, or lit where most of it is, what is kept is drawn as it was made, and is
    /// [`Shown::Stale`] until a worker's triangles ([`Look::sheet`], [`make`]) take its place: the frame never waits for them.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_sheet(
        &mut self,
        ctx: &Context,
        pipeline: &Arc<Pipeline>,
        p: &Painter,
        at: Place,
        d: &Arc<Drawing>,
        selected: &[Id],
        hovered: Option<Id>,
        thin: bool,
    ) -> Shown {
        if under(d) != Some(0) || !(at.k.is_finite() && at.k > 0.0) {
            return Shown::Not;
        }
        let mut look = Look::sheet(ctx, p, at, thin);
        // What is kept stays where it was made, an edit's drawing too, so that what the edit didn't change is kept with it.
        if let Some((old, _)) = &self.kept
            && old.look.same_ink(&look)
            && let Some(made) = old.look.paper
            && (Arc::ptr_eq(&old.drawing, d) || NEAR.contains(&(at.k / made)))
        {
            (look.origin, look.paper) = (old.look.origin, old.look.paper);
        }
        let holds = |old: &Key| Arc::ptr_eq(&old.drawing, d) && old.look.same_ink(&look) && old.look.same_place(&look);
        match &mut self.kept {
            Some((old, kept)) if holds(old) => {
                if let Kept::Mesh(mesh, tinted) = kept
                    && (tinted.selected != selected || tinted.hovered != hovered)
                    && retint(pipeline, old, mesh, tinted, selected, hovered)
                {
                    #[cfg(test)]
                    {
                        self.retinted += 1;
                    }
                }
            }
            _ => self.keep(pipeline, d, look, false, selected, hovered),
        }
        let made = look.paper.unwrap_or(at.k);
        let k = if made == at.k { 1.0 } else { at.k / made };
        let mut moved = at.origin - look.origin * k;
        if k == 1.0 {
            // By whole pixels, so that a hairline stays as sharp as it was made.
            let ppp = look.pixels_per_point;
            moved = egui::vec2((moved.x * ppp).round() / ppp, (moved.y * ppp).round() / ppp);
        }
        if !self.draw(pipeline, p, k, moved) {
            Shown::Not
        } else if k == 1.0 && self.kept.as_ref().is_some_and(|(_, kept)| tints_hold(kept, selected, hovered)) {
            Shown::Exact
        } else {
            Shown::Stale(k)
        }
    }

    /// Makes what is kept `d`'s, in `look` and these tints, unless it is; `anywhere`, wherever on the canvas it was made.
    fn keep(&mut self, pipeline: &Pipeline, d: &Arc<Drawing>, look: Look, anywhere: bool, selected: &[Id], hovered: Option<Id>) {
        let holds = |old: &Key| Arc::ptr_eq(&old.drawing, d) && old.look.same_ink(&look) && (anywhere || old.look.same_place(&look));
        // Only the tints changed: the same triangles, their colours written where they are.
        if let Some((old, Kept::Mesh(mesh, tinted))) = &mut self.kept
            && holds(old)
            && (tinted.selected != selected || tinted.hovered != hovered)
        {
            if retint(pipeline, old, mesh, tinted, selected, hovered) {
                #[cfg(test)]
                {
                    self.retinted += 1;
                }
            } else {
                self.kept = None;
            }
        }
        if !self.kept.as_ref().is_some_and(|(old, kept)| holds(old) && tints_hold(kept, selected, hovered)) {
            let key = Key { drawing: Arc::clone(d), look };
            // Another drawing where the last was, as after an edit: the runs of primitives it shares with the last are kept, made
            // in the tints they have and then brought to these.
            let again = match self.kept.take() {
                Some((old, Kept::Mesh(mesh, tinted))) if old.look.same_ink(&look) && old.look.same_place(&look) => {
                    let (was_selected, was_hovered) = (tinted.selected.clone(), tinted.hovered);
                    drop(tinted);
                    let built = build(pipeline, &key, &was_selected, was_hovered, &|| false, Some((&old, &mesh)));
                    #[cfg(test)]
                    if let Some(Kept::Mesh(new, _)) = &built {
                        self.runs_kept = new.runs.iter().filter(|r| mesh.runs.iter().any(|o| Arc::ptr_eq(r, o))).count();
                    }
                    built.and_then(|kept| match kept {
                        Kept::Mesh(mesh, mut tinted) => {
                            let fits = tinted.selected == selected && tinted.hovered == hovered
                                || retint(pipeline, &key, &mesh, &mut tinted, selected, hovered);
                            fits.then_some(Kept::Mesh(mesh, tinted))
                        }
                        other => Some(other),
                    })
                }
                // Release the old triangles before making the new.
                _ => None,
            };
            let kept = match again {
                Some(kept) => kept,
                None => build(pipeline, &key, selected, hovered, &|| false, None).unwrap_or(Kept::Nothing),
            };
            self.kept = Some((key, kept));
            #[cfg(test)]
            {
                self.built += 1;
            }
        }
    }

    /// Draws what is kept through `p`, scaled by `k` and then moved. False where the card can't hold it.
    fn draw(&self, pipeline: &Arc<Pipeline>, p: &Painter, k: f32, moved: egui::Vec2) -> bool {
        match self.kept.as_ref() {
            Some((_, Kept::Mesh(mesh, _))) => {
                let draw = Draw { pipeline: Arc::clone(pipeline), mesh: Arc::clone(mesh), k, moved, opacity: p.opacity() };
                p.add(egui_wgpu::Callback::new_paint_callback(p.clip_rect(), draw));
                true
            }
            Some((_, Kept::Nothing)) => true,
            _ => false,
        }
    }

    /// What a worker made takes the place of what is kept.
    pub(crate) fn adopt(&mut self, made: Made) {
        self.kept = Some((made.key, made.kept));
    }

    /// The tints what is kept shows, for what's made next to start from.
    pub(crate) fn tints(&self) -> (Vec<Id>, Option<Id>) {
        match &self.kept {
            Some((_, Kept::Mesh(_, tinted))) => (tinted.selected.clone(), tinted.hovered),
            _ => (Vec::new(), None),
        }
    }
}

/// How many pictures drawing `d` starts with, under all the rest; none where one is drawn over something else, which takes the
/// shapes' own painter.
fn under(d: &Drawing) -> Option<usize> {
    let picture = |prim: &Prim| matches!(prim, Prim::Image { .. });
    let first = d.prims.iter().take_while(|prim| picture(prim)).count();
    (!d.prims.iter().skip(first).any(picture)).then_some(first)
}

/// A drawing's triangles, made away from the interface's thread.
pub(crate) struct Made {
    key: Key,
    kept: Kept,
}

impl Made {
    /// Whether they are `d`'s.
    pub(crate) fn of(&self, d: &Arc<Drawing>) -> bool {
        Arc::ptr_eq(&self.key.drawing, d)
    }
}

/// `drawing`'s triangles on the card, for [`Retained::adopt`]; none for what stays on `canvas::paint`, or when `cancelled`.
pub(crate) fn make(
    pipeline: &Pipeline,
    drawing: Arc<Drawing>,
    look: Look,
    selected: &[Id],
    hovered: Option<Id>,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<Made> {
    under(&drawing)?;
    let key = Key { drawing, look };
    let kept = build(pipeline, &key, selected, hovered, cancelled, None)?;
    Some(Made { key, kept })
}

/// Whether what is kept shows these tints. What draws nothing has none to show; what the card couldn't hold is drawn by `canvas::paint`.
fn tints_hold(kept: &Kept, selected: &[Id], hovered: Option<Id>) -> bool {
    match kept {
        Kept::Mesh(_, tinted) => tinted.selected == selected && tinted.hovered == hovered,
        Kept::Nothing | Kept::TooBig => true,
    }
}

/// Each primitive's hash, of what it paints, whose it is and what part: what [`cuts`] cuts runs by, and what finds a run kept.
fn hashes(d: &Drawing) -> Vec<u64> {
    use rayon::prelude::*;
    use std::hash::{Hash, Hasher};
    (0..d.prims.len())
        .into_par_iter()
        .with_min_len(1024)
        .map(|i| {
            let mut h = std::hash::DefaultHasher::new();
            if let Some(prim) = d.prims.get(i) {
                prim.hash_paint(&mut h);
            }
            d.owners.get(i).hash(&mut h);
            d.parts.get(i).map(|p| *p as u8).hash(&mut h);
            h.finish()
        })
        .collect()
}

/// Where a drawing's primitives are cut into runs: after one whose hash is a multiple of [`CUT`], once a run holds [`LEAST`], and
/// at [`MOST`]. Cut by what is drawn, an edit's primitives change the runs they are in and leave where the others are cut.
fn cuts(hashes: &[u64]) -> Vec<std::ops::Range<usize>> {
    let mut runs = Vec::new();
    let mut start = 0;
    for (i, h) in hashes.iter().enumerate() {
        let len = i + 1 - start;
        if (len >= LEAST && h % CUT == 0) || len >= MOST {
            runs.push(start..i + 1);
            start = i + 1;
        }
    }
    if start < hashes.len() {
        runs.push(start..hashes.len());
    }
    runs
}

/// A run's hash: of its primitives' hashes.
fn run_hash(hashes: &[u64]) -> u64 {
    use std::hash::Hasher;
    let mut h = std::hash::DefaultHasher::new();
    hashes.iter().for_each(|x| h.write_u64(*x));
    h.finish()
}

/// Whether primitives `a` of drawing `d` are `b` of `e` to the bit, whose they are and what part.
fn same_run(d: &Drawing, a: std::ops::Range<usize>, e: &Drawing, b: std::ops::Range<usize>) -> bool {
    a.len() == b.len()
        && a.zip(b).all(|(i, j)| {
            d.owners.get(i) == e.owners.get(j)
                && d.parts.get(i) == e.parts.get(j)
                && matches!((d.prims.get(i), e.prims.get(j)), (Some(x), Some(y)) if x.same_as(y))
        })
}

/// The triangles of `key`; none once `cancelled`. With `again`, what was kept of another drawing in the same look, whose runs that
/// are the same to the bit in this one are kept rather than made again: they are in its tints, which must be `selected` and `hovered`.
fn build(
    pipeline: &Pipeline,
    key: &Key,
    selected: &[Id],
    hovered: Option<Id>,
    cancelled: &(dyn Fn() -> bool + Sync),
    again: Option<(&Key, &Mesh)>,
) -> Option<Kept> {
    use rayon::prelude::*;
    let d = &key.drawing;
    let (at, reach, look) = (key.look.place(), key.reach(), &key.look);
    let set: HashSet<Id> = selected.iter().copied().collect();
    let hashes = hashes(d);
    let ranges = cuts(&hashes);
    // The runs kept: each of another drawing's found by its hash and length, and checked to the bit.
    let mut found: Vec<Option<Arc<Run>>> = vec![None; ranges.len()];
    if let Some((old, mesh)) = again {
        let mut by: HashMap<(u64, u32), Vec<usize>> = HashMap::new();
        for (r, run) in mesh.runs.iter().enumerate() {
            by.entry((run.hash, run.len)).or_default().push(r);
        }
        // Each run's kept twin, compared to the bit on every core; then each kept run given to one run only.
        let twins: Vec<Vec<usize>> = ranges
            .par_iter()
            .map(|range| {
                let hash = run_hash(&hashes[range.clone()]);
                by.get(&(hash, range.len() as u32)).map_or_else(Vec::new, |candidates| {
                    candidates
                        .iter()
                        .copied()
                        .filter(|&r| {
                            let from = mesh.starts[r] as usize;
                            same_run(&old.drawing, from..from + range.len(), d, range.clone())
                        })
                        .collect()
                })
            })
            .collect();
        let mut given = HashSet::new();
        for (k, twins) in twins.into_iter().enumerate() {
            if let Some(r) = twins.into_iter().find(|r| given.insert(*r)) {
                found[k] = Some(Arc::clone(&mesh.runs[r]));
            }
        }
    }
    let made: Vec<Option<Arc<Run>>> = ranges
        .par_iter()
        .zip(found)
        .map(|(range, found)| {
            if let Some(run) = found {
                return Some(run);
            }
            if cancelled() {
                return None;
            }
            // The canvas's look is kept per thread, and this may be another.
            crate::style::set_canvas(look.dark, look.ground);
            // The shapes `canvas::paint` makes hold no circles or text, the only things that read the two last.
            let mut tessellator = Tessellator::new(look.pixels_per_point, look.options, [1, 1], Vec::new());
            tessellator.set_clip_rect(reach);
            let (mut mesh, mut pieces, mut motion) = (epaint::Mesh::default(), Vec::new(), crate::motion::Mesh::default());
            for i in range.clone() {
                let (Some(prim), Some(owner), Some(part)) = (d.prims.get(i), d.owners.get(i), d.parts.get(i)) else { continue };
                let (first, indices) = (mesh.vertices.len(), mesh.indices.len());
                // The same shapes, as the motion shader draws them while the view zooms.
                let out = &mut |shape: epaint::Shape| {
                    motion.add(&shape);
                    tessellator.tessellate_shape(shape, &mut mesh)
                };
                canvas::paint_prim(out, reach, at, (prim, *owner, *part), &set, hovered, look.thin, &mut [].iter());
                if let Some(id) = owner
                    && mesh.vertices.len() > first
                {
                    let piece = Piece {
                        prim: (i - range.start) as u32,
                        run: 0,
                        first: first as u32,
                        vertices: (mesh.vertices.len() - first) as u32,
                        indices: (mesh.indices.len() - indices) as u32,
                    };
                    pieces.push((*id, piece));
                }
            }
            let triangles = buffers(pipeline, "canvas", &mesh.vertices, STRIDE, &mesh.indices);
            // More than a buffer holds: not drawn here at all.
            if triangles.is_none() && !mesh.indices.is_empty() {
                return None;
            }
            let motion = buffers(pipeline, "canvas motion", &motion.vertices, crate::motion::STRIDE, &motion.indices);
            Some(Arc::new(Run { hash: run_hash(&hashes[range.clone()]), len: range.len() as u32, triangles, motion, pieces }))
        })
        .collect();
    if cancelled() {
        return None;
    }
    let Some(runs) = made.into_iter().collect::<Option<Vec<Arc<Run>>>>() else { return Some(Kept::TooBig) };
    if runs.iter().all(|run| run.triangles.is_none()) {
        return Some(Kept::Nothing);
    }
    let starts: Vec<u32> = ranges.iter().map(|r| r.start as u32).collect();
    let pieces = runs
        .iter()
        .zip(&starts)
        .enumerate()
        .flat_map(|(r, (run, start))| {
            run.pieces.iter().map(move |(id, piece)| (*id, Piece { prim: piece.prim + start, run: r as u32, ..*piece }))
        })
        .collect();
    let mesh = Mesh::new(pipeline, runs, starts);
    Some(Kept::Mesh(Arc::new(mesh), Tinted { pieces, owned: None, asked: 0, selected: selected.to_vec(), hovered }))
}

/// `tinted` brought to `selected` and `hovered`, each element whose tint changes tessellated again and written where it is.
/// False when that can't be done (most of the drawing changes, or its triangles came out otherwise): make it again.
fn retint(pipeline: &Pipeline, key: &Key, mesh: &Mesh, tinted: &mut Tinted, selected: &[Id], hovered: Option<Id>) -> bool {
    #[derive(PartialEq)]
    enum Tint {
        Selected,
        Hovered,
        Plain,
    }
    let (was, now): (HashSet<Id>, HashSet<Id>) = (tinted.selected.iter().copied().collect(), selected.iter().copied().collect());
    let tint = |id: Id, set: &HashSet<Id>, over: Option<Id>| {
        if set.contains(&id) {
            Tint::Selected
        } else if over == Some(id) {
            Tint::Hovered
        } else {
            Tint::Plain
        }
    };
    let touched = was.iter().chain(&now).copied().chain(tinted.hovered).chain(hovered).collect::<HashSet<Id>>();
    let changed: Vec<Id> = touched.into_iter().filter(|id| tint(*id, &was, tinted.hovered) != tint(*id, &now, hovered)).collect();
    let d = &key.drawing;
    // Each element's pieces, kept once a few tints have asked: the first tints after a drawing (an edit's) find theirs alone.
    tinted.asked += 1;
    if tinted.owned.is_none() && tinted.asked > 2 {
        let mut owned: HashMap<Id, Vec<Piece>> = HashMap::new();
        for (id, piece) in &tinted.pieces {
            owned.entry(*id).or_default().push(*piece);
        }
        tinted.owned = Some(owned);
    }
    let found: HashMap<Id, Vec<Piece>>;
    let owned = match &tinted.owned {
        Some(owned) => owned,
        None => {
            let mut some: HashMap<Id, Vec<Piece>> = changed.iter().map(|id| (*id, Vec::new())).collect();
            for (id, piece) in &tinted.pieces {
                if let Some(pieces) = some.get_mut(id) {
                    pieces.push(*piece);
                }
            }
            found = some;
            &found
        }
    };
    let pieces: usize = changed.iter().filter_map(|id| owned.get(id)).map(Vec::len).sum();
    if pieces > d.prims.len() / 4 + 16 {
        return false;
    }
    let (at, reach, look) = (key.look.place(), key.reach(), &key.look);
    let mut tessellator = Tessellator::new(look.pixels_per_point, look.options, [1, 1], Vec::new());
    tessellator.set_clip_rect(reach);
    // All first: a piece that doesn't come out the same leaves what is kept as it was.
    let mut writes = Vec::with_capacity(pieces);
    for id in &changed {
        for piece in owned.get(id).map_or(&[][..], Vec::as_slice) {
            let i = piece.prim as usize;
            let (Some(prim), Some(part)) = (d.prims.get(i), d.parts.get(i)) else { return false };
            let mut again = epaint::Mesh::default();
            let out = &mut |shape| tessellator.tessellate_shape(shape, &mut again);
            canvas::paint_prim(out, reach, at, (prim, Some(*id), *part), &now, hovered, look.thin, &mut [].iter());
            if again.vertices.len() != piece.vertices as usize || again.indices.len() != piece.indices as usize {
                return false;
            }
            writes.push((piece.run, piece.first, again.vertices));
        }
    }
    for (run, first, vertices) in writes {
        let Some((buffer, _, _)) = mesh.runs.get(run as usize).and_then(|r| r.triangles.as_ref()) else { continue };
        pipeline.queue.write_buffer(buffer, u64::from(first) * STRIDE, bytemuck::cast_slice(&vertices));
    }
    tinted.selected = selected.to_vec();
    tinted.hovered = hovered;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use bimcraft_core::engine::Session;
    use bimcraft_core::render::{self, View};
    use egui::{Color32, Pos2, RawInput, Rect, Stroke, ViewportId, pos2, vec2};

    const SIDE: [u32; 2] = [900, 640];

    fn card() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            // As `gpu::headless`: without the debug names the Vulkan loader crashes on, between tests side by side.
            flags: wgpu::InstanceFlags::empty(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        crate::gpu::alone_on(adapter.get_info().device_type);
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
    }

    /// The window's pixels, drawn by egui's own renderer as the window's, what `draw` paints between a ground and an overlay.
    fn frame(
        (device, queue): &(wgpu::Device, wgpu::Queue),
        format: wgpu::TextureFormat,
        ppp: f32,
        clip: Rect,
        mut draw: impl FnMut(&Painter, &Context),
    ) -> Vec<u8> {
        let ctx = Context::default();
        ctx.options_mut(crate::style::tessellation);
        let mut raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(SIDE[0] as f32, SIDE[1] as f32) / ppp)),
            ..RawInput::default()
        };
        raw.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
        let output = ctx.run_ui(raw, |ui| {
            let ctx = ui.ctx().clone();
            let window = ctx.layer_painter(egui::LayerId::background());
            window.rect_filled(ctx.content_rect(), 0.0, Color32::from_rgb(40, 60, 90));
            let p = window.with_clip_rect(clip);
            p.rect_filled(clip, 0.0, canvas::color(render::PAPER));
            draw(&p, &ctx);
            // What the tools draw over it must stay over it.
            p.add(egui::Shape::line_segment([clip.min, clip.max], Stroke::new(3.0, Color32::from_rgba_unmultiplied(200, 30, 30, 160))));
        });
        pixels((device, queue), format, &ctx, vec![output])
    }

    /// `outputs`, frames of `ctx` one after another, drawn as the window's renderer would; the last frame's pixels.
    fn pixels(
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        format: wgpu::TextureFormat,
        ctx: &Context,
        mut outputs: Vec<egui::FullOutput>,
    ) -> Vec<u8> {
        let mut renderer = egui_wgpu::Renderer::new(
            device,
            format,
            egui_wgpu::RendererOptions { msaa_samples: 1, depth_stencil_format: None, dithering: DITHERING, ..Default::default() },
        );
        for output in &mut outputs {
            for (id, deltas) in output.textures_delta.set.drain() {
                for delta in deltas {
                    renderer.update_texture(device, queue, id, &delta);
                }
            }
            output.textures_delta.free.clear();
        }
        let Some(mut output) = outputs.pop() else { return Vec::new() };
        let jobs = ctx.tessellate(std::mem::take(&mut output.shapes), output.pixels_per_point);
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: SIDE, pixels_per_point: output.pixels_per_point };
        let size = wgpu::Extent3d { width: SIDE[0], height: SIDE[1], depth_or_array_layers: 1 };
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        let prepared = renderer.update_buffers(device, queue, &mut encoder, &jobs, &screen);
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            renderer.render(&mut pass.forget_lifetime(), &jobs, &screen);
        }
        let row = (SIDE[0] * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * SIDE[1]),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &read,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
            },
            size,
        );
        queue.submit(prepared.into_iter().chain([encoder.finish()]));
        read.slice(..).map_async(wgpu::MapMode::Read, |_| ());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let mapped = read.slice(..).get_mapped_range().unwrap();
        mapped.chunks(row as usize).flat_map(|r| r[..SIDE[0] as usize * 4].iter().copied()).collect()
    }

    /// A house with dashed lines, fills and lettering, its plan fitted to the window; and an element of it.
    fn drawing() -> (Arc<bimcraft_core::model::Model>, Id, View, Id) {
        let mut s = Session::new();
        s.script(bimcraft_core::sample::SAMPLE).unwrap();
        let m = Arc::clone(&s.model);
        let level = m.levels()[0].0;
        let view = render::plan(&m, level, SIDE[0], SIDE[1]).view;
        let owner = render::draw(&m, level, view).owners.iter().flatten().next().copied().unwrap();
        (m, level, view, owner)
    }

    #[test]
    fn kept_triangles_draw_the_pixels_egui_draws() {
        let Some(card) = card() else {
            eprintln!("no card: the comparison needs one");
            return;
        };
        let (m, level, view, owner) = drawing();
        let second = render::draw(&m, level, view).owners.iter().flatten().copied().find(|id| *id != owner).unwrap();
        let zoomed = View { scale: view.scale * 6.0, ..view };
        let clips = [Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 640.0)), Rect::from_min_max(pos2(37.0, 21.0), pos2(611.0, 503.0))];
        for format in [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb] {
            let pipeline = Arc::new(Pipeline::new(&card.0, &card.1, format));
            // A paper of the user's colour, which the canvas paints the drawing's white in.
            let tan = Some(egui::Color32::from_rgb(232, 220, 196));
            for (ppp, view, clip, selected, hovered, thin, dark, ground) in [
                (1.0, view, clips[0], vec![], None, false, false, None),
                (1.0, view, clips[0], vec![], None, false, true, None),
                (1.0, view, clips[1], vec![owner], None, false, false, None),
                (1.0, zoomed, clips[1], vec![], Some(owner), true, true, None),
                (1.5, zoomed, clips[0], vec![owner], None, false, false, None),
                (1.0, view, clips[0], vec![owner], None, false, false, tan),
            ] {
                crate::style::set_canvas(dark, ground);
                let d = Arc::new(render::draw(&m, level, view));
                let at = Place::at(clip.min);
                let today = frame(&card, format, ppp, clip, |p, _| canvas::paint(p, at, &d, &selected, hovered, thin, &[]));
                let mut retained = Retained::default();
                let mut drew = false;
                let kept = frame(&card, format, ppp, clip, |p, ctx| {
                    drew = retained.paint(ctx, &pipeline, p, at, at.origin, &d, &selected, hovered, thin, &[]);
                });
                assert!(drew, "the kept triangles draw");
                // And brought there from another tint, written in place.
                let mut moved = Retained::default();
                let other = frame(&card, format, ppp, clip, |p, ctx| {
                    moved.paint(ctx, &pipeline, p, at, at.origin, &d, &[], Some(second), thin, &[]);
                });
                let through = frame(&card, format, ppp, clip, |p, ctx| {
                    moved.paint(ctx, &pipeline, p, at, at.origin, &d, &selected, hovered, thin, &[]);
                });
                assert_eq!(moved.built, 1, "a change of tint keeps the triangles");
                assert!(moved.retinted <= 1);
                let differs = today.chunks(4).zip(through.chunks(4)).filter(|(a, b)| a != b).count();
                assert_eq!(differs, 0, "{format:?} at {ppp}: {differs} pixels differ once retinted (dark {dark}, thin {thin})");
                let second_today = frame(&card, format, ppp, clip, |p, _| canvas::paint(p, at, &d, &[], Some(second), thin, &[]));
                assert!(other.chunks(4).zip(second_today.chunks(4)).all(|(a, b)| a == b), "the tint it came from");
                assert!(today.iter().any(|b| *b != today[0]), "the frame holds something");
                let differs = today.chunks(4).zip(kept.chunks(4)).filter(|(a, b)| a != b).count();
                assert_eq!(differs, 0, "{format:?} at {ppp}: {differs} pixels differ from egui's (dark {dark}, thin {thin})");
            }
        }
        crate::style::set_canvas(false, None);
    }

    /// Lettering a third of a pixel below the clip: its outline, a stroke thinner than a pixel, is drawn with a soft edge a pixel
    /// wide, which reaches the clip's last row. egui's coarse culling measured it by half its width and left it out, so the kept
    /// triangles, made for more than the clip, drew a row egui didn't (a fallback font on Linux ARM put a room tag there).
    #[test]
    fn lettering_just_past_the_clip_shows_its_soft_edge_as_egui_draws_it() {
        let Some(card) = card() else {
            eprintln!("no card: the comparison needs one");
            return;
        };
        let (m, level, view, _) = drawing();
        let clip = Rect::from_min_max(pos2(37.0, 21.0), pos2(611.0, 503.0));
        let mut d = render::draw(&m, level, view);
        // In the drawing's pixels, which the canvas puts at the clip's corner.
        let (left, top) = (400.0, clip.max.y - clip.min.y + 0.3);
        d.prims.push(render::Prim::Fill {
            rings: vec![vec![(left, top), (left + 10.0, top), (left + 10.0, top + 10.0), (left, top + 10.0)]],
            color: render::Rgb(0, 0, 0),
        });
        d.owners.push(None);
        d.parts.push(render::Part::Text);
        d.pens.push(None);
        let d = Arc::new(d);
        let at = Place::at(clip.min);
        crate::style::set_canvas(false, None);
        for format in [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb] {
            let pipeline = Arc::new(Pipeline::new(&card.0, &card.1, format));
            let today = frame(&card, format, 1.0, clip, |p, _| canvas::paint(p, at, &d, &[], None, false, &[]));
            let mut retained = Retained::default();
            let kept = frame(&card, format, 1.0, clip, |p, ctx| {
                retained.paint(ctx, &pipeline, p, at, at.origin, &d, &[], None, false, &[]);
            });
            let last = |v: &[u8]| {
                let row = (clip.max.y as usize - 1) * SIDE[0] as usize * 4;
                v[row + (clip.min.x + left) as usize * 4..row + (clip.min.x + left + 10.0) as usize * 4].to_vec()
            };
            assert!(last(&today).chunks(4).any(|px| px[0] < 250), "{format:?}: the soft edge shows on the clip's last row");
            let differs = today.chunks(4).zip(kept.chunks(4)).filter(|(a, b)| a != b).count();
            assert_eq!(differs, 0, "{format:?}: {differs} pixels differ from egui's");
        }
    }

    /// A sheet of the house's plan, notes in a system font and dashed lines, its paper drawn; and the viewport on it.
    fn sheet_drawing() -> (Arc<Drawing>, Id) {
        let mut s = Session::new();
        s.script(bimcraft_core::sample::SAMPLE).unwrap();
        s.script(
            r#"duplicate_view {"view": "Level 1", "name": "Kept"}
               sheet {"number": "Z1", "name": "Kept"}
               place {"sheet": "Z1", "view": "Kept", "at": [150, 150]}
               text {"text": "NOTES: FRAMING", "at": [30, 250], "view": "Z1"}"#,
        )
        .unwrap();
        let (sheet, viewport) = placed(&s, "Z1");
        (Arc::new(bimcraft_core::sheet::draw(&s.model, sheet).unwrap()), viewport)
    }

    /// The sheet of that number, and the viewport last placed.
    fn placed(s: &Session, number: &str) -> (Id, Id) {
        use bimcraft_core::model::Element;
        let sheet = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Sheet(x) if x.number == number));
        let viewports = s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Viewport(_)));
        (*sheet.unwrap().0, viewports.map(|(id, _)| *id).max().unwrap())
    }

    fn unlike(a: &[u8], b: &[u8]) -> usize {
        a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a != b).count()
    }

    /// Where two pictures' pixels differ, and by how many of a channel's 255 levels.
    fn apart(a: &[u8], b: &[u8]) -> Vec<(u32, u32, u8)> {
        let off = |(i, (a, b)): (usize, (&[u8], &[u8]))| {
            let by = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
            (by > 0).then_some((i as u32 % SIDE[0], i as u32 / SIDE[0], by))
        };
        a.chunks(4).zip(b.chunks(4)).enumerate().filter_map(off).collect()
    }

    /// A sheet on the card is the sheet egui draws, to the pixel: its paper's colours on a dark canvas too, lit, thin, and cut by
    /// the canvas's edge.
    #[test]
    fn a_sheets_kept_triangles_draw_the_pixels_egui_draws() {
        let Some(card) = card() else { return };
        let (d, viewport) = sheet_drawing();
        let clip = Rect::from_min_max(pos2(37.0, 21.0), pos2(811.0, 603.0));
        for format in [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Bgra8UnormSrgb] {
            let pipeline = Arc::new(Pipeline::new(&card.0, &card.1, format));
            // `dark`: the canvas; `sheet`: the paper too, as Dark Sheets has it.
            for (ppp, k, origin, selected, hovered, thin, (dark, sheet)) in [
                (1.0, 0.4, pos2(60.0, 40.0), vec![], None, false, (false, false)),
                (1.0, 0.4, pos2(60.0, 40.0), vec![], None, false, (true, false)),
                (1.0, 0.4, pos2(60.0, 40.0), vec![], None, false, (true, true)),
                (1.5, 0.3, pos2(40.0, 30.0), vec![], None, true, (false, false)),
                (1.0, 1.7, pos2(-900.0, -700.0), vec![], Some(viewport), false, (false, false)),
                (1.0, 1.7, pos2(-900.0, -700.0), vec![viewport], None, false, (true, false)),
                (1.0, 1.7, pos2(-900.0, -700.0), vec![viewport], None, false, (true, true)),
            ] {
                crate::style::set_canvas(dark, None);
                let at = Place { origin, k, paper: true, dark: sheet, hide: None };
                let today = frame(&card, format, ppp, clip, |p, _| canvas::paint(p, at, &d, &selected, hovered, thin, &[]));
                let mut retained = Retained::default();
                let mut shown = Shown::Not;
                let kept = frame(&card, format, ppp, clip, |p, ctx| {
                    shown = retained.paint_sheet(ctx, &pipeline, p, at, &d, &selected, hovered, thin);
                });
                assert_eq!(shown, Shown::Exact, "the kept triangles draw");
                assert!(today.iter().any(|b| *b != today[0]), "the frame holds something");
                assert_eq!(unlike(&today, &kept), 0, "{format:?} at {ppp}, {k} times (dark {dark}, its paper {sheet}, thin {thin})");
            }
        }
        crate::style::set_canvas(false, None);
    }

    #[test]
    fn a_sheet_fades_and_returns_to_full_opacity_without_new_triangles() {
        let Some(card) = card() else { return };
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let pipeline = Arc::new(Pipeline::new(&card.0, &card.1, format));
        let (d, _) = sheet_drawing();
        let at = Place { origin: pos2(40.0, 30.0), k: 0.4, paper: true, dark: false, hide: None };
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(900.0, 640.0));
        let mut retained = Retained::default();
        let mut show = |opacity| {
            frame(&card, format, 1.0, clip, |p, ctx| {
                let mut p = p.clone();
                p.multiply_opacity(opacity);
                assert_eq!(retained.paint_sheet(ctx, &pipeline, &p, at, &d, &[], None, false), Shown::Exact);
            })
        };
        let plain = show(1.0);
        let faded = show(0.35);
        assert_eq!(unlike(&plain, &show(1.0)), 0, "leaving restores the sheet");
        assert_eq!(retained.built, 1, "entering and leaving reuse the same triangles");
        assert!(unlike(&plain, &faded) > 0, "the background fades");
        let expected = frame(&card, format, 1.0, clip, |p, _| {
            let mut p = p.clone();
            p.multiply_opacity(0.35);
            canvas::paint(&p, at, &d, &[], None, false, &[]);
        });
        // The painter rounds the colour before antialiasing, the shader after.
        // Several soft edges may meet at one pixel.
        let off = apart(&faded, &expected);
        assert!(off.len() < (SIDE[0] * SIDE[1] / 100) as usize && off.iter().all(|(.., by)| *by <= 8));
    }

    #[test]
    fn editing_on_paper_keeps_both_the_sheet_and_the_plan_until_the_plan_covers_the_canvas() {
        let Some(card) = card() else { return };
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               sheet {"number": "A1", "name": "Plans", "title_block": "none"}
               place {"sheet": "A1", "view": "Level 1", "scale": 100, "at": [200,150]}"#,
        )
        .unwrap();
        let (sheet, viewport) = placed(&s, "A1");
        let mut app = crate::BimApp::new(s);
        app.card.canvas = Some(Arc::new(Pipeline::new(&card.0, &card.1, wgpu::TextureFormat::Bgra8Unorm)));
        app.open_sheet(crate::Sheet::Paper(sheet));
        let ctx = Context::default();
        let draws = |app: &mut crate::BimApp, i| {
            let mut output = step(app, &ctx, i);
            output.textures_delta.clear();
            output.shapes.iter().filter(|s| matches!(s.shape, egui::Shape::Callback(_))).count()
        };
        for i in 0..4 {
            draws(&mut app, i);
        }
        assert_eq!(draws(&mut app, 4), 1);
        assert!(app.enter_view(viewport));
        assert_eq!(draws(&mut app, 5), 2, "faded sheet, then the active plan");
        app.canvas.set_view(sheet, 200.0, 150.0, 30.0);
        assert_eq!(draws(&mut app, 6), 1, "the plan covers the whole canvas");
    }

    /// What makes a sheet slow is making its triangles: a frame panned, zoomed or lit makes none, shows the sheet where it is, and
    /// says when a worker's are wanted.
    #[test]
    fn a_sheet_panned_zoomed_or_lit_makes_no_triangles_in_the_frame() {
        let Some(card) = card() else { return };
        let (d, viewport) = sheet_drawing();
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(900.0, 640.0));
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let pipeline = Arc::new(Pipeline::new(&card.0, &card.1, format));
        let mut retained = Retained::default();
        // What a frame shows, what egui would, and whether it is that; `worker`, once a worker has made what was wanted.
        let show = |retained: &mut Retained, origin, k, hovered, worker: bool| {
            let at = Place { origin, k, paper: true, dark: false, hide: None };
            let mut shown = Shown::Not;
            let kept = frame(&card, format, 1.0, clip, |p, ctx| {
                if worker {
                    let look = Look::sheet(ctx, p, at, false);
                    let made = make(&pipeline, Arc::clone(&d), look, &[], hovered, &|| false).unwrap();
                    assert!(made.of(&d));
                    retained.adopt(made);
                }
                shown = retained.paint_sheet(ctx, &pipeline, p, at, &d, &[], hovered, false);
            });
            (kept, frame(&card, format, 1.0, clip, |p, _| canvas::paint(p, at, &d, &[], hovered, false, &[])), shown)
        };
        show(&mut retained, pos2(20.0, 10.0), 0.5, None, false);
        // Panned far enough that what was off the canvas comes onto it.
        for origin in [pos2(-300.0, -200.0), pos2(150.0, 90.0)] {
            let (kept, today, shown) = show(&mut retained, origin, 0.5, None, false);
            assert_eq!((retained.built, shown), (1, Shown::Exact), "a pan moves what is kept");
            // What is moved is rounded apart from what is made there: a soft edge's pixel here and there is a level off, and a
            // dash that ends between two pixels may end on the other.
            let off = apart(&kept, &today);
            assert!(off.len() <= 40 && off.iter().filter(|(.., by)| *by > 2).count() <= 2, "{origin:?}: {off:?}");
        }
        let (moving, today, shown) = show(&mut retained, pos2(10.0, 5.0), 0.6, None, false);
        assert_eq!((retained.built, shown), (1, Shown::Stale(0.6 / 0.5)), "a zoom under way scales what is kept");
        // Its lines are as wide as they were, so not to the pixel, but the sheet is where it is: most of what is dark is dark.
        let dark = |v: &[u8]| v.chunks(4).map(|p| p[0] < 128).collect::<Vec<_>>();
        let (a, b) = (dark(&moving), dark(&today));
        let both = a.iter().zip(&b).filter(|(a, b)| **a && **b).count();
        assert!(both * 10 > b.iter().filter(|b| **b).count() * 6, "{both} of {} dark pixels", b.iter().filter(|b| **b).count());
        let (kept, today, shown) = show(&mut retained, pos2(10.0, 5.0), 0.6, None, true);
        assert_eq!((unlike(&kept, &today), retained.built, shown), (0, 1, Shown::Exact), "a worker's takes its place");
        // The view lit is most of the sheet: more than is written in place.
        let (_, _, shown) = show(&mut retained, pos2(10.0, 5.0), 0.6, Some(viewport), false);
        assert_eq!((retained.built, shown), (1, Shown::Stale(1.0)), "its tint waits for a worker");
        let (kept, today, shown) = show(&mut retained, pos2(10.0, 5.0), 0.6, Some(viewport), true);
        assert_eq!((unlike(&kept, &today), retained.built, shown), (0, 1, Shown::Exact));
    }

    /// The whole app's window on a plan, with a wall selected: `card` given or not.
    fn window(
        card: &(wgpu::Device, wgpu::Queue),
        format: wgpu::TextureFormat,
        pipeline: Option<Arc<Pipeline>>,
        dark: bool,
        light_canvas: bool,
    ) -> (Vec<u8>, bool) {
        let mut s = Session::new();
        s.script(bimcraft_core::sample::SAMPLE).unwrap();
        let level = s.model.levels()[0].0;
        let wall = s.model.elements.iter().find_map(|(&id, e)| matches!(e, bimcraft_core::model::Element::Wall(_)).then_some(id)).unwrap();
        let mut app = crate::BimApp::new(s);
        app.light_canvas = light_canvas;
        app.open_sheet(crate::Sheet::Plan(level));
        app.selection = vec![wall];
        app.card.canvas = pipeline;
        app.theme_wanted = Some(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        let ctx = Context::default();
        let mut outputs: Vec<_> = (0..6).map(|i| step(&mut app, &ctx, i)).collect();
        // The layout settles over the first frames, which moves the plan's view: on the card the frame shows the last drawing moved,
        // which may round a pixel otherwise, until a worker brings the one for where it settled.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let mut i = 6;
        while app.canvas.drawing.shown_drawing().map(|d| d.view) != app.canvas.current_view(level) {
            assert!(std::time::Instant::now() < deadline, "the worker published nothing");
            std::thread::sleep(std::time::Duration::from_millis(5));
            outputs.push(step(&mut app, &ctx, i));
            i += 1;
        }
        assert_eq!(
            (crate::style::dark(), crate::style::canvas_dark()),
            (dark, dark && !light_canvas),
            "the look asked for is the one drawn"
        );
        let kept = app.canvas.drawing.retained.built > 0;
        (pixels((&card.0, &card.1), format, &ctx, outputs), kept)
    }

    /// The whole app's window on a section of the house, with a wall selected: `pipeline` given or not; and whether the drawing over
    /// the picture was drawn from kept triangles.
    fn section_window(card: &(wgpu::Device, wgpu::Queue), format: wgpu::TextureFormat, pipeline: Option<Arc<Pipeline>>) -> (Vec<u8>, bool) {
        let mut s = Session::new();
        s.script(bimcraft_core::sample::SAMPLE).unwrap();
        let section =
            s.execute("section", &serde_json::json!({"start": [-2000, 3000], "end": [14000, 3000]})).unwrap()["id"].as_u64().unwrap();
        let wall = s.model.elements.iter().find_map(|(&id, e)| matches!(e, bimcraft_core::model::Element::Wall(_)).then_some(id)).unwrap();
        let mut app = crate::BimApp::new(s);
        app.open_sheet(crate::Sheet::Section(section));
        app.selection = vec![wall];
        app.card.canvas = pipeline;
        app.theme_wanted = Some(egui::ThemePreference::Light);
        let ctx = Context::default();
        let outputs: Vec<_> = (0..8).map(|i| step(&mut app, &ctx, i)).collect();
        let kept = app.cut.retained.built > 0;
        (pixels((&card.0, &card.1), format, &ctx, outputs), kept)
    }

    /// A section's drawing over its picture on kept triangles is the window egui draws, a pixel at most where the card's
    /// renderer rounds otherwise.
    #[test]
    fn a_section_on_kept_triangles_is_the_window_egui_draws() {
        let Some(card) = card() else { return };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let pipeline = Arc::new(Pipeline::new(&card.0, &card.1, format));
        let (today, off) = section_window(&card, format, None);
        let (kept, on) = section_window(&card, format, Some(pipeline));
        assert!(!off && on, "the two paths are the two paths");
        assert!(today.iter().any(|b| *b != today[0]), "the window holds something");
        let differs = today.chunks(4).zip(kept.chunks(4)).filter(|(a, b)| a != b).count();
        assert!(differs <= crate::gpu::pixels_that_may_differ(), "{differs} pixels of the section's window differ");
    }

    /// The whole app's window on a drafting view with a line selected, panned once drawn: `pipeline` given or not; and how many
    /// times its triangles were made.
    fn drafting_window(card: &(wgpu::Device, wgpu::Queue), format: wgpu::TextureFormat, pipeline: Option<Arc<Pipeline>>) -> (Vec<u8>, u64) {
        let mut s = Session::new();
        let mut made = |c: &str, p: serde_json::Value| s.execute(c, &p).unwrap()["id"].as_u64().unwrap();
        let view = made("drafting_view", serde_json::json!({"name": "Eave", "scale": 5}));
        let line = made("detail_line", serde_json::json!({"view": view, "points": [[-300, 0], [300, 200]]}));
        made("text", serde_json::json!({"view": view, "at": [0, 400], "text": "Slate on battens"}));
        let square = serde_json::json!([{"points": [[-600, -600], [600, -600], [600, -100], [-600, -100]], "closed": true}]);
        made("filled_region", serde_json::json!({"view": view, "sketch": square}));
        let mut app = crate::BimApp::new(s);
        app.open_sheet(crate::Sheet::Drafting(view));
        app.selection = vec![line];
        app.card.canvas = pipeline;
        app.theme_wanted = Some(egui::ThemePreference::Light);
        let ctx = Context::default();
        let mut outputs: Vec<_> = (0..8).map(|i| step(&mut app, &ctx, i)).collect();
        let (times, built) = (app.drafted.times, app.drafted.retained.built);
        let v = app.canvas.view(view).unwrap();
        app.canvas.centre(view, bimcraft_core::geom::P2(v.cx + 40.0 / v.scale, v.cy - 24.0 / v.scale));
        outputs.extend((8..11).map(|i| step(&mut app, &ctx, i)));
        assert_eq!((app.drafted.times, app.drafted.retained.built), (times, built), "a pan makes nothing again");
        (pixels((&card.0, &card.1), format, &ctx, outputs), built)
    }

    /// A drafting view's drawing on kept triangles, moved by a pan, is the window egui draws, a pixel at most where the card's
    /// renderer rounds otherwise.
    #[test]
    fn a_drafting_view_panned_on_kept_triangles_is_the_window_egui_draws() {
        let Some(card) = card() else { return };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let pipeline = Arc::new(Pipeline::new(&card.0, &card.1, format));
        let (today, off) = drafting_window(&card, format, None);
        let (kept, on) = drafting_window(&card, format, Some(pipeline));
        assert!(off == 0 && on > 0, "the two paths are the two paths");
        let differs = today.chunks(4).zip(kept.chunks(4)).filter(|(a, b)| a != b).count();
        assert!(differs <= crate::gpu::pixels_that_may_differ(), "{differs} pixels of the drafting view's window differ");
    }

    /// The whole app's window on a sheet with a plan and a 3D view's picture, the plan's view selected, come to from another sheet
    /// zoomed into: `pipeline` given or not.
    fn sheet_window(card: &(wgpu::Device, wgpu::Queue), format: wgpu::TextureFormat, pipeline: Option<Arc<Pipeline>>) -> Vec<u8> {
        let mut s = Session::new();
        s.script(bimcraft_core::sample::SAMPLE).unwrap();
        s.script(
            r#"duplicate_view {"view": "Level 1", "name": "Kept"}
               place {"sheet": "A103", "view": "Kept", "at": [130, 90]}
               text {"text": "Over it", "at": [200, 150], "view": "A103"}"#,
        )
        .unwrap();
        let (sheet, viewport) = placed(&s, "A103");
        let (other, _) = placed(&s, "A101");
        let mut app = crate::BimApp::new(s);
        app.open_sheet(crate::Sheet::Paper(other));
        app.card.canvas = pipeline;
        app.theme_wanted = Some(egui::ThemePreference::Light);
        let ctx = Context::default();
        let mut outputs: Vec<_> = (0..5).map(|i| step(&mut app, &ctx, i)).collect();
        let was = app.canvas.view(other).map(|v| v.scale);
        let middle = pos2(SIDE[0] as f32 / 2.0, SIDE[1] as f32 / 2.0);
        outputs.push(step_with(&mut app, &ctx, 5, vec![egui::Event::PointerMoved(middle)]));
        outputs.push(step_with(&mut app, &ctx, 6, vec![egui::Event::Zoom(1.5)]));
        outputs.push(step_with(&mut app, &ctx, 7, vec![egui::Event::PointerGone]));
        assert_ne!(app.canvas.view(other).map(|v| v.scale), was, "the other sheet is zoomed");
        let mut i = 8;
        while app.paper.at_work() {
            assert!(i < 500, "the worker makes the zoomed sheet");
            std::thread::sleep(std::time::Duration::from_millis(20));
            outputs.push(step(&mut app, &ctx, i));
            i += 1;
        }
        // The frame that takes them.
        outputs.push(step(&mut app, &ctx, i));
        i += 1;
        app.open_sheet(crate::Sheet::Paper(sheet));
        app.selection = vec![viewport];
        // Two frames: what a worker makes comes later.
        outputs.extend((i..i + 2).map(|i| step(&mut app, &ctx, i)));
        pixels((&card.0, &card.1), format, &ctx, outputs)
    }

    /// A sheet on kept triangles is the window egui draws from its first frames, whatever was open before, its pictures in their
    /// place in the drawing's order.
    #[test]
    fn a_sheet_on_kept_triangles_is_the_window_egui_draws() {
        let Some(card) = card() else { return };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let pipeline = Arc::new(Pipeline::new(&card.0, &card.1, format));
        let today = sheet_window(&card, format, None);
        let kept = sheet_window(&card, format, Some(pipeline));
        assert!(today.iter().any(|b| *b != today[0]), "the window holds something");
        assert!(unlike(&today, &kept) <= crate::gpu::pixels_that_may_differ(), "{} pixels differ", unlike(&today, &kept));
    }

    #[test]
    #[ignore = "exports family document pixels for visual inspection"]
    fn export_family_document_looks() {
        let card = card().expect("a graphics adapter for visual inspection");
        let dir = std::path::Path::new("target/a3-verification/looks");
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("size.txt"), format!("{} {}", SIDE[0], SIDE[1])).unwrap();
        for profile in [crate::style::Profile::Rev, crate::style::Profile::BimCraft] {
            for (look, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
                let mut app = crate::BimApp::new(Session::new());
                app.profile = profile;
                app.light_canvas = light_canvas;
                app.theme_wanted = Some(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
                app.new_family(bimcraft_core::family::Category::Generic);
                let ctx = Context::default();
                let side = Rect::from_min_size(Pos2::ZERO, vec2(SIDE[0] as f32, SIDE[1] as f32));
                let mut outputs = Vec::new();
                for i in 0..6 {
                    let mut raw = RawInput { screen_rect: Some(side), time: Some(f64::from(i) * 10.), ..RawInput::default() };
                    raw.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(1.);
                    outputs.push(ctx.run_ui(raw, |ui| app.show(ui)));
                }
                let rgba = pixels((&card.0, &card.1), wgpu::TextureFormat::Rgba8Unorm, &ctx, outputs);
                std::fs::write(dir.join(format!("{profile:?}-{look}.rgba")), rgba).unwrap();
            }
        }
    }

    #[test]
    fn the_whole_window_is_the_same_on_kept_triangles_in_each_look() {
        let Some(card) = card() else { return };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let pipeline = Arc::new(Pipeline::new(&card.0, &card.1, format));
        let mut looks: Vec<Vec<u8>> = Vec::new();
        for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
            let (today, off) = window(&card, format, None, dark, light_canvas);
            let (kept, on) = window(&card, format, Some(Arc::clone(&pipeline)), dark, light_canvas);
            assert!(!off && on, "{name}: the two paths are the two paths");
            let differs = today.chunks(4).zip(kept.chunks(4)).filter(|(a, b)| a != b).count();
            assert!(differs <= crate::gpu::pixels_that_may_differ(), "{name}: {differs} pixels of the window differ");
            assert!(!looks.contains(&kept), "{name} looks like a look before it");
            looks.push(kept);
        }
    }

    #[test]
    fn what_nothing_changed_in_is_not_made_again() {
        let Some(card) = card() else { return };
        let (m, level, view, owner) = drawing();
        let d = Arc::new(render::draw(&m, level, view));
        let pipeline = Arc::new(Pipeline::new(&card.0, &card.1, wgpu::TextureFormat::Rgba8Unorm));
        let clip = Rect::from_min_size(Pos2::ZERO, vec2(900.0, 640.0));
        let ctx = Context::default();
        let p = Painter::new(ctx.clone(), egui::LayerId::background(), clip);
        let at = Place::at(clip.min);
        let mut kept = Retained::default();
        for _ in 0..5 {
            assert!(kept.paint(&ctx, &pipeline, &p, at, at.origin, &d, &[], None, false, &[]));
        }
        assert_eq!(kept.built, 1, "frames that change nothing make nothing");
        assert!(kept.paint(&ctx, &pipeline, &p, at, at.origin, &d, &[], Some(owner), false, &[]));
        assert!(kept.paint(&ctx, &pipeline, &p, at, at.origin, &d, &[owner], Some(owner), false, &[]));
        assert!(kept.paint(&ctx, &pipeline, &p, at, at.origin, &d, &[owner], Some(owner), true, &[]));
        assert_eq!((kept.built, kept.retinted), (2, 2), "a tint writes its element where it is; Thin Lines makes the whole again");
        let again = Arc::new(render::draw(&m, level, view));
        assert!(kept.paint(&ctx, &pipeline, &p, at, at.origin, &again, &[owner], Some(owner), true, &[]));
        assert_eq!(kept.built, 3, "another drawing shows");
    }

    #[test]
    fn what_is_kept_moves_a_whole_pixel_to_what_egui_draws_there_and_is_not_made_again() {
        let Some(card) = card() else { return };
        let (m, level, view, owner) = drawing();
        let zoomed = View { scale: view.scale * 3.0, ..view };
        let d = Arc::new(render::draw(&m, level, zoomed));
        let clip = Rect::from_min_max(pos2(37.0, 21.0), pos2(611.0, 503.0));
        let base = clip.min;
        for format in [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb] {
            let pipeline = Arc::new(Pipeline::new(&card.0, &card.1, format));
            let mut kept = Retained::default();
            frame(&card, format, 1.0, clip, |p, ctx| {
                kept.paint(ctx, &pipeline, p, Place::at(base), base, &d, &[owner], None, false, &[]);
            });
            for by in [vec2(40.0, -25.0), vec2(-90.0, 60.0)] {
                let at = Place::at(base + by);
                let moved = frame(&card, format, 1.0, clip, |p, ctx| {
                    assert!(kept.paint(ctx, &pipeline, p, at, base, &d, &[owner], None, false, &[]));
                });
                let today = frame(&card, format, 1.0, clip, |p, _| canvas::paint(p, at, &d, &[owner], None, false, &[]));
                // A vertex's position is summed otherwise, in floats, so an edge's coverage may round the other way: this is what shows
                // only until the exact drawing comes.
                let differs: Vec<u8> = today.iter().zip(&moved).filter(|(a, b)| a != b).map(|(a, b)| a.abs_diff(*b)).collect();
                // (Three levels where sRGB's curve is steep, at its darkest.)
                let rounding = if format.is_srgb() { 3 } else { 1 };
                // A vertex's position is summed otherwise, in floats, so an edge's coverage may round the other
                // way: this is what shows only until the exact drawing comes. A thin (one-pixel) stroke can flip a
                // whole pixel's coverage, so one pixel may be off by up to an eighth while every other channel stays
                // within rounding.
                let off: Vec<u8> = differs.iter().copied().filter(|d| *d > rounding).collect();
                assert!(off.len() <= 3 && off.iter().all(|d| *d <= 32), "{format:?} moved {by:?}: {off:?} off by more than rounding");

                assert!(differs.len() < 200, "{format:?} moved {by:?}: {} channels differ", differs.len());
            }
            assert_eq!(kept.built, 1, "moving makes nothing");
            // A zoom scales them; and home again, the pixels they were made for.
            let home = frame(&card, format, 1.0, clip, |p, _| canvas::paint(p, Place::at(base), &d, &[owner], None, false, &[]));
            let scaled = frame(&card, format, 1.0, clip, |p, ctx| {
                kept.paint(ctx, &pipeline, p, Place { k: 1.5, ..Place::at(base) }, base, &d, &[owner], None, false, &[]);
            });
            assert_ne!(home, scaled);
            let back = frame(&card, format, 1.0, clip, |p, ctx| {
                kept.paint(ctx, &pipeline, p, Place::at(base), base, &d, &[owner], None, false, &[]);
            });
            assert_eq!(home, back);
            assert_eq!(kept.built, 1);
        }
    }

    /// After an edit, the runs of triangles the edit left are kept, and the frame is the pixels egui draws of the drawing after it,
    /// in each tint: no line, seam or triangle more or less.
    #[test]
    fn an_edit_keeps_the_runs_it_leaves_and_draws_the_pixels_egui_draws() {
        let Some(card) = card() else { return };
        for format in [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb] {
            let mut s = Session::new();
            s.script(bimcraft_core::sample::SAMPLE).unwrap();
            let row: String = (0..400)
                .map(|i| format!("wall {{\"points\": [[{x}, -6000], [{x}, -5000]], \"type\": \"Interior - 100mm\"}}\n", x = i * 60))
                .collect();
            s.script(&row).unwrap();
            let level = s.model.levels()[0].0;
            let walls: Vec<Id> =
                s.model.elements.iter().filter_map(|(&id, e)| matches!(e, bimcraft_core::model::Element::Wall(_)).then_some(id)).collect();
            let view = render::plan(&s.model, level, SIDE[0], SIDE[1]).view;
            let pipeline = Arc::new(Pipeline::new(&card.0, &card.1, format));
            let clip = Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 640.0));
            let at = Place::at(clip.min);
            let mut retained = Retained::default();
            let (d, mut plan) = render::draw_near_kept(&s.model, level, view, false, None);
            let selected = vec![walls[0]];
            let d = Arc::new(d);
            frame(&card, format, 1.0, clip, |p, ctx| {
                retained.paint(ctx, &pipeline, p, at, at.origin, &d, &selected, None, false, &[]);
            });
            let edits = [
                ("move", serde_json::json!({"ids": [walls[0]], "by": [0, 120]})),
                ("move", serde_json::json!({"ids": [walls[walls.len() - 5]], "by": [30, 0]})),
                ("delete", serde_json::json!({"ids": [walls[walls.len() / 2]]})),
                ("undo", serde_json::json!({})),
            ];
            let mut kept_any = false;
            for (i, (command, params)) in edits.iter().enumerate() {
                s.execute(command, params).unwrap();
                let (d, next) = render::draw_near_kept(&s.model, level, view, false, Some(plan));
                plan = next;
                let d = Arc::new(d);
                // A tint that changes too, now and then.
                let hovered = (i % 2 == 1).then_some(walls[2]);
                let today = frame(&card, format, 1.0, clip, |p, _| canvas::paint(p, at, &d, &selected, hovered, false, &[]));
                let through = frame(&card, format, 1.0, clip, |p, ctx| {
                    assert!(retained.paint(ctx, &pipeline, p, at, at.origin, &d, &selected, hovered, false, &[]));
                });
                kept_any |= retained.runs_kept > 0;
                let differs = today.chunks(4).zip(through.chunks(4)).filter(|(a, b)| a != b).count();
                assert_eq!(differs, 0, "{format:?}, after {command} {params}: {differs} pixels differ from egui's");
            }
            assert!(kept_any, "{format:?}: an edit keeps runs it left");
        }
    }

    /// One frame of the app in `ctx`.
    fn step(app: &mut crate::BimApp, ctx: &Context, i: u32) -> egui::FullOutput {
        step_with(app, ctx, i, Vec::new())
    }

    fn step_with(app: &mut crate::BimApp, ctx: &Context, i: u32, events: Vec<egui::Event>) -> egui::FullOutput {
        let side = Rect::from_min_size(Pos2::ZERO, vec2(SIDE[0] as f32, SIDE[1] as f32));
        let mut raw = RawInput { screen_rect: Some(side), time: Some(f64::from(i) * 10.0), events, ..RawInput::default() };
        raw.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(1.0);
        ctx.run_ui(raw, |ui| app.show(ui))
    }

    #[test]
    fn a_view_moved_shows_what_is_kept_until_a_worker_replaces_it_with_the_exact_pixels() {
        let Some(card) = card() else { return };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let pipeline = Arc::new(Pipeline::new(&card.0, &card.1, format));
        let (_, level, _, _) = drawing();
        let start = |pipeline: Option<Arc<Pipeline>>| {
            let mut s = Session::new();
            s.script(bimcraft_core::sample::SAMPLE).unwrap();
            let mut app = crate::BimApp::new(s);
            app.open_sheet(crate::Sheet::Plan(level));
            app.card.canvas = pipeline;
            app
        };
        let (lo, hi) = (bimcraft_core::geom::P2(1000.0, 1000.0), bimcraft_core::geom::P2(6000.0, 5000.0));

        let mut app = start(Some(Arc::clone(&pipeline)));
        let ctx = Context::default();
        let mut outputs = Vec::new();
        for i in 0..4 {
            outputs.push(step(&mut app, &ctx, i));
        }
        assert_eq!(app.canvas.drawing.retained.built, 1, "the plan's first drawing is made in the frame");
        // The window's layout settles over its first frames, which is a view that moved too.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let mut i = 4;
        while app.canvas.drawing.shown_drawing().unwrap().view != app.canvas.current_view(level).unwrap() {
            assert!(std::time::Instant::now() < deadline, "the worker published nothing");
            std::thread::sleep(std::time::Duration::from_millis(5));
            outputs.push(step(&mut app, &ctx, i));
            i += 1;
        }
        let first = app.canvas.drawing.shown_drawing().unwrap();
        app.canvas.show(level, lo, hi);
        outputs.push(step(&mut app, &ctx, i));
        i += 1;
        assert!(Arc::ptr_eq(&first, &app.canvas.drawing.shown_drawing().unwrap()), "the frame that moved doesn't wait for a drawing");
        let wanted = app.canvas.current_view(level).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while app.canvas.drawing.shown_drawing().unwrap().view != wanted {
            assert!(std::time::Instant::now() < deadline, "the worker published nothing");
            std::thread::sleep(std::time::Duration::from_millis(5));
            outputs.push(step(&mut app, &ctx, i));
            i += 1;
        }
        for _ in 0..3 {
            outputs.push(step(&mut app, &ctx, i));
            i += 1;
        }
        assert_eq!(app.canvas.drawing.retained.built, 1, "nothing was made on the interface's thread for the move");
        let kept = pixels((&card.0, &card.1), format, &ctx, outputs);

        // The same window drawn the way a window with no card draws it, at the same view.
        let mut today = start(None);
        let ctx = Context::default();
        let mut outputs = Vec::new();
        for i in 0..2 {
            outputs.push(step(&mut today, &ctx, i));
        }
        today.canvas.show(level, lo, hi);
        for i in 2..6 {
            outputs.push(step(&mut today, &ctx, i));
        }
        let differs = pixels((&card.0, &card.1), format, &ctx, outputs).chunks(4).zip(kept.chunks(4)).filter(|(a, b)| a != b).count();
        assert_eq!(differs, 0, "{differs} pixels differ once the exact drawing is in");
    }

    #[test]
    fn an_edit_while_a_worker_draws_shows_at_once_and_what_the_worker_made_of_before_is_dropped() {
        let Some(card) = card() else { return };
        let pipeline = Arc::new(Pipeline::new(&card.0, &card.1, wgpu::TextureFormat::Bgra8Unorm));
        let (_, level, _, _) = drawing();
        let mut s = Session::new();
        s.script(bimcraft_core::sample::SAMPLE).unwrap();
        let mut app = crate::BimApp::new(s);
        app.open_sheet(crate::Sheet::Plan(level));
        app.card.canvas = Some(pipeline);
        let ctx = Context::default();
        let mut outputs = Vec::new();
        for i in 0..4 {
            outputs.push(step(&mut app, &ctx, i));
        }
        let before = app.canvas.drawing.shown_drawing().unwrap().prims.len();
        app.canvas.show(level, bimcraft_core::geom::P2(1000.0, 1000.0), bimcraft_core::geom::P2(6000.0, 5000.0));
        outputs.push(step(&mut app, &ctx, 4));
        app.session.execute("wall", &serde_json::json!({"points": [[500, 500], [500, 3000]]})).unwrap();
        outputs.push(step(&mut app, &ctx, 5));
        let edited = app.canvas.drawing.shown_drawing().unwrap();
        let wanted = app.canvas.current_view(level).unwrap();
        assert_eq!(edited.view, wanted, "the edit's frame made its own drawing");
        assert_ne!(edited.prims.len(), before, "and it holds the edit");
        for i in 6..40 {
            outputs.push(step(&mut app, &ctx, i));
            std::thread::sleep(std::time::Duration::from_millis(10));
            assert!(
                Arc::ptr_eq(&edited, &app.canvas.drawing.shown_drawing().unwrap()),
                "what the worker made of the model before never shows"
            );
        }
        // The frames' textures must be handed on, as a window's are.
        pixels((&card.0, &card.1), wgpu::TextureFormat::Bgra8Unorm, &ctx, outputs);
    }

    #[test]
    fn what_was_moved_is_picked_where_it_shows() {
        let (m, level, view, _) = drawing();
        let d = Arc::new(render::draw(&m, level, view));
        let (q, owner) = d
            .prims
            .iter()
            .zip(&d.owners)
            .find_map(|(prim, owner)| match prim {
                render::Prim::Line { pts, .. } => owner.and_then(|o| pts.first().map(|p| (*p, o))),
                _ => None,
            })
            .unwrap();
        // Half as far in, and moved: the same element is where it now shows.
        let later = View { scale: view.scale * 2.0, cx: view.cx + 500.0, cy: view.cy - 300.0, ..view };
        let shown = canvas::Shown::new(Arc::clone(&d), later, Pos2::ZERO);
        let there = later.px(view.mm(q));
        assert!(shown.pick_all(there, 2.0).contains(&owner));
        let held = canvas::Shown::new(Arc::clone(&d), view, Pos2::ZERO);
        assert_eq!(held.pick_all(q, 2.0), d.pick_all(q, 2.0));
        assert_eq!((held.place.k, held.place.origin), (1.0, Pos2::ZERO), "at its own view it is exactly where it was");
    }

    #[test]
    fn what_cant_reach_the_canvas_makes_no_shapes_and_a_picture_stays_on_todays_path() {
        let (m, level, view, _) = drawing();
        let zoomed = View { scale: view.scale * 64.0, ..view };
        let d = render::draw(&m, level, zoomed);
        let count = |clip| {
            let mut n = 0;
            canvas::paint_to(&mut |_| n += 1, clip, Place::at(Pos2::ZERO), &d, &[], None, false, &[]);
            n
        };
        let everywhere = count(Rect::EVERYTHING);
        let canvas = count(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 640.0)));
        assert!(canvas < everywhere, "{canvas} shapes on the canvas of {everywhere}");
        assert_eq!(count(Rect::from_min_size(pos2(1e7, 1e7), vec2(10.0, 10.0))), 0);
    }
}
