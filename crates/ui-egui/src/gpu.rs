//! The 3D view drawn on the graphics card: the core's `view3d::gpu::Mesh` uploaded once for a model, and the passes for each
//! picture (the opaque surfaces; those seen through; edges, ground and the blend; the levels' lines; the work plane and its
//! patch, depth tested as the processor's `Image::draw_marks` lays them), in `gpu.wgsl`, into a
//! texture that egui shows as it shows the CPU picture. What changes between pictures is small: the camera, the levels' lines,
//! and, only when they change, the selection's tints and the textures' mip levels. A section box is a uniform each pixel is cut
//! to, so a face being dragged builds nothing. The renderer catches validation and out-of-memory errors in error scopes.
//! The device-lost callback lets the 3D view fall back to CPU rendering after a driver reset.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use bimcraft_core::model::Id;
use bimcraft_core::render::Rgb;
use bimcraft_core::view3d::gpu::{Instance, Mesh, Owner, Patched, Vertex, Visible};
use bimcraft_core::view3d::shadow::ShadowMap;
use bimcraft_core::view3d::{Camera, Caps, MAX_SIDE, PlaneMark, SOFT_PLANE};
use eframe::egui_wgpu::{RenderState, wgpu};
use egui::TextureId;

pub(crate) mod owner_bounds;
#[cfg(test)]
mod patch_tests;
mod raster;
pub use raster::{features_for, points_drawn_by};

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// The plane a pixel shows and its element.
const IDS: wgpu::TextureFormat = wgpu::TextureFormat::Rg32Uint;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// A vertex (see [`Vertex`]) as the card takes it: its position as three floats, its two normals as four 16-bit signed fractions
/// each (the fourth 0), and three words: its colour or its texture ([`look`]), its owner and its plane. 40 bytes, not the 52
/// of floats.
const STRIDE: u64 = 40;
/// The bit of a vertex's look that says the rest is its texture, not its colour.
const TEXTURED: u32 = 1 << 31;

/// A vertex's colour and texture as one word: a textured face shows its texture and never its colour, so the word holds the
/// texture (with [`TEXTURED`]) where there is one, else the colour.
fn look(color: u32, tex: u32) -> u32 {
    if tex == 0 { color & !TEXTURED } else { TEXTURED | tex }
}
/// The view's 11 vec4s, its two marks' 7 each, its light, and its cast shadows' 6.
const GLOBALS: u64 = (18 + MARKS as u64 * 7) * 16;
/// How many marks a picture has room for: the work plane and its patch.
pub(crate) const MARKS: usize = 2;
/// The prefix of a device-loss error.
pub(crate) const LOST: &str = "the card was lost";
/// A section box: its least corner and its greatest, in the model.
type Cut = Option<([f64; 3], [f64; 3])>;
/// An owner's edge, tint and pattern frame, a skin's parts and a segment's ends and colour: 3, 3 and 3 vec4s.
const OWNER: u64 = 48;
const SKIN: u64 = 48;
/// How a curved surface's picture is laid (`bimcraft_core::view3d::gpu::Lay`): six vec4s.
const LAY: u64 = 96;
const SEGMENT: u64 = 48;
/// A copy of a shape (see `Instance`): where it is as three floats, its turn as two, its owner, where its planes are, and its
/// owner seen through.
const INSTANCE: u64 = 60;
/// An edge a wireframe draws (see `Wire`): its ends from the mesh's origin as three floats each, and its owner.
const WIRE: u64 = 28;
/// A scan's point (see `Dot`): where it is from the mesh's origin as three floats, its colour and its owner.
const DOT: u64 = 20;

/// One loss signal shared by all renderers using a wgpu device, which has a single callback slot.
#[derive(Clone)]
pub(crate) struct DeviceLoss(Arc<LossSignal>);

#[derive(Default)]
struct LossSignal {
    reason: OnceLock<String>,
    repaint: OnceLock<egui::Context>,
}

impl DeviceLoss {
    fn watch(device: &wgpu::Device) -> Self {
        let loss = Arc::new(LossSignal::default());
        let reported = Arc::downgrade(&loss);
        device.set_device_lost_callback(move |reason, message| {
            let Some(reported) = reported.upgrade() else { return };
            let reason = if message.is_empty() { format!("{reason:?}") } else { format!("{reason:?}, {message}") };
            if reported.reason.set(format!("{LOST}: {reason}")).is_ok()
                && let Some(ctx) = reported.repaint.get()
            {
                ctx.request_repaint();
            }
        });
        Self(loss)
    }

    fn error(&self) -> Option<&str> {
        self.0.reason.get().map(String::as_str)
    }

    fn alive(&self) -> Result<(), String> {
        match self.error() {
            Some(error) => Err(error.to_owned()),
            None => Ok(()),
        }
    }
}

/// The window's use of the card: whether the user asked for it, the wgpu state it would be made on (none where the window has
/// no wgpu device, as in every test), the card once it's made, and why the last picture was drawn on the processor, if it was.
pub struct Card {
    pub wanted: bool,
    state: Option<(RenderState, DeviceLoss)>,
    pub gpu: Option<Gpu>,
    pub note: Option<String>,
    /// The card was tried and can't draw the 3D view.
    pub(crate) failed: bool,
    /// How the 2D canvas draws its kept triangles, on the card egui draws on: made the first time, whatever the 3D view's setting.
    pub(crate) canvas: Option<std::sync::Arc<crate::retained::Pipeline>>,
}

/// Wanted from the start: a window with a card draws on it unless the user says otherwise.
impl Default for Card {
    fn default() -> Card {
        Card { wanted: true, state: None, gpu: None, note: None, failed: false, canvas: None }
    }
}

impl Card {
    pub(crate) fn set_device(&mut self, state: &RenderState) {
        if self.state.as_ref().is_some_and(|(current, _)| current.device == state.device) {
            return;
        }
        let state = Some((state.clone(), DeviceLoss::watch(&state.device)));
        *self = Self { wanted: self.wanted, state, ..Self::default() };
    }

    fn device_loss(&self) -> Option<&DeviceLoss> {
        self.state.as_ref().map(|(_, loss)| loss).or_else(|| self.gpu.as_ref().map(|gpu| &gpu.loss))
    }

    pub(crate) fn watch_window(&self, ctx: &egui::Context) {
        if let Some(loss) = self.device_loss() {
            loss.0.repaint.get_or_init(|| ctx.clone());
        }
    }

    /// A card already made, as a test has one.
    #[cfg(test)]
    pub(crate) fn with(gpu: Gpu) -> Card {
        Card { wanted: true, gpu: Some(gpu), ..Card::default() }
    }

    /// Reuse a healthy canvas pipeline. Only creating a pipeline needs the window's render state.
    pub(crate) fn canvas(&mut self) -> Option<std::sync::Arc<crate::retained::Pipeline>> {
        if self.device_loss().and_then(DeviceLoss::error).is_some() {
            return None;
        }
        if self.canvas.is_none() {
            let (state, _) = self.state.as_ref()?;
            self.canvas = Some(std::sync::Arc::new(crate::retained::Pipeline::new(&state.device, &state.queue, state.target_format)));
        }
        self.canvas.clone()
    }

    /// The card a section's or an elevation's worker draws its pictures on, where the user wants the card and it hasn't failed:
    /// the window's device, which the worker makes a card of its own on.
    pub(crate) fn section_device(&self) -> Option<crate::section_worker::Device> {
        let (state, loss) = self.state.as_ref()?;
        if !self.wanted || self.failed || loss.error().is_some() || state.adapter.get_info().backend == wgpu::Backend::Gl {
            return None;
        }
        Some(crate::section_worker::Device { device: state.device.clone(), queue: state.queue.clone(), loss: loss.clone() })
    }

    /// Whether there is a card the user can ask for.
    pub fn available(&self) -> bool {
        self.device_loss().and_then(DeviceLoss::error).is_none() && (self.gpu.is_some() || (self.state.is_some() && !self.failed))
    }

    /// The card's name, as the driver gives it.
    pub fn adapter(&self) -> Option<String> {
        self.gpu.as_ref().map(|g| g.adapter().to_string()).or_else(|| self.state.as_ref().map(|(s, _)| s.adapter.get_info().name))
    }

    /// The card, if it's wanted and there is one: made the first time (making it compiles its shaders, which a start with it
    /// off doesn't wait for). One that can't be made is said why in `note`, and not tried again.
    pub fn ready(&mut self) -> Option<&mut Gpu> {
        if self.wanted
            && self.gpu.is_none()
            && !self.failed
            && let Some((state, loss)) = &self.state
            && loss.error().is_none()
        {
            match Gpu::new(state, loss.clone()) {
                Ok(gpu) => self.gpu = Some(gpu),
                Err(e) => (self.failed, self.note) = (true, Some(format!("the card failed: {e}"))),
            }
        }
        self.gpu.as_mut().filter(|gpu| self.wanted && gpu.loss.error().is_none())
    }

    /// Retire the device and report the loss once, including when the view is idle.
    pub(crate) fn take_loss(&mut self) -> Option<&str> {
        let error = self.device_loss()?.error()?;
        if self.failed && self.note.as_deref() == Some(error) {
            return None;
        }
        let error = error.to_owned();
        Some(self.give_up(error))
    }

    /// Drop the renderer and remember why it failed. A lost device cannot be used to create another renderer.
    pub(crate) fn give_up(&mut self, error: String) -> &str {
        let error = self.device_loss().and_then(DeviceLoss::error).map_or(error, str::to_owned);
        if error.starts_with(LOST) {
            (self.failed, self.canvas) = (true, None);
        }
        self.gpu = None;
        self.note.insert(error)
    }
}

/// A picture read back from the card ([`Gpu::read_back`]): its pixels, and at each the plane and the element it shows (each one
/// more than its number; 0 for none), which [`Image::from_card`](bimcraft_core::view3d::Image::from_card) makes a picture of.
pub(crate) struct ReadBack {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub ids: Vec<[u32; 2]>,
}

/// The opaque surfaces' three targets, those seen through's three, and the picture they are put together in.
struct Targets {
    size: (u32, u32),
    color: wgpu::TextureView,
    /// The colour target itself, which a wireframe drawn in parts is copied from.
    color_texture: wgpu::Texture,
    ids: wgpu::TextureView,
    /// The ids target itself, which a section's picture is read back from.
    ids_texture: wgpu::Texture,
    depth: wgpu::TextureView,
    clear_color: wgpu::TextureView,
    clear_ids: wgpu::TextureView,
    clear_depth: wgpu::TextureView,
    /// The picture itself, which a section's is read back from.
    picture: wgpu::Texture,
    picture_view: wgpu::TextureView,
    /// The opaque targets, as the later passes read them; and those seen through, as the picture's pass does.
    bind: wgpu::BindGroup,
    clear_bind: wgpu::BindGroup,
}

/// A mesh on the card, the buffers that change with the pictures, and what they were last written with.
struct Uploaded {
    mesh: Arc<Mesh>,
    /// Its vertices, those the card holds now.
    vertices: Store,
    /// How many bytes of these, a wireframe's lines and a scan's points it holds, and the most it may.
    held: u64,
    room: u64,
    count: u64,
    /// Where the vertices seen through start.
    clear_from: u64,
    /// The shapes' vertices, in one buffer; their copies, as many buffers as they take, each but the last holding
    /// [`Uploaded::instances_per`]; and the copies' planes.
    shape_vertices: Option<wgpu::Buffer>,
    instances: Vec<wgpu::Buffer>,
    instances_per: u64,
    /// A wireframe's edges, those the card holds now, and how far a picture too big to hold at once is drawn.
    wires: Store,
    wire_stream: Option<WireStream>,
    /// A scan's points, those the card holds now.
    dots: Store,
    /// The copies a view sees, gathered in their order into one buffer (and how many it has room for) when it doesn't see them
    /// all: which they are, and where each shape's are in it.
    seen: Option<(wgpu::Buffer, u64)>,
    seen_runs: Vec<std::ops::Range<usize>>,
    seen_shapes: Vec<std::ops::Range<u32>>,
    /// The boxes standing in, in a frame of a moving view, and how many it has room for.
    stand_ins: Option<(wgpu::Buffer, u64)>,
    /// The camera and section box the surfaces in the targets are of, and how far they are drawn.
    progress: Option<(Camera, Cut, Stage)>,
    planes: wgpu::Buffer,
    owners: wgpu::Buffer,
    skins: wgpu::Buffer,
    /// How the curved textured surfaces are laid, the mesh's then its patch's: none until written, which is once for each.
    lays: Option<wgpu::Buffer>,
    texels: wgpu::Buffer,
    /// The tints the owners were written with (none yet), and the textures' lookups.
    tints: Option<Vec<(Id, Rgb)>>,
    lookups: Vec<[u32; 12]>,
    /// The buffers bound, made again when the segments' buffer is.
    bind: Option<wgpu::BindGroup>,
}

struct UploadJob {
    device: wgpu::Device,
    queue: wgpu::Queue,
    vertex_bytes: u64,
    share_corners: bool,
    room: Room,
    mesh: Arc<Mesh>,
}

struct UploadDone {
    mesh: Arc<Mesh>,
    uploaded: Result<Uploaded, String>,
}

fn build_upload(job: UploadJob, cancel: &crate::view_worker::Cancel) -> Option<UploadDone> {
    let guard = scopes(&job.device);
    let uploaded =
        Gpu::make_uploaded(&job.device, &job.queue, (job.vertex_bytes, job.share_corners), job.room, &job.mesh, &|| cancel.cancelled());
    let caught = caught(guard);
    if cancel.cancelled() {
        return None;
    }
    Some(UploadDone { mesh: job.mesh, uploaded: uploaded.and_then(|u| caught.map(|()| u)) })
}

/// The most bytes of vertices a card is asked to hold, and where a test says allocations fail.
#[derive(Clone, Copy, Debug)]
struct Room {
    bytes: u64,
    full_at: Option<u64>,
}

/// Why a buffer of vertices isn't on the card: it has no room, which is a signal to hold less, or something else went wrong.
enum Hold {
    Full,
    Failed(String),
}

const TOO_LITTLE: &str = "more memory than the card has: it can't hold one buffer of the model's vertices";

/// What of a mesh the card can let go of and bring back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Own,
    Wires,
    Dots,
}

const KINDS: [Kind; 3] = [Kind::Own, Kind::Wires, Kind::Dots];

/// One kind of it, in as many buffers as it takes, each but the last holding `per` items of `stride` bytes.
struct Store {
    buffers: Vec<Option<wgpu::Buffer>>,
    /// Where a buffer's corners are shared ([`share_corners`]), each corner's index into it, in its place.
    indices: Vec<Option<wgpu::Buffer>>,
    /// What each buffer takes on the card, once it has been made (0 before): no more than [`Store::bytes_of`] says before.
    sizes: Vec<u64>,
    per: u64,
    count: u64,
    stride: u64,
    /// Whether the corners its triangles share are held once.
    share: bool,
}

impl Store {
    fn new(per: u64, count: u64, stride: u64, share: bool) -> Store {
        Store { buffers: Vec::new(), indices: Vec::new(), sizes: Vec::new(), per, count, stride, share }
    }

    /// What buffer `k` takes on the card: as made, or before it is, the most it may.
    fn bytes_of(&self, k: usize) -> u64 {
        match self.sizes.get(k) {
            Some(&size) if size > 0 => size,
            _ => self.count.saturating_sub(k as u64 * self.per).min(self.per) * self.stride,
        }
    }

    /// That buffer `k` takes `size` on the card, made.
    fn sized(&mut self, k: usize, size: u64) {
        if self.sizes.len() <= k {
            self.sizes.resize(k + 1, 0);
        }
        if let Some(slot) = self.sizes.get_mut(k) {
            *slot = size;
        }
    }

    /// Buffer `k` put in its place (none where it isn't held), and what it takes.
    fn set(&mut self, k: usize, held: Option<Held>) {
        for list in [&mut self.buffers, &mut self.indices] {
            if list.len() <= k {
                list.resize_with(k + 1, || None);
            }
        }
        if self.sizes.len() <= k {
            self.sizes.resize(k + 1, 0);
        }
        let (buffer, indices) = match held {
            Some(Held { buffer, indices, size }) => {
                if let Some(slot) = self.sizes.get_mut(k) {
                    *slot = size;
                }
                (Some(buffer), indices)
            }
            None => (None, None),
        };
        if let Some(slot) = self.buffers.get_mut(k) {
            *slot = buffer;
        }
        if let Some(slot) = self.indices.get_mut(k) {
            *slot = indices;
        }
    }

    /// The buffers items `r` lie in.
    fn of(&self, r: &std::ops::Range<usize>) -> std::ops::Range<usize> {
        let per = self.per.max(1) as usize;
        if r.is_empty() { 0..0 } else { r.start / per..(r.end - 1) / per + 1 }
    }

    fn holds(&self, r: &std::ops::Range<usize>) -> bool {
        self.of(r).all(|k| matches!(self.buffers.get(k), Some(Some(_))))
    }

    /// How many buffers it holds now.
    fn held(&self) -> usize {
        self.buffers.iter().flatten().count()
    }
}

/// A wireframe's picture drawn in parts because the card can't hold all its lines at once: what it is of, and how many parts
/// are done (a part being one buffer's lines, once for all of them and again for what is tinted).
/// What a streamed wireframe was drawn for: the camera, the box, the tints, whether ink is swapped and the ground left clear,
/// and the marks.
type WireKey = (Camera, Cut, Vec<(Id, Rgb)>, (bool, bool), Vec<PlaneMark>);

struct WireStream {
    key: WireKey,
    done: usize,
}

/// A buffer's bytes as the card reads them, and where its corners are shared, each corner's index into them.
struct Packed {
    bytes: Words,
    indices: Option<Words>,
}

impl Packed {
    /// What it takes on the card.
    fn size(&self) -> u64 {
        (self.bytes.len() + self.indices.as_ref().map_or(0, Vec::len)) as u64
    }
}

/// Buffer `k` of a kind held `per` to a buffer, as the card reads it: the triangles drawn of their own with the corners they
/// share held once where `share` says.
fn store_bytes(
    mesh: &Mesh,
    kind: Kind,
    (k, per): (usize, usize),
    share: bool,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Packed, Hold> {
    let stop = "3D upload was cancelled";
    let mut bytes = Words::new();
    let range = |len: usize| (k * per).min(len)..((k + 1) * per).min(len);
    match kind {
        Kind::Own => {
            let part = mesh.vertices.get(range(mesh.vertices.len())).unwrap_or_default();
            let bytes = pack_vertices(part, cancelled).ok_or_else(|| Hold::Failed(stop.into()))?;
            return if share {
                share_corners(bytes, cancelled).ok_or_else(|| Hold::Failed(stop.into()))
            } else {
                Ok(Packed { bytes, indices: None })
            };
        }
        // From the origin so that f32 holds them.
        Kind::Wires => {
            let part = mesh.wires.get(range(mesh.wires.len())).unwrap_or_default();
            bytes.reserve(part.len() * WIRE as usize);
            for (n, wire) in part.iter().enumerate() {
                if n % 8192 == 0 && cancelled() {
                    return Err(Hold::Failed(stop.into()));
                }
                let [a, b] = wire.ends.map(|p| std::array::from_fn::<f32, 3, _>(|i| (p[i] - mesh.origin[i]) as f32));
                put(&mut bytes, &a);
                put(&mut bytes, &b);
                put_words(&mut bytes, &[wire.owner]);
            }
        }
        Kind::Dots => {
            let part = mesh.dots.get(range(mesh.dots.len())).unwrap_or_default();
            bytes.reserve(part.len() * DOT as usize);
            for (n, dot) in part.iter().enumerate() {
                if n % 8192 == 0 && cancelled() {
                    return Err(Hold::Failed(stop.into()));
                }
                let at = std::array::from_fn::<f32, 3, _>(|i| (dot.at[i] - mesh.origin[i]) as f32);
                put(&mut bytes, &at);
                put_words(&mut bytes, &[dot.color, dot.owner]);
            }
        }
    }
    Ok(Packed { bytes, indices: None })
}

/// `bytes`, corners of [`STRIDE`] bytes, with each that repeats within a run of [`SHARED_RUN`] held once, and each corner's
/// index (a word) into them; as they are where that takes no less. None when `cancelled`. A corner is shared only with one
/// equal to it to the byte, so each triangle the card draws is drawn from the bytes it was, flat values (taken from a
/// triangle's first corner) and all. The runs are gone through on several threads, each put in its place.
fn share_corners(bytes: Words, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Packed> {
    let stride = STRIDE as usize;
    // A word indexes no more corners than this.
    if bytes.len() / stride > u32::MAX as usize {
        return Some(Packed { bytes, indices: None });
    }
    let run = |part: &[u8]| -> Option<(Words, Vec<u32>)> {
        if cancelled() {
            return None;
        }
        let mut seen: std::collections::HashMap<&[u8], u32> = std::collections::HashMap::with_capacity(part.len() / stride);
        let (mut once, mut indices) = (Words::new(), Vec::with_capacity(part.len() / stride));
        for corner in part.chunks_exact(stride) {
            let next = (once.len() / stride) as u32;
            let i = *seen.entry(corner).or_insert(next);
            if i == next {
                once.extend_from_slice(corner);
            }
            indices.push(i);
        }
        Some((once, indices))
    };
    let parts: Vec<(Words, Vec<u32>)> = if bytes.len() >= 4 * SHARED_RUN * stride {
        use rayon::prelude::*;
        bytes.par_chunks(SHARED_RUN * stride).map(run).collect::<Option<_>>()?
    } else {
        bytes.chunks(SHARED_RUN * stride).map(run).collect::<Option<_>>()?
    };
    let corners = bytes.len() / stride;
    let held: usize = parts.iter().map(|(once, _)| once.len()).sum();
    if held + corners * 4 >= bytes.len() {
        return Some(Packed { bytes, indices: None });
    }
    let (mut once, mut indices) = (Words::with_capacity(held), Words::with_capacity(corners * 4));
    for (part, local) in parts {
        let first = u32::try_from(once.len() / stride).ok()?;
        once.extend_from_slice(&part);
        indices.extend(local.iter().flat_map(|i| first.saturating_add(*i).to_ne_bytes()));
    }
    Some(Packed { bytes: once, indices: Some(indices) })
}

/// How many corners in a row [`share_corners`] looks for repeats among: a triangle's are next to those it shares them with,
/// so a longer run finds hardly more (40.5% of the 10-storey tower's corners held either way).
const SHARED_RUN: usize = 3 * 4096;

/// Vertices as the card reads them, [`STRIDE`] bytes each; none when `cancelled`. Many are packed a run at a time on several
/// threads, each run into its own place, so the bytes are those packed one after another.
fn pack_vertices(part: &[Vertex], cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Words> {
    const RUN: usize = 8192;
    let stride = STRIDE as usize;
    let mut bytes = vec![0u8; part.len() * stride];
    let pack = |(out, vertices): (&mut [u8], &[Vertex])| {
        if cancelled() {
            return None;
        }
        let mut one = Words::with_capacity(stride);
        for (slot, Vertex { position, normal, face, color, owner, plane, tex }) in out.chunks_exact_mut(stride).zip(vertices) {
            one.clear();
            put(&mut one, position);
            put_unit(&mut one, normal);
            put_unit(&mut one, face);
            put_words(&mut one, &[look(*color, *tex), *owner, *plane]);
            slot.copy_from_slice(&one);
        }
        Some(())
    };
    if part.len() >= 4 * RUN {
        use rayon::prelude::*;
        bytes.par_chunks_mut(RUN * stride).zip(part.par_chunks(RUN)).map(pack).collect::<Option<()>>()?;
    } else {
        bytes.chunks_mut(RUN * stride).zip(part.chunks(RUN)).map(pack).collect::<Option<()>>()?;
    }
    Some(bytes)
}

/// A buffer of a [`Store`] on the card: its bytes, the indices of its corners where they are shared, and what both take.
struct Held {
    buffer: wgpu::Buffer,
    indices: Option<wgpu::Buffer>,
    size: u64,
}

/// `packed`, a buffer of `kind`, on the card in a buffer of its own (and its indices in another), with `held` bytes there
/// already.
fn hold(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    (packed, kind): (&Packed, Kind),
    held: u64,
    full_at: Option<u64>,
) -> Result<Held, Hold> {
    let size = packed.size();
    if full_at.is_some_and(|at| held + size > at) {
        return Err(Hold::Full);
    }
    let guard = scopes(device);
    let made = |bytes: &[u8], usage: wgpu::BufferUsages| {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bimcraft-3d-held"),
            size: bytes.len() as u64,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, bytes);
        buffer
    };
    // A scan's points are read by the compute pass too, on a card that draws them so (`raster.rs`).
    let read = if kind == Kind::Dots { wgpu::BufferUsages::STORAGE } else { wgpu::BufferUsages::empty() };
    let buffer = made(&packed.bytes, wgpu::BufferUsages::VERTEX | read);
    let indices = packed.indices.as_ref().map(|i| made(i, wgpu::BufferUsages::INDEX));
    queue.submit([]);
    match out_of_memory(guard) {
        Ok(false) => Ok(Held { buffer, indices, size }),
        Ok(true) => Err(Hold::Full),
        Err(e) => Err(Hold::Failed(e)),
    }
}

impl Uploaded {
    fn store(&self, kind: Kind) -> &Store {
        match kind {
            Kind::Own => &self.vertices,
            Kind::Wires => &self.wires,
            Kind::Dots => &self.dots,
        }
    }

    fn store_mut(&mut self, kind: Kind) -> &mut Store {
        match kind {
            Kind::Own => &mut self.vertices,
            Kind::Wires => &mut self.wires,
            Kind::Dots => &mut self.dots,
        }
    }

    /// The buffers `draws` read, each once.
    fn wanted_by(&self, draws: &[(bool, Draw)]) -> Vec<(Kind, usize)> {
        let mut wanted = Vec::new();
        for (_, draw) in draws {
            let (kind, range) = match draw {
                Draw::Own(r) => (Kind::Own, self.vertices.of(r)),
                Draw::Dots(r) => (Kind::Dots, self.dots.of(r)),
                Draw::Copies { .. } => continue,
            };
            for k in range {
                if !wanted.contains(&(kind, k)) {
                    wanted.push((kind, k));
                }
            }
        }
        wanted
    }

    /// Lets go of a buffer it needn't `keep`, the last of the last kind first. False where there's none.
    fn let_go(&mut self, keep: &dyn Fn(Kind, usize) -> bool) -> bool {
        for kind in KINDS.into_iter().rev() {
            let store = self.store(kind);
            let Some(k) = (0..store.buffers.len()).rev().find(|&k| !keep(kind, k) && matches!(store.buffers.get(k), Some(Some(_)))) else {
                continue;
            };
            let size = store.bytes_of(k);
            self.store_mut(kind).set(k, None);
            self.held -= size;
            return true;
        }
        false
    }

    /// Puts buffer `k` of `kind` on the card, letting go of any it needn't `keep` to make room. False where there's none to be
    /// had.
    fn bring_in(
        &mut self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        mesh: &Mesh,
        (kind, k): (Kind, usize),
        keep: &dyn Fn(Kind, usize) -> bool,
        full_at: Option<u64>,
    ) -> Result<bool, String> {
        let store = self.store(kind);
        if !matches!(store.buffers.get(k), Some(None)) {
            return Ok(true);
        }
        let (per, share) = (store.per as usize, store.share);
        // Made first, so the room it is given is what it takes.
        let packed = store_bytes(mesh, kind, (k, per), share, &|| false).map_err(|e| match e {
            Hold::Failed(e) => e,
            Hold::Full => TOO_LITTLE.to_string(),
        })?;
        let size = packed.size();
        self.store_mut(kind).sized(k, size);
        let keeping = |n: Kind, m: usize| (n, m) == (kind, k) || keep(n, m);
        while self.held + size > self.room {
            if !self.let_go(&keeping) {
                return Ok(false);
            }
        }
        loop {
            match hold(device, queue, (&packed, kind), self.held, full_at) {
                Ok(held) => {
                    self.held += held.size;
                    self.store_mut(kind).set(k, Some(held));
                    return Ok(true);
                }
                Err(Hold::Full) => {
                    // The card has no more than it holds now: from here on, no more than that is asked of it.
                    self.room = self.held;
                    if !self.let_go(&keeping) {
                        return Ok(false);
                    }
                }
                Err(Hold::Failed(e)) => return Err(e),
            }
        }
    }
}

/// The card, and what it keeps between pictures.
pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    loss: DeviceLoss,
    state: Option<RenderState>,
    scene: wgpu::RenderPipeline,
    /// The opaque surfaces cut to a section box. Pipelines of their own, as a shader that may discard gives up what the depth
    /// test saves before it runs, which a view with no box keeps.
    scene_cut: wgpu::RenderPipeline,
    instanced_cut: wgpu::RenderPipeline,
    instanced: wgpu::RenderPipeline,
    instanced_clear: wgpu::RenderPipeline,
    clear: wgpu::RenderPipeline,
    post: wgpu::RenderPipeline,
    lines: wgpu::RenderPipeline,
    /// A wireframe's edges; then, over them, only those tinted.
    wires: wgpu::RenderPipeline,
    wires_tinted: wgpu::RenderPipeline,
    /// A scan's points, in the opaque surfaces' targets.
    dots: wgpu::RenderPipeline,
    dots_clear: wgpu::RenderPipeline,
    node_clear_pipeline: wgpu::RenderPipeline,
    group0: wgpu::BindGroupLayout,
    group1: wgpu::BindGroupLayout,
    group2: wgpu::BindGroupLayout,
    globals: wgpu::Buffer,
    segments: (wgpu::Buffer, u64),
    /// The section box's caps drawn last, over the surfaces it cuts.
    caps: Option<CapsUp>,
    /// An edit's patch over the mesh drawn ([`Gpu::set_patch`]): its own vertices, drawn after the mesh's, and the mesh's
    /// owners it leaves out.
    patch: Option<PatchUp>,
    /// The nodes of scans' indexes, drawn beside the mesh's own points, and how.
    nodes: Nodes,
    node_pipeline: wgpu::RenderPipeline,
    node_layout: wgpu::BindGroupLayout,
    /// The points (the mesh's and the nodes') drawn by a compute pass, on a card with 64-bit atomics; none draws them as quads.
    raster: Option<raster::Raster>,
    /// Eye-dome lighting in a parallel view: the nearest depth of the picture, found on the card, and how.
    near: wgpu::Buffer,
    near_pipeline: wgpu::ComputePipeline,
    near_bind: wgpu::BindGroup,
    mesh: Option<Uploaded>,
    /// A second mesh kept on the card beside the one drawn: what [`park`](Self::park) set aside, so that a view showing it again
    /// (another document's tab gone back to) draws it without uploading it again. The two share [`card_bytes`](Self::card_bytes).
    parked: Option<Uploaded>,
    /// The views the mesh drawn and the parked one are of ([`hold_for`](Self::hold_for)).
    owner: Option<u64>,
    parked_owner: Option<u64>,
    upload_worker: Option<crate::view_worker::Latest<UploadJob, UploadDone>>,
    upload_requested: Option<Arc<Mesh>>,
    /// A mesh sent up beside the one drawn, which goes on being drawn until this one is ([`preload`](Self::preload)).
    preloaded: Option<Uploaded>,
    targets: Option<Targets>,
    has_seen_through: bool,
    owner_bounds: Option<Result<wgpu::ComputePipeline, String>>,
    texture: Option<TextureId>,
    adapter: String,
    /// The most bytes of vertices in one buffer.
    pub(crate) vertex_bytes: u64,
    /// Whether the corners triangles share are held once ([`share_corners`]); off only to test that the picture is the same,
    /// and to measure what it saves.
    pub(crate) share_corners: bool,
    /// Whether what a view can't see is left out ([`Mesh::visible`]); off only to test that the picture is the same, and to
    /// measure what it saves.
    pub(crate) cull: bool,
    /// The most triangles a frame draws ([`FRAME_TRIANGLES`]; fewer in a test).
    pub(crate) budget: usize,
    /// The most bytes of a mesh's own vertices the card holds at once: all there are, until an allocation says otherwise.
    pub(crate) card_bytes: u64,
    /// Where allocations fail, for a test: a card can't be made to run out to order.
    pub(crate) full_at: Option<u64>,
    /// Hidden line is drawn as a section is, paper and ink swapped on a dark canvas (`canvas::color`).
    pub(crate) swapped_ink: bool,
    /// The view's light the next picture is drawn with, where the mesh was made under another: none, the mesh's own.
    pub(crate) light: Option<bimcraft_core::view3d::light::Lit>,
    /// The shadows the next picture's opaque surfaces take: the map the core made of what casts (`view3d::shadow`), which
    /// the card holds as its depths and looks up as the core does. None: no shadow is cast.
    pub(crate) shadow: Option<Arc<ShadowMap>>,
    cast: Cast,
    /// The light the surfaces in the targets were drawn under.
    lit: Option<bimcraft_core::view3d::light::Lit>,
    /// The view has a background of its own (`view3d::background`): where nothing is drawn the picture is left clear, for the
    /// window to paint it under.
    pub(crate) see_through: bool,
    /// The work plane and its patch, drawn over the picture where nothing opaque is nearer (the first [`MARKS`]).
    pub(crate) marks: Vec<PlaneMark>,
    /// Pass 5: the marks, blended over the picture.
    marking: wgpu::RenderPipeline,
}

/// The most bytes a buffer of vertices holds, whatever the card allows: some drivers place a very large buffer badly.
const VERTEX_BUFFER: u64 = 256 << 20;

/// What a device is asked for to draw any model: the buffers as big as the adapter has them, the rest as `asked`. OpenGL isn't the card's.
pub fn limits_for(adapter: &wgpu::Adapter, asked: wgpu::Limits) -> wgpu::Limits {
    if adapter.get_info().backend == wgpu::Backend::Gl {
        return asked;
    }
    let has = adapter.limits();
    wgpu::Limits { max_buffer_size: has.max_buffer_size, max_storage_buffer_binding_size: has.max_storage_buffer_binding_size, ..asked }
}

/// Which vertices of which buffer `range` is, buffers holding `per` vertices each, in order.
fn spans(per: u64, range: std::ops::Range<u64>) -> Vec<(usize, std::ops::Range<u32>)> {
    let per = per.max(3);
    let (mut out, mut at) = (Vec::new(), range.start);
    while at < range.end {
        let k = at / per;
        let stop = ((k + 1) * per).min(range.end);
        out.push((k as usize, (at - k * per) as u32..(stop - k * per) as u32));
        at = stop;
    }
    out
}

/// The bytes of a buffer, 32-bit words as the card's byte order has them.
type Words = Vec<u8>;

/// The first plane number a section box's cap takes, each its own from here up: past any the scene numbers, short of
/// [`SOFT_PLANE`], the bit of a surface that is never outlined, which a cap is not.
const CAP_PLANE: u32 = SOFT_PLANE / 2;

/// A point of a scan's index's node on the card (see `view3d::NodeDots`): its place in the node as three 16-bit numbers in two
/// words, and its colour.
const NODE: u64 = 12;
/// A node's own numbers, as `gpu.wgsl`'s `Node`: its least corner, its step and its owner, a vec4 each.
const NODE_PARAMS: u64 = 48;
/// Where in the view's numbers the nearest depth goes (the section box's greatest corner's w): 11th vec4, last float.
const NEAREST_AT: u64 = 10 * 16 + 12;
/// The most bytes of nodes the card keeps, unless it says it holds less: those wanted now, and those wanted lately.
pub(crate) const NODE_BYTES: u64 = 1 << 30;

/// A node of a scan's index on the card: its points, and where they are (from the mesh's origin, mm), and its owner as the
/// mesh numbers them.
struct NodeUp {
    buffer: wgpu::Buffer,
    min: [f32; 3],
    step: [f32; 3],
    owner: u32,
    count: u32,
    /// Its points bound for the compute pass, on a card that draws them so.
    points: Option<wgpu::BindGroup>,
}

/// The nodes of scans' indexes the card keeps (`stream.rs`), by node, within a budget, those used longest ago let go first.
struct Nodes {
    held: crate::stream::Resident<crate::stream::Key, NodeUp>,
    /// How they were packed (`stream::Packing`): another packing lets them all go.
    packing: Option<u64>,
    budget: u64,
    /// The nodes the picture draws, in the order wanted, as a set too; and how often that has changed.
    drawn: Vec<crate::stream::Key>,
    drawn_set: std::collections::HashSet<crate::stream::Key>,
    version: u64,
    /// The nodes drawn in the targets now, which a frame that only adds nodes draws over.
    in_targets: std::collections::HashSet<crate::stream::Key>,
    /// Each node's numbers drawn, a slot each `stride` bytes apart, bound at its slot; and how many slots it has room for.
    params: Option<(wgpu::Buffer, u64, wgpu::BindGroup)>,
    stride: u64,
}

impl Nodes {
    fn new(budget: u64, stride: u64) -> Nodes {
        Nodes {
            held: crate::stream::Resident::default(),
            packing: None,
            budget,
            drawn: Vec::new(),
            drawn_set: std::collections::HashSet::new(),
            version: 0,
            in_targets: std::collections::HashSet::new(),
            params: None,
            stride,
        }
    }

    /// The numbers of nodes `keys`, a slot each in that order, for a pass to bind each at its own.
    fn write_params(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, layout: &wgpu::BindGroupLayout, keys: &[crate::stream::Key]) {
        if keys.is_empty() {
            return;
        }
        let slots = keys.len() as u64;
        if self.params.as_ref().is_none_or(|(_, room, _)| *room < slots) {
            let room = slots.next_power_of_two().max(64);
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("bimcraft-3d-nodes"),
                size: room * self.stride,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bimcraft-3d-nodes"),
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &buffer,
                        offset: 0,
                        size: wgpu::BufferSize::new(NODE_PARAMS),
                    }),
                }],
            });
            self.params = Some((buffer, room, bind));
        }
        let Some((buffer, _, _)) = &self.params else { return };
        let stride = self.stride as usize;
        let mut bytes = vec![0u8; keys.len() * stride];
        for (slot, key) in keys.iter().enumerate() {
            let Some(n) = self.held.get(key) else { continue };
            let mut one = Words::with_capacity(NODE_PARAMS as usize);
            put(&mut one, &[n.min[0], n.min[1], n.min[2], 0.0, n.step[0], n.step[1], n.step[2], 0.0]);
            put_words(&mut one, &[n.owner, 0, 0, 0]);
            if let Some(at) = bytes.get_mut(slot * stride..slot * stride + one.len()) {
                at.copy_from_slice(&one);
            }
        }
        queue.write_buffer(buffer, 0, &bytes);
    }
}

/// A section box's caps on the card: what they are of (the caps, and the mesh whose elements they name), and their vertices.
struct CapsUp {
    caps: Arc<Caps>,
    mesh: Arc<Mesh>,
    buffer: Option<wgpu::Buffer>,
    count: u32,
}

/// An edit's patch on the card: the patch's vertices, the opaque then those seen through, drawn in the surfaces' passes as the
/// mesh's own are; the mesh's owners it names gone are left out by the shader (an owner's edge `w` below 0).
struct PatchUp {
    patched: Arc<Patched>,
    buffer: Option<wgpu::Buffer>,
    count: u32,
    clear_from: u32,
}

/// The caps' triangles as the card reads a mesh's own vertices: from its origin, each its cap's own plane, owned as the mesh
/// numbers its elements.
fn cap_bytes(mesh: &Mesh, caps: &Caps) -> Words {
    let owners: std::collections::HashMap<Id, u32> = mesh.owners.iter().enumerate().map(|(i, o)| (o.id, i as u32 + 1)).collect();
    let mut bytes = Words::with_capacity(caps.tris.len() * 3 * STRIDE as usize);
    for t in &caps.tris {
        let owner = owners.get(&t.owner).copied().unwrap_or(0);
        let normal = t.normal.map(|v| v as f32);
        let color = u32::from(t.color.0) | u32::from(t.color.1) << 8 | u32::from(t.color.2) << 16;
        let plane = CAP_PLANE.saturating_add(t.cap).min(SOFT_PLANE - 1);
        for p in t.p {
            let at = std::array::from_fn::<f32, 3, _>(|i| (p[i] - mesh.origin[i]) as f32);
            put(&mut bytes, &at);
            put_unit(&mut bytes, &normal);
            put_unit(&mut bytes, &normal);
            put_words(&mut bytes, &[look(color, 0), owner, plane]);
        }
    }
    bytes
}

/// The most triangles a frame draws: past it, while the view moves, the nearest of what it sees and a box for each of the
/// rest, and once it stays, the exact picture over as many frames as it takes. About 12 ms of an RTX 2060.
const FRAME_TRIANGLES: usize = 12_000_000;

/// How far the surfaces in the targets are drawn for the camera they're of: what a moving frame drew, or the exact drawing up
/// to `done` of its `total` triangles.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Moving,
    Exact { done: usize, total: usize },
}

/// What one frame does: the picture again over surfaces already whole, the next part of the exact drawing from a triangle,
/// or a frame of a moving view.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Frame {
    Picture,
    Exact(usize),
    Moving,
}

/// Where a draw's copies are read from: the buffers the mesh went up in (by their place in [`Mesh::instances`]), those a view
/// sees gathered, or the boxes standing in (each by its place in its buffer).
#[derive(Clone, Copy, Debug, PartialEq)]
enum From {
    Mesh,
    Seen,
    StandIns,
}

/// One draw of the surfaces: triangles drawn of their own, by their vertices, copies of the shape whose vertices are `corners`,
/// or a scan's points, by their place in [`Mesh::dots`].
#[derive(Clone, Debug, PartialEq)]
enum Draw {
    Own(std::ops::Range<usize>),
    Copies { corners: std::ops::Range<u32>, from: From, copies: std::ops::Range<usize> },
    Dots(std::ops::Range<usize>),
}

impl Draw {
    /// The triangles it draws.
    fn cost(&self) -> usize {
        match self {
            Draw::Own(r) => r.len() / 3,
            Draw::Copies { corners, copies, .. } => corners.len() / 3 * copies.len(),
            // As much of a frame as a triangle takes, measured, though it is drawn in two very small ones.
            Draw::Dots(r) => r.len(),
        }
    }

    /// What of it lies from triangle `a` to `b` of it: whole triangles, and of copies those that end there, so that parts
    /// taken one after another draw each copy once.
    fn part(&self, a: usize, b: usize) -> Draw {
        match self {
            Draw::Own(r) => Draw::Own((r.start + 3 * a).min(r.end)..(r.start + 3 * b).min(r.end)),
            Draw::Copies { corners, from, copies } => {
                let each = (corners.len() / 3).max(1);
                let (first, last) = ((copies.start + a / each).min(copies.end), (copies.start + b / each).min(copies.end));
                Draw::Copies { corners: corners.clone(), from: *from, copies: first..last }
            }
            Draw::Dots(r) => Draw::Dots((r.start + a).min(r.end)..(r.start + b).min(r.end)),
        }
    }
}

/// What of `draws` lies from triangle `a` to `b` of them all, in order, with whether each is of what is seen through.
fn part_of(draws: &[(bool, Draw)], a: usize, b: usize) -> Vec<(bool, Draw)> {
    let mut at = 0;
    let mut out = Vec::new();
    for (clear, d) in draws {
        let (start, end) = (at, at + d.cost());
        at = end;
        if end <= a || start >= b {
            continue;
        }
        let part = d.part(a.max(start) - start, b.min(end) - start);
        if part.cost() > 0 {
            out.push((*clear, part));
        }
    }
    out
}

/// The draws of what `seen` holds and of `stand_ins`, in the order the picture needs them: what is opaque of the triangles drawn
/// of their own, then of each shape's copies, then the boxes, then a scan's points; then what is seen through of each. The copies a view sees, when it
/// doesn't see them all, are gathered into one buffer in their order (one draw a shape), and the boxes into another, each
/// written again only when it changes.
fn surfaces(
    mesh: &Mesh,
    up: &mut Uploaded,
    queue: &wgpu::Queue,
    device: &wgpu::Device,
    seen: &Visible,
    stand_ins: &[Instance],
    limit: u64,
) -> Vec<(bool, Draw)> {
    let room_for = |up_slot: &mut Option<(wgpu::Buffer, u64)>, n: u64, label: &str| {
        if up_slot.as_ref().is_none_or(|(_, room)| *room < n) {
            let room = n.max(1024).next_power_of_two().min((limit / INSTANCE).max(1));
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: room * INSTANCE,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            *up_slot = Some((buffer, room));
        }
    };
    let all = seen.instances.len() == 1 && seen.instances.first() == Some(&(0..mesh.instances.len()));
    let gathered = seen.instances.iter().map(|r| r.len() as u64).sum::<u64>();
    let gather = !all && gathered > 0 && gathered * INSTANCE <= limit;
    if !gather {
        up.seen_runs.clear();
    } else if up.seen_runs != seen.instances {
        let mut bytes = Words::with_capacity(gathered as usize * INSTANCE as usize);
        up.seen_shapes.clear();
        let mut at = 0u32;
        for shape in &mesh.shapes {
            let start = (shape.vertices.start / 3) as u32;
            let first = at;
            for run in within(&seen.instances, shape.instances.clone()) {
                for c in mesh.instances.get(run).unwrap_or_default() {
                    put_copy(&mut bytes, c, start);
                    at += 1;
                }
            }
            up.seen_shapes.push(first..at);
        }
        room_for(&mut up.seen, gathered, "bimcraft-3d-seen-copies");
        if let Some((buffer, _)) = &up.seen
            && !bytes.is_empty()
        {
            queue.write_buffer(buffer, 0, &bytes);
        }
        up.seen_runs.clone_from(&seen.instances);
    }
    // As many boxes as a buffer holds: they only stand in.
    let boxes = stand_ins.len().min((limit / INSTANCE) as usize);
    if boxes > 0 {
        let start = (mesh.cube.start / 3) as u32;
        let mut bytes = Words::with_capacity(boxes * INSTANCE as usize);
        stand_ins.iter().take(boxes).for_each(|c| put_copy(&mut bytes, c, start));
        room_for(&mut up.stand_ins, boxes as u64, "bimcraft-3d-stand-ins");
        if let Some((buffer, _)) = &up.stand_ins {
            queue.write_buffer(buffer, 0, &bytes);
        }
    }
    let mut draws = Vec::new();
    for clear in [false, true] {
        let own = if clear { up.clear_from as usize..up.count as usize } else { 0..up.clear_from as usize };
        draws.extend(within(&seen.vertices, own).into_iter().map(|r| (clear, Draw::Own(r))));
        for (n, shape) in mesh.shapes.iter().enumerate() {
            let corners = if clear { shape.clear_from..shape.vertices.end } else { shape.vertices.start..shape.clear_from };
            if corners.is_empty() {
                continue;
            }
            let corners = corners.start as u32..corners.end as u32;
            if gather {
                if let Some(copies) = up.seen_shapes.get(n).filter(|c| !c.is_empty()) {
                    draws.push((clear, Draw::Copies { corners, from: From::Seen, copies: copies.start as usize..copies.end as usize }));
                }
            } else {
                for run in within(&seen.instances, shape.instances.clone()) {
                    draws.push((clear, Draw::Copies { corners: corners.clone(), from: From::Mesh, copies: run }));
                }
            }
        }
        if !clear && boxes > 0 {
            let corners = mesh.cube.start as u32..mesh.cube.end as u32;
            draws.push((false, Draw::Copies { corners, from: From::StandIns, copies: 0..boxes }));
        }
        // The scans' points: those seen through with the surfaces seen through.
        let from = mesh.clear_dots_from.min(mesh.dots.len());
        let dots = if clear { from..mesh.dots.len() } else { 0..from };
        if !dots.is_empty() {
            draws.push((clear, Draw::Dots(dots)));
        }
    }
    draws
}

/// A copy as the card reads it: where, its axes, its element, where its planes are less where its shape's vertices `start`, a
/// third, and its element as seen through.
fn put_copy(into: &mut Words, c: &Instance, start: u32) {
    put(into, &c.at);
    c.axes.iter().for_each(|v| put(into, v));
    put_words(into, &[c.owner, c.planes.wrapping_sub(start), c.clear_owner]);
}

/// What of `span` the runs `seen` (in order, apart) hold, in order.
fn within(seen: &[std::ops::Range<usize>], span: std::ops::Range<usize>) -> Vec<std::ops::Range<usize>> {
    let first = seen.partition_point(|r| r.end <= span.start);
    seen[first..]
        .iter()
        .take_while(|r| r.start < span.end)
        .map(|r| r.start.max(span.start)..r.end.min(span.end))
        .filter(|r| !r.is_empty())
        .collect()
}

#[cfg(test)]
#[test]
fn vertices_packed_on_many_threads_are_the_bytes_packed_one_after_another() {
    let vertices: Vec<Vertex> = (0..100_003u32)
        .map(|i| {
            let f = i as f32;
            Vertex {
                position: [f, -f * 0.5, f * 1e-3],
                normal: [(f * 0.01).sin(), (f * 0.01).cos(), 0.0],
                face: [0.0, (f * 0.02).sin(), (f * 0.02).cos()],
                color: i.wrapping_mul(2_654_435_761),
                owner: i % 977,
                plane: i / 3,
                tex: i % 5,
            }
        })
        .collect();
    let mut one = Words::new();
    for Vertex { position, normal, face, color, owner, plane, tex } in &vertices {
        put(&mut one, position);
        put_unit(&mut one, normal);
        put_unit(&mut one, face);
        put_words(&mut one, &[look(*color, *tex), *owner, *plane]);
    }
    assert!(pack_vertices(&vertices, &|| false) == Some(one));
    assert!(pack_vertices(&vertices, &|| true).is_none());
}

/// The shadow map on the card: its depths in a buffer the opaque surfaces' shader reads, sent when the map is another.
struct Cast {
    layout: wgpu::BindGroupLayout,
    /// What is bound where no shadow is cast: a depth nothing reads.
    none: wgpu::BindGroup,
    /// The maps the card holds, the one last drawn with first, and whether the picture is drawn with it.
    held: Vec<(Arc<ShadowMap>, wgpu::BindGroup)>,
    on: bool,
    /// How many times a map's depths were sent, which a test counts.
    #[cfg(test)]
    sent: usize,
}

impl Cast {
    fn new(device: &wgpu::Device, fragment: wgpu::ShaderStages) -> Cast {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bimcraft-3d-shadow"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: fragment,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let none = Cast::bind(device, &layout, &Gpu::storage(device, 4));
        Cast {
            layout,
            none,
            held: Vec::new(),
            on: false,
            #[cfg(test)]
            sent: 0,
        }
    }

    fn bind(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, depths: &wgpu::Buffer) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("bimcraft-3d-shadow"), layout, entries: &[entry(3, depths)] })
    }

    /// Draws with `map`'s depths from now on, sent only where the card holds neither it nor room for it: the two maps last
    /// drawn with stay, so two views with a light each send theirs once. False where the map is the one drawn with already.
    fn hold(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, map: Option<&Arc<ShadowMap>>) -> bool {
        // More than the card binds at once casts nothing: its depths are 4 bytes a texel, 17 MB at the most.
        let fits = |m: &&Arc<ShadowMap>| {
            !m.depths().is_empty() && (m.depths().len() as u64 * 4) <= device.limits().max_storage_buffer_binding_size
        };
        let Some(map) = map.filter(fits) else {
            return std::mem::replace(&mut self.on, false);
        };
        match self.held.iter().position(|(held, _)| Arc::ptr_eq(held, map)) {
            Some(0) => return !std::mem::replace(&mut self.on, true),
            Some(k) => self.held.swap(0, k),
            None => {
                let bytes: &[u8] = bytemuck::cast_slice(map.depths());
                let buffer = Gpu::storage(device, bytes.len() as u64);
                queue.write_buffer(&buffer, 0, bytes);
                #[cfg(test)]
                {
                    self.sent += 1;
                }
                self.held.insert(0, (Arc::clone(map), Cast::bind(device, &self.layout, &buffer)));
                self.held.truncate(2);
            }
        }
        self.on = true;
        true
    }

    /// The map drawn with now, none where no shadow is cast.
    fn current(&self) -> Option<&Arc<ShadowMap>> {
        self.held.first().filter(|_| self.on).map(|(map, _)| map)
    }

    fn bound(&self) -> &wgpu::BindGroup {
        self.held.first().filter(|_| self.on).map_or(&self.none, |(_, bind)| bind)
    }
}

fn put(into: &mut Words, floats: &[f32]) {
    into.extend(floats.iter().flat_map(|f| f.to_ne_bytes()));
}

fn put_words(into: &mut Words, words: &[u32]) {
    into.extend(words.iter().flat_map(|w| w.to_ne_bytes()));
}

fn entry(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource: buffer.as_entire_binding() }
}

/// A unit vector as four 16-bit signed fractions, the last 0.
fn put_unit(into: &mut Words, v: &[f32; 3]) {
    let q = |x: f32| (x.clamp(-1.0, 1.0) * 32767.0).round() as i16;
    into.extend([q(v[0]), q(v[1]), q(v[2]), 0].iter().flat_map(|q| q.to_ne_bytes()));
}

fn rgb(c: Rgb) -> [f32; 3] {
    [c.0, c.1, c.2].map(f32::from)
}

/// Whether the work since `scope` began ran the card out of memory; what else went wrong, as text.
fn out_of_memory(scopes: [wgpu::ErrorScopeGuard; 2]) -> Result<bool, String> {
    let [first, second] = scopes;
    let (memory, other) = (pollster::block_on(second.pop()), pollster::block_on(first.pop()));
    match (memory, other) {
        (Some(_), _) => Ok(true),
        (None, Some(e)) => Err(e.to_string()),
        (None, None) => Ok(false),
    }
}

/// Waits for the device to say whether the work since `scope` began went wrong: validation and out-of-memory errors come back
/// here as text rather than going to the device's handler, which would end the program.
fn caught(scopes: [wgpu::ErrorScopeGuard; 2]) -> Result<(), String> {
    let [first, second] = scopes;
    // Popped in the order they were pushed in reverse.
    let (inner, outer) = (pollster::block_on(second.pop()), pollster::block_on(first.pop()));
    match inner.or(outer) {
        Some(e) => Err(e.to_string()),
        None => Ok(()),
    }
}

fn scopes(device: &wgpu::Device) -> [wgpu::ErrorScopeGuard; 2] {
    [device.push_error_scope(wgpu::ErrorFilter::Validation), device.push_error_scope(wgpu::ErrorFilter::OutOfMemory)]
}

impl Gpu {
    /// The card egui draws on, if it can draw this view: it needs storage buffers in its shaders, which a few older ones lack.
    fn new(state: &RenderState, loss: DeviceLoss) -> Result<Gpu, String> {
        // OpenGL can't read what the shaders need (a depth texture, buffers in a vertex shader), and when it can't wgpu panics in
        // the shader compiler rather than saying so: the card is for the backends that can.
        if state.adapter.get_info().backend == wgpu::Backend::Gl {
            return Err("needs Vulkan, Metal or DirectX 12, and the window is on OpenGL".into());
        }
        // Whatever else a driver's compiler stops at, it is a reason, not a crash.
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            Gpu::from_device(state.device.clone(), state.queue.clone(), loss.clone())
        }));
        loss.alive()?;
        let mut gpu = made.unwrap_or_else(|_| Err("stopped the shader compiler".into()))?;
        gpu.adapter = state.adapter.get_info().name;
        gpu.state = Some(state.clone());
        Ok(gpu)
    }

    /// A card with no window to show it in: a picture is read back, not shown.
    pub(crate) fn from_device(device: wgpu::Device, queue: wgpu::Queue, loss: DeviceLoss) -> Result<Gpu, String> {
        loss.alive()?;
        let limits = device.limits();
        // A surface's pixels read five: its owner, its texture and texels, how it is laid, and the shadow map.
        if limits.max_storage_buffers_per_shader_stage < 5 || limits.max_color_attachment_bytes_per_sample < 20 {
            return Err("it can't read buffers in its shaders".into());
        }
        let guard = scopes(&device);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bimcraft-3d"),
            source: wgpu::ShaderSource::Wgsl(include_str!("gpu.wgsl").into()),
        });
        let buffer = |ty: wgpu::BufferBindingType, binding: u32, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let storage = wgpu::BufferBindingType::Storage { read_only: true };
        let (vertex, fragment) = (wgpu::ShaderStages::VERTEX, wgpu::ShaderStages::FRAGMENT);
        let group0 = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bimcraft-3d-buffers"),
            entries: &[
                // The view's numbers are read by the compute pass that draws points too (`raster.rs`).
                buffer(wgpu::BufferBindingType::Uniform, 0, vertex | fragment | wgpu::ShaderStages::COMPUTE),
                buffer(storage, 1, vertex | fragment),
                buffer(storage, 2, vertex),
                buffer(storage, 3, fragment),
                buffer(storage, 4, fragment),
                buffer(storage, 5, vertex),
                buffer(storage, 6, fragment),
            ],
        });
        let texture = |binding: u32, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            // The opaque depth is read by eye-dome lighting's measure of the nearest too.
            visibility: fragment | wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let (float, uint) = (wgpu::TextureSampleType::Float { filterable: false }, wgpu::TextureSampleType::Uint);
        let group1 = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bimcraft-3d-targets"),
            entries: &[texture(0, float), texture(1, uint), texture(2, wgpu::TextureSampleType::Depth)],
        });
        let group2 = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bimcraft-3d-clear-targets"),
            entries: &[texture(0, float), texture(1, uint), texture(4, wgpu::TextureSampleType::Depth)],
        });
        let layout = |label, groups: &[Option<&wgpu::BindGroupLayout>]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: groups,
                immediate_size: 0,
            })
        };
        let surface_layout = layout("bimcraft-3d-scene", &[Some(&group0)]);
        // The opaque surfaces read the shadow map's depths too, bound second.
        let cast = Cast::new(&device, fragment);
        let cast_layout = layout("bimcraft-3d-shaded", &[Some(&group0), Some(&cast.layout)]);
        let targets_layout = layout("bimcraft-3d-over", &[Some(&group0), Some(&group1)]);
        let picture_layout = layout("bimcraft-3d-picture", &[Some(&group0), Some(&group1), Some(&group2)]);
        let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm16x4, 2 => Snorm16x4, 3 => Uint32, 4 => Uint32, 5 => Uint32];
        let target = |format| Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL });
        let pipeline = |label,
                        layout: &wgpu::PipelineLayout,
                        vs: &'static str,
                        fs: &'static str,
                        buffers: &[Option<wgpu::VertexBufferLayout>],
                        targets: &[Option<wgpu::ColorTargetState>],
                        depth: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some(vs), compilation_options: Default::default(), buffers },
                // A triangle that winds counter-clockwise in the picture faces the camera: `fs_scene` reads which from `front_facing`.
                primitive: wgpu::PrimitiveState { cull_mode: None, front_face: wgpu::FrontFace::Ccw, ..Default::default() },
                depth_stencil: depth.then(|| wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    // Larger is nearer; the first of surfaces as near as each other stays, as in the processor's.
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let vertex_layout =
            wgpu::VertexBufferLayout { array_stride: STRIDE, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attributes };
        let copy_attributes = wgpu::vertex_attr_array![7 => Float32x3, 8 => Float32x3, 9 => Float32x3, 10 => Float32x3, 11 => Uint32, 12 => Uint32, 13 => Uint32];
        let instance_layout =
            wgpu::VertexBufferLayout { array_stride: INSTANCE, step_mode: wgpu::VertexStepMode::Instance, attributes: &copy_attributes };
        let instanced = pipeline(
            "bimcraft-3d-instanced",
            &cast_layout,
            "vs_instanced",
            "fs_scene",
            &[Some(vertex_layout.clone()), Some(instance_layout.clone())],
            &[target(COLOR), target(IDS)],
            true,
        );
        let instanced_cut = pipeline(
            "bimcraft-3d-instanced-cut",
            &cast_layout,
            "vs_instanced",
            "fs_scene_cut",
            &[Some(vertex_layout.clone()), Some(instance_layout.clone())],
            &[target(COLOR), target(IDS)],
            true,
        );
        let scene_cut = pipeline(
            "bimcraft-3d-scene-cut",
            &cast_layout,
            "vs_scene",
            "fs_scene_cut",
            &[Some(vertex_layout.clone())],
            &[target(COLOR), target(IDS)],
            true,
        );
        let instanced_clear = pipeline(
            "bimcraft-3d-instanced-clear",
            &targets_layout,
            "vs_instanced_clear",
            "fs_clear",
            &[Some(vertex_layout.clone()), Some(instance_layout)],
            &[target(COLOR), target(IDS)],
            true,
        );
        let scene = pipeline(
            "bimcraft-3d-scene",
            &cast_layout,
            "vs_scene",
            "fs_scene",
            &[Some(vertex_layout.clone())],
            &[target(COLOR), target(IDS)],
            true,
        );
        let clear = pipeline(
            "bimcraft-3d-clear",
            &targets_layout,
            "vs_scene",
            "fs_clear",
            &[Some(vertex_layout)],
            &[target(COLOR), target(IDS)],
            true,
        );
        let marking = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("bimcraft-3d-marks"),
            layout: Some(&targets_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_marks"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let post = pipeline("bimcraft-3d-post", &picture_layout, "vs_full", "fs_post", &[], &[target(COLOR)], false);
        let lines = pipeline("bimcraft-3d-lines", &targets_layout, "vs_line", "fs_line", &[], &[target(COLOR)], false);
        let wire_attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Uint32];
        let wire_layout =
            wgpu::VertexBufferLayout { array_stride: WIRE, step_mode: wgpu::VertexStepMode::Instance, attributes: &wire_attributes };
        let wires =
            pipeline("bimcraft-3d-wires", &surface_layout, "vs_wire", "fs_wire", &[Some(wire_layout.clone())], &[target(COLOR)], false);
        let wires_tinted = pipeline(
            "bimcraft-3d-wires-tinted",
            &surface_layout,
            "vs_wire_tinted",
            "fs_wire",
            &[Some(wire_layout)],
            &[target(COLOR)],
            false,
        );
        let dot_attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Uint32, 2 => Uint32];
        let dot_layout =
            wgpu::VertexBufferLayout { array_stride: DOT, step_mode: wgpu::VertexStepMode::Instance, attributes: &dot_attributes };
        let dots = pipeline(
            "bimcraft-3d-dots",
            &surface_layout,
            "vs_dot",
            "fs_dot",
            &[Some(dot_layout.clone())],
            &[target(COLOR), target(IDS)],
            true,
        );
        // A scan's points the view sees through, with the surfaces seen through: reading the opaque depth.
        let dots_clear = pipeline(
            "bimcraft-3d-dots-clear",
            &targets_layout,
            "vs_dot",
            "fs_dot_clear",
            &[Some(dot_layout)],
            &[target(COLOR), target(IDS)],
            true,
        );
        // The nodes of scans' indexes: a point in 12 bytes, and the node's numbers bound at its slot for each draw.
        let node_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bimcraft-3d-node"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: vertex | wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(NODE_PARAMS),
                },
                count: None,
            }],
        });
        let nodes_layout = layout("bimcraft-3d-nodes", &[Some(&group0), Some(&node_layout)]);
        let node_attributes = wgpu::vertex_attr_array![0 => Uint32, 1 => Uint32, 2 => Uint32];
        let node_vertices =
            wgpu::VertexBufferLayout { array_stride: NODE, step_mode: wgpu::VertexStepMode::Instance, attributes: &node_attributes };
        let node_pipeline = pipeline(
            "bimcraft-3d-nodes",
            &nodes_layout,
            "vs_node",
            "fs_dot",
            &[Some(node_vertices.clone())],
            &[target(COLOR), target(IDS)],
            true,
        );
        let nodes_clear_layout = layout("bimcraft-3d-nodes-clear", &[Some(&group0), Some(&group1), Some(&node_layout)]);
        let node_clear_pipeline = pipeline(
            "bimcraft-3d-nodes-clear",
            &nodes_clear_layout,
            "vs_node_clear",
            "fs_dot_clear",
            &[Some(node_vertices)],
            &[target(COLOR), target(IDS)],
            true,
        );
        let align = u64::from(limits.min_uniform_buffer_offset_alignment.max(1));
        let stride = NODE_PARAMS.div_ceil(align) * align;
        // Eye-dome lighting's nearest depth, found over the opaque depth.
        let near_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bimcraft-3d-near"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let near = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bimcraft-3d-near"),
            size: 4,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let near_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bimcraft-3d-near"),
            layout: &near_layout,
            entries: &[entry(2, &near)],
        });
        let near_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("bimcraft-3d-near"),
            layout: Some(&layout("bimcraft-3d-near", &[Some(&group0), Some(&group1), Some(&near_layout)])),
            module: &module,
            entry_point: Some("cs_near"),
            compilation_options: Default::default(),
            cache: None,
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bimcraft-3d-globals"),
            size: GLOBALS,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let segments = (Gpu::storage(&device, SEGMENT), SEGMENT);
        caught(guard)?;
        // Points by a compute pass where the device has 64-bit atomics; a card whose compiler refuses it draws quads.
        let guard = scopes(&device);
        let raster = raster::Raster::new(&device, &group0, &node_layout, stride);
        let raster = caught(guard).ok().and(raster);
        loss.alive()?;
        Ok(Gpu {
            device,
            queue,
            loss,
            state: None,
            scene,
            scene_cut,
            instanced_cut,
            instanced,
            instanced_clear,
            clear,
            post,
            lines,
            wires,
            wires_tinted,
            dots,
            dots_clear,
            group0,
            group1,
            group2,
            globals,
            segments,
            caps: None,
            patch: None,
            nodes: Nodes::new(NODE_BYTES.min(limits.max_buffer_size.saturating_mul(4)), stride),
            node_pipeline,
            node_clear_pipeline,
            node_layout,
            raster,
            near,
            near_pipeline,
            near_bind,
            mesh: None,
            parked: None,
            owner: None,
            parked_owner: None,
            upload_worker: None,
            upload_requested: None,
            preloaded: None,
            targets: None,
            has_seen_through: false,
            owner_bounds: None,
            texture: None,
            adapter: String::new(),
            vertex_bytes: VERTEX_BUFFER,
            share_corners: true,
            cull: true,
            budget: FRAME_TRIANGLES,
            card_bytes: u64::MAX,
            full_at: None,
            swapped_ink: false,
            light: None,
            shadow: None,
            cast,
            lit: None,
            see_through: false,
            marks: Vec::new(),
            marking,
        })
    }

    /// The card's name, as the driver gives it.
    pub fn adapter(&self) -> &str {
        &self.adapter
    }

    fn storage(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bimcraft-3d-storage"),
            size: size.max(4),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// The picture last drawn, read back from the card: what a section's picture is made of on its worker.
    pub(crate) fn read_back(&self) -> Result<ReadBack, String> {
        self.loss.alive()?;
        let targets = self.targets.as_ref().ok_or("nothing has been drawn")?;
        let (w, h) = targets.size;
        let guard = scopes(&self.device);
        // Each target into a buffer, its rows as wide as a copy must be.
        let buffer = |texture: &wgpu::Texture, bytes: usize, encoder: &mut wgpu::CommandEncoder| {
            let row = (w as usize * bytes).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("bimcraft-section-read-back"),
                size: (row * h as usize) as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row as u32), rows_per_image: None },
                },
                texture.size(),
            );
            (buffer, row)
        };
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("bimcraft-section-read-back") });
        let (colors, color_row) = buffer(&targets.picture, 4, &mut encoder);
        let (ids, ids_row) = buffer(&targets.ids_texture, 8, &mut encoder);
        self.queue.submit([encoder.finish()]);
        for b in [&colors, &ids] {
            b.slice(..).map_async(wgpu::MapMode::Read, |_| ());
        }
        // The device can be lost while the worker waits for the copies to finish.
        let waited = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.device.poll(wgpu::PollType::wait_indefinitely())));
        let errors = caught(guard);
        self.loss.alive()?;
        waited.map_err(|_| "the card stopped during readback".to_owned())?.map_err(|e| e.to_string())?;
        errors?;
        let rows = |b: &wgpu::Buffer, row: usize, bytes: usize| -> Result<Vec<u8>, String> {
            let mapped = b.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
            Ok(mapped.chunks_exact(row).flat_map(|r| r.get(..w as usize * bytes).unwrap_or_default().to_vec()).collect())
        };
        let rgba = rows(&colors, color_row, 4)?;
        let words: Vec<u32> = rows(&ids, ids_row, 8)?.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
        let ids = words.as_chunks::<2>().0.to_vec();
        Ok(ReadBack { width: w, height: h, rgba, ids })
    }

    /// Where egui finds the last picture drawn.
    pub fn texture(&self) -> Option<TextureId> {
        self.texture
    }

    /// The picture's texture, for a test to read back.
    #[cfg(test)]
    pub(crate) fn picture(&self) -> Option<&wgpu::Texture> {
        self.targets.as_ref().map(|t| &t.picture)
    }

    /// [`draw_cut`](Self::draw_cut), to the mesh's own section box.
    #[cfg(test)]
    pub(crate) fn draw(&mut self, mesh: &Arc<Mesh>, cam: &Camera, tints: &[(Id, Rgb)], ground: Rgb) -> Result<bool, String> {
        self.draw_capped(mesh, cam, tints, ground, mesh.section_box, None)
    }

    /// An edit's patch drawn over its base mesh from now on (none: the mesh alone): only where the mesh drawn is the patch's
    /// base. Its vertices are sent at once (an edit's are few), and the picture is made again.
    pub(crate) fn set_patch(&mut self, patched: Option<&Arc<Patched>>) {
        let same = match (&self.patch, patched) {
            (Some(up), Some(p)) => Arc::ptr_eq(&up.patched, p),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        // The patch before holds the mesh it was over, which after the scene is made whole nothing else does: let go off the
        // interface's thread.
        let up = patched.map(|p| {
            let bytes = pack_vertices(&p.patch.vertices, &|| false).unwrap_or_default();
            let buffer = (!bytes.is_empty()).then(|| {
                let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("bimcraft-3d-patch"),
                    size: bytes.len() as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.queue.write_buffer(&buffer, 0, &bytes);
                buffer
            });
            let count = u32::try_from(p.patch.vertices.len()).unwrap_or(u32::MAX);
            PatchUp { patched: Arc::clone(p), buffer, count, clear_from: u32::try_from(p.patch.clear_from).unwrap_or(count) }
        });
        if let Some(old) = std::mem::replace(&mut self.patch, up) {
            crate::view_worker::drop_later(old);
        }
        // The owners are written again, the patch's after the mesh's, and the picture made again.
        if let Some(up) = &mut self.mesh {
            up.tints = None;
            up.lays = None;
            up.progress = None;
        }
    }

    /// Draws `mesh` as `cam` sees it, `tints` colouring (halfway, and the edges whole) what they name, on `ground` where nothing is,
    /// cut to section box `cut`: the mesh's own, or one being dragged, before its command runs. The picture is in
    /// [`texture`](Self::texture). An error leaves the card with nothing kept: the caller does without it. True when the picture
    /// is the exact one; false while it stands in, or the exact one is on its way: then draw again with the same camera on the
    /// next frame, until it is.
    #[cfg(test)]
    pub fn draw_cut(&mut self, mesh: &Arc<Mesh>, cam: &Camera, tints: &[(Id, Rgb)], ground: Rgb, cut: Cut) -> Result<bool, String> {
        self.draw_capped(mesh, cam, tints, ground, cut, None)
    }

    /// [`draw_cut`](Self::draw_cut), with the caps of section box `cut`: what it cuts, filled.
    pub fn draw_capped(
        &mut self,
        mesh: &Arc<Mesh>,
        cam: &Camera,
        tints: &[(Id, Rgb)],
        ground: Rgb,
        cut: Cut,
        caps: Option<&Arc<Caps>>,
    ) -> Result<bool, String> {
        let drawn = self.loss.alive().and_then(|()| {
            let guard = scopes(&self.device);
            let drawn = self.encode(mesh, cam, tints, ground, cut, caps);
            let full = out_of_memory(guard);
            self.loss.alive()?;
            if let Some(up) = &self.mesh {
                self.card_bytes = self.card_bytes.min(up.room.saturating_add(self.parked_bytes()));
            }
            // Retry an allocation failure with fewer buffers.
            if matches!(full, Ok(true)) && drawn.is_ok() && self.hold_less() {
                return Ok(false);
            }
            match full {
                Ok(true) => Err(TOO_LITTLE.to_string()),
                Ok(false) => drawn,
                Err(e) => Err(e),
            }
        });
        if drawn.is_err() {
            (self.mesh, self.parked, self.parked_owner, self.targets) = (None, None, None, None);
        }
        drawn
    }

    /// Asks the card to hold half of what it does, and starts the picture again: a parked mesh is let go of first. False where it
    /// holds no more than one buffer.
    pub(crate) fn hold_less(&mut self) -> bool {
        if self.parked.take().is_some() {
            self.parked_owner = None;
            return true;
        }
        let Some(up) = &mut self.mesh else { return false };
        let buffers = |up: &Uploaded| KINDS.iter().map(|kind| up.store(*kind).held()).sum::<usize>();
        if buffers(up) < 2 {
            return false;
        }
        up.room = up.held / 2;
        while up.held > up.room && buffers(up) > 1 && up.let_go(&|_, _| false) {}
        up.room = up.room.max(up.held);
        up.progress = None;
        up.wire_stream = None;
        // Nothing is parked here: it went first.
        self.card_bytes = self.card_bytes.min(up.room);
        true
    }

    /// Starts the large first upload away from the interface thread. A result belongs to its exact mesh snapshot.
    /// Tests that call `draw` directly retain the synchronous path there.
    pub(crate) fn prepare_upload(&mut self, ctx: &egui::Context, mesh: &Arc<Mesh>) -> Result<bool, String> {
        self.loss.alive()?;
        if self.mesh.as_ref().is_some_and(|u| Arc::ptr_eq(&u.mesh, mesh)) || self.unpark(mesh) {
            return Ok(true);
        }
        // A mesh sent up beside the one drawn is drawn now; any other is let go. What is let go of (a whole mesh and its
        // buffers) is let go off the interface's thread.
        if let Some(up) = self.preloaded.take() {
            if !Arc::ptr_eq(&up.mesh, mesh) {
                crate::view_worker::drop_later(up);
            } else {
                self.card_bytes = self.card_bytes.min(up.room.saturating_add(self.parked_bytes()));
                if let Some(old) = self.mesh.replace(up) {
                    crate::view_worker::drop_later(old);
                }
                return Ok(true);
            }
        }
        if let Some(done) = self.upload_worker.as_ref().and_then(crate::view_worker::Latest::take)
            && Arc::ptr_eq(&done.mesh, mesh)
        {
            let up = done.uploaded?;
            self.card_bytes = self.card_bytes.min(up.room.saturating_add(self.parked_bytes()));
            if let Some(old) = self.mesh.replace(up) {
                crate::view_worker::drop_later(old);
            }
            return Ok(true);
        }
        if !self.upload_requested.as_ref().is_some_and(|m| Arc::ptr_eq(m, mesh)) {
            if let Some(old) = self.mesh.take() {
                crate::view_worker::drop_later(old);
            }
            let job = UploadJob {
                device: self.device.clone(),
                queue: self.queue.clone(),
                vertex_bytes: self.vertex_bytes,
                share_corners: self.share_corners,
                room: self.room(),
                mesh: Arc::clone(mesh),
            };
            let wake = ctx.clone();
            let worker =
                self.upload_worker.get_or_insert_with(|| crate::view_worker::Latest::new(build_upload, move || wake.request_repaint()));
            worker.request(job);
            self.upload_requested = Some(Arc::clone(mesh));
        }
        if let Some(worker) = &self.upload_worker {
            worker.start()?;
            if let Some(error) = worker.take_error() {
                return Err(error);
            }
            if worker.busy() {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
        }
        Ok(false)
    }

    /// How many bytes of the mesh's own vertices the card holds now.
    #[cfg(test)]
    pub(crate) fn holding(&self) -> u64 {
        self.mesh.as_ref().map_or(0, |up| up.held)
    }

    /// Waits for what was sent to the card to be done, for a measurement.
    #[cfg(test)]
    pub(crate) fn wait(&self) {
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
    }

    /// Destroy the test device and wait for wgpu to deliver its callback once the queue is empty.
    #[cfg(test)]
    pub(crate) fn lose(&self) {
        self.device.destroy();
        self.wait();
    }

    pub(crate) fn suspend_upload(&mut self) {
        self.upload_worker = None;
        self.upload_requested = None;
    }

    pub(crate) fn forget_mesh(&mut self) {
        self.suspend_upload();
        self.mesh = None;
    }

    /// Sets the mesh drawn now aside, kept on the card in place of any parked before, for a view that will show it again: the
    /// next mesh drawn is another's. Drawing it again brings it back without an upload.
    pub(crate) fn park(&mut self) {
        self.suspend_upload();
        if let Some(up) = self.mesh.take() {
            self.parked = Some(up);
            self.parked_owner = self.owner.take();
        }
    }

    /// The card made ready for view `owner` to draw on: its own mesh back where it was parked (the other view's parked in turn),
    /// else another view's set aside. Whether the card held another's: the picture on it is not the view's, which draws again.
    pub(crate) fn hold_for(&mut self, owner: u64) -> bool {
        if self.owner == Some(owner) {
            return false;
        }
        if self.parked_owner == Some(owner) {
            self.suspend_upload();
            std::mem::swap(&mut self.mesh, &mut self.parked);
            std::mem::swap(&mut self.owner, &mut self.parked_owner);
            self.forget_progress();
            return true;
        }
        if self.mesh.is_some() {
            self.park();
        }
        self.owner = Some(owner);
        true
    }

    /// The parked mesh back in place of the one drawn, which is parked in turn, where it is `mesh`: whether it was.
    fn unpark(&mut self, mesh: &Arc<Mesh>) -> bool {
        if !self.parked.as_ref().is_some_and(|u| Arc::ptr_eq(&u.mesh, mesh)) {
            return false;
        }
        std::mem::swap(&mut self.mesh, &mut self.parked);
        std::mem::swap(&mut self.owner, &mut self.parked_owner);
        self.forget_progress();
        true
    }

    /// The nodes of scans' indexes from now on packed as `packing` says (`stream::Packing`; none where no scan's index is
    /// open): those packed otherwise are let go, and the picture drawn again. Whether any packing was let go of: another
    /// view's, which this one's was before it.
    pub(crate) fn node_packing(&mut self, packing: Option<u64>) -> bool {
        if self.nodes.packing == packing {
            return false;
        }
        let n = &mut self.nodes;
        (n.packing, n.drawn, n.version) = (packing, Vec::new(), n.version + 1);
        n.held.clear();
        n.drawn_set.clear();
        self.forget_progress();
        true
    }

    /// Whether the card holds node `key`.
    pub(crate) fn has_node(&self, key: &crate::stream::Key) -> bool {
        self.nodes.held.contains(key)
    }

    /// Sends the nodes waiting in `ready` to the card, first come first, till `most` bytes are sent this frame: those `wanted`
    /// still, for which there is room once the nodes used longest ago and not wanted are let go. What there's no room for is
    /// dropped (the view asks for it again when it moves); where the card runs out, it keeps no more than it holds. How many
    /// went.
    pub(crate) fn upload_nodes(
        &mut self,
        ready: &mut std::collections::VecDeque<crate::stream::Ready>,
        wanted: &std::collections::HashSet<crate::stream::Key>,
        most: u64,
    ) -> usize {
        if ready.is_empty() || self.loss.error().is_some() {
            return 0;
        }
        let guard = scopes(&self.device);
        let (mut sent, mut fresh) = (0, Vec::new());
        let before = self.nodes.held.bytes();
        while sent < most {
            let Some(crate::stream::Ready { key, owner, dots }) = ready.pop_front() else { break };
            let bytes = dots.words.len() as u64 * 4;
            if bytes == 0 || dots.count == 0 || !wanted.contains(&key) || self.nodes.held.contains(&key) {
                continue;
            }
            if u64::from(dots.count) * NODE != bytes || !self.nodes.held.make_room(bytes, self.nodes.budget, &|k| wanted.contains(k)) {
                continue;
            }
            if self.full_at.is_some_and(|at| self.nodes.held.bytes() + bytes > at) {
                self.nodes.budget = self.nodes.held.bytes();
                continue;
            }
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("bimcraft-3d-node"),
                size: bytes,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            });
            let mut words = Words::with_capacity(bytes as usize);
            put_words(&mut words, &dots.words);
            self.queue.write_buffer(&buffer, 0, &words);
            let points = self.raster.as_ref().and_then(|r| r.bind_points(&self.device, &buffer));
            let node = NodeUp { buffer, min: dots.min, step: dots.step, owner, count: dots.count, points };
            self.nodes.held.insert(key, node, bytes);
            fresh.push(key);
            sent += bytes;
        }
        self.queue.submit([]);
        match out_of_memory(guard) {
            Ok(false) => fresh.len(),
            // The card holds no more than it did: from here on, no more than that is asked of it.
            Ok(true) | Err(_) => {
                for key in &fresh {
                    self.nodes.held.remove(key);
                }
                self.nodes.budget = self.nodes.budget.min(before.max(self.nodes.held.bytes()));
                0
            }
        }
    }

    /// The nodes the picture draws from now on: those of `wanted` the card holds, in that order. The version of what it draws,
    /// which changes when that does.
    pub(crate) fn draw_nodes(&mut self, wanted: &[crate::stream::Key]) -> u64 {
        let n = &mut self.nodes;
        let drawn: Vec<crate::stream::Key> = wanted.iter().filter(|k| n.held.contains(k)).copied().collect();
        for k in &drawn {
            n.held.touch(k);
        }
        if drawn != n.drawn {
            n.drawn_set = drawn.iter().copied().collect();
            n.drawn = drawn;
            n.version += 1;
        }
        // Past the budget (lowered, or a view before this one's nodes): what this picture doesn't draw goes, longest unused first;
        // then, still past it, what it draws least needs, from the end of its ranking.
        n.held.make_room(0, n.budget, &|k| n.drawn_set.contains(k));
        while n.held.bytes() > n.budget {
            let Some(k) = n.drawn.pop() else { break };
            n.held.remove(&k);
            n.drawn_set.remove(&k);
            n.version += 1;
        }
        n.version
    }

    /// What the card holds of nodes, bytes, and how many.
    #[cfg(test)]
    pub(crate) fn node_bytes(&self) -> (u64, usize) {
        (self.nodes.held.bytes(), self.nodes.held.len())
    }

    /// The most bytes of nodes the card keeps, for a test.
    #[cfg(test)]
    pub(crate) fn set_node_budget(&mut self, bytes: u64) {
        self.nodes.budget = bytes;
        let n = &mut self.nodes;
        n.held.make_room(0, n.budget, &|k| n.drawn_set.contains(k));
        while n.held.bytes() > n.budget {
            let Some(k) = n.drawn.pop() else { break };
            n.held.remove(&k);
            n.drawn_set.remove(&k);
            n.version += 1;
        }
    }

    /// The targets hold another mesh's surfaces: the one drawn starts its picture again.
    fn forget_progress(&mut self) {
        if let Some(up) = &mut self.mesh {
            up.progress = None;
            up.wire_stream = None;
        }
    }

    /// `mesh` sent up to the card on the worker beside the mesh drawn, which goes on being drawn meanwhile: whether it is there,
    /// so that [`prepare_upload`](Self::prepare_upload) of it draws it at once. An error where the card hasn't room for both
    /// (it is then sent up in place of the one drawn). None lets go of a mesh sent up so.
    pub(crate) fn preload(&mut self, ctx: &egui::Context, mesh: Option<&Arc<Mesh>>) -> Result<bool, String> {
        let Some(mesh) = mesh else {
            self.preloaded = None;
            return Ok(false);
        };
        if self.mesh.as_ref().is_some_and(|u| Arc::ptr_eq(&u.mesh, mesh))
            || self.preloaded.as_ref().is_some_and(|u| Arc::ptr_eq(&u.mesh, mesh))
        {
            return Ok(true);
        }
        if let Some(done) = self.upload_worker.as_ref().and_then(crate::view_worker::Latest::take)
            && Arc::ptr_eq(&done.mesh, mesh)
        {
            self.upload_requested = None;
            self.preloaded = Some(done.uploaded?);
            return Ok(true);
        }
        if !self.upload_requested.as_ref().is_some_and(|m| Arc::ptr_eq(m, mesh)) {
            self.preloaded = None;
            let held = self.mesh.as_ref().map_or(0, |up| up.held);
            let room = self.room();
            let job = UploadJob {
                device: self.device.clone(),
                queue: self.queue.clone(),
                vertex_bytes: self.vertex_bytes,
                share_corners: self.share_corners,
                room: Room { bytes: room.bytes.saturating_sub(held), ..room },
                mesh: Arc::clone(mesh),
            };
            let wake = ctx.clone();
            let worker =
                self.upload_worker.get_or_insert_with(|| crate::view_worker::Latest::new(build_upload, move || wake.request_repaint()));
            worker.request(job);
            self.upload_requested = Some(Arc::clone(mesh));
        }
        if let Some(worker) = &self.upload_worker {
            worker.start()?;
            if let Some(error) = worker.take_error() {
                return Err(error);
            }
            if worker.busy() {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
        }
        Ok(false)
    }

    pub(crate) fn holds_mesh(&self, mesh: &Arc<Mesh>) -> bool {
        self.mesh.as_ref().is_some_and(|up| Arc::ptr_eq(&up.mesh, mesh))
    }

    /// Keep the displayed mesh when the card cannot hold a complete refinement beside it.
    pub(crate) fn preload_refinement(&mut self, ctx: &egui::Context, mesh: &Arc<Mesh>) -> Result<bool, String> {
        self.loss.alive()?;
        let fixed = |m: &Mesh| {
            m.shape_vertices.len() as u64 * STRIDE
                + m.instances.len() as u64 * INSTANCE
                + m.instance_planes.len() as u64 * 4
                + m.texels.len() as u64 * 4
                + m.owners.len() as u64 * OWNER
                + m.skins.len() as u64 * SKIN
        };
        let held = self.mesh.as_ref().map_or(0, |up| up.held + fixed(&up.mesh));
        let needed = fixed(mesh) + mesh.vertices.len() as u64 * STRIDE + mesh.wires.len() as u64 * WIRE + mesh.dots.len() as u64 * DOT;
        if needed > self.room().bytes.saturating_sub(held) {
            return Err(TOO_LITTLE.into());
        }
        let ready = self.preload(ctx, Some(mesh))?;
        if ready
            && self.preloaded.as_ref().is_some_and(|up| {
                KINDS.iter().any(|kind| {
                    let store = up.store(*kind);
                    store.buffers.iter().any(|buffer| buffer.is_none())
                })
            })
        {
            return Err(TOO_LITTLE.into());
        }
        Ok(ready)
    }

    /// Cancel an upload belonging to a superseded refinement.
    pub(crate) fn cancel_upload_for(&mut self, mesh: &Arc<Mesh>) {
        if self.upload_requested.as_ref().is_some_and(|asked| Arc::ptr_eq(asked, mesh)) {
            self.suspend_upload();
        }
        if self.preloaded.as_ref().is_some_and(|up| Arc::ptr_eq(&up.mesh, mesh))
            && let Some(up) = self.preloaded.take()
        {
            crate::view_worker::drop_later(up);
        }
    }

    /// How many bytes of its own vertices the parked mesh holds.
    fn parked_bytes(&self) -> u64 {
        self.parked.as_ref().map_or(0, |up| up.held)
    }

    /// The room a mesh uploaded now has: what the card holds at most, less what the parked one holds.
    fn room(&self) -> Room {
        Room { bytes: self.card_bytes.saturating_sub(self.parked_bytes()), full_at: self.full_at }
    }

    /// Whether the card keeps `mesh` parked, for a test.
    #[cfg(test)]
    pub(crate) fn parks(&self, mesh: &Arc<Mesh>) -> bool {
        self.parked.as_ref().is_some_and(|u| Arc::ptr_eq(&u.mesh, mesh))
    }

    fn encode(
        &mut self,
        mesh: &Arc<Mesh>,
        cam: &Camera,
        tints: &[(Id, Rgb)],
        ground: Rgb,
        cut: Cut,
        caps: Option<&Arc<Caps>>,
    ) -> Result<bool, String> {
        let (w, h) = (cam.width.clamp(1, MAX_SIDE), cam.height.clamp(1, MAX_SIDE));
        if w.max(h) > self.device.limits().max_texture_dimension_2d {
            return Err("the picture is bigger than the card draws".into());
        }
        self.upload(mesh)?;
        self.size(w, h);
        // What the view can see, the rest left out as leaving no pixel; in the order it is drawn either way.
        let seen = if self.cull {
            mesh.visible_cut(cam, cut)
        } else {
            Visible {
                vertices: std::iter::once(0..mesh.vertices.len()).collect(),
                instances: std::iter::once(0..mesh.instances.len()).collect(),
            }
        };
        // The caps, sent again when they or the mesh change; the picture is then made again whatever else stayed.
        let caps = caps.filter(|c| cut.is_some() && !c.is_empty() && !mesh.wireframe);
        let same = match (&self.caps, caps) {
            (Some(up), Some(c)) => Arc::ptr_eq(&up.caps, c) && Arc::ptr_eq(&up.mesh, mesh),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.caps = caps.map(|c| {
                let bytes = cap_bytes(mesh, c);
                let buffer = (!bytes.is_empty()).then(|| {
                    let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("bimcraft-3d-caps"),
                        size: bytes.len() as u64,
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    self.queue.write_buffer(&buffer, 0, &bytes);
                    buffer
                });
                CapsUp { caps: Arc::clone(c), mesh: Arc::clone(mesh), buffer, count: (c.tris.len() * 3) as u32 }
            });
            if let Some(up) = &mut self.mesh {
                up.progress = None;
            }
        }
        // The shadow map, sent when it is another; the picture is then made again whatever else stayed.
        let shadow = self.shadow.clone().filter(|_| !mesh.wireframe);
        let lit = Some(self.light.unwrap_or(mesh.light));
        let relit = std::mem::replace(&mut self.lit, lit) != lit;
        if (self.cast.hold(&self.device, &self.queue, shadow.as_ref()) || relit)
            && let Some(up) = &mut self.mesh
        {
            up.progress = None;
        }
        let (device, queue, full_at) = (&self.device, &self.queue, self.full_at);
        let write = |buffer: &wgpu::Buffer, bytes: &[u8]| {
            if !bytes.is_empty() {
                queue.write_buffer(buffer, 0, bytes);
            }
        };
        let (Some(up), Some(targets)) = (&mut self.mesh, &self.targets) else { return Err("nothing to draw on".into()) };
        // An edit's patch over this mesh, if it is the patch's base.
        let patch = self.patch.as_ref().filter(|p| Arc::ptr_eq(&p.patched.base, mesh));
        // Each owner's edge, how much of it shows, and its tint: written again only when the tints change. With a patch, the
        // mesh's then the patch's, those it names gone with an edge's `w` below 0, which the shader leaves out.
        if up.tints.as_deref() != Some(tints) {
            let tinted: BTreeMap<Id, Rgb> = tints.iter().copied().collect();
            let listed: Vec<(Owner, bool)> = match patch {
                Some(p) => p.patched.owners(),
                None => mesh.owners.iter().map(|o| (*o, false)).collect(),
            };
            let mut owners = Words::with_capacity(listed.len() * OWNER as usize);
            for (o, hidden) in &listed {
                let (e, t) = (rgb(o.edge), tinted.get(&o.id));
                let c = t.map_or([0.0; 3], |c| rgb(*c));
                let shows = if *hidden { -1.0 } else { 1.0 - f32::from(o.transparency) / 100.0 };
                put(
                    &mut owners,
                    &[
                        e[0],
                        e[1],
                        e[2],
                        shows,
                        c[0],
                        c[1],
                        c[2],
                        if t.is_some() { 1.0 } else { 0.0 },
                        o.frame[0],
                        o.frame[1],
                        o.frame[2],
                        o.frame[3],
                    ],
                );
            }
            if owners.len() as u64 > up.owners.size() {
                up.owners = Gpu::storage(device, owners.len() as u64);
                up.bind = None;
            }
            write(&up.owners, &owners);
            up.tints = Some(tints.to_vec());
        }
        // How its curved surfaces are laid, and its patch's: once for the mesh and once for each patch, never as the camera turns.
        let lays = up.lays.take().unwrap_or_else(|| {
            up.bind = None;
            let mut words = Words::new();
            match patch {
                Some(p) => p.patched.lays().for_each(|l| put_words(&mut words, &l.words())),
                None => mesh.lays.iter().for_each(|l| put_words(&mut words, &l.words())),
            }
            // An array in a shader is at least one element long.
            let buffer = Gpu::storage(device, (words.len() as u64).max(LAY));
            write(&buffer, &words);
            buffer
        });
        up.lays = Some(lays.clone());
        // Each skin as the zoom looks it up: written again only when a level changes.
        let lookups = mesh.lookups(cam);
        if lookups != up.lookups {
            let mut skins = Words::new();
            for words in &lookups {
                put_words(&mut skins, words);
            }
            write(&up.skins, &skins);
            up.lookups = lookups;
        }
        // Each mark's lines, from the mesh's origin so that f32 holds them.
        let mut lines = Words::new();
        let mut count = 0u32;
        // The components' model lines (FE-15), as thin as a mark's thin lines: with a patch, the mesh's but those of what it
        // names gone, and the patch's.
        let strokes = patch.map_or_else(|| mesh.strokes_cut(tints, cut), |p| p.patched.strokes_cut(tints, cut));
        for ([a, b], c) in strokes {
            let Some([a, b]) = cam.in_front(a, b) else { continue };
            let rel = |p: &[f64; 3]| std::array::from_fn::<f32, 3, _>(|i| (p[i] - mesh.origin[i]) as f32);
            let (a, b, c) = (rel(&a), rel(&b), rgb(c));
            put(&mut lines, &[a[0], a[1], a[2], 1.0, b[0], b[1], b[2], 0.0, c[0], c[1], c[2], 0.0]);
            count += 1;
        }
        let model_lines = count;
        for marks in mesh.marks_cut(cam, tints, cut) {
            let c = rgb(marks.color);
            for ([a, b], wide) in &marks.lines {
                let rel = |p: &[f64; 3]| std::array::from_fn::<f32, 3, _>(|i| (p[i] - mesh.origin[i]) as f32);
                let (a, b) = (rel(a), rel(b));
                put(&mut lines, &[a[0], a[1], a[2], f32::from(*wide), b[0], b[1], b[2], 0.0, c[0], c[1], c[2], 0.0]);
                count += 1;
            }
        }
        // The caps' outlines and patterns, in their colours or their elements' tints.
        for ([a, b], c, owner) in self.caps.as_ref().map_or(&[][..], |up| &up.caps.lines[..]) {
            let c = rgb(tints.iter().find(|(id, _)| id == owner).map_or(*c, |(_, t)| *t));
            let rel = |p: &[f64; 3]| std::array::from_fn::<f32, 3, _>(|i| (p[i] - mesh.origin[i]) as f32);
            let (a, b) = (rel(a), rel(b));
            put(&mut lines, &[a[0], a[1], a[2], 1.0, b[0], b[1], b[2], 0.0, c[0], c[1], c[2], 0.0]);
            count += 1;
        }
        if lines.len() as u64 > self.segments.1 {
            self.segments = (Gpu::storage(device, lines.len() as u64), lines.len() as u64);
            up.bind = None;
        }
        write(&self.segments.0, &lines);
        // The view: scaled so that a mm is as many pixels in clip space as in the picture, and the mesh's depth is 0 to 1.
        let view = mesh.view(cam);
        let (width, height) = (w as f32, h as f32);
        // A scan seen through is too: its points, and its nodes.
        let through = up.clear_from < up.count
            || patch.is_some_and(|p| p.clear_from < p.count)
            || mesh.shapes.iter().any(|s| s.clear_from < s.vertices.end && !s.instances.is_empty())
            || !mesh.clear_owners.is_empty();
        self.has_seen_through = through;
        let mut globals = Words::new();
        // In perspective, a mm a mm in front of the eye: the focal length.
        let across = view.perspective.map_or(view.scale, |p| p.focal);
        put(&mut globals, &[view.right[0], view.right[1], view.right[2], 2.0 * across / width]);
        put(&mut globals, &[view.up[0], view.up[1], view.up[2], 2.0 * across / height]);
        put(&mut globals, &[view.back[0], view.back[1], view.back[2], 0.5 / view.depth]);
        put(&mut globals, &[view.target[0], view.target[1], view.target[2], view.scale]);
        let swapped = if mesh.lines && self.swapped_ink { 1.0 } else { 0.0 };
        put(&mut globals, &[mesh.origin[0] as f32, mesh.origin[1] as f32, mesh.origin[2] as f32, swapped]);
        put(&mut globals, &[rgb(ground)[0], rgb(ground)[1], rgb(ground)[2], if mesh.lines { 1.0 } else { 0.0 }]);
        // 1.5 px, as the processor lets a line show through a surface that near.
        let slack = view.perspective.map_or(1.5 / view.scale * 0.5 / view.depth, |p| 1.5 / p.focal);
        put(&mut globals, &[width, height, slack, if through { 1.0 } else { 0.0 }]);
        let lens = view.perspective.map_or([0.0; 4], |p| [p.focal, p.eye, p.a, p.b]);
        put(&mut globals, &lens);
        // The view's edges, silhouettes and ambient shadows, as the processor draws them.
        let d = mesh.display;
        let silhouette = d.silhouette.min(bimcraft_core::view3d::MAX_SILHOUETTE) as f32;
        // The fourth: 1 for a background of the view's own, 2 for eye-dome lighting, 3 for both.
        let flags = if self.see_through { 1.0 } else { 0.0 } + if d.eye_dome { 2.0 } else { 0.0 };
        put(&mut globals, &[if d.edges { 1.0 } else { 0.0 }, silhouette, if d.ambient_shadows { 1.0 } else { 0.0 }, flags]);
        // The section box from the mesh's origin, as a surface's point is.
        let (lo, hi) = cut.unwrap_or_default();
        let from = |p: [f64; 3]| std::array::from_fn::<f32, 3, _>(|i| (p[i] - mesh.origin[i]) as f32);
        let (lo, hi) = (from(lo), from(hi));
        put(&mut globals, &[lo[0], lo[1], lo[2], if cut.is_some() { 1.0 } else { 0.0 }]);
        // The nearest depth in the picture, which eye-dome lighting in a parallel view finds on the card (`cs_near`).
        put(&mut globals, &[hi[0], hi[1], hi[2], 0.0]);
        // The marks, from the mesh's origin; a mark not there is drawn nowhere.
        for k in 0..MARKS {
            match self.marks.get(k) {
                Some(m) => {
                    let o = from(m.origin);
                    let f = |v: [f64; 3]| v.map(|x| x as f32);
                    let (a, u) = (f(m.axes.0), f(m.axes.1));
                    let c = |c: [u8; 4]| c.map(|x| f32::from(x) / 255.0);
                    put(&mut globals, &[o[0], o[1], o[2], 1.0]);
                    put(&mut globals, &[a[0], a[1], a[2], m.step as f32]);
                    put(&mut globals, &[u[0], u[1], u[2], m.edge_width as f32]);
                    put(&mut globals, &[m.lo.0 as f32, m.lo.1 as f32, m.hi.0 as f32, m.hi.1 as f32]);
                    for colour in [m.fill, m.grid, m.edge] {
                        put(&mut globals, &c(colour));
                    }
                }
                None => put(&mut globals, &[0.0; 28]),
            }
        }
        let marked = !self.marks.is_empty();
        // The view's light, where it stands in the model: after the marks, so nothing before it moves.
        let light = match self.light.unwrap_or(mesh.light) {
            bimcraft_core::view3d::light::Lit::Viewer => [0.0; 4],
            bimcraft_core::view3d::light::Lit::From(l) => {
                [l[0] as f32, l[1] as f32, l[2] as f32, bimcraft_core::view3d::light::FILL as f32]
            }
        };
        put(&mut globals, &light);
        // The cast shadows' map, where it lies from the mesh's origin (`shadow::Frame`), and what its test is made with.
        match self.cast.current().filter(|_| light[3] > 0.0) {
            Some(map) => {
                use bimcraft_core::view3d::shadow;
                let (f, (wide, high)) = (map.frame(), map.size());
                let v = |p: [f64; 3], w: f64| [p[0] as f32, p[1] as f32, p[2] as f32, w as f32];
                let at: [f64; 3] = std::array::from_fn(|i| f.target[i] - mesh.origin[i]);
                put(&mut globals, &v(f.right, f.scale));
                put(&mut globals, &v(f.up, map.texel()));
                put(&mut globals, &v(f.back, 1.0));
                put(&mut globals, &v(at, 0.0));
                put(&mut globals, &[wide as f32, high as f32, 0.0, 0.0]);
                put(&mut globals, &v([shadow::OUT_SQUARE, shadow::OUT_EDGE_ON, shadow::DEPTH_SPARE], shadow::HIDDEN_LINE_TONE));
            }
            None => put(&mut globals, &[0.0; 24]),
        }
        write(&self.globals, &globals);
        // Nodes of scans' indexes the picture draws and the targets don't hold yet are drawn over them; but the picture is drawn
        // again where the view sees through something (what is seen through lies over what is opaque in front of it), and
        // where it no longer draws a node the targets hold.
        let nodes_shown = !mesh.wireframe;
        let fresh = nodes_shown && self.nodes.drawn.iter().any(|k| !self.nodes.in_targets.contains(k));
        if (fresh && through) || self.nodes.in_targets.iter().any(|k| !self.nodes.drawn_set.contains(k)) {
            up.progress = None;
        }
        // What this frame draws of the surfaces: nothing where they are drawn already for this camera (a tint changes only the
        // picture); the next part of the exact drawing while the camera stays; else, the camera moved, all it sees if that fits
        // in a frame, or the nearest of it and a box for each of the rest, finished exactly once the camera stays.
        let budget = self.budget.max(1);
        // A picture's points are few enough that they are all drawn: what is left of a frame is the surfaces'.
        let dots = mesh.dots.len();
        let frame = match &up.progress {
            Some((c, k, Stage::Exact { done, total })) if c == cam && *k == cut && done >= total => Frame::Picture,
            Some((c, k, Stage::Exact { done, .. })) if c == cam && *k == cut => Frame::Exact(*done),
            Some((c, k, Stage::Moving)) if c == cam && *k == cut => Frame::Exact(0),
            _ if mesh.cost(&seen).saturating_add(dots) <= budget
                && seen.vertices.iter().all(|r| up.vertices.holds(r))
                && up.dots.holds(&(0..mesh.dots.len())) =>
            {
                Frame::Exact(0)
            }
            _ => Frame::Moving,
        };
        let limit = self.vertex_bytes.min(device.limits().max_buffer_size);
        let (draws, first) = match frame {
            Frame::Picture => (Vec::new(), false),
            Frame::Exact(done) => {
                let all = surfaces(mesh, up, queue, device, &seen, &[], limit);
                let total: usize = all.iter().map(|(_, d)| d.cost()).sum();
                // A budget's worth, or as much as the card holds at once, what it has drawn let go for what comes next: the
                // picture is in the targets, whatever is held, so however little it holds it comes to the same one.
                let mut end = done.saturating_add(budget).min(total);
                let part = loop {
                    let part = part_of(&all, done, end);
                    let wanted = up.wanted_by(&part);
                    let bytes: u64 = wanted.iter().map(|(kind, k)| up.store(*kind).bytes_of(*k)).sum();
                    if bytes <= up.room {
                        let keep = |kind: Kind, k: usize| wanted.contains(&(kind, k));
                        let mut whole = true;
                        for &one in &wanted {
                            whole &= up.bring_in((device, queue), mesh, one, &keep, full_at)?;
                        }
                        if whole {
                            break part;
                        }
                    }
                    if end <= done.saturating_add(1) {
                        return Err(TOO_LITTLE.into());
                    }
                    end = done + ((end - done) / 2).max(1);
                };
                up.progress = Some((*cam, cut, Stage::Exact { done: end, total }));
                (part, done == 0)
            }
            Frame::Moving => {
                // A buffer a frame, the nearest the view wants and the card doesn't hold, in place of one the view doesn't see;
                // then the points, where there's room with what the view sees.
                let seen_now: Vec<usize> = seen.vertices.iter().flat_map(|r| up.vertices.of(r)).collect();
                let keep = |kind: Kind, k: usize| kind == Kind::Own && seen_now.contains(&k);
                let next = mesh.nearest_not_held(cam, &seen, &|r| up.vertices.holds(r));
                if let Some(next) = next {
                    for k in up.vertices.of(&next) {
                        up.bring_in((device, queue), mesh, (Kind::Own, k), &keep, full_at)?;
                    }
                } else if let Some(k) = up.dots.buffers.iter().position(Option::is_none) {
                    let keep_points = |kind: Kind, n: usize| kind == Kind::Dots || keep(kind, n);
                    up.bring_in((device, queue), mesh, (Kind::Dots, k), &keep_points, full_at)?;
                }
                let near = mesh.nearest_first_held(cam, &seen, budget.saturating_sub(dots), &|r| up.vertices.holds(r));
                up.progress = Some((*cam, cut, Stage::Moving));
                (surfaces(mesh, up, queue, device, &near.seen, &near.stand_ins, limit), true)
            }
        };
        let node_draws: Vec<crate::stream::Key> = match (nodes_shown, first) {
            (false, _) => Vec::new(),
            (true, true) => self.nodes.drawn.clone(),
            (true, false) => self.nodes.drawn.iter().filter(|k| !self.nodes.in_targets.contains(k)).copied().collect(),
        };
        if first {
            self.nodes.in_targets.clear();
        }
        self.nodes.in_targets.extend(node_draws.iter().copied());
        // Each node at its slot of the nodes' numbers, those of scans seen through apart: drawn with the surfaces seen through.
        let seen_through = |key: &crate::stream::Key| self.nodes.held.get(key).is_some_and(|n| mesh.clear_owners.contains(&n.owner));
        type Slotted = Vec<(usize, crate::stream::Key)>;
        let (clear_nodes, opaque_nodes): (Slotted, Slotted) = node_draws.iter().copied().enumerate().partition(|(_, k)| seen_through(k));
        // The points by a compute pass where the card has it and this frame can (`raster.rs`): no more owners than it has slots,
        // and every buffer one a shader may read; else as quads.
        let mut owners: Vec<u32> = Vec::new();
        let dot_draws: Vec<std::ops::Range<usize>> = draws
            .iter()
            .filter_map(|(clear, d)| match d {
                Draw::Dots(range) if !clear => Some(range.clone()),
                _ => None,
            })
            .collect();
        let mut by_compute = false;
        let mut point_binds: Vec<(std::ops::Range<u32>, wgpu::BindGroup)> = Vec::new();
        if let Some(raster) = self.raster.as_mut().filter(|_| raster::Raster::fits(device, (w, h)))
            && let Some(mesh_owners) = if dot_draws.is_empty() { Some(Vec::new()) } else { raster.dot_owners(mesh).map(<[u32]>::to_vec) }
        {
            owners = mesh_owners;
            for (_, key) in &opaque_nodes {
                if let Some(n) = self.nodes.held.get(key)
                    && !owners.contains(&n.owner)
                {
                    owners.push(n.owner);
                }
            }
            by_compute = owners.len() <= raster::SLOTS
                && opaque_nodes.iter().all(|(_, k)| self.nodes.held.get(k).is_none_or(|n| n.points.is_some()));
            for range in if by_compute { &dot_draws[..] } else { &[] } {
                for (k, part) in spans(up.dots.per, range.start as u64..range.end as u64) {
                    match up.dots.buffers.get(k).and_then(Option::as_ref).and_then(|b| raster.bind_points(device, b)) {
                        Some(bound) => point_binds.push((part, bound)),
                        None => by_compute = false,
                    }
                }
            }
        }
        if !by_compute || !clear_nodes.is_empty() {
            self.nodes.write_params(device, queue, &self.node_layout, &node_draws);
        }
        let complete = matches!(up.progress, Some((_, _, Stage::Exact { done, total })) if done >= total);
        // The picture is made again when the surfaces are whole, exact or standing in; while the exact ones are on their way it
        // stays what the camera last showed.
        let picture = complete || frame == Frame::Moving;
        let bind = up
            .bind
            .get_or_insert_with(|| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("bimcraft-3d-buffers"),
                    layout: &self.group0,
                    entries: &[
                        entry(0, &self.globals),
                        entry(1, &up.owners),
                        entry(2, &self.segments.0),
                        entry(3, &up.skins),
                        entry(4, &up.texels),
                        entry(5, &up.planes),
                        entry(6, &lays),
                    ],
                })
            })
            .clone();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("bimcraft-3d") });
        // The opaque surfaces, then (when the view sees through any) those seen through, the nearest in front of them: begun
        // afresh in a frame's first part, and carried on in the same targets in the next.
        let load = if first { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load };
        let depth_load = if first { wgpu::LoadOp::Clear(0.0) } else { wgpu::LoadOp::Load };
        for (clear, color, ids, z) in
            [(false, &targets.color, &targets.ids, &targets.depth), (true, &targets.clear_color, &targets.clear_ids, &targets.clear_depth)]
        {
            let nodes_here = if clear { &clear_nodes } else { &opaque_nodes };
            if (clear && !through) || (!first && !draws.iter().any(|(c, _)| *c == clear) && nodes_here.is_empty()) {
                continue;
            }
            let attachment = |view| wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(if clear { "bimcraft-3d-seen-through" } else { "bimcraft-3d-surfaces" }),
                color_attachments: &[Some(attachment(color)), Some(attachment(ids))],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: z,
                    depth_ops: Some(wgpu::Operations { load: depth_load, store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let (own, copies) = match (clear, cut.is_some()) {
                (true, _) => (&self.clear, &self.instanced_clear),
                (false, true) => (&self.scene_cut, &self.instanced_cut),
                (false, false) => (&self.scene, &self.instanced),
            };
            let mut set = None;
            for (_, draw) in draws.iter().filter(|(c, _)| *c == clear) {
                let pipeline = match draw {
                    Draw::Own(_) => own,
                    Draw::Copies { .. } => copies,
                    Draw::Dots(_) if clear => &self.dots_clear,
                    Draw::Dots(_) => &self.dots,
                };
                if set != Some(pipeline as *const wgpu::RenderPipeline) {
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &bind, &[]);
                    // What is seen through reads the opaque depth, which the opaque pass wrote; an opaque surface, the
                    // shadow map.
                    if clear {
                        pass.set_bind_group(1, &targets.bind, &[]);
                    } else if matches!(draw, Draw::Own(_) | Draw::Copies { .. }) {
                        pass.set_bind_group(1, self.cast.bound(), &[]);
                    }
                    set = Some(pipeline as *const wgpu::RenderPipeline);
                }
                match draw {
                    Draw::Own(range) => {
                        for (k, part) in spans(up.vertices.per, range.start as u64..range.end as u64) {
                            if let Some(Some(buffer)) = up.vertices.buffers.get(k) {
                                pass.set_vertex_buffer(0, buffer.slice(..));
                                // Where its corners are shared, the same corners through their indices.
                                match up.vertices.indices.get(k) {
                                    Some(Some(indices)) => {
                                        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                                        pass.draw_indexed(part, 0, 0..1);
                                    }
                                    _ => pass.draw(part, 0..1),
                                }
                            }
                        }
                    }
                    Draw::Copies { corners, from, copies } => {
                        let Some(shapes) = &up.shape_vertices else { continue };
                        pass.set_vertex_buffer(0, shapes.slice(..));
                        let one = match from {
                            From::Mesh => None,
                            From::Seen => up.seen.as_ref().map(|(b, _)| b),
                            From::StandIns => up.stand_ins.as_ref().map(|(b, _)| b),
                        };
                        match (from, one) {
                            (From::Mesh, _) => {
                                for (k, part) in spans(up.instances_per, copies.start as u64..copies.end as u64) {
                                    if let Some(buffer) = up.instances.get(k) {
                                        pass.set_vertex_buffer(1, buffer.slice(..));
                                        pass.draw(corners.clone(), part);
                                    }
                                }
                            }
                            (_, Some(buffer)) => {
                                pass.set_vertex_buffer(1, buffer.slice(..));
                                pass.draw(corners.clone(), copies.start as u32..copies.end as u32);
                            }
                            (_, None) => {}
                        }
                    }
                    // Drawn by the compute pass after this one.
                    Draw::Dots(_) if by_compute && !clear => {}
                    Draw::Dots(range) => {
                        for (k, part) in spans(up.dots.per, range.start as u64..range.end as u64) {
                            if let Some(Some(buffer)) = up.dots.buffers.get(k) {
                                pass.set_vertex_buffer(0, buffer.slice(..));
                                pass.draw(0..6, part);
                            }
                        }
                    }
                }
            }
            // An edit's patch, once a picture, after the mesh's own: its opaque surfaces, then those seen through.
            if first && let Some(PatchUp { buffer: Some(buffer), count, clear_from, .. }) = patch {
                let part = if clear { *clear_from..*count } else { 0..*clear_from };
                if !part.is_empty() {
                    pass.set_pipeline(own);
                    pass.set_bind_group(0, &bind, &[]);
                    if clear {
                        pass.set_bind_group(1, &targets.bind, &[]);
                    } else {
                        pass.set_bind_group(1, self.cast.bound(), &[]);
                    }
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(part, 0..1);
                }
            }
            // The section box's caps, once a picture, with the opaque surfaces: on the box's faces, which they aren't cut to.
            if !clear
                && first
                && let Some(CapsUp { buffer: Some(buffer), count, .. }) = &self.caps
            {
                pass.set_pipeline(&self.scene);
                pass.set_bind_group(0, &bind, &[]);
                pass.set_bind_group(1, self.cast.bound(), &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*count, 0..1);
            }
            // The nodes of scans' indexes, after the mesh's own points and cut as theirs are: all of them in a picture's first
            // part, else those not in the targets yet, drawn over what is there.
            // Those of scans seen through, with what is seen through: reading the opaque depth, their numbers bound third.
            if (clear || !by_compute)
                && let Some((_, _, params)) = self.nodes.params.as_ref().filter(|_| !nodes_here.is_empty())
            {
                pass.set_pipeline(if clear { &self.node_clear_pipeline } else { &self.node_pipeline });
                pass.set_bind_group(0, &bind, &[]);
                if clear {
                    pass.set_bind_group(1, &targets.bind, &[]);
                }
                for &(slot, key) in nodes_here {
                    let Some(node) = self.nodes.held.get(&key) else { continue };
                    pass.set_bind_group(if clear { 2 } else { 1 }, params, &[(slot as u64 * self.nodes.stride) as u32]);
                    pass.set_vertex_buffer(0, node.buffer.slice(..));
                    pass.draw(0..6, 0..node.count);
                }
            }
            drop(pass);
            // The points by a compute pass, the mesh's and the nodes', into the opaque targets where nearer than what they hold:
            // before what is seen through, which reads their depth.
            if !clear
                && by_compute
                && let Some(raster) = self.raster.as_mut()
            {
                let mut jobs: Vec<raster::Job<'_>> = point_binds
                    .iter()
                    .map(|(part, bound)| raster::Job {
                        points: bound,
                        min: [0.0; 3],
                        step: [0.0; 3],
                        owner: 0,
                        first: part.start,
                        count: part.end.saturating_sub(part.start),
                        mesh: true,
                    })
                    .collect();
                for (_, key) in &opaque_nodes {
                    if let Some(n) = self.nodes.held.get(key)
                        && let Some(points) = &n.points
                    {
                        jobs.push(raster::Job { points, min: n.min, step: n.step, owner: n.owner, first: 0, count: n.count, mesh: false });
                    }
                }
                raster.draw((device, queue), &mut encoder, &bind, &self.node_layout, (color, ids, z), (w, h), &jobs, &owners);
            }
        }
        if !picture {
            self.queue.submit([encoder.finish()]);
            return Ok(false);
        }
        // A wireframe past what the card holds: what it holds stands in on a moved view, and the exact picture is drawn a part at a
        // time into the colour target, shown once it is whole.
        let lines = mesh.wires.len() as u64;
        let streams = mesh.wireframe && lines > 0 && up.wires.count * WIRE > up.room;
        let mut stands_in = false;
        if streams {
            let key = (*cam, cut, tints.to_vec(), (self.swapped_ink, self.see_through), self.marks.clone());
            let passes: &[&wgpu::RenderPipeline] = if tints.is_empty() { &[&self.wires] } else { &[&self.wires, &self.wires_tinted] };
            let buffers = up.wires.buffers.len();
            let total = buffers * passes.len();
            match up.wire_stream.as_ref().filter(|stream| stream.key == key).map(|stream| stream.done) {
                Some(done) if done >= total => return Ok(true),
                Some(done) => {
                    // As many parts as it holds at once and a frame's budget lets it draw, what it has drawn let go.
                    let (mut end, mut bytes, mut drawn) = (done, 0, 0);
                    let mut wanted: Vec<usize> = Vec::new();
                    while end < total {
                        let k = end % buffers;
                        let (size, count) = (up.wires.bytes_of(k), (up.wires.bytes_of(k) / WIRE) as usize);
                        let fresh = !wanted.contains(&k);
                        if end > done && ((fresh && bytes + size > up.room) || (drawn + count) * 2 > budget) {
                            break;
                        }
                        if fresh {
                            bytes += size;
                            wanted.push(k);
                        }
                        drawn += count;
                        end += 1;
                    }
                    let keep = |kind: Kind, k: usize| kind == Kind::Wires && wanted.contains(&k);
                    for &k in &wanted {
                        if !up.bring_in((device, queue), mesh, (Kind::Wires, k), &keep, full_at)? {
                            // It held less than it said: try again, for less, next frame; a buffer alone it can't hold at all.
                            if wanted.len() == 1 {
                                return Err(TOO_LITTLE.into());
                            }
                            self.queue.submit([encoder.finish()]);
                            return Ok(false);
                        }
                    }
                    let paper = if swapped > 0.5 { 26.0 / 255.0 } else { 1.0 };
                    let load = if done == 0 && self.see_through {
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                    } else if done == 0 {
                        wgpu::LoadOp::Clear(wgpu::Color { r: paper, g: paper, b: paper, a: 1.0 })
                    } else {
                        wgpu::LoadOp::Load
                    };
                    {
                        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("wires, a part"),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: &targets.color,
                                depth_slice: None,
                                resolve_target: None,
                                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                            })],
                            depth_stencil_attachment: None,
                            timestamp_writes: None,
                            occlusion_query_set: None,
                            multiview_mask: None,
                        });
                        pass.set_bind_group(0, &bind, &[]);
                        for part in done..end {
                            if let Some((pipeline, Some(Some(buffer)))) =
                                passes.get(part / buffers).zip(Some(up.wires.buffers.get(part % buffers)))
                            {
                                pass.set_pipeline(pipeline);
                                pass.set_vertex_buffer(0, buffer.slice(..));
                                pass.draw(0..6, 0..(up.wires.bytes_of(part % buffers) / WIRE) as u32);
                            }
                        }
                    }
                    let whole = end >= total;
                    if whole {
                        let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
                        encoder.copy_texture_to_texture(targets.color_texture.as_image_copy(), targets.picture.as_image_copy(), size);
                        if model_lines > 0 {
                            draw_model_wires(&self.lines, targets, &mut encoder, &bind, model_lines);
                        }
                        if marked {
                            mark(&self.marking, targets, &mut encoder, &bind);
                        }
                    }
                    up.wire_stream = Some(WireStream { key, done: end });
                    self.queue.submit([encoder.finish()]);
                    return Ok(whole);
                }
                None => {
                    up.wire_stream = Some(WireStream { key, done: 0 });
                    stands_in = true;
                }
            }
        } else if mesh.wireframe {
            let keep = |kind: Kind, _: usize| kind == Kind::Wires;
            for k in 0..up.wires.buffers.len() {
                up.bring_in((device, queue), mesh, (Kind::Wires, k), &keep, full_at)?;
            }
        }
        // Eye-dome lighting in a parallel view measures the distance of each point from the nearest thing in the picture: found
        // here, and put in the view's numbers for the edges' pass to read.
        let points = !mesh.dots.is_empty() || !self.nodes.drawn.is_empty();
        if d.eye_dome && points && view.perspective.is_none() {
            encoder.clear_buffer(&self.near, 0, None);
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("nearest"), timestamp_writes: None });
                pass.set_pipeline(&self.near_pipeline);
                pass.set_bind_group(0, &bind, &[]);
                pass.set_bind_group(1, &targets.bind, &[]);
                pass.set_bind_group(2, &self.near_bind, &[]);
                pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
            }
            encoder.copy_buffer_to_buffer(&self.near, 0, &self.globals, NEAREST_AT, 4);
        }
        for (name, pipeline, load, instances) in
            [("edges", &self.post, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), 1), ("levels", &self.lines, wgpu::LoadOp::Load, count)]
        {
            if instances == 0 {
                continue;
            }
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(name),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.picture_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.set_bind_group(1, &targets.bind, &[]);
            if name == "edges" {
                pass.set_bind_group(2, &targets.clear_bind, &[]);
            }
            // The edges are one triangle over the whole picture; the levels' lines two to a segment.
            let first = if mesh.wireframe && name == "levels" { model_lines } else { 0 };
            pass.draw(0..if name == "edges" { 3 } else { 6 }, first..instances);
        }
        // A wireframe's edges over the paper, in their order, and then those tinted over them.
        if mesh.wireframe && !mesh.wires.is_empty() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("wires"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.picture_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let passes: &[&wgpu::RenderPipeline] = if tints.is_empty() { &[&self.wires] } else { &[&self.wires, &self.wires_tinted] };
            for pipeline in passes {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &bind, &[]);
                for (k, part) in spans(up.wires.per, 0..lines) {
                    if let Some(Some(buffer)) = up.wires.buffers.get(k) {
                        pass.set_vertex_buffer(0, buffer.slice(..));
                        pass.draw(0..6, part);
                    }
                }
            }
        }
        if mesh.wireframe && model_lines > 0 {
            draw_model_wires(&self.lines, targets, &mut encoder, &bind, model_lines);
        }
        if marked {
            mark(&self.marking, targets, &mut encoder, &bind);
        }
        self.queue.submit([encoder.finish()]);
        Ok(complete && !stands_in)
    }
}

/// The components' model lines (FE-15) over the picture in `targets`, `count` of them, through `pipeline` (the lines'): after a
/// wireframe's surface edges, those drawn in batches too, so that no edge covers them.
fn draw_model_wires(
    pipeline: &wgpu::RenderPipeline,
    targets: &Targets,
    encoder: &mut wgpu::CommandEncoder,
    bind: &wgpu::BindGroup,
    count: u32,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("model lines"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &targets.picture_view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind, &[]);
    pass.set_bind_group(1, &targets.bind, &[]);
    pass.draw(0..6, 0..count);
}

/// Pass 5: the marks over the picture in `targets`, where nothing opaque is nearer, through pipeline `marking`.
fn mark(marking: &wgpu::RenderPipeline, targets: &Targets, encoder: &mut wgpu::CommandEncoder, bind: &wgpu::BindGroup) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("marks"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &targets.picture_view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(marking);
    pass.set_bind_group(0, bind, &[]);
    pass.set_bind_group(1, &targets.bind, &[]);
    pass.draw(0..3, 0..1);
}

impl Gpu {
    /// Puts `mesh` on the card, unless it's there already.
    fn upload(&mut self, mesh: &Arc<Mesh>) -> Result<(), String> {
        if self.mesh.as_ref().is_some_and(|u| Arc::ptr_eq(&u.mesh, mesh)) || self.unpark(mesh) {
            return Ok(());
        }
        self.mesh = None;
        let room = self.room();
        self.mesh = Some(Self::make_uploaded(&self.device, &self.queue, (self.vertex_bytes, self.share_corners), room, mesh, &|| false)?);
        Ok(())
    }

    fn make_uploaded(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        (vertex_bytes, share_corners): (u64, bool),
        room: Room,
        mesh: &Arc<Mesh>,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<Uploaded, String> {
        let binding = device.limits().max_storage_buffer_binding_size;
        if mesh.texels.len() as u64 * 4 > binding
            || mesh.owners.len() as u64 * OWNER > binding
            || mesh.lays.len() as u64 * LAY > binding
            || mesh.instance_planes.len() as u64 * 4 > binding
        {
            return Err("the model is bigger than the card holds".into());
        }
        if mesh.shape_vertices.len() as u64 * STRIDE > device.limits().max_buffer_size {
            return Err("the model's shapes are bigger than a buffer the card holds".into());
        }
        // Whole triangles to a buffer, written and sent one at a time, so that what waits to go up is one buffer's.
        let per = (vertex_bytes.min(device.limits().max_buffer_size) / STRIDE / 3).max(1) * 3;
        // As many as the card holds; the rest come when a view wants them.
        let (mut held, mut most) = (0u64, room.bytes);
        let limit = vertex_bytes.min(device.limits().max_buffer_size);
        let mut fill = |kind: Kind, count: usize, per: u64, stride: u64| -> Result<Store, String> {
            let mut store = Store::new(per, count as u64, stride, share_corners && kind == Kind::Own);
            for k in 0..count.div_ceil(per as usize) {
                if cancelled() {
                    return Err("3D upload was cancelled".into());
                }
                // Made first, so what it takes is known, held or not.
                let packed = match store_bytes(mesh, kind, (k, per as usize), store.share, cancelled) {
                    Ok(packed) => packed,
                    Err(Hold::Failed(e)) => return Err(e),
                    Err(Hold::Full) => return Err(TOO_LITTLE.into()),
                };
                store.sized(k, packed.size());
                if held + packed.size() > most {
                    store.set(k, None);
                    continue;
                }
                let made = hold(device, queue, (&packed, kind), held, room.full_at);
                match made {
                    Ok(one) => {
                        held += one.size;
                        store.set(k, Some(one));
                    }
                    Err(Hold::Full) => {
                        most = held;
                        store.set(k, None);
                    }
                    Err(Hold::Failed(e)) => return Err(e),
                }
            }
            Ok(store)
        };
        let vertices = fill(Kind::Own, mesh.vertices.len(), per, STRIDE)?;
        let wires = fill(Kind::Wires, mesh.wires.len(), (limit / WIRE).max(3), WIRE)?;
        let dots = fill(Kind::Dots, mesh.dots.len(), (limit / DOT).max(3), DOT)?;
        if held == 0 && !(mesh.vertices.is_empty() && mesh.wires.is_empty() && mesh.dots.is_empty()) {
            return Err(TOO_LITTLE.into());
        }
        let mut bytes = Words::new();
        if cancelled() {
            return Err("3D upload was cancelled".into());
        }
        let vertex_buffer = |label: &str, bytes: &[u8]| {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: bytes.len() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&buffer, 0, bytes);
            buffer
        };
        // The shapes, each vertex in its family's axes.
        let shape_vertices = match (!mesh.shape_vertices.is_empty()).then(|| pack_vertices(&mesh.shape_vertices, cancelled)) {
            Some(Some(bytes)) => Some(vertex_buffer("bimcraft-3d-shapes", &bytes)),
            Some(None) => return Err("3D upload was cancelled".into()),
            None => None,
        };
        // The copies, each knowing where its shape's vertices start, so that a vertex's index finds its triangle's plane.
        let instances_per = (vertex_bytes.min(device.limits().max_buffer_size) / INSTANCE).max(3);
        let mut instances = Vec::new();
        let starts: Vec<u32> =
            mesh.shapes.iter().flat_map(|s| std::iter::repeat_n((s.vertices.start / 3) as u32, s.instances.len())).collect();
        for (part, starts) in mesh.instances.chunks(instances_per as usize).zip(starts.chunks(instances_per as usize)) {
            if cancelled() {
                return Err("3D upload was cancelled".into());
            }
            bytes.clear();
            for (c, start) in part.iter().zip(starts) {
                put_copy(&mut bytes, c, *start);
            }
            instances.push(vertex_buffer("bimcraft-3d-instances", &bytes));
            queue.submit([]);
        }
        let planes = Gpu::storage(device, mesh.instance_planes.len() as u64 * 4);
        if !mesh.instance_planes.is_empty() {
            let mut words = Words::with_capacity(mesh.instance_planes.len() * 4);
            put_words(&mut words, &mesh.instance_planes);
            queue.write_buffer(&planes, 0, &words);
        }
        let texels = Gpu::storage(device, mesh.texels.len() as u64 * 4);
        let mut words = Words::with_capacity(mesh.texels.len() * 4);
        put_words(&mut words, &mesh.texels);
        if !words.is_empty() {
            queue.write_buffer(&texels, 0, &words);
        }
        Ok(Uploaded {
            mesh: Arc::clone(mesh),
            vertices,
            held,
            room: most,
            count: mesh.vertices.len() as u64,
            clear_from: mesh.clear_from.min(mesh.vertices.len()) as u64,
            shape_vertices,
            instances,
            instances_per,
            wires,
            wire_stream: None,
            dots,
            seen: None,
            seen_runs: Vec::new(),
            seen_shapes: Vec::new(),
            stand_ins: None,
            progress: None,
            planes,
            tints: None,
            lays: None,
            lookups: Vec::new(),
            bind: None,
            // An array in a shader is at least one element long.
            owners: Gpu::storage(device, mesh.owners.len().max(1) as u64 * OWNER),
            skins: Gpu::storage(device, mesh.skins.len().max(1) as u64 * SKIN),
            texels,
        })
    }

    /// Targets of `w` by `h` pixels, made again where the picture's size changed, and put in egui's reach.
    fn size(&mut self, w: u32, h: u32) {
        if self.targets.as_ref().is_some_and(|t| t.size == (w, h)) {
            return;
        }
        // New targets hold no surfaces yet.
        if let Some(up) = &mut self.mesh {
            up.progress = None;
            up.wire_stream = None;
        }
        let texture = |label: &str, format: wgpu::TextureFormat, usage: wgpu::TextureUsages| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let (render, sampled) = (wgpu::TextureUsages::RENDER_ATTACHMENT, wgpu::TextureUsages::TEXTURE_BINDING);
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        let color_texture = texture("bimcraft-3d-color", COLOR, render | sampled | wgpu::TextureUsages::COPY_SRC);
        let ids_texture = texture("bimcraft-3d-ids", IDS, render | sampled | wgpu::TextureUsages::COPY_SRC);
        let (color, ids, depth) = (view(&color_texture), view(&ids_texture), view(&texture("bimcraft-3d-depth", DEPTH, render | sampled)));
        let (clear_color, clear_ids, clear_depth) = (
            view(&texture("bimcraft-3d-clear-color", COLOR, render | sampled)),
            view(&texture("bimcraft-3d-clear-ids", IDS, render | sampled)),
            view(&texture("bimcraft-3d-clear-depth", DEPTH, render | sampled)),
        );
        let picture =
            texture("bimcraft-3d-picture", COLOR, render | sampled | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST);
        let picture_view = view(&picture);
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bimcraft-3d-targets"),
            layout: &self.group1,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&color) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&ids) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&depth) },
            ],
        });
        let clear_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bimcraft-3d-clear-targets"),
            layout: &self.group2,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&clear_color) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&clear_ids) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&clear_depth) },
            ],
        });
        if let Some(state) = &self.state {
            let mut renderer = state.renderer.write();
            match self.texture {
                Some(id) => renderer.update_egui_texture_from_wgpu_texture(&self.device, &picture_view, wgpu::FilterMode::Nearest, id),
                None => self.texture = Some(renderer.register_native_texture(&self.device, &picture_view, wgpu::FilterMode::Nearest)),
            }
        }
        self.targets = Some(Targets {
            size: (w, h),
            color,
            color_texture,
            ids,
            ids_texture,
            depth,
            clear_color,
            clear_ids,
            clear_depth,
            picture,
            picture_view,
            bind,
            clear_bind,
        });
    }
}

/// How many pixels may differ between one picture drawn two ways, on a card of this kind. A real card must match to the byte. The
/// software card on Windows' CI has differed by one pixel, in a different test from run to run, so it is allowed a few.
#[cfg(test)]
pub(crate) fn pixels_that_may_differ_on(kind: wgpu::DeviceType) -> usize {
    if kind == wgpu::DeviceType::Cpu { 4 } else { 0 }
}

/// [`pixels_that_may_differ_on`] the card a test here gets, the one `headless` asks for.
#[cfg(test)]
pub(crate) fn pixels_that_may_differ() -> usize {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        flags: wgpu::InstanceFlags::empty(),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .map_or(0, |adapter| pixels_that_may_differ_on(adapter.get_info().device_type))
}

/// Gives a test on a software card that card alone until the test's thread ends; a real card is shared. D3D12 hands every device
/// made on one adapter the same one, so the tests' cards on Windows' CI were one WARP device, its pipelines made and drawn from
/// four threads at once, which a window's one card never is; and WARP's shader compiler read out of bounds
/// (`PixelJitProgram::ClassifyVars`) and took the test binary down in about one run in five.
#[cfg(test)]
pub(crate) fn alone_on(kind: wgpu::DeviceType) {
    static SOFTWARE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    alone_with(kind, &SOFTWARE);
}

/// `alone_on` with the lock that stands for the card, so that the test of it needn't wait for the tests that draw.
#[cfg(test)]
fn alone_with(kind: wgpu::DeviceType, card: &'static std::sync::Mutex<()>) {
    use std::sync::{MutexGuard, PoisonError};
    thread_local!(static HELD: std::cell::RefCell<Option<MutexGuard<'static, ()>>> = const { std::cell::RefCell::new(None) });
    if kind == wgpu::DeviceType::Cpu {
        HELD.with_borrow_mut(|held| {
            if held.is_none() {
                *held = Some(card.lock().unwrap_or_else(PoisonError::into_inner));
            }
        });
    }
}

/// The machine's graphics card with no window to show on, for tests; none on a runner that has no adapter (those tests say so
/// and pass).
#[cfg(test)]
pub(crate) fn headless() -> Option<Gpu> {
    // Without the debug names a debug build gives each object: tests make cards side by side, and the Vulkan loader looks a name's
    // device up in lists it doesn't lock against another thread making or dropping an instance, which crashes one run in a few.
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        flags: wgpu::InstanceFlags::empty(),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
    // OpenGL is not the card's (see `Gpu::new`).
    if adapter.get_info().backend == wgpu::Backend::Gl {
        return None;
    }
    alone_on(adapter.get_info().device_type);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: limits_for(&adapter, wgpu::Limits::default()),
        required_features: features_for(&adapter, wgpu::Features::empty()),
        ..Default::default()
    }))
    .ok()?;
    let loss = DeviceLoss::watch(&device);
    match Gpu::from_device(device, queue, loss) {
        Ok(gpu) => Some(gpu),
        // A software adapter may lack what the card needs; a real one that can't draw is a bug to hear about.
        Err(_) if adapter.get_info().device_type == wgpu::DeviceType::Cpu => None,
        Err(e) => panic!("{} can't draw the 3D view: {e}", adapter.get_info().name),
    }
}

/// A card for tests, as a section's worker is given the window's: its device and queue.
#[cfg(test)]
pub(crate) fn headless_device() -> Option<crate::section_worker::Device> {
    let gpu = headless()?;
    Some(crate::section_worker::Device { device: gpu.device.clone(), queue: gpu.queue.clone(), loss: gpu.loss.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bimcraft_core::engine::Session;
    use bimcraft_core::graphics::Look;
    use bimcraft_core::render::PAPER;
    use bimcraft_core::view3d::{AZIMUTH, ELEVATION, Scene};

    #[test]
    fn only_a_software_card_may_differ_by_a_few_pixels_and_a_real_one_must_match_to_the_byte() {
        for real in [wgpu::DeviceType::DiscreteGpu, wgpu::DeviceType::IntegratedGpu, wgpu::DeviceType::VirtualGpu] {
            assert_eq!(pixels_that_may_differ_on(real), 0, "{real:?}");
        }
        assert_eq!(pixels_that_may_differ_on(wgpu::DeviceType::Cpu), 4);
    }

    #[test]
    fn a_software_card_is_one_test_s_until_its_thread_ends_and_a_real_one_is_shared() {
        use std::sync::mpsc::channel;
        use std::time::Duration;
        // A lock of its own: the drawing tests queue for the real one, on a slow machine for longer than this waits.
        static CARD: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let (held, holding) = channel();
        let (end, ending) = channel::<()>();
        let first = std::thread::spawn(move || {
            alone_with(wgpu::DeviceType::Cpu, &CARD);
            alone_with(wgpu::DeviceType::Cpu, &CARD);
            held.send(()).unwrap();
            ending.recv().ok();
        });
        holding.recv().unwrap();
        std::thread::spawn(|| alone_with(wgpu::DeviceType::DiscreteGpu, &CARD)).join().unwrap();
        let (got, getting) = channel();
        let second = std::thread::spawn(move || {
            alone_with(wgpu::DeviceType::Cpu, &CARD);
            got.send(()).unwrap();
        });
        assert!(getting.recv_timeout(Duration::from_millis(200)).is_err(), "two tests held the software card");
        end.send(()).unwrap();
        first.join().unwrap();
        getting.recv_timeout(Duration::from_secs(10)).unwrap();
        second.join().unwrap();
    }

    /// DirectX 12's FXC compiler refuses a function that can end without returning a value, and a last `discard` is such an end:
    /// no pipeline, so a window on it has no card at all. Vulkan and Metal take it, so a card here never finds this one out.
    #[test]
    fn no_shader_function_ends_in_a_discard_which_directx_refuses() {
        let lines: Vec<&str> = include_str!("gpu.wgsl").lines().collect();
        let ends: Vec<usize> = lines
            .windows(2)
            .enumerate()
            .filter(|(_, pair)| pair[0].trim() == "discard;" && pair[1] == "}")
            .map(|(line, _)| line + 1)
            .collect();
        assert!(ends.is_empty(), "gpu.wgsl: a function ends in a discard at line {ends:?}");
    }

    /// The shader is whole and valid WGSL, as the card's compiler would find it: checked here without a card.
    #[test]
    fn the_shader_parses_and_validates_without_a_card() {
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(include_str!("gpu.wgsl"))
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(include_str!("gpu.wgsl"))));
        let mut validator = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::default());
        validator.validate(&module).unwrap_or_else(|e| panic!("{e:?}"));
        for entry in ["vs_node", "vs_dot", "fs_dot", "fs_post", "cs_near"] {
            assert!(module.entry_points.iter().any(|e| e.name == entry), "{entry}");
        }
    }

    /// The compute path's shader (`gpu.wgsl` and `points.wgsl` after it) is valid WGSL on a card with 64-bit integers and their
    /// atomic least and greatest, and on no less: it is compiled only on a card that has them.
    #[test]
    fn the_points_shader_validates_with_64_bit_atomics_and_only_with_them() {
        use wgpu::naga;
        use wgpu::naga::valid::Capabilities;
        let source = concat!(include_str!("gpu.wgsl"), "\n", include_str!("gpu/points.wgsl"));
        let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
        let atomics = Capabilities::SHADER_INT64 | Capabilities::SHADER_INT64_ATOMIC_MIN_MAX;
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), atomics).validate(&module).unwrap_or_else(|e| panic!("{e:?}"));
        for entry in ["cs_points", "fs_points", "vs_full"] {
            assert!(module.entry_points.iter().any(|e| e.name == entry), "{entry}");
        }
        for less in [Capabilities::default(), Capabilities::SHADER_INT64, Capabilities::SHADER_INT64_ATOMIC_MIN_MAX] {
            let refused = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), less).validate(&module);
            assert!(refused.is_err(), "validated with {less:?}");
        }
        // The features a device is asked for are those the capabilities stand for.
        assert_eq!(raster::point_features(), wgpu::Features::SHADER_INT64 | wgpu::Features::SHADER_INT64_ATOMIC_MIN_MAX);
        assert_eq!(points_drawn_by(wgpu::Features::empty()), "quads");
        assert_eq!(points_drawn_by(raster::point_features()), "a compute pass with 64-bit atomics");
    }

    /// The last picture's ids: each pixel's plane and owner.
    fn read_ids(gpu: &Gpu) -> Vec<[u32; 2]> {
        let texture = &gpu.targets.as_ref().expect("a picture drawn").ids_texture;
        let (w, h) = (texture.width() as usize, texture.height() as usize);
        let row = (w * 8).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (row * h) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row as u32), rows_per_image: None },
            },
            texture.size(),
        );
        gpu.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| ());
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("the card finishes");
        let mapped = buffer.slice(..).get_mapped_range().expect("a mapped buffer");
        mapped
            .chunks_exact(row)
            .flat_map(|r| {
                r[..w * 8]
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .map(|c| [u32::from_le_bytes([c[0], c[1], c[2], c[3]]), u32::from_le_bytes([c[4], c[5], c[6], c[7]])])
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// The picture's pixels as rows of red, green, blue and alpha.
    fn read(gpu: &Gpu) -> Vec<u8> {
        let texture = gpu.picture().expect("a picture drawn");
        let (w, h) = (texture.width() as usize, texture.height() as usize);
        let row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (row * h) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row as u32), rows_per_image: None },
            },
            texture.size(),
        );
        gpu.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| ());
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("the card finishes");
        let mapped = buffer.slice(..).get_mapped_range().expect("a mapped buffer");
        mapped.chunks_exact(row).flat_map(|r| r[..w * 4].to_vec()).collect()
    }

    /// Whether the card's picture of `s`'s 3D view, with `tints`, is the processor's: no more than one pixel in 200 further
    /// than six levels of a channel from it.
    fn draws_as_the_processor(gpu: &mut Gpu, s: &Session, tints: &[(Id, Rgb)]) {
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        draws_through(gpu, s, tints, scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look));
    }

    /// [`draws_as_the_processor`] through `cam`.
    fn draws_through(gpu: &mut Gpu, s: &Session, tints: &[(Id, Rgb)], cam: Camera) {
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let cpu = scene.render_in(&cam, tints, &look);
        gpu.draw(&mesh, &cam, tints, PAPER).unwrap();
        let pixels = read(gpu);
        assert_eq!(pixels.len(), cpu.rgba.len());
        let far = |a: &[u8], b: &[u8]| a[..3].iter().zip(&b[..3]).any(|(x, y)| x.abs_diff(*y) > 6);
        let wrong: Vec<usize> = (0..pixels.len() / 4).filter(|&k| far(&pixels[4 * k..4 * k + 4], &cpu.rgba[4 * k..4 * k + 4])).collect();
        // DUMP=<folder> keeps both pictures, and the pixels that differ, as raw rows of red, green, blue and alpha.
        if let Ok(dir) = std::env::var("DUMP") {
            let raw = |name: &str, rgba: &[u8]| std::fs::write(format!("{dir}/{name}.rgba"), rgba).unwrap();
            raw("card", &pixels);
            raw("processor", &cpu.rgba);
            let mut diff = vec![0u8; pixels.len()];
            for &k in &wrong {
                diff[4 * k..4 * k + 4].copy_from_slice(&[255, 0, 0, 255]);
            }
            raw("difference", &diff);
        }
        assert!(wrong.len() * 200 < pixels.len() / 4, "{} of {} pixels differ from the processor's picture", wrong.len(), pixels.len() / 4);
    }

    /// Cast shadows on the card are the processor's: the card is handed the map the scene keeps and looks it up as the core
    /// does. Shaded and hidden line, turned round, in perspective, and under a section box, whose caps take them too.
    #[test]
    fn the_card_casts_the_shadows_the_processor_does() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's shadows are not compared");
            return;
        };
        let mut s = sample();
        let shadowed = |gpu: &mut Gpu, s: &Session, cam: Option<Camera>| {
            let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
            let bimcraft_core::view3d::light::Lit::From(toward) = look.lit() else { panic!("a light in the model") };
            gpu.shadow = scene.shadow_map(&look, toward, &|| false);
            assert!(gpu.shadow.is_some(), "the sample house casts");
            let cam = cam.unwrap_or_else(|| scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look));
            draws_through(gpu, s, &[], cam);
            (scene, look)
        };
        for style in ["shaded", "hidden_line"] {
            s.execute("visual_style", &serde_json::json!({"style": style})).unwrap();
            s.execute("graphic_display_options", &serde_json::json!({"light": {"azimuth": 200, "altitude": 35}, "cast_shadows": true}))
                .unwrap();
            let (scene, look) = shadowed(&mut gpu, &s, None);
            let with = read(&gpu);
            for azimuth in [AZIMUTH + 90.0, AZIMUTH + 180.0] {
                shadowed(&mut gpu, &s, Some(scene.fit_in(azimuth, ELEVATION, 640, 480, &look)));
            }
            let lens = Camera { lens: Some(bimcraft_core::view3d::LENS), ..scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look) };
            shadowed(&mut gpu, &s, Some(scene.fit_from(lens, &look)));
            // And it is another picture than the one with no map handed over.
            gpu.shadow = None;
            gpu.draw(&Arc::new(Mesh::new(&scene, &look).unwrap()), &scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look), &[], PAPER).unwrap();
            let without = read(&gpu);
            let changed = with.as_chunks::<4>().0.iter().zip(without.as_chunks::<4>().0).filter(|(a, b)| a != b).count();
            assert!(changed > 300, "{style}: {changed} pixels are in shadow");
        }
        // A building cut open by a section box, from outside and from a room inside it: what the box cut away casts nothing,
        // and a face seen from behind is tested from the side seen.
        cut_through(&mut s, [0.6, 0.7, 0.45]);
        let (scene, look) = shadowed(&mut gpu, &s, None);
        let cam =
            scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look) }, &look);
        shadowed(&mut gpu, &s, Some(inside(&s, cam)));
    }

    /// A light handed over for a mesh and a camera the card has drawn makes the picture again: the surfaces in its targets
    /// were lit by the one before.
    #[test]
    fn another_light_draws_the_surfaces_again_though_mesh_and_camera_stay() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's light is not compared");
            return;
        };
        let s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        gpu.draw(&mesh, &cam, &[], PAPER).unwrap();
        let viewer = read(&gpu);
        gpu.light = Some(bimcraft_core::view3d::light::Lit::From(bimcraft_core::view3d::light::toward(20.0, 10.0)));
        gpu.draw(&mesh, &cam, &[], PAPER).unwrap();
        assert!(viewer != read(&gpu), "the picture is lit from the new side");
    }

    /// The card is sent a shadow map once: turning the camera sends nothing, another map is sent, and none lets go of it.
    #[test]
    fn a_shadow_map_goes_to_the_card_once_however_the_camera_turns() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's shadows are not counted");
            return;
        };
        let mut s = sample();
        s.execute("graphic_display_options", &serde_json::json!({"light": {"azimuth": 200, "altitude": 35}, "cast_shadows": true}))
            .unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let map = |azimuth: f64| scene.shadow_map(&look, bimcraft_core::view3d::light::toward(azimuth, 35.0), &|| false);
        gpu.shadow = map(200.0);
        for azimuth in [AZIMUTH, AZIMUTH + 40.0, AZIMUTH + 170.0, AZIMUTH] {
            gpu.draw(&mesh, &scene.fit_in(azimuth, ELEVATION, 640, 480, &look), &[], PAPER).unwrap();
        }
        assert_eq!(gpu.cast.sent, 1, "one map, sent once for four cameras");
        // The scene hands the same map again: nothing is sent.
        gpu.shadow = map(200.0);
        gpu.draw(&mesh, &scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look), &[], PAPER).unwrap();
        assert_eq!(gpu.cast.sent, 1);
        let before = read(&gpu);
        // A map for another light is another map; the picture is made again though the camera stayed.
        let other = map(20.0);
        gpu.shadow = other.clone();
        gpu.draw(&mesh, &scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look), &[], PAPER).unwrap();
        assert_eq!(gpu.cast.sent, 2);
        assert!(before != read(&gpu), "the shadows fall another way");
        // Two views with a light each, drawn in turn: the card holds both maps and is sent neither again.
        for _ in 0..3 {
            gpu.shadow = map(200.0);
            gpu.draw(&mesh, &scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look), &[], PAPER).unwrap();
            assert!(before == read(&gpu), "the first view's shadows again");
            gpu.shadow = other.clone();
            gpu.draw(&mesh, &scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look), &[], PAPER).unwrap();
        }
        assert_eq!(gpu.cast.sent, 2);
        // None handed over: none cast, and the maps stay for when they are.
        gpu.shadow = None;
        gpu.draw(&mesh, &scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look), &[], PAPER).unwrap();
        assert!(before != read(&gpu));
        gpu.shadow = map(200.0);
        gpu.draw(&mesh, &scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look), &[], PAPER).unwrap();
        assert!(before == read(&gpu) && gpu.cast.sent == 2);
    }

    /// A vertex takes 40 bytes on the card: its colour and its texture are one word, as a textured face shows its texture and
    /// never its colour.
    #[test]
    fn a_vertex_holds_its_colour_or_its_texture_in_one_word() {
        let v = |color: u32, tex: u32| Vertex {
            position: [1.0, 2.0, 3.0],
            normal: [0.0, 0.0, 1.0],
            face: [0.0, 0.0, 1.0],
            color,
            owner: 7,
            plane: 9,
            tex,
        };
        let bytes = pack_vertices(&[v(0x00ab_cdef, 0), v(0x0012_3456, 5)], &|| false).unwrap();
        assert_eq!(STRIDE, 40);
        assert_eq!(bytes.len(), 2 * 40);
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        assert_eq!([word(28), word(32), word(36)], [0x00ab_cdef, 7, 9], "a colour, its owner and its plane");
        assert_eq!(word(40 + 28), TEXTURED | 5, "a texture, its colour left out");
    }

    /// Corners that repeat within a run are held once, and each corner's index finds its own bytes: where none repeat, the
    /// corners stay as they are, as indices would only add to them.
    #[test]
    fn corners_that_repeat_are_held_once_and_each_index_finds_its_own() {
        let v = |x: f32, plane: u32| Vertex {
            position: [x, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            face: [0.0, 0.0, 1.0],
            color: 0x0080_8080,
            owner: 1,
            plane,
            tex: 0,
        };
        // Quads of two triangles, each sharing two corners; the third quad's on another plane, so nothing of it is shared
        // with the first.
        let mut corners = Vec::new();
        for (x, plane) in [(0.0, 1), (10.0, 1), (0.0, 2)] {
            let [a, b, c, d] = [v(x, plane), v(x + 1.0, plane), v(x + 2.0, plane), v(x + 3.0, plane)];
            corners.extend([a, b, c, a, c, d]);
        }
        let bytes = pack_vertices(&corners, &|| false).unwrap();
        let shared = share_corners(bytes.clone(), &|| false).unwrap();
        let indices = shared.indices.as_ref().expect("shared");
        assert_eq!(shared.bytes.len(), 12 * STRIDE as usize, "each corner once");
        assert_eq!(indices.len(), corners.len() * 4);
        let stride = STRIDE as usize;
        for (k, i) in indices.as_chunks::<4>().0.iter().enumerate() {
            let i = u32::from_ne_bytes(*i) as usize;
            assert_eq!(shared.bytes[i * stride..(i + 1) * stride], bytes[k * stride..(k + 1) * stride], "corner {k}");
        }
        assert!(shared.size() < bytes.len() as u64);
        // Nothing repeats: as it was.
        let lone: Vec<Vertex> = (0..9).map(|k| v(k as f32, 1)).collect();
        let bytes = pack_vertices(&lone, &|| false).unwrap();
        let kept = share_corners(bytes.clone(), &|| false).unwrap();
        assert!(kept.indices.is_none() && kept.bytes == bytes);
        assert!(share_corners(bytes, &|| true).is_none(), "abandoned");
    }

    /// The card draws from corners held once exactly the bytes it draws from each triangle's own, in less: whole and split
    /// across buffers, seen through and in hidden line.
    #[test]
    fn corners_held_once_draw_the_bytes_of_each_triangle_s_own_in_less() {
        let Some(mut own) = headless() else { return };
        let Some(mut shared) = headless() else { return };
        let Some(mut split) = headless() else { return };
        own.share_corners = false;
        split.vertex_bytes = STRIDE * 3 * 25;
        let mut s = with_copies();
        for step in ["shaded", "seen through", "hidden line"] {
            match step {
                "seen through" => {
                    s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"walls": {"transparency": 50}}})).unwrap();
                }
                "hidden line" => {
                    s.execute("visual_style", &serde_json::json!({"style": "hidden_line"})).unwrap();
                }
                _ => {}
            }
            let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
            let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
            let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
            let tints = [(mesh.owners[0].id, Rgb(0, 120, 215))];
            for gpu in [&mut own, &mut shared, &mut split] {
                gpu.draw(&mesh, &cam, &tints, PAPER).unwrap();
                gpu.wait();
            }
            assert_eq!(read(&own), read(&shared), "{step}");
            assert_eq!(read(&own), read(&split), "{step}, split");
            assert!(split.mesh.as_ref().unwrap().vertices.buffers.len() > 3, "{step}: split");
            assert_eq!(own.holding(), mesh.vertices.len() as u64 * STRIDE, "{step}: each corner its own");
            assert!(shared.holding() * 4 < own.holding() * 3, "{step}: {} against {}", shared.holding(), own.holding());
        }
    }

    fn sample() -> Session {
        let mut s = Session::new();
        s.script(bimcraft_core::sample::SAMPLE).unwrap();
        s
    }

    #[test]
    fn visible_bounds_on_the_card_match_its_visible_owner_pixels() {
        use bimcraft_core::geom::P2;
        let Some(mut gpu) = headless() else { return };
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[-1600,0],[1600,0]]}
               wall {"points": [[-1600,600],[1600,600]]}
               wall {"points": [[1000,1200],[1900,1200]]}"#,
        )
        .unwrap();
        let walls: Vec<_> = s.model.elements.iter().filter(|(_, e)| e.category() == "wall").map(|(id, _)| *id).collect();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let cam = Camera::parallel_at([0.0, -5000.0, 1500.0], [0.0, 0.0, 1500.0], 0.08, 385, 213);
        assert!(gpu.draw_capped(&mesh, &cam, &[], PAPER, None, None).unwrap());
        assert!(!gpu.has_seen_through);
        let ids = mesh.owners.iter().map(|o| o.id).collect();
        let pending = gpu.visible_owner_bounds(&egui::Context::default(), &ids).unwrap().unwrap();
        gpu.wait();
        let bounds = pending.poll(&gpu).unwrap().unwrap();
        let mut pixels = BTreeMap::<Id, (P2, P2)>::new();
        for (i, [_, owner]) in read_ids(&gpu).into_iter().enumerate() {
            let Some(id) = owner.checked_sub(1).and_then(|o| mesh.owners.get(o as usize)).map(|o| o.id) else { continue };
            let x = (i % cam.width as usize) as f64;
            let y = (i / cam.width as usize) as f64;
            let (lo, hi) = pixels.entry(id).or_insert((P2(x, y), P2(x + 1.0, y + 1.0)));
            (*lo, *hi) = (P2(lo.0.min(x), lo.1.min(y)), P2(hi.0.max(x + 1.0), hi.1.max(y + 1.0)));
        }
        assert!(pixels.contains_key(&walls[0]));
        assert!(!pixels.contains_key(&walls[1]), "the wall behind is completely occluded");
        assert!(pixels.contains_key(&walls[2]));
        assert_eq!(bounds, pixels);
    }

    /// A section's and an elevation's pictures drawn on the card, from one scene each through its fitted view, turned to look
    /// along the model's x axis and cut to a box for each framing, are the processor's at every framing: no more than one pixel
    /// in 200 further than six levels of a channel from it, the same elements picked from all but one pixel in 100, and tinted
    /// alike.
    #[test]
    fn the_card_draws_a_section_and_an_elevation_as_the_processor_does() {
        use bimcraft_core::render;
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let mut s = sample();
        // One of its own, across the house with a far clip; and the sample's section and elevations.
        s.execute("section", &serde_json::json!({"start": [4000, -1500], "end": [6000, 8500], "depth": 3000})).unwrap();
        // Every material shows a pattern, which the card's picture must find on the same faces.
        let lines = serde_json::json!([{"angle": 0, "spacing": 150}, {"angle": 90, "spacing": 300}]);
        s.execute("fill_pattern", &serde_json::json!({"name": "Courses", "target": "model", "lines": lines})).unwrap();
        for name in s.model.materials.keys().cloned().collect::<Vec<_>>() {
            s.execute("material", &serde_json::json!({"name": name, "surface": "Courses"})).unwrap();
        }
        let m = Arc::clone(&s.model);
        let views: Vec<Id> = m.elements.iter().map(|(id, _)| *id).filter(|id| m.section_geometry(*id).is_some()).collect();
        assert!(views.len() >= 6, "the sample's four elevations and its section, and the one made here");
        let work = render::SectionWork::new(&m);
        let wall = *m.elements.iter().find(|(_, e)| e.category() == "wall").unwrap().0;
        let (mut compared, mut patterned) = (0, 0.0);
        for id in views {
            let card = render::section_card_cancellable(&m, &work, id, &|| false).unwrap();
            let fit = render::section_fit(&m, id, 480, 320);
            let views = [
                fit,
                render::View { scale: fit.scale * 2.0, cx: fit.cx + 1500.0, ..fit },
                render::View { scale: fit.scale * 6.0, cx: fit.cx - 2000.0, cy: fit.cy + 800.0, width: 300, ..fit },
            ];
            for view in views {
                let cpu = render::section_picture(&m, id, view, &[]).unwrap();
                let (cam, cut) = card.through(&m, id, view).unwrap();
                while !gpu.draw_capped(&card.mesh, &cam, &[], PAPER, Some(cut), None).unwrap() {}
                let crate::gpu::ReadBack { width: w, height: h, rgba, ids } = gpu.read_back().unwrap();
                assert_eq!((w, h), (cpu.width, cpu.height));
                let far = |a: &[u8], b: &[u8]| a[..3].iter().zip(&b[..3]).any(|(x, y)| x.abs_diff(*y) > 6);
                let n = (w * h) as usize;
                let wrong = (0..n).filter(|&k| far(&rgba[4 * k..4 * k + 4], &cpu.rgba[4 * k..4 * k + 4])).count();
                assert!(wrong * 200 <= n, "{id}: {wrong} pixels of {n} differ from the processor's");
                let mut image = bimcraft_core::view3d::Image::from_card(w, h, rgba, &ids, &card.mesh, &card.faces);
                let picked = |i: &bimcraft_core::view3d::Image, k: usize| {
                    let (x, y) = ((k % w as usize) as f64 + 0.5, (k / w as usize) as f64 + 0.5);
                    (i.pick(x, y), i.face(x, y))
                };
                let other = (0..n).filter(|&k| picked(&image, k) != picked(&cpu, k)).count();
                assert!(other * 100 <= n, "{id}: {other} pixels of {n} pick otherwise");
                // The surface patterns over it, by how long their lines are where they show: an end behind something is to a
                // pixel, and inside what the line cuts, which its fill covers, the two may see different backs.
                let inked = |i: &bimcraft_core::view3d::Image| -> f64 {
                    use bimcraft_core::geom::{P2, contains, dist_to_segment};
                    let d = render::section_over(&m, id, view, i);
                    let at = |p: &(f32, f32)| P2(f64::from(p.0), f64::from(p.1));
                    let cut: Vec<Vec<P2>> = d
                        .prims
                        .iter()
                        .zip(&d.parts)
                        .filter_map(|(p, part)| match p {
                            render::Prim::Fill { rings, .. } if *part == render::Part::Cut => Some(rings),
                            _ => None,
                        })
                        .flatten()
                        .map(|r| r.iter().map(at).collect())
                        .collect();
                    let covered = |q: P2| {
                        cut.iter().any(|r| {
                            contains(r, q) || r.iter().zip(r.iter().cycle().skip(1)).any(|(a, b)| dist_to_segment(q, *a, *b) < 1.5)
                        })
                    };
                    let mut shown = 0.0;
                    for (p, _) in d.prims.iter().zip(&d.parts).filter(|(_, part)| **part == render::Part::Pattern) {
                        let render::Prim::Line { pts, .. } = p else { continue };
                        for (a, b) in pts.iter().zip(pts.iter().skip(1)).map(|(a, b)| (at(a), at(b))) {
                            let n = a.dist(b).ceil().max(1.0);
                            let clear = (0..n as usize).filter(|k| !covered(a + (b - a) * ((*k as f64 + 0.5) / n))).count();
                            shown += a.dist(b) * clear as f64 / n;
                        }
                    }
                    shown
                };
                let (ours, theirs) = (inked(&image), inked(&cpu));
                assert!((ours - theirs).abs() <= 0.02 * theirs + 50.0, "{id}: {ours} px of pattern lines, the processor's {theirs}");
                patterned += theirs;
                // Tinted as the processor's picture is.
                let mut tinted = cpu.clone();
                let tints = [(wall, Rgb(255, 160, 0))];
                assert!(image.retint_section(&tints) && tinted.retint_section(&tints));
                let wrong = (0..n).filter(|&k| far(&image.rgba[4 * k..4 * k + 4], &tinted.rgba[4 * k..4 * k + 4])).count();
                assert!(wrong * 100 <= n, "{id}: {wrong} pixels of {n} tinted otherwise");
                compared += 1;
            }
        }
        assert!(compared >= 18);
        assert!(patterned > 10_000.0, "{patterned} px of pattern lines");
    }

    /// The time a section's and an elevation's picture takes on the card and on the processor, of the project at
    /// `BIMCRAFT_TIMING` (a big one, the 100-storey tower's): run in release, with `--ignored --nocapture`.
    #[test]
    #[ignore = "times a big project: release, by hand"]
    fn a_section_s_picture_on_the_card_and_on_the_processor_timed() {
        use bimcraft_core::render;
        use std::time::Instant;
        let Ok(path) = std::env::var("BIMCRAFT_TIMING") else { return };
        let Some(mut gpu) = headless() else { return };
        let mut s = Session::new();
        s.execute("open", &serde_json::json!({"path": path})).unwrap();
        // The north elevation and a section through the middle, as the performance probe makes them.
        let [lo, hi] = s.model.model_extent();
        let y = (lo.1 + hi.1) / 2.0 + 1500.0;
        s.execute("elevation", &serde_json::json!({"facing": "north", "name": "Timed Elevation"})).unwrap();
        s.execute("section", &serde_json::json!({"start": [lo.0, y], "end": [hi.0, y], "name": "Timed Section"})).unwrap();
        let m = Arc::clone(&s.model);
        let work = render::SectionWork::new(&m);
        let named = |name: &str| {
            m.elements.iter().find_map(|(id, e)| match e {
                bimcraft_core::model::Element::Section(v) | bimcraft_core::model::Element::Elevation(v) if v.name == name => Some(*id),
                _ => None,
            })
        };
        for (id, elevation) in [(named("Timed Section").unwrap(), false), (named("Timed Elevation").unwrap(), true)] {
            let view = render::section_fit(&m, id, 1600, 1000);
            let ms = |t: Instant| t.elapsed().as_secs_f64() * 1e3;
            let t = Instant::now();
            let (_, kept) = render::section_picture_kept_cancellable(&m, &work, (id, view), &[], None, &|| false).unwrap();
            let cpu_first = ms(t);
            let t = Instant::now();
            let _ = render::section_picture_kept_cancellable(&m, &work, (id, view), &[], Some(kept), &|| false).unwrap();
            let cpu_again = ms(t);
            let t = Instant::now();
            let card = render::section_card_cancellable(&m, &work, id, &|| false).unwrap();
            let made = ms(t);
            let t = Instant::now();
            let (cam, cut) = card.through(&m, id, view).unwrap();
            let mut calls = 1;
            while !gpu.draw_capped(&card.mesh, &cam, &[], PAPER, Some(cut), None).unwrap() {
                calls += 1;
            }
            let drawn = ms(t);
            // A pan and a zoom: the processor's picture made again, and the card's drawn again.
            let moved = render::View { scale: view.scale * 1.5, cx: view.cx + 3000.0, ..view };
            let t = Instant::now();
            let _ = render::section_picture_kept_cancellable(&m, &work, (id, moved), &[], None, &|| false).unwrap();
            let cpu_moved = ms(t);
            let t = Instant::now();
            let (cam, cut) = card.through(&m, id, moved).unwrap();
            while !gpu.draw_capped(&card.mesh, &cam, &[], PAPER, Some(cut), None).unwrap() {}
            let back = gpu.read_back().unwrap();
            let image = bimcraft_core::view3d::Image::from_card(back.width, back.height, back.rgba, &back.ids, &card.mesh, &card.faces);
            let card_moved = ms(t);
            eprintln!(
                "{} {id}: processor {cpu_first:.0} ms (after an edit {cpu_again:.0}, a pan and zoom {cpu_moved:.0}); card: made \
                 {made:.0} ms, first drawn {drawn:.0} ms in {calls} calls, a pan and zoom {card_moved:.0} ms; {}x{}",
                if elevation { "elevation" } else { "section" },
                image.width,
                image.height
            );
        }
    }

    #[test]
    fn a_parked_mesh_comes_back_without_an_upload_and_draws_the_same_pixels() {
        let Some(mut gpu) = headless() else { return };
        let s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let project = Arc::new(Mesh::new(&scene, &look).unwrap());
        let other = Arc::new(Mesh::new(&scene, &look).unwrap());
        gpu.draw(&project, &cam, &[], PAPER).unwrap();
        let pixels = read(&gpu);
        let owners = gpu.mesh.as_ref().unwrap().owners.clone();
        // Another view's mesh drawn: the project's is kept aside.
        gpu.park();
        gpu.draw(&other, &cam, &[], PAPER).unwrap();
        assert!(gpu.parks(&project));
        // Back to the project's: the same buffers, the same picture, and the other's parked in turn.
        assert!(gpu.prepare_upload(&egui::Context::default(), &project).unwrap());
        assert!(gpu.mesh.as_ref().is_some_and(|up| up.owners == owners));
        assert!(gpu.parks(&other));
        gpu.draw(&project, &cam, &[], PAPER).unwrap();
        assert_eq!(read(&gpu), pixels);
        // A mesh of neither replaces the one drawn and leaves the parked one be; the card short of room lets the parked go first.
        let third = Arc::new(Mesh::new(&scene, &look).unwrap());
        gpu.draw(&third, &cam, &[], PAPER).unwrap();
        assert!(gpu.parks(&other));
        assert!(gpu.hold_less());
        assert!(!gpu.parks(&other));
        assert!(gpu.mesh.as_ref().is_some_and(|up| Arc::ptr_eq(&up.mesh, &third)));
    }

    #[test]
    fn two_views_take_turns_on_the_card_each_finding_its_own_mesh_where_it_left_it() {
        let Some(mut gpu) = headless() else { return };
        let s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let (project, family) = (Arc::new(Mesh::new(&scene, &look).unwrap()), Arc::new(Mesh::new(&scene, &look).unwrap()));
        assert!(gpu.hold_for(1), "the card was no view's");
        gpu.draw(&project, &cam, &[], PAPER).unwrap();
        let owners = gpu.mesh.as_ref().unwrap().owners.clone();
        assert!(!gpu.hold_for(1), "the same view again");
        // The family's view: the project's set aside.
        assert!(gpu.hold_for(2));
        assert!(gpu.parks(&project) && gpu.mesh.is_none());
        gpu.draw(&family, &cam, &[], PAPER).unwrap();
        // An edit of the family's: its own mesh replaced, the project's still kept.
        let edited = Arc::new(Mesh::new(&scene, &look).unwrap());
        assert!(!gpu.hold_for(2));
        gpu.draw(&edited, &cam, &[], PAPER).unwrap();
        assert!(gpu.parks(&project));
        // Back to the project's: its own buffers, not uploaded again; the family's parked in turn.
        assert!(gpu.hold_for(1));
        assert!(gpu.mesh.as_ref().is_some_and(|up| up.owners == owners) && gpu.parks(&edited));
    }

    #[test]
    fn the_card_draws_a_section_box_s_caps_as_the_processor_does_and_drops_them_when_asked() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's caps are not compared");
            return;
        };
        let mut s = sample();
        cut_through(&mut s, [0.6, 0.7, 0.45]);
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let caps = Arc::new(bimcraft_core::view3d::CapSource::new(&s.model).caps_in(&s.model, s.model.default_3d(), &look));
        assert!(!caps.is_empty());
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let hollow = scene.render_in(&cam, &[], &look);
        let mut cpu = hollow.clone();
        cpu.capped(&cam, &caps, &[], &look);
        let far = |a: &[u8], b: &[u8]| a[..3].iter().zip(&b[..3]).any(|(x, y)| x.abs_diff(*y) > 6);
        let differ = |a: &[u8], b: &[u8]| (0..a.len() / 4).filter(|&k| far(&a[4 * k..4 * k + 4], &b[4 * k..4 * k + 4])).count();
        let capped = differ(&hollow.rgba, &cpu.rgba);
        assert!(capped > 500, "the caps change {capped} pixels");
        gpu.draw_capped(&mesh, &cam, &[], PAPER, mesh.section_box, Some(&caps)).unwrap();
        let card = read(&gpu);
        // What differs lies along the outlines and the patterns' lines, a pixel either way: a pixel whose four neighbours differ
        // too is a cap filled otherwise.
        let w = 640;
        let off = |k: usize| far(&card[4 * k..4 * k + 4], &cpu.rgba[4 * k..4 * k + 4]);
        let wrong = (w..w * 479).filter(|&k| [k, k - 1, k + 1, k - w, k + w].iter().all(|&n| off(n))).count();
        assert!(wrong * 50 < capped, "{wrong} pixels of caps differ from the processor's, of {capped} the caps change");
        // Without them, the card's picture is hollow again: the same camera and box draw anew.
        gpu.draw_capped(&mesh, &cam, &[], PAPER, mesh.section_box, None).unwrap();
        assert!(differ(&read(&gpu), &hollow.rgba) * 10 < capped);
    }

    #[test]
    fn the_card_draws_no_line_between_the_pieces_of_ground_a_section_box_cuts_beside_a_floor_dug_in() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's caps are not compared");
            return;
        };
        let json = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
        for open in [true, false] {
            let mut s = Session::new();
            let mut run = |id: &str, p: serde_json::Value| s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"));
            let points = json("[[0,0,0],[20000,0,3000],[20000,20000,3000],[0,20000,0]]");
            let plot = json("[[0,0],[20000,0],[20000,20000],[0,20000]]");
            let ground = run("toposolid", serde_json::json!({"boundary": plot, "points": points}))["id"].clone();
            let floor = json("[[6000,5000],[12000,5000],[12000,11000],[6000,11000]]");
            let slab = run("floor", serde_json::json!({"boundary": floor}))["id"].clone();
            run("excavate", serde_json::json!({"id": ground, "by": [slab], "open": open}));
            run("section_box", serde_json::json!({"min": [-1000, 8000, -5000], "max": [21000, 21000, 6000]}));
            let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
            let caps = Arc::new(bimcraft_core::view3d::CapSource::new(&s.model).caps_in(&s.model, s.model.default_3d(), &look));
            let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
            let cam = scene.fit_in(-80.0, 10.0, 1200, 600, &look);
            let mut cpu = scene.render_in(&cam, &[], &look);
            cpu.capped(&cam, &caps, &[], &look);
            // Ink on the card with none by it in the processor's picture, which draws only the caps' own outlines and patterns.
            let mut stray = |caps: &Arc<Caps>| {
                gpu.draw_capped(&mesh, &cam, &[], PAPER, mesh.section_box, Some(caps)).unwrap();
                let card = read(&gpu);
                let light = |p: &[u8], k: usize| p[4 * k..4 * k + 3].iter().map(|v| i32::from(*v)).sum::<i32>();
                let w = 1200;
                (3 * w..w * 597)
                    .filter(|k| (3..w - 3).contains(&(k % w)))
                    .filter(|&k| {
                        let near = (0..49).map(|n| k + n % 7 + n / 7 * w - 3 - 3 * w);
                        let darkest = near.map(|n| light(&cpu.rgba, n)).min().unwrap_or(0);
                        light(&card, k) + 45 < darkest
                    })
                    .count()
            };
            // Numbered each on its own, the pieces have lines between them: the card inks where two caps meet.
            let mut apart = (*caps).clone();
            apart.tris.iter_mut().zip(0..).for_each(|(t, i)| t.cap = i);
            let (apart, stray) = (stray(&Arc::new(apart)), stray(&caps));
            assert!(apart > 60, "{apart} pixels: this test would not see the lines");
            assert!(stray < 12, "{stray} pixels of lines that are no edge, dug open: {open}");
        }
    }

    #[test]
    fn worker_upload_keeps_only_the_latest_mesh_and_draws_the_same_pixels() {
        let Some(mut gpu) = headless() else { return };
        let s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let perspective = scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..cam }, &look);
        let first = Arc::new(Mesh::new(&scene, &look).unwrap());
        let latest = Arc::new(Mesh::new(&scene, &look).unwrap());
        gpu.draw(&first, &cam, &[], PAPER).unwrap();
        let pixels = read(&gpu);
        gpu.draw(&first, &perspective, &[], PAPER).unwrap();
        let perspective_pixels = read(&gpu);
        gpu.mesh = None;
        let ctx = egui::Context::default();
        assert!(!gpu.prepare_upload(&ctx, &first).unwrap());
        assert!(!gpu.prepare_upload(&ctx, &latest).unwrap());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !gpu.prepare_upload(&ctx, &latest).unwrap() {
            assert!(std::time::Instant::now() < deadline, "worker upload did not finish");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(gpu.mesh.as_ref().is_some_and(|up| Arc::ptr_eq(&up.mesh, &latest)));
        gpu.draw(&latest, &cam, &[], PAPER).unwrap();
        assert_eq!(read(&gpu), pixels);
        gpu.draw(&latest, &perspective, &[], PAPER).unwrap();
        assert_eq!(read(&gpu), perspective_pixels);
    }

    #[test]
    fn a_mesh_preloaded_beside_the_one_drawn_is_drawn_at_once_and_the_one_drawn_until_then() {
        let Some(mut gpu) = headless() else { return };
        let s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 320, 240, &look);
        let drawn = Arc::new(Mesh::new(&scene, &look).unwrap());
        let next = Arc::new(Mesh::new(&scene, &look).unwrap());
        gpu.draw(&drawn, &cam, &[], PAPER).unwrap();
        let pixels = read(&gpu);
        let ctx = egui::Context::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !gpu.preload(&ctx, Some(&next)).unwrap() {
            assert!(std::time::Instant::now() < deadline, "the preload did not finish");
            // The mesh drawn stays drawn meanwhile, with no upload of its own.
            assert!(gpu.prepare_upload(&ctx, &drawn).unwrap(), "the mesh drawn is kept");
            gpu.draw(&drawn, &cam, &[], PAPER).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(gpu.mesh.as_ref().is_some_and(|up| Arc::ptr_eq(&up.mesh, &drawn)), "still the one drawn");
        assert!(gpu.prepare_upload(&ctx, &next).unwrap(), "drawn at once");
        assert!(gpu.mesh.as_ref().is_some_and(|up| Arc::ptr_eq(&up.mesh, &next)));
        gpu.draw(&next, &cam, &[], PAPER).unwrap();
        assert_eq!(read(&gpu), pixels);
        // Let go of: a mesh preloaded and never drawn holds nothing on the card.
        let other = Arc::new(Mesh::new(&scene, &look).unwrap());
        while !gpu.preload(&ctx, Some(&other)).unwrap() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!gpu.preload(&ctx, None).unwrap());
        assert!(gpu.preloaded.is_none());
    }

    /// The sample with copies of every kind: three lamps, each a frame and a lens seen through, and round runs, one tube
    /// stretched and turned (level, sloped, upright and at an angle in plan).
    fn with_copies() -> Session {
        let mut s = sample();
        // And three lamps, each a frame and a lens seen through.
        s.execute("material", &serde_json::json!({"name": "Lens", "color": [250, 250, 230], "transparency": 60})).unwrap();
        s.execute(
            "family",
            &serde_json::json!({"name": "Lamp", "types": {"A": {}}, "forms": [
                {"profile": [[0,0],[600,0],[600,600],[0,600]], "from": 2400, "to": 2500, "material": "Concrete"},
                {"profile": [[50,50],[550,50],[550,550],[50,550]], "from": 2300, "to": 2400, "material": "Lens"}]}),
        )
        .unwrap();
        for (x, angle) in [(2000, 0), (5000, 30), (8000, 90)] {
            s.execute("component", &serde_json::json!({"family": "Lamp", "at": [x, 3000], "angle": angle})).unwrap();
        }
        // And round runs, one tube stretched and turned: level, sloped, upright and at an angle in plan.
        for (command, points, offset, end) in [
            ("pipe", [[1000, 1000], [7000, 1000]], 2600, 2600),
            ("pipe", [[1000, 2000], [6000, 5000]], 2700, 2200),
            ("pipe", [[3000, 3000], [3000, 3000]], 0, 2800),
            ("conduit", [[2000, 6000], [2000, 1000]], 2800, 2500),
        ] {
            s.execute(command, &serde_json::json!({"points": points, "offset": offset, "end_offset": end})).unwrap();
        }
        s
    }

    #[test]
    fn copies_placed_draw_the_pixels_of_their_own_triangles_and_tubes_of_their_runs() {
        let Some(mut gpu) = headless() else { return };
        let s = with_copies();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let (mesh, flat) = (Arc::new(Mesh::new(&scene, &look).unwrap()), Arc::new(Mesh::flat(&scene, &look).unwrap()));
        assert!(mesh.instances.len() > 8 && flat.instances.is_empty());
        assert!(mesh.instances.iter().any(|i| i.clear_owner != 0), "the lamps' lenses are copies too");
        let chair = mesh.owners[mesh.instances[0].owner as usize - 1].id;
        let parallel = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let perspective = scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..parallel }, &look);
        for (name, cam) in [("parallel", parallel), ("perspective", perspective), ("inside", inside(&s, perspective))] {
            for tints in [vec![], vec![(chair, Rgb(255, 160, 0))]] {
                gpu.draw(&flat, &cam, &tints, PAPER).unwrap();
                let own = read(&gpu);
                gpu.draw(&mesh, &cam, &tints, PAPER).unwrap();
                let placed = read(&gpu);
                let differ = own.chunks(4).zip(placed.chunks(4)).filter(|(a, b)| a != b).count();
                assert!(differ <= pixels_that_may_differ(), "{name}, {} tints: {differ} pixels differ", tints.len());
            }
        }
    }

    #[test]
    fn leaving_out_what_the_view_cannot_see_draws_the_same_pixels() {
        let Some(mut all) = headless() else { return };
        let Some(mut culled) = headless() else { return };
        all.cull = false;
        // A few triangles to a buffer, so that what is left out falls across buffers too.
        culled.vertex_bytes = STRIDE * 3 * 25;
        let mut s = with_copies();
        for seen_through in [false, true] {
            if seen_through {
                s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"walls": {"transparency": 50}}})).unwrap();
            }
            let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
            let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
            let chair = mesh.owners[mesh.instances[0].owner as usize - 1].id;
            let parallel = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
            let near =
                Camera { scale: parallel.scale * 8.0, target: [parallel.target[0] - 3000.0, parallel.target[1] - 2000.0, 0.0], ..parallel };
            let perspective = scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..parallel }, &look);
            for (name, cam) in [("parallel", parallel), ("near", near), ("perspective", perspective), ("inside", inside(&s, perspective))] {
                let seen = mesh.visible(&cam);
                let drawn = seen.vertices.iter().map(|r| r.len()).sum::<usize>() + seen.instances.iter().map(|r| r.len()).sum::<usize>();
                if matches!(name, "near" | "inside") {
                    assert!(drawn < mesh.vertices.len() + mesh.instances.len(), "{name}: something is left out");
                    let copies: usize = seen.instances.iter().map(|r| r.len()).sum();
                    assert!(0 < copies && copies < mesh.instances.len(), "{name}: {copies} of {} copies gathered", mesh.instances.len());
                }
                for tints in [vec![], vec![(chair, Rgb(255, 160, 0))]] {
                    for gpu in [&mut all, &mut culled] {
                        gpu.draw(&mesh, &cam, &tints, PAPER).unwrap();
                    }
                    let (a, b) = (read(&all), read(&culled));
                    let differ = a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a != b).count();
                    assert_eq!(differ, 0, "{name}, seen through {seen_through}, {} tints: {differ} pixels differ", tints.len());
                }
            }
        }
    }

    #[test]
    fn past_a_frame_s_budget_the_view_stands_in_while_moving_and_settles_on_the_exact_picture() {
        let Some(mut once) = headless() else { return };
        let Some(mut parts) = headless() else { return };
        let mut s = with_copies();
        for seen_through in [false, true] {
            if seen_through {
                s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"walls": {"transparency": 50}}})).unwrap();
            }
            let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
            let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
            let chair = mesh.owners[mesh.instances[0].owner as usize - 1].id;
            let parallel = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
            let perspective = scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..parallel }, &look);
            for (name, cam) in [("parallel", parallel), ("perspective", perspective), ("inside", inside(&s, perspective))] {
                // A budget of a seventh of what the view sees: many frames to finish, each part's end inside a copy or a run.
                parts.budget = mesh.cost(&mesh.visible(&cam)) / 7 + 1;
                assert!(once.draw(&mesh, &cam, &[], PAPER).unwrap(), "{name}: within its budget, exact at once");
                let exact = read(&once);
                // Come to from another camera: the first frame stands in.
                let turned = Camera { azimuth: cam.azimuth + 10.0, ..cam };
                parts.draw(&mesh, &turned, &[], PAPER).unwrap();
                let standing = parts.draw(&mesh, &cam, &[], PAPER).unwrap();
                let first = read(&parts);
                assert!(!standing, "{name}: past the budget, the first frame stands in");
                let mut frames = 1;
                while !parts.draw(&mesh, &cam, &[], PAPER).unwrap() {
                    frames += 1;
                    assert!(frames < 50, "{name}: never settles");
                    // While the exact surfaces come, the picture stays what stood in.
                    assert_eq!(read(&parts), first, "{name}: the picture changed before the exact one was whole");
                }
                assert!(frames >= 3, "{name}: {frames} frames");
                let settled = read(&parts);
                let differ = exact.chunks(4).zip(settled.chunks(4)).filter(|(a, b)| a != b).count();
                assert_eq!(differ, 0, "{name}, seen through {seen_through}: {differ} pixels differ from the picture drawn at once");
                assert_ne!(first, settled, "{name}: what stood in is not the exact picture");
                // A tint over surfaces already whole is the picture again, at once and as if drawn afresh.
                let tints = [(chair, Rgb(255, 160, 0))];
                assert!(parts.draw(&mesh, &cam, &tints, PAPER).unwrap(), "{name}: a tint draws no surfaces");
                once.draw(&mesh, &cam, &tints, PAPER).unwrap();
                assert_eq!(read(&parts), read(&once), "{name}: tinted");
            }
        }
    }

    #[test]
    fn the_card_draws_what_the_processor_does() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let s = sample();
        let level = s.model.levels().first().unwrap().0;
        let wall = s.model.elements.iter().find(|(_, e)| e.category() == "wall").unwrap().0;
        draws_as_the_processor(&mut gpu, &s, &[(level, Rgb(0, 120, 215)), (*wall, Rgb(255, 160, 0))]);
    }

    /// Curved surfaces with a picture on them: a curved wall and one that leans, round columns turned every way (drawn from one
    /// shape), a dome and a vault. The card rolls the picture round each where the processor does, close up as well, where a
    /// brick is many pixels; and so it does over an edit's patch, whose surfaces' lays are numbered on from the mesh's.
    #[test]
    fn the_card_rolls_a_picture_round_a_curved_surface_as_the_processor_does() {
        use bimcraft_core::view3d::Patched as Edited;
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let mut s = Session::new();
        s.script(
            r##"type {"category": "wall", "name": "Brick wall", "layers": [{"function": "finish", "material": "Brick", "thickness": 100}]}
               wall {"points": [[0, 0], [4000, 0]], "type": "Brick wall", "height": 3000}
               wall {"points": [[4000, 0], [7000, 3000]], "arc": 90, "type": "Brick wall", "height": 3000}
               wall {"points": [[9000, 0], [14000, 0]], "arc": 120, "slant": 15, "type": "Brick wall", "height": 3000}
               family {"name": "Column", "category": "generic", "types": {"A": {}}, "forms": [{"circle": {"centre": [0, 0], "radius": 600}, "from": 0, "to": 3000, "material": "Brick"}]}
               family {"name": "Dome", "category": "generic", "types": {"A": {}}, "forms": [{"plane": "xz", "sketch": [{"start": [0, 0], "end": [1500, 0]}, {"start": [1500, 0], "end": [0, 1500], "turn": 90}, {"start": [0, 1500], "end": [0, 0]}, {"start": [0, -100], "end": [0, 1600], "axis": true}], "from": 0, "to": 360, "material": "Brick"}]}
               component {"family": "Column", "at": [1500, -3500]}
               component {"family": "Column", "at": [4500, -3500], "angle": 40}
               component {"family": "Column", "at": [7500, -3500], "angle": 200}
               component {"family": "Dome", "at": [11000, -4000], "angle": 75}"##,
        )
        .unwrap();
        draws_as_the_processor(&mut gpu, &s, &[]);
        let look = Look::of_3d(&s.model);
        let scene = Scene::new(&s.model);
        let whole = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        for target in [[5500.0, 500.0, 1500.0], [4500.0, -4100.0, 1500.0], [11_000.0, -5000.0, 900.0], [11_500.0, -1000.0, 1500.0]] {
            draws_through(&mut gpu, &s, &[], Camera { target, scale: 0.2, ..whole });
        }
        // An edit's patch over the mesh, against the scene made whole.
        let before = s.model.clone();
        for k in 0..12 {
            s.execute("wall", &serde_json::json!({"points": [[0, 20_000 + k * 3000], [4000, 20_000 + k * 3000]]})).unwrap();
        }
        let base_model = s.model.clone();
        assert_ne!(before.elements.len(), base_model.elements.len());
        let scene = Scene::new(&s.model);
        let base = Arc::new(Mesh::new(&scene, &look).unwrap());
        let curved =
            s.model.elements.iter().find(|(_, e)| matches!(e, bimcraft_core::model::Element::Wall(w) if w.slant != 0.0)).unwrap().0;
        let curved = *curved;
        s.execute("modify", &serde_json::json!({"id": curved, "arc": 90})).unwrap();
        let Edited::Some(patch) = scene.patch(&base_model, &s.model, &|| false) else { panic!("an edit of one wall is a patch") };
        let mesh = Arc::new(Mesh::patch(&base, &patch, &look, &|| false).unwrap().unwrap());
        assert!(!mesh.lays.is_empty() && !base.lays.is_empty());
        gpu.set_patch(Some(&Arc::new(Patched::new(Arc::clone(&base), mesh, patch.gone.clone()))));
        let cam = Camera { target: [11_500.0, -1000.0, 1500.0], scale: 0.1, ..whole };
        gpu.draw(&base, &cam, &[], PAPER).unwrap();
        let (card, cpu) = (read(&gpu), Scene::new(&s.model).render_in(&cam, &[], &look));
        let far = |a: &[u8], b: &[u8]| a[..3].iter().zip(&b[..3]).any(|(x, y)| x.abs_diff(*y) > 6);
        let wrong = card.as_chunks::<4>().0.iter().zip(cpu.rgba.as_chunks::<4>().0).filter(|(a, b)| far(*a, *b)).count();
        assert!(wrong * 200 < card.len() / 4, "{wrong} pixels of the patched picture differ");
    }

    /// Faces told where their picture starts, how far it is turned and how big it is (Align Material), flat and round, of an
    /// element of its own triangles and of one of many copies: the card draws them as the processor does, each at the level of the
    /// picture's pixels its size asks for, close up and from afar.
    #[test]
    fn the_card_draws_an_aligned_face_as_the_processor_does() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let mut s = Session::new();
        s.script(
            r##"type {"category": "wall", "name": "Brick wall", "layers": [{"function": "finish", "material": "Brick", "thickness": 100}]}
               type {"category": "floor", "name": "Brick floor", "layers": [{"material": "Brick", "thickness": 200}]}
               @a = wall {"points": [[0, 0], [4000, 0]], "type": "Brick wall", "height": 3000}
               @b = wall {"points": [[4000, 0], [7000, 3000]], "arc": 90, "type": "Brick wall", "height": 3000}
               @f = floor {"boundary": [[0, -6000], [7000, -6000], [7000, -1500], [0, -1500]], "type": "Brick floor"}
               family {"name": "Crate", "category": "generic", "types": {"A": {}}, "forms": [{"profile": [[-500, -400], [500, -400], [500, 400], [-500, 400]], "from": 0, "to": 1000, "material": "Brick"}]}
               @c = component {"family": "Crate", "at": [9000, -2000], "angle": 20}
               component {"family": "Crate", "at": [11000, -2000], "angle": 20}
               component {"family": "Crate", "at": [13000, -2000]}
               align_material {"id": "@a.ids.0", "at": [2000, -50, 1500], "normal": [0, -1, 0], "origin": [4000, -50, 0], "angle": 30, "scale": 4}
               align_material {"id": "@b.ids.0", "at": [4000, -50, 1500], "normal": [0, -1, 0], "origin": [4000, -50, 0], "scale": 0.3}
               align_material {"id": "@f.id", "at": [3000, -3000, 0], "normal": [0, 0, 1], "origin": [1234, -3000, 0], "angle": 45, "scale": 2.5}
               align_material {"id": "@c.id", "at": [9137, -2376, 500], "normal": [0.34, -0.94, 0], "angle": 90, "scale": 0.5}"##,
        )
        .unwrap();
        draws_as_the_processor(&mut gpu, &s, &[]);
        let whole = Scene::new(&s.model).fit_in(AZIMUTH, ELEVATION, 640, 480, &Look::of_3d(&s.model));
        for target in [[3500.0, -50.0, 1500.0], [3000.0, -3000.0, 0.0], [9137.0, -2376.0, 500.0]] {
            for scale in [0.2, 0.02] {
                draws_through(&mut gpu, &s, &[], Camera { target, scale, ..whole });
            }
        }
    }

    /// The work plane through the box's walls (half way up them, and on Level 1, where a floor's top is) and a patch of it:
    /// the card lays them where the processor does, hidden where a wall stands in front of them and seen on the floor they
    /// lie on, from afar and from among the walls. `BIMCRAFT_P1_DUMP` (a folder) keeps the card's pictures.
    #[test]
    fn the_card_draws_the_work_plane_where_the_processor_does_hidden_by_what_stands_in_front_of_it() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's work plane is not compared");
            return;
        };
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
floor {}"#,
        )
        .unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let mark = |z: f64, lo: (f64, f64), hi: (f64, f64), fill: [u8; 4], step: f64| PlaneMark {
            origin: [4000.0, 3000.0, z],
            axes: ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            lo,
            hi,
            step,
            fill,
            grid: [60, 60, 60, 120],
            edge: [20, 60, 200, 255],
            edge_width: 1.0,
        };
        let far_cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        for (k, (z, cam)) in [(1500.0, far_cam), (0.0, far_cam), (1500.0, inside(&s, far_cam))].into_iter().enumerate() {
            let marks = vec![
                mark(z, (-6000.0, -5000.0), (6000.0, 5000.0), [30, 70, 140, 60], 1000.0),
                mark(z, (-5500.0, -4500.0), (-4500.0, -3500.0), [0, 90, 200, 110], 0.0),
            ];
            let mut cpu = scene.render_in(&cam, &[], &look);
            let plain = cpu.rgba.clone();
            cpu.draw_marks(&cam, &marks);
            gpu.marks.clone_from(&marks);
            gpu.draw(&mesh, &cam, &[], PAPER).unwrap();
            let pixels = read(&gpu);
            if let Ok(dir) = std::env::var("BIMCRAFT_P1_DUMP") {
                let img = image::RgbaImage::from_raw(cam.width, cam.height, pixels.clone()).unwrap();
                img.save(format!("{dir}/p1-card-{k}.png")).unwrap();
                let cpu_img = image::RgbaImage::from_raw(cam.width, cam.height, cpu.rgba.clone()).unwrap();
                cpu_img.save(format!("{dir}/p1-processor-{k}.png")).unwrap();
            }
            let far = |a: &[u8], b: &[u8]| a[..3].iter().zip(&b[..3]).any(|(x, y)| x.abs_diff(*y) > 6);
            let n = pixels.len() / 4;
            let wrong = (0..n).filter(|&i| far(&pixels[4 * i..4 * i + 4], &cpu.rgba[4 * i..4 * i + 4])).count();
            let marked = (0..n).filter(|&i| far(&plain[4 * i..4 * i + 4], &cpu.rgba[4 * i..4 * i + 4])).count();
            assert!(marked * 10 > n, "picture {k}: the plane covers much of it ({marked} of {n})");
            assert!(wrong * 100 < marked, "picture {k}: {wrong} of the {marked} pixels the plane changes differ from the processor's");
            // Where a wall stands in front of the plane the card leaves it as it was (seen from afar: from among the walls the
            // plane runs off to the horizon at eye height, where f32 can't tell the wall from it).
            if cam.lens.is_some() {
                continue;
            }
            let wall = scene.render_in(&cam, &[], &look);
            let hidden = (0..n)
                .filter(|&i| {
                    let (x, y) = ((i % cam.width as usize) as f64 + 0.5, (i / cam.width as usize) as f64 + 0.5);
                    let on = cam.on((x, y), [0.0, 0.0, z], [0.0, 0.0, 1.0]).map(|q| cam.project(q).2);
                    let seen = wall.point(&cam, x, y).map(|p| cam.project(p).2);
                    matches!((on, seen), (Some(a), Some(b)) if b > a + 200.0)
                })
                .collect::<Vec<_>>();
            let shown = hidden.iter().filter(|&&i| far(&pixels[4 * i..4 * i + 4], &plain[4 * i..4 * i + 4])).count();
            assert!(hidden.len() > 1000 && shown * 100 <= hidden.len(), "picture {k}: {shown} of {} hidden pixels drawn", hidden.len());
        }
        gpu.marks.clear();
    }

    fn inside(s: &Session, cam: Camera) -> Camera {
        bimcraft_core::view3d::inside(&s.model, cam)
    }

    #[test]
    fn the_card_draws_in_perspective_what_the_processor_does_from_afar_and_from_among_the_walls() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let flat = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let cam = scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..flat }, &look);
        let level = s.model.levels().first().unwrap().0;
        draws_through(&mut gpu, &s, &[(level, Rgb(0, 120, 215))], cam);
        // The eye inside the house, 1.6 m up, through a wide lens: what is behind it is cut away alike.
        draws_through(&mut gpu, &s, &[], inside(&s, cam));
    }

    /// The sample house with a section box through it: from its least corner to `(x, y, z)` of the way across what it holds.
    fn cut_through(s: &mut Session, [x, y, z]: [f64; 3]) -> ([f64; 3], [f64; 3]) {
        s.execute("section_box", &serde_json::json!({"on": true})).unwrap();
        let (lo, hi) = Look::of_3d(&s.model).section_box().unwrap();
        let to = [lo[0] + (hi[0] - lo[0]) * x, lo[1] + (hi[1] - lo[1]) * y, lo[2] + (hi[2] - lo[2]) * z];
        s.execute("section_box", &serde_json::json!({"min": lo, "max": to})).unwrap();
        Look::of_3d(&s.model).section_box().unwrap()
    }

    #[test]
    fn the_card_cuts_to_a_section_box_as_the_processor_does() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let mut s = sample();
        cut_through(&mut s, [0.6, 0.7, 0.45]);
        let wall = s.model.elements.iter().find(|(_, e)| e.category() == "wall").unwrap().0;
        let level = s.model.levels().first().unwrap().0;
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let flat = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        draws_through(&mut gpu, &s, &[], flat);
        draws_through(&mut gpu, &s, &[(*wall, Rgb(255, 160, 0)), (level, Rgb(0, 120, 215))], flat);
        let cam = scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..flat }, &look);
        draws_through(&mut gpu, &s, &[], cam);
        draws_through(&mut gpu, &s, &[], inside(&s, cam));
        // What is seen through is cut too.
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"walls": {"transparency": 50}}})).unwrap();
        draws_through(&mut gpu, &s, &[], flat);
    }

    #[test]
    fn what_is_seen_through_flush_against_what_is_opaque_lies_behind_it_as_on_the_processor() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        // A wardrobe's back in the plane of a wall's face, the box cutting away what stood in front of them.
        let mut s = sample();
        cut_through(&mut s, [0.6, 0.7, 0.45]);
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"walls": {"transparency": 50}}})).unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        // This compares the card's passes for the cut with the processor's at the whole model's framing; fitting to the cut
        // is compared in `the_card_cuts_to_a_section_box_as_the_processor_does`.
        let cam = scene.fit(AZIMUTH, ELEVATION, 640, 480);
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let cpu = scene.render_in(&cam, &[], &look);
        gpu.draw(&mesh, &cam, &[], PAPER).unwrap();
        let pixels = read(&gpu);
        // What differs lies along edges and in the strips where two layers of a cut wall touch: both are seen through and equally near,
        // so which one's colour shows is the card's rounding, three or four pixels wide here. A surface drawn otherwise is wider: a
        // pixel differs across an area where all the five by five round it do, 760 of them when what is flush came in front.
        let differs = |k: usize| pixels[4 * k..4 * k + 3].iter().zip(&cpu.rgba[4 * k..4 * k + 3]).any(|(a, b)| a.abs_diff(*b) > 6);
        let (w, h) = (640, 480);
        let across = |x: usize, y: usize| (y - 2..=y + 2).all(|b| (x - 2..=x + 2).all(|a| differs(b * w + a)));
        let solid = (2..h - 2).flat_map(|y| (2..w - 2).map(move |x| (x, y))).filter(|&(x, y)| across(x, y)).count();
        assert!(solid < 40, "{solid} pixels differ across an area of the picture");
    }

    #[test]
    fn model_lines_remain_visible_as_gpu_wireframe_batches_finish() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here");
            return;
        };
        gpu.vertex_bytes = WIRE * 4;
        gpu.card_bytes = WIRE * 8;
        let mut s = Session::new();
        s.execute(
            "family",
            &serde_json::json!({"name":"Profile","types":{"A":{}},
            "forms":[{"profile":[[0,0],[200,0],[200,100],[0,100]],"to":100}],
            "model_lines":[{"start":[-1000,0,0],"end":[-200,0,0]}]}),
        )
        .unwrap();
        let id = s.execute("component", &serde_json::json!({"family":"Profile","at":[0,0]})).unwrap()["id"].as_u64().unwrap();
        s.execute("visual_style", &serde_json::json!({"style":"wireframe"})).unwrap();
        let look = Look::of_3d(&s.model);
        let scene = Scene::new(&s.model);
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let cam = Camera {
            azimuth: -90.,
            elevation: 35.,
            scale: 0.25,
            target: [-600., 0., 0.],
            width: 400,
            height: 300,
            lens: None,
            oblique: None,
        };
        let tints = [(id, Rgb(255, 0, 0))];
        let mut frames = 1;
        while !gpu.draw(&mesh, &cam, &tints, PAPER).unwrap() {
            frames += 1;
            assert!(frames < 40);
        }
        assert!(frames > 1, "test must exercise the batched drawing path");
        let pixels = read(&gpu);
        let (x, y, _) = cam.project([-600., 0., 0.]);
        let red = (-2..=2).any(|dx| {
            (-2..=2).any(|dy| {
                let at = 4 * ((y as i32 + dy) as usize * cam.width as usize + (x as i32 + dx) as usize);
                pixels[at..at + 3] == [255, 0, 0]
            })
        });
        assert!(red, "completed wireframe lost its selected model line");
    }

    #[test]
    fn the_card_draws_hidden_line_as_the_processor_does() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let mut s = sample();
        s.execute("visual_style", &serde_json::json!({"style": "hidden_line"})).unwrap();
        let wall = *s.model.elements.iter().find(|(_, e)| e.category() == "wall").unwrap().0;
        let level = s.model.levels().first().unwrap().0;
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let flat = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let cam = scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..flat }, &look);
        draws_through(&mut gpu, &s, &[], flat);
        draws_through(&mut gpu, &s, &[(wall, Rgb(255, 160, 0)), (level, Rgb(0, 120, 215))], flat);
        draws_through(&mut gpu, &s, &[], cam);
        draws_through(&mut gpu, &s, &[], inside(&s, cam));
        // Paper and ink: nothing shaded is left on the card.
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        gpu.draw(&mesh, &flat, &[], PAPER).unwrap();
        let pixels = read(&gpu);
        let cpu = scene.render_in(&flat, &[], &look);
        let far = |a: &[u8], b: &[u8]| a[..3].iter().zip(&b[..3]).any(|(x, y)| x.abs_diff(*y) > 6);
        let wrong = (0..pixels.len() / 4).filter(|&k| far(&pixels[4 * k..4 * k + 4], &cpu.rgba[4 * k..4 * k + 4])).count();
        assert!(wrong * 400 < pixels.len() / 4, "{wrong} pixels differ");
        // And cut to a box.
        cut_through(&mut s, [0.6, 0.7, 0.45]);
        draws_through(&mut gpu, &s, &[], flat);
    }

    #[test]
    fn in_a_dark_canvas_hidden_line_swaps_paper_and_ink_as_the_processor_s_picture_is_swapped() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let mut s = sample();
        s.execute("visual_style", &serde_json::json!({"style": "hidden_line"})).unwrap();
        let wall = *s.model.elements.iter().find(|(_, e)| e.category() == "wall").unwrap().0;
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let tints = [(wall, Rgb(255, 160, 0))];
        gpu.draw(&mesh, &cam, &tints, PAPER).unwrap();
        let light = read(&gpu);
        gpu.swapped_ink = true;
        gpu.draw(&mesh, &cam, &tints, PAPER).unwrap();
        let dark = read(&gpu);
        // canvas::color, with its dark canvas, from the light picture.
        let over = |c: [u8; 3]| {
            let [r, g, b] = c.map(i32::from);
            let shift = 255 - r.max(g).max(b) - r.min(g).min(b);
            [r, g, b].map(|v| (26 + (v + shift).clamp(0, 255) * 206 / 255) as u8)
        };
        assert_eq!(over([255, 255, 255]), [26, 26, 26], "paper is the dark ground");
        for (l, d) in light.as_chunks::<4>().0.iter().zip(dark.as_chunks::<4>().0) {
            assert_eq!(over([l[0], l[1], l[2]]), [d[0], d[1], d[2]], "from {l:?}");
        }
    }

    /// The pixels of the card's picture of `s` through `cam` that aren't the processor's, to the byte.
    fn wire_differences(gpu: &mut Gpu, s: &Session, tints: &[(Id, Rgb)], cam: Camera) -> (usize, usize) {
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let cpu = scene.render_in(&cam, tints, &look);
        gpu.draw(&mesh, &cam, tints, PAPER).unwrap();
        let pixels = read(gpu);
        assert_eq!(pixels.len(), cpu.rgba.len());
        let (card, cpu) = (pixels.as_chunks::<4>().0, cpu.rgba.as_chunks::<4>().0);
        let ink = cpu.iter().filter(|c| c[..3] != [255, 255, 255]).count();
        (card.iter().zip(cpu).filter(|(a, b)| a[..3] != b[..3]).count(), ink)
    }

    #[test]
    fn the_card_draws_wireframe_as_the_processor_does_a_pixel_at_a_time() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let mut s = sample();
        s.execute("visual_style", &serde_json::json!({"style": "wireframe"})).unwrap();
        let wall = *s.model.elements.iter().find(|(_, e)| e.category() == "wall").unwrap().0;
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let flat = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let cam = scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..flat }, &look);
        let near = Camera { scale: flat.scale * 6.0, ..flat };
        let check = |what: &str, gpu: &mut Gpu, s: &Session, tints: &[(Id, Rgb)], cam: Camera| {
            let (wrong, ink) = wire_differences(gpu, s, tints, cam);
            eprintln!("{what}: {wrong} pixels differ, of {ink} inked");
            assert!(ink > 500, "{what}: a picture with lines in it, {ink}");
            assert!(wrong * 500 < ink, "{what}: {wrong} of the {ink} pixels inked differ");
        };
        // DUMP=<folder> keeps a tinted picture to look at.
        draws_through(&mut gpu, &s, &[(wall, Rgb(255, 160, 0))], flat);
        check("parallel", &mut gpu, &s, &[], flat);
        check("tinted", &mut gpu, &s, &[(wall, Rgb(255, 160, 0))], flat);
        check("near, lines past the picture", &mut gpu, &s, &[], near);
        check("perspective", &mut gpu, &s, &[], cam);
        check("inside, lines past the eye", &mut gpu, &s, &[], inside(&s, cam));
        // And cut to a box; then what the view hides.
        cut_through(&mut s, [0.6, 0.7, 0.45]);
        check("cut", &mut gpu, &s, &[], flat);
        check("cut, perspective", &mut gpu, &s, &[], cam);
        s.execute("section_box", &serde_json::json!({"on": false})).unwrap();
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"walls": {"hidden": true}}})).unwrap();
        check("hidden", &mut gpu, &s, &[], flat);
    }

    #[test]
    fn in_a_dark_canvas_wireframe_swaps_paper_and_ink_and_a_box_being_dragged_cuts_its_lines() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let mut s = sample();
        s.execute("visual_style", &serde_json::json!({"style": "wireframe"})).unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        gpu.draw(&mesh, &cam, &[], PAPER).unwrap();
        let light = read(&gpu);
        gpu.swapped_ink = true;
        gpu.draw(&mesh, &cam, &[], PAPER).unwrap();
        let dark = read(&gpu);
        let over = |c: [u8; 3]| {
            let [r, g, b] = c.map(i32::from);
            let shift = 255 - r.max(g).max(b) - r.min(g).min(b);
            [r, g, b].map(|v| (26 + (v + shift).clamp(0, 255) * 206 / 255) as u8)
        };
        for (l, d) in light.as_chunks::<4>().0.iter().zip(dark.as_chunks::<4>().0) {
            assert_eq!(over([l[0], l[1], l[2]]), [d[0], d[1], d[2]], "from {l:?}");
        }
        gpu.swapped_ink = false;
        // The mesh of the whole model cut as it is dragged: the picture of that box's own mesh.
        let cut = cut_through(&mut s, [0.6, 0.7, 0.45]);
        gpu.draw_cut(&mesh, &cam, &[], PAPER, Some(cut)).unwrap();
        let dragged = read(&gpu);
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let own = Arc::new(Mesh::new(&scene, &look).unwrap());
        gpu.draw(&own, &cam, &[], PAPER).unwrap();
        let settled = read(&gpu);
        // Its origin is its own, as both are the same model's, which is all f32 rounds differently by.
        let wrong = dragged.iter().zip(&settled).filter(|(a, b)| a != b).count() / 3;
        assert!(wrong < 20, "{wrong} pixels differ");
        assert_ne!(dragged, light, "the box cut something away");
    }

    #[test]
    fn a_box_being_dragged_draws_the_pixels_of_the_box_it_will_be_and_leaves_out_none_of_them() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let mut s = sample();
        let before = cut_through(&mut s, [0.8, 0.9, 0.6]);
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let held = Arc::new(Mesh::new(&scene, &look).unwrap());
        let flat = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let perspective = scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..flat }, &look);
        let after = cut_through(&mut s, [0.5, 0.6, 0.4]);
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let made = Arc::new(Mesh::new(&scene, &look).unwrap());
        assert_ne!(before, after);
        for cam in [flat, perspective] {
            gpu.draw(&made, &cam, &[], PAPER).unwrap();
            let want = read(&gpu);
            // The same camera, and the box moved: nothing of the last box's picture is kept.
            gpu.draw(&held, &cam, &[], PAPER).unwrap();
            let start = read(&gpu);
            assert_ne!(start, want, "the two boxes differ in the picture");
            gpu.draw_cut(&held, &cam, &[], PAPER, Some(after)).unwrap();
            assert!(read(&gpu) == want, "the mesh of the box before, cut to the box after");
            // Back to its own: exact, and with nothing left out that shows.
            gpu.draw(&held, &cam, &[], PAPER).unwrap();
            assert!(read(&gpu) == start);
            gpu.cull = false;
            gpu.draw(&made, &cam, &[], PAPER).unwrap();
            assert!(read(&gpu) == want, "drawing all of it is the same picture");
            gpu.cull = true;
        }
    }

    /// A scan of a red face 4 m across standing in the sample house.
    fn scanned(s: &mut Session) -> Id {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scan.xyz");
        let text: String = (0..=200)
            .flat_map(|i| (0..=150).map(move |k| format!("{} 0 {} 220 30 30\n", f64::from(i) * 0.02, f64::from(k) * 0.02)))
            .collect();
        std::fs::write(&path, text).unwrap();
        s.execute("point_cloud", &serde_json::json!({"path": path, "at": [4000, 3000]})).unwrap();
        // The points' own colours, to the pixel: eye-dome lighting, which shades them, off (its test has it on).
        s.execute("graphic_display_options", &serde_json::json!({"eye_dome": false})).unwrap();
        s.model.elements.iter().rev().find(|(_, e)| e.category() == "pointcloud").map(|(id, _)| *id).unwrap()
    }

    /// Holds the card's picture of `s` to the processor's through `cam`, and its points to theirs: of the pixels either picture
    /// shows in the scan's red, no more than one in 100 only one of them does.
    fn dots_as_the_processor(gpu: &mut Gpu, s: &Session, tints: &[(Id, Rgb)], cam: Camera, expect: bool) {
        draws_through(gpu, s, tints, cam);
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let cpu = scene.render_in(&cam, tints, &look);
        gpu.draw(&mesh, &cam, tints, PAPER).unwrap();
        let pixels = read(gpu);
        let red = |c: &[u8; 4]| c[0] > 200 && c[1] < 60 && c[2] < 60;
        let (card, cpu) = (pixels.as_chunks::<4>().0, cpu.rgba.as_chunks::<4>().0);
        let both = card.iter().zip(cpu).filter(|(a, b)| red(a) && red(b)).count();
        let one = card.iter().zip(cpu).filter(|(a, b)| red(a) != red(b)).count();
        assert_eq!(both > 200, expect, "{both} red pixels in both");
        assert!(one * 100 <= both.max(100), "{one} red pixels in one picture only, {both} in both");
    }

    #[test]
    fn the_card_draws_a_scan_s_points_as_the_processor_does() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let mut s = sample();
        let scan = scanned(&mut s);
        let wall = *s.model.elements.iter().find(|(_, e)| e.category() == "wall").unwrap().0;
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"roofs": {"hidden": true}}})).unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let flat = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let cam = scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..flat }, &look);
        dots_as_the_processor(&mut gpu, &s, &[], flat, true);
        // Selected: the points mixed with the tint, no longer red, and a wall's edges unmoved by them.
        draws_through(&mut gpu, &s, &[(scan, Rgb(0, 120, 215)), (wall, Rgb(255, 160, 0))], flat);
        dots_as_the_processor(&mut gpu, &s, &[], cam, true);
        draws_through(&mut gpu, &s, &[], inside(&s, cam));
        // Hidden line: the faces paper, the points still in their colours and hiding and hidden as ever.
        s.execute("visual_style", &serde_json::json!({"style": "hidden_line"})).unwrap();
        dots_as_the_processor(&mut gpu, &s, &[], flat, true);
        s.execute("visual_style", &serde_json::json!({"style": "shaded"})).unwrap();
        // What is seen through blends over the points behind it.
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"walls": {"transparency": 60}}})).unwrap();
        draws_through(&mut gpu, &s, &[], flat);
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"walls": {"transparency": 0}}})).unwrap();
        // A section box keeps a point whole or not at all.
        cut_through(&mut s, [0.6, 0.7, 0.45]);
        dots_as_the_processor(&mut gpu, &s, &[], flat, true);
        s.execute("section_box", &serde_json::json!({"on": false})).unwrap();
        // What the view hides.
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"pointcloud": {"hidden": true}}})).unwrap();
        dots_as_the_processor(&mut gpu, &s, &[], flat, false);
    }

    /// The card's picture of `mesh` through `cam` with `tints`, drawn afresh, and its ids: the points by the compute pass, or by
    /// quads where `quads`.
    fn points_drawn(gpu: &mut Gpu, mesh: &Arc<Mesh>, cam: &Camera, tints: &[(Id, Rgb)], quads: bool) -> (Vec<u8>, Vec<[u32; 2]>) {
        let raster = if quads { gpu.raster.take() } else { None };
        gpu.forget_progress();
        let mut drawn = None;
        for _ in 0..1000 {
            if gpu.draw(mesh, cam, tints, PAPER).unwrap() {
                drawn = Some((read(gpu), read_ids(gpu)));
                break;
            }
        }
        if raster.is_some() {
            gpu.raster = raster;
        }
        drawn.expect("the picture settles")
    }

    /// The pixels where two pictures differ, and where their ids do.
    fn differ((a, a_ids): &(Vec<u8>, Vec<[u32; 2]>), (b, b_ids): &(Vec<u8>, Vec<[u32; 2]>)) -> (usize, usize) {
        let pixels = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0).filter(|(x, y)| x != y).count();
        (pixels, a_ids.iter().zip(b_ids).filter(|(x, y)| x != y).count())
    }

    /// How many pixels show a point of the mesh's owner `owner`, as the ids name it.
    fn points_of(ids: &[[u32; 2]], owner: u32) -> usize {
        ids.iter().filter(|[plane, o]| *plane == u32::MAX && *o == owner).count()
    }

    #[test]
    fn the_compute_pass_draws_a_scan_s_points_as_the_quads_do_and_names_the_scan_for_picking() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        if gpu.raster.is_none() {
            eprintln!("this card has no 64-bit atomics: its points are drawn as quads alone");
            return;
        }
        let mut s = sample();
        let scan = scanned(&mut s);
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"roofs": {"hidden": true}}})).unwrap();
        let may = pixels_that_may_differ();
        for cut in [false, true] {
            if cut {
                cut_through(&mut s, [0.6, 0.7, 0.45]);
            }
            let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
            let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
            let owner = mesh.owners.iter().position(|o| o.id == scan).unwrap() as u32 + 1;
            let flat = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
            let lens = scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..flat }, &look);
            for (cam, tints) in [(flat, vec![]), (lens, vec![]), (flat, vec![(scan, Rgb(0, 120, 215))])] {
                // The same picture as the processor's, as the quads draw it.
                dots_as_the_processor(&mut gpu, &s, &tints, cam, true);
                let compute = points_drawn(&mut gpu, &mesh, &cam, &tints, false);
                let quads = points_drawn(&mut gpu, &mesh, &cam, &tints, true);
                let (pixels, ids) = differ(&compute, &quads);
                assert!(pixels <= may && ids <= may, "cut {cut}, {cam:?}: {pixels} pixels and {ids} ids differ from the quads'");
                // Picking and the edges read the scan off the points' pixels.
                let shown = points_of(&compute.1, owner);
                assert!(shown > 200, "{shown} pixels name the scan");
                assert_eq!(shown, points_of(&quads.1, owner));
            }
        }
    }

    #[test]
    fn a_card_drawing_quads_draws_a_scan_s_points_as_it_always_has() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        // As a card without 64-bit atomics: none of the compute path.
        gpu.raster = None;
        let mut s = sample();
        scanned(&mut s);
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"roofs": {"hidden": true}}})).unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let flat = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let cam = scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..flat }, &look);
        dots_as_the_processor(&mut gpu, &s, &[], flat, true);
        dots_as_the_processor(&mut gpu, &s, &[], cam, true);
        cut_through(&mut s, [0.6, 0.7, 0.45]);
        dots_as_the_processor(&mut gpu, &s, &[], flat, true);
        assert!(gpu.raster.is_none());
    }

    #[test]
    fn the_compute_pass_draws_a_scan_s_index_nodes_as_the_quads_do() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        if gpu.raster.is_none() {
            eprintln!("this card has no 64-bit atomics: its points are drawn as quads alone");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let mut s = sample();
        crate::stream::testing::indexed_scan(&mut s, dir.path(), [4000.0, 3000.0]);
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"roofs": {"hidden": true}}})).unwrap();
        let model = Arc::clone(&s.model);
        let (scene, look) = (Scene::new(&model), Look::of_3d(&model));
        let far = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let may = pixels_that_may_differ();
        for cam in [
            Camera { scale: far.scale * 3.0, target: [6000.0, 3000.0, 1500.0], ..far },
            Camera { lens: Some(bimcraft_core::view3d::LENS), ..far },
        ] {
            let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
            let mut stream = crate::stream::Stream::default();
            settled(&mut gpu, &mesh, &cam);
            stream_all(&mut gpu, &mut stream, &model, &mesh, cam);
            let compute = points_drawn(&mut gpu, &mesh, &cam, &[], false);
            let quads = points_drawn(&mut gpu, &mesh, &cam, &[], true);
            let (pixels, ids) = differ(&compute, &quads);
            assert!(pixels <= may && ids <= may, "{cam:?}: {pixels} pixels and {ids} ids differ from the quads'");
            let points = compute.1.iter().filter(|[plane, _]| *plane == u32::MAX).count();
            assert!(points > 500, "{points} pixels show the nodes' points");
        }
    }

    /// Streams the nodes `cam` wants of `model`'s indexes to the card, packed for `mesh`, until none is left to come.
    fn stream_all(
        gpu: &mut Gpu,
        stream: &mut crate::stream::Stream,
        model: &Arc<bimcraft_core::model::Model>,
        mesh: &Arc<Mesh>,
        cam: Camera,
    ) {
        let ctx = egui::Context::default();
        for _ in 0..1000 {
            let on = crate::stream::On::Card(mesh);
            stream.frame(&ctx, model, None, &cam, None, 10_000_000, on, &|k| gpu.has_node(k));
            gpu.node_packing(stream.pack());
            let (ready, wanted) = stream.waiting();
            gpu.upload_nodes(ready, wanted, crate::stream::FRAME_BYTES);
            gpu.draw_nodes(stream.wanted());
            if !stream.busy() {
                return;
            }
        }
        panic!("the nodes never all came");
    }

    /// Draws `mesh` through `cam` until the picture is the exact one, and reads it.
    fn settled(gpu: &mut Gpu, mesh: &Arc<Mesh>, cam: &Camera) -> Vec<u8> {
        for _ in 0..1000 {
            if gpu.draw(mesh, cam, &[], PAPER).unwrap() {
                return read(gpu);
            }
        }
        panic!("the picture never settled");
    }

    #[test]
    fn the_card_draws_the_nodes_of_a_scan_s_index_it_streams_as_the_processor_draws_them_read() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let mut s = sample();
        crate::stream::testing::indexed_scan(&mut s, dir.path(), [4000.0, 3000.0]);
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"roofs": {"hidden": true}}})).unwrap();
        let model = Arc::clone(&s.model);
        let (scene, look) = (Scene::new(&model), Look::of_3d(&model));
        let far = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let red = |c: &[u8; 4]| c[0] > 200 && c[1] < 60 && c[2] < 60;
        for cam in [
            Camera { scale: far.scale * 3.0, target: [6000.0, 3000.0, 1500.0], ..far },
            Camera { lens: Some(bimcraft_core::view3d::LENS), ..far },
        ] {
            let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
            let mut stream = crate::stream::Stream::default();
            let top = settled(&mut gpu, &mesh, &cam);
            stream_all(&mut gpu, &mut stream, &model, &mesh, cam);
            // Every node wanted is on the card (those of a view before it may stay there too, within the budget).
            assert!(stream.wanted().iter().all(|k| gpu.has_node(k)), "every node wanted is on the card");
            let card = settled(&mut gpu, &mesh, &cam);
            let detail = bimcraft_core::view3d::scan_detail(&model, &cam, &look, 10_000_000, true);
            let cpu = scene.render_detailed(&cam, &[], &look, &detail);
            let count = |p: &[u8]| p.as_chunks::<4>().0.iter().filter(|c| red(c)).count();
            // Near, the nodes add many points; far, in perspective, a node or so, much of it where the top's are.
            if cam.lens.is_none() {
                assert!(count(&card) > count(&top) + 500, "the nodes add points: {} {}", count(&top), count(&card));
            }
            let (card, cpu) = (card.as_chunks::<4>().0, cpu.rgba.as_chunks::<4>().0);
            let both = card.iter().zip(cpu).filter(|(a, b)| red(a) && red(b)).count();
            let one = card.iter().zip(cpu).filter(|(a, b)| red(a) != red(b)).count();
            // A node's points are 16-bit places in its box: a pixel here and there lands on its neighbour.
            assert!(one * 50 <= both, "{one} red pixels in one picture only, {both} in both");
        }
    }

    #[test]
    fn the_card_draws_a_scan_the_view_sees_through_as_the_processor_does_its_points_and_its_nodes() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let mut s = sample();
        let scan = scanned(&mut s);
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"roofs": {"hidden": true}}})).unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let flat = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let cam = scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..flat }, &look);
        for clear in [50, 100] {
            s.execute("modify", &serde_json::json!({"id": scan, "transparency": clear})).unwrap();
            draws_through(&mut gpu, &s, &[], flat);
            draws_through(&mut gpu, &s, &[], cam);
            draws_through(&mut gpu, &s, &[(scan, Rgb(0, 120, 215))], flat);
        }
        // With a wall seen through too, the nearer of the two over what is opaque.
        s.execute("modify", &serde_json::json!({"id": scan, "transparency": 50})).unwrap();
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"walls": {"transparency": 60}}})).unwrap();
        draws_through(&mut gpu, &s, &[], flat);
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"walls": {"transparency": 0}}})).unwrap();
        // A click on a point of it picks it, where the processor's picture does.
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Mesh::new(&scene, &look).unwrap();
        let cpu = scene.render_in(&flat, &[], &look);
        let mut on = 0;
        for y in (0..480).step_by(3) {
            for x in (0..640).step_by(3) {
                let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                if cpu.pick(x, y) == Some(scan) {
                    on += 1;
                    assert_eq!(mesh.pick(&flat, &[], x, y).map(|h| h.id), Some(scan), "({x}, {y})");
                }
            }
        }
        assert!(on > 20, "{on}");
        // The nodes of an index seen through, drawn with what is seen through.
        let dir = tempfile::tempdir().unwrap();
        let mut s = sample();
        crate::stream::testing::indexed_scan(&mut s, dir.path(), [4000.0, 3000.0]);
        let id = s.model.elements.iter().rev().find(|(_, e)| e.category() == "pointcloud").map(|(id, _)| *id).unwrap();
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"roofs": {"hidden": true}}})).unwrap();
        s.execute("graphic_display_options", &serde_json::json!({"eye_dome": false})).unwrap();
        s.execute("modify", &serde_json::json!({"id": id, "transparency": 50})).unwrap();
        let model = Arc::clone(&s.model);
        let (scene, look) = (Scene::new(&model), Look::of_3d(&model));
        let far = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let near = Camera { scale: far.scale * 3.0, target: [6000.0, 3000.0, 1500.0], ..far };
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let mut stream = crate::stream::Stream::default();
        let top = settled(&mut gpu, &mesh, &near);
        stream_all(&mut gpu, &mut stream, &model, &mesh, near);
        assert!(stream.wanted().iter().all(|k| gpu.has_node(k)));
        let card = settled(&mut gpu, &mesh, &near);
        let detail = bimcraft_core::view3d::scan_detail(&model, &near, &look, 10_000_000, true);
        let cpu = scene.render_detailed(&near, &[], &look, &detail);
        let far_apart = |a: &[u8; 4], b: &[u8; 4]| a[..3].iter().zip(&b[..3]).any(|(x, y)| x.abs_diff(*y) > 6);
        let (card, cpu, top) = (card.as_chunks::<4>().0, cpu.rgba.as_chunks::<4>().0, top.as_chunks::<4>().0);
        // The nodes change many pixels of the top's picture, and the card's are the processor's but for a 16-bit place here and there.
        let added = card.iter().zip(top).filter(|(a, b)| far_apart(a, b)).count();
        let wrong = card.iter().zip(cpu).filter(|(a, b)| far_apart(a, b)).count();
        assert!(added > 500, "the nodes add points: {added}");
        assert!(wrong * 20 <= added, "{wrong} pixels differ from the processor's, {added} the nodes changed");
    }

    #[test]
    fn the_card_keeps_no_more_nodes_than_its_budget_letting_go_of_those_used_longest_ago() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let mut s = Session::new();
        crate::stream::testing::indexed_scan(&mut s, dir.path(), [0.0, 0.0]);
        let model = Arc::clone(&s.model);
        let (scene, look) = (Scene::new(&model), Look::of_3d(&model));
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let far = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let near = Camera { scale: far.scale * 4.0, ..far };
        let mut stream = crate::stream::Stream::default();
        stream_all(&mut gpu, &mut stream, &model, &mesh, near);
        let (all, nodes) = gpu.node_bytes();
        assert!(nodes > 2, "{nodes} nodes");
        // Half as much room: the nodes of another view take the place of those wanted no longer, never past it.
        gpu.set_node_budget(all / 2);
        let mut fresh = crate::stream::Stream::default();
        for cam in [far, Camera { target: [1500.0, 0.0, 2500.0], ..near }, near] {
            stream_all(&mut gpu, &mut fresh, &model, &mesh, cam);
            assert!(gpu.node_bytes().0 <= all / 2, "{} bytes of {}", gpu.node_bytes().0, all / 2);
            assert!(gpu.node_bytes().1 > 0);
        }
    }

    #[test]
    fn eye_dome_lighting_on_the_card_darkens_a_scan_s_edges_as_the_processor_does() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("two.xyz");
        // Two red sheets 2 m square, one a metre in front of the other and half over it.
        let mut text = String::new();
        for i in 0..=100 {
            for k in 0..=100 {
                let (x, z) = (f64::from(i) * 0.02, f64::from(k) * 0.02);
                text += &format!("{x} 0 {z} 255 0 0\n{} -1 {} 255 0 0\n", x + 1.0, z + 1.0);
            }
        }
        std::fs::write(&path, text).unwrap();
        let mut s = Session::new();
        s.execute("point_cloud", &serde_json::json!({"path": path})).unwrap();
        let dark = |p: &[[u8; 4]]| p.iter().filter(|c| c[0] < 120 && c[1] < 40 && c[2] < 40).count();
        let pictures = |s: &Session, gpu: &mut Gpu, perspective: bool| {
            let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
            let flat = scene.fit_in(AZIMUTH, ELEVATION, 320, 240, &look);
            let cam = if perspective { scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..flat }, &look) } else { flat };
            let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
            let card = settled(gpu, &mesh, &cam);
            let cpu = scene.render_in(&cam, &[], &look);
            (dark(card.as_chunks::<4>().0), dark(cpu.rgba.as_chunks::<4>().0))
        };
        for perspective in [false, true] {
            s.execute("graphic_display_options", &serde_json::json!({"eye_dome": false})).unwrap();
            let (card_before, cpu_before) = pictures(&s, &mut gpu, perspective);
            s.execute("graphic_display_options", &serde_json::json!({"eye_dome": true})).unwrap();
            let (card, cpu) = pictures(&s, &mut gpu, perspective);
            s.execute("graphic_display_options", &serde_json::json!({"eye_dome": false})).unwrap();
            assert!(cpu > cpu_before + 50, "the processor darkens: {cpu_before} {cpu}");
            assert!(card > card_before + 50, "the card darkens: {card_before} {card}");
            assert!(card.abs_diff(cpu) * 5 <= cpu, "as much: {card} on the card, {cpu} on the processor");
            assert_eq!(pictures(&s, &mut gpu, perspective).0, card_before, "off again, as it was");
        }
    }

    #[test]
    fn a_scan_alone_is_drawn_with_no_edges_round_its_points() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let mut s = Session::new();
        scanned(&mut s);
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        dots_as_the_processor(&mut gpu, &s, &[], cam, true);
        // Nothing but points and a level's lines: no edge is drawn round them.
        gpu.draw(&Arc::new(Mesh::new(&scene, &look).unwrap()), &cam, &[], PAPER).unwrap();
        let pixels = read(&gpu);
        let edges = pixels.as_chunks::<4>().0.iter().filter(|c| c[..3] == [48, 48, 48]).count();
        assert_eq!(edges, 0, "pixels in the edges' colour");
    }

    #[test]
    fn past_a_frame_s_budget_a_scan_settles_on_the_picture_drawn_in_one_go() {
        let Some(mut once) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let Some(mut parts) = headless() else { return };
        let mut s = sample();
        scanned(&mut s);
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        once.draw(&mesh, &cam, &[], PAPER).unwrap();
        let want = read(&once);
        parts.budget = (mesh.cost(&mesh.visible(&cam)) + mesh.dots.len()) / 5 + 1;
        let turned = Camera { azimuth: cam.azimuth + 20.0, ..cam };
        parts.draw(&mesh, &turned, &[], PAPER).unwrap();
        let mut frames = 0;
        while !parts.draw(&mesh, &cam, &[], PAPER).unwrap() {
            frames += 1;
            assert!(frames < 64, "it settles");
        }
        assert!(frames >= 2, "{frames} frames");
        assert!(read(&parts) == want, "the settled picture is the one drawn in one go");
    }

    #[test]
    fn past_a_frame_s_budget_a_section_box_settles_on_the_picture_drawn_in_one_go() {
        let Some(mut once) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let Some(mut parts) = headless() else { return };
        let mut s = sample();
        cut_through(&mut s, [0.6, 0.7, 0.45]);
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        once.draw(&mesh, &cam, &[], PAPER).unwrap();
        let want = read(&once);
        parts.budget = mesh.cost(&mesh.visible(&cam)) / 5 + 1;
        let turned = Camera { azimuth: cam.azimuth + 20.0, ..cam };
        parts.draw(&mesh, &turned, &[], PAPER).unwrap();
        let mut frames = 0;
        while !parts.draw(&mesh, &cam, &[], PAPER).unwrap() {
            frames += 1;
            assert!(frames < 64, "it settles");
        }
        assert!(frames >= 2, "{frames} frames");
        assert!(read(&parts) == want, "the settled picture is the one drawn in one go");
    }

    #[test]
    fn the_card_draws_what_the_view_sees_through_as_the_processor_does() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let mut s = sample();
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"walls": {"transparency": 60}}})).unwrap();
        draws_as_the_processor(&mut gpu, &s, &[]);
        // A wall seen through and selected shows its tint, however see-through it is.
        let wall = *s.model.elements.iter().find(|(_, e)| e.category() == "wall").unwrap().0;
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "elements": {wall.to_string(): {"transparency": 90}}})).unwrap();
        draws_as_the_processor(&mut gpu, &s, &[(wall, Rgb(255, 160, 0))]);
        // A mass is seen through unless the view says otherwise.
        s.execute("mass", &serde_json::json!({"level": "Level 1", "boundary": [[-3000, -3000], [3000, -3000], [3000, 3000], [-3000, 3000]], "height": 9000}))
            .unwrap();
        draws_as_the_processor(&mut gpu, &s, &[]);
    }

    #[test]
    fn the_card_draws_a_translucent_roofs_hips_and_silhouette_as_the_processor_does() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the roof's strokes are not compared");
            return;
        };
        let mut s = Session::new();
        let id = s
            .execute("roof", &serde_json::json!({"level":"Level 2","boundary":[[0,0],[8000,0],[8000,5400],[0,5400]],"slope":30}))
            .unwrap()["id"]
            .as_u64()
            .unwrap();
        s.execute("graphics", &serde_json::json!({"view":"{3D}","hide":["level","grid"],"categories":{"roof":{"transparency":1,"projection":{"fill":[235,190,120],"color":[177,14,38]}}}})).unwrap();
        let cam = Scene::new(&s.model).fit_in(-55.0, 28.0, 760, 450, &Look::of_3d(&s.model));
        for (edges, silhouette) in [(true, 2), (true, 0), (false, 5), (false, 0)] {
            s.execute(
                "graphic_display_options",
                &serde_json::json!({"view":"{3D}","edges":edges,"silhouette":silhouette,"ambient_shadows":false}),
            )
            .unwrap();
            draws_through(&mut gpu, &s, &[], cam);
        }
        s.execute("graphic_display_options", &serde_json::json!({"view":"{3D}","edges":true,"silhouette":4})).unwrap();
        s.execute("graphics", &serde_json::json!({"view":"{3D}","categories":{"roof":{"transparency":100}}})).unwrap();
        draws_through(&mut gpu, &s, &[], cam);
        draws_through(&mut gpu, &s, &[(id, Rgb(255, 160, 0))], cam);
    }

    #[test]
    fn the_card_draws_a_glass_layer_as_the_processor_does() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's glass is not compared");
            return;
        };
        let mut s = sample();
        s.script(
            r#"type {"category": "wall", "name": "Curtain", "layers": [{"material": "Glass", "thickness": 50}, {"material": "Concrete block", "thickness": 100}]}
               wall {"points": [[-6000,-6000],[6000,-6000]], "type": "Curtain"}
               column {"at": [0, -7000]}"#,
        )
        .unwrap();
        draws_as_the_processor(&mut gpu, &s, &[]);
    }

    #[test]
    fn the_card_draws_edges_silhouettes_and_ambient_shadows_as_the_processor_does() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's edges and shadows are not compared");
            return;
        };
        let mut s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let mesh = |s: &Session| Arc::new(Mesh::new(&Scene::new(&s.model), &Look::of_3d(&s.model)).unwrap());
        gpu.draw(&mesh(&s), &cam, &[], PAPER).unwrap();
        let plain = read(&gpu);
        for options in [
            serde_json::json!({"edges": false}),
            serde_json::json!({"edges": true, "silhouette": 3}),
            serde_json::json!({"silhouette": 0, "ambient_shadows": true}),
            serde_json::json!({"edges": false, "silhouette": 6, "ambient_shadows": true}),
        ] {
            s.execute("graphic_display_options", &options).unwrap();
            draws_as_the_processor(&mut gpu, &s, &[]);
        }
        // In perspective too, where a pixel's worth of depth changes with the depth.
        let cam_p = scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..cam }, &look);
        draws_through(&mut gpu, &s, &[], cam_p);
        // Ambient shadows alone: the card's own picture darkens in corners and lightens nowhere.
        s.execute("graphic_display_options", &serde_json::json!({"edges": true, "silhouette": 0})).unwrap();
        gpu.draw(&mesh(&s), &cam, &[], PAPER).unwrap();
        let shadowed = read(&gpu);
        let (a, b) = (plain.as_chunks::<4>().0, shadowed.as_chunks::<4>().0);
        let darker = a.iter().zip(b).filter(|(p, q)| (0..3).all(|i| q[i] < p[i])).count();
        let lighter = a.iter().zip(b).filter(|(p, q)| (0..3).any(|i| q[i] > p[i])).count();
        assert!(darker > 500 && lighter == 0, "{darker} pixels darker, {lighter} lighter");
    }

    /// Low-poly plants, never outlined: before a wall and behind it, on the ground, in a bed and a hedge, with every setting of the
    /// view's edges, in each style, selected, in perspective and from far enough off that boxes stand in for some.
    #[test]
    fn the_card_draws_low_poly_plants_without_outlines_as_the_processor_does() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's low-poly plants are not compared");
            return;
        };
        let mut s = Session::new();
        let mut run = |id: &str, p: serde_json::Value| s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"));
        run("floor", serde_json::json!({"boundary": [[-12000, -12000], [12000, -12000], [12000, 12000], [-12000, 12000]]}));
        let tree = run("component", serde_json::json!({"family": "Plant", "type": "Generic Tree", "at": [0, 0]}))["id"].as_u64().unwrap();
        run("component", serde_json::json!({"family": "Plant", "type": "Generic Tree", "at": [7000, 6000], "angle": 40}));
        run("wall", serde_json::json!({"points": [[-6000, -6000], [6000, -6000]], "height": 2400}));
        let shrub = serde_json::json!({"family": "Plant", "type": "Generic Shrub"});
        run("hedge", serde_json::json!({"line": [[-9000, -9000], [9000, -9000]], "plant": shrub, "spacing": 1200}));
        run(
            "planting_area",
            serde_json::json!({"boundary": [[-11000, 2000], [-5000, 2000], [-5000, 10000], [-11000, 10000]], "density": 0.3, "mix": [shrub]}),
        );
        run("graphics", serde_json::json!({"view": "{3D}", "plants": "low_poly"}));
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let cam = scene.fit_in(AZIMUTH, 15.0, 640, 480, &look);
        for style in ["shaded", "hidden_line"] {
            s.execute("visual_style", &serde_json::json!({"style": style})).unwrap();
            for options in [serde_json::json!({"edges": true, "silhouette": 0}), serde_json::json!({"edges": true, "silhouette": 3})] {
                s.execute("graphic_display_options", &options).unwrap();
                draws_through(&mut gpu, &s, &[], cam);
                draws_through(&mut gpu, &s, &[(tree, Rgb(40, 110, 220))], cam);
                draws_through(&mut gpu, &s, &[], scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..cam }, &look));
                draws_through(&mut gpu, &s, &[], Camera { scale: cam.scale / 12.0, ..cam });
            }
        }
    }

    /// A view's own light, a fixed one or the sun's, shades on the card as on the processor, from the lit side and the shaded.
    #[test]
    fn the_card_lights_a_view_from_a_light_in_the_model_as_the_processor_does() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: the card's light is not compared");
            return;
        };
        let mut s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        gpu.draw(&Arc::new(Mesh::new(&scene, &look).unwrap()), &scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look), &[], PAPER).unwrap();
        let viewer = read(&gpu);
        for light in [
            serde_json::json!({"azimuth": 200, "altitude": 35}),
            serde_json::json!({"azimuth": 20, "altitude": 10}),
            serde_json::json!({"azimuth": 0, "altitude": 90}),
        ] {
            s.execute("graphic_display_options", &serde_json::json!({"light": light})).unwrap();
            draws_as_the_processor(&mut gpu, &s, &[]);
            let look = Look::of_3d(&s.model);
            for azimuth in [AZIMUTH + 90.0, AZIMUTH + 180.0] {
                draws_through(&mut gpu, &s, &[], scene.fit_in(azimuth, ELEVATION, 640, 480, &look));
            }
            draws_through(
                &mut gpu,
                &s,
                &[],
                scene.fit_from(
                    Camera { lens: Some(bimcraft_core::view3d::LENS), ..scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look) },
                    &look,
                ),
            );
        }
        // And it is another picture than the viewer's light gives.
        draws_as_the_processor(&mut gpu, &s, &[]);
        let lit = read(&gpu);
        let changed = viewer.as_chunks::<4>().0.iter().zip(lit.as_chunks::<4>().0).filter(|(a, b)| a != b).count();
        assert!(changed > 2000, "{changed} pixels changed with the light");
        // A mesh made under one light draws under another it is handed, as a mesh made under that one does.
        let old = Arc::new(Mesh::new(&scene, &Look::of_3d(&s.model)).unwrap());
        s.execute("graphic_display_options", &serde_json::json!({"light": {"azimuth": 120, "altitude": 50}})).unwrap();
        let look = Look::of_3d(&s.model);
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        gpu.light = Some(look.lit());
        gpu.draw(&old, &cam, &[], PAPER).unwrap();
        let handed = read(&gpu);
        gpu.light = None;
        gpu.draw(&Arc::new(Mesh::new(&scene, &look).unwrap()), &cam, &[], PAPER).unwrap();
        assert!(handed == read(&gpu), "the light handed over draws as the mesh's own");
        gpu.draw(&old, &cam, &[], PAPER).unwrap();
        assert!(handed != read(&gpu), "and the old mesh alone still draws under its own");
    }

    #[test]
    fn a_model_with_nothing_to_draw_draws_the_ground() {
        let Some(mut gpu) = headless() else { return };
        let s = Session::new();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 64, 48, &look);
        gpu.draw(&mesh, &cam, &[], Rgb(10, 20, 30)).unwrap();
        let pixels = read(&gpu);
        // Nothing but the ground, and the new project's level lines over it.
        let ground = pixels.as_chunks::<4>().0.iter().filter(|p| **p == [10, 20, 30, 255]).count();
        assert!(ground * 10 >= pixels.len() / 4 * 9 && ground < pixels.len() / 4, "{ground} of {} pixels are the ground", pixels.len() / 4);
    }

    #[test]
    fn a_cached_canvas_works_without_a_window_until_its_device_is_lost() {
        let Some(gpu) = headless() else {
            eprintln!("no graphics adapter here: the cached canvas is not tested");
            return;
        };
        let pipeline = Arc::new(crate::retained::Pipeline::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Bgra8Unorm));
        let mut card = Card::with(gpu);
        card.canvas = Some(pipeline.clone());
        assert!(Arc::ptr_eq(&card.canvas().unwrap(), &pipeline));
        card.gpu.as_ref().unwrap().lose();
        assert!(card.canvas().is_none());
        assert!(card.take_loss().is_some());
        assert!(card.canvas.is_none());
    }

    #[test]
    fn a_lost_device_rejects_draws_and_uploads_in_both_renderers() {
        let Some(mut gpu) = headless() else {
            eprintln!("no graphics adapter here: device loss is not tested");
            return;
        };
        // A section worker creates a second renderer on the same device.
        let mut section = Gpu::from_device(gpu.device.clone(), gpu.queue.clone(), gpu.loss.clone()).unwrap();
        let s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 320, 240, &look);
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        assert!(gpu.draw(&mesh, &cam, &[], PAPER).unwrap());
        gpu.lose();
        for renderer in [&mut gpu, &mut section] {
            let drawn = renderer.draw(&mesh, &cam, &[], PAPER).unwrap_err();
            assert!(drawn.starts_with(LOST), "{drawn}");
            assert!(renderer.picture().is_none() && renderer.mesh.is_none());
            let upload = renderer.prepare_upload(&egui::Context::default(), &mesh).unwrap_err();
            assert_eq!(upload, drawn);
            assert!(renderer.upload_requested.is_none());
        }
        let restarted = Gpu::from_device(gpu.device.clone(), gpu.queue.clone(), gpu.loss.clone());
        assert!(restarted.is_err_and(|e| e.starts_with(LOST)));
    }

    /// `cargo test -p bimcraft-ui-egui --release gpu_speed -- --ignored --nocapture`: the 20-storey tower at 1920 x 1080, orbited.
    /// The card's frames are timed back to back, apart from the processor's: timed straight after a processor's picture, a frame
    /// waits for the card to wake from idle (24 ms on an RTX 2060 for a 1.5 ms frame), which a window turning the view never does.
    #[test]
    fn within_finds_what_of_a_span_is_seen_in_order() {
        let seen = [0..3, 6..12, 15..30];
        assert_eq!(within(&seen, 0..30), vec![0..3, 6..12, 15..30]);
        assert_eq!(within(&seen, 3..6), vec![]);
        assert_eq!(within(&seen, 9..18), vec![9..12, 15..18]);
        assert_eq!(within(&seen, 30..40), vec![]);
        assert_eq!(within(&[], 0..9), vec![]);
    }

    #[test]
    fn parts_taken_one_after_another_draw_each_triangle_and_copy_once() {
        let draws = vec![
            (false, Draw::Own(0..30)),
            (false, Draw::Copies { corners: 6..18, from: From::Seen, copies: 2..9 }),
            (false, Draw::Dots(5..12)),
            (true, Draw::Copies { corners: 0..9, from: From::Mesh, copies: 0..4 }),
        ];
        let total: usize = draws.iter().map(|(_, d)| d.cost()).sum();
        assert_eq!(total, 10 + 28 + 7 + 12);
        for step in [1, 3, 5, 7, 11, 50] {
            let (mut own, mut copies, mut dots) = (Vec::new(), Vec::new(), Vec::new());
            let mut a = 0;
            while a < total {
                let b = (a + step).min(total);
                for (clear, d) in part_of(&draws, a, b) {
                    match d {
                        Draw::Own(r) => own.extend(r),
                        Draw::Copies { copies: c, from, .. } => copies.extend(c.map(|k| (clear, from, k))),
                        Draw::Dots(r) => dots.extend(r),
                    }
                }
                a = b;
            }
            assert_eq!(own, (0..30).collect::<Vec<_>>(), "step {step}");
            assert_eq!(dots, (5..12).collect::<Vec<_>>(), "step {step}");
            let mut want: Vec<_> = (2..9).map(|k| (false, From::Seen, k)).collect();
            want.extend((0..4).map(|k| (true, From::Mesh, k)));
            assert_eq!(copies, want, "step {step}");
        }
    }

    #[test]
    fn spans_are_whole_and_in_order_across_buffers() {
        assert_eq!(spans(6, 0..15), vec![(0, 0..6), (1, 0..6), (2, 0..3)]);
        assert_eq!(spans(6, 3..9), vec![(0, 3..6), (1, 0..3)]);
        assert_eq!(spans(6, 6..12), vec![(1, 0..6)]);
        assert_eq!(spans(6, 4..4), vec![]);
        // Past what 32 bits count, each buffer's own stay small.
        let far = 9_000_000_000 / 300 * 300;
        assert_eq!(spans(300, far..far + 600), vec![((far / 300) as usize, 0..300), ((far / 300 + 1) as usize, 0..300)]);
    }

    /// Draws until the picture is exact, the card never holding more than `room` bytes of vertices; how many frames it took.
    fn settles(gpu: &mut Gpu, mesh: &Arc<Mesh>, cam: &Camera, room: u64) -> usize {
        let mut frames = 1;
        while !gpu.draw(mesh, cam, &[], PAPER).unwrap() {
            frames += 1;
            assert!(gpu.holding() <= room, "{} bytes held, of {room}", gpu.holding());
            assert!(frames < 400, "it never settles");
        }
        assert!(gpu.holding() <= room, "{} bytes held, of {room}", gpu.holding());
        frames
    }

    /// A buffer of 200 triangles, so that the sample house takes many.
    const CHUNK: u64 = STRIDE * 3 * 200;

    #[test]
    fn a_card_that_holds_little_settles_on_the_picture_of_one_that_holds_all() {
        let Some(mut whole) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let Some(mut small) = headless() else { return };
        small.vertex_bytes = CHUNK;
        small.card_bytes = 2 * CHUNK;
        let mut s = sample();
        for seen_through in [false, true] {
            if seen_through {
                s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"walls": {"transparency": 50}}})).unwrap();
            }
            let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
            let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
            assert!(mesh.vertices.len() as u64 * STRIDE > 8 * CHUNK, "far more than it holds: {} vertices", mesh.vertices.len());
            let parallel = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
            let cam = scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..parallel }, &look);
            for cam in [parallel, cam, inside(&s, cam)] {
                whole.draw(&mesh, &cam, &[], PAPER).unwrap();
                let want = read(&whole);
                let turned = Camera { azimuth: cam.azimuth + 10.0, ..cam };
                small.draw(&mesh, &turned, &[], PAPER).unwrap();
                let frames = settles(&mut small, &mesh, &cam, 2 * CHUNK);
                assert!(frames >= 3, "{frames} frames");
                assert!(read(&small) == want, "seen through {seen_through}: the settled picture is the one drawn with all of it held");
            }
        }
    }

    #[test]
    fn an_allocation_that_fails_is_a_signal_to_hold_less_not_a_card_that_failed() {
        let Some(mut whole) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let Some(mut full) = headless() else { return };
        full.vertex_bytes = CHUNK;
        // It says nothing of how much it has until it has no more.
        assert_eq!(full.card_bytes, u64::MAX);
        full.full_at = Some(3 * CHUNK);
        let s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        whole.draw(&mesh, &cam, &[], PAPER).unwrap();
        settles(&mut full, &mesh, &cam, 3 * CHUNK);
        assert!(full.card_bytes <= 3 * CHUNK, "{} bytes", full.card_bytes);
        // Asked to hold less again, as a frame's own work running out asks: half of it, and the same picture.
        assert!(full.hold_less());
        assert!(full.card_bytes < 3 * CHUNK, "{} bytes", full.card_bytes);
        let less = full.card_bytes;
        settles(&mut full, &mesh, &cam, less);
        assert!(read(&full) == read(&whole), "the same picture, for less held");
        // And so is the next mesh, from what the last one found: it isn't asked to fail again.
        let again = Arc::new(Mesh::new(&scene, &look).unwrap());
        settles(&mut full, &again, &cam, 3 * CHUNK);
        assert!(read(&full) == read(&whole));
    }

    #[test]
    fn a_view_that_stays_within_what_the_card_holds_comes_to_be_drawn_whole_and_what_it_cannot_see_is_let_go() {
        let Some(mut small) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        small.vertex_bytes = CHUNK;
        let s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let fit = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        // Near the last of the vertices, seeing few of the buffers: room for those and no more, and they aren't the ones a first
        // upload holds.
        let last = mesh.vertices.last().map_or(fit.target, |v| std::array::from_fn(|i| f64::from(v.position[i]) + mesh.origin[i]));
        let near = Camera { scale: fit.scale * 12.0, target: last, ..fit };
        let chunks = |seen: &Visible| -> std::collections::BTreeSet<u64> {
            let per = CHUNK / STRIDE;
            seen.vertices.iter().flat_map(|r| r.start as u64 / per..=(r.end as u64 - 1) / per).collect()
        };
        let seen = chunks(&mesh.visible(&near));
        let all = (mesh.vertices.len() as u64 * STRIDE).div_ceil(CHUNK);
        assert!((seen.len() as u64) < all, "{} of {all} buffers seen", seen.len());
        // What those buffers take on the card, their corners shared.
        let per = (CHUNK / STRIDE) as usize;
        let room: u64 = seen.iter().map(|k| store_bytes(&mesh, Kind::Own, (*k as usize, per), true, &|| false).ok().unwrap().size()).sum();
        assert!(room < seen.len() as u64 * CHUNK, "shared, they take less");
        small.card_bytes = room;
        // Past what it holds, standing in, at first; moving a little each frame, and the card bringing in what the view wants.
        let moved = |i: u32| Camera { azimuth: near.azimuth + f64::from(i) * 1e-6, ..near };
        small.draw(&mesh, &fit, &[], PAPER).unwrap();
        let first: std::collections::BTreeSet<u64> =
            small.mesh.as_ref().unwrap().vertices.buffers.iter().enumerate().filter(|(_, b)| b.is_some()).map(|(k, _)| k as u64).collect();
        assert!(!seen.is_subset(&first), "seen {seen:?}, held at first {first:?}");
        let mut whole = false;
        for i in 0..seen.len() as u32 + 8 {
            let cam = moved(i);
            whole = small.draw(&mesh, &cam, &[], PAPER).unwrap();
            assert!(small.holding() <= room, "{} bytes held, of {room}", small.holding());
        }
        assert!(whole, "all it sees is held, so a moved frame is drawn at once");
        let up = small.mesh.as_ref().unwrap();
        let held: std::collections::BTreeSet<u64> =
            up.vertices.buffers.iter().enumerate().filter(|(_, b)| b.is_some()).map(|(k, _)| k as u64).collect();
        assert!(chunks(&mesh.visible(&moved(0))).is_subset(&held), "held {held:?}");
    }

    /// The card run out for real: filled with buffers until an allocation fails, which takes all of its memory from whatever else
    /// is using it, so it is run by hand, on a machine with nothing else to lose: `cargo test -p bimcraft-ui-egui -- --ignored
    /// a_card_really_out_of_memory --nocapture`.
    #[test]
    #[ignore]
    fn a_card_really_out_of_memory_still_settles_on_the_picture() {
        let Some(mut whole) = headless() else { return };
        let Some(mut full) = headless() else { return };
        full.vertex_bytes = CHUNK;
        let s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        whole.draw(&mesh, &cam, &[], PAPER).unwrap();
        let want = read(&whole);
        // The targets first, then all that is left in buffers, each written so that the card must place it.
        full.draw(&Arc::new(Mesh::new(&Scene::new(&Session::new().model), &look).unwrap()), &cam, &[], PAPER).unwrap();
        let mut filler = Vec::new();
        for _ in 0..1024 {
            let guard = scopes(&full.device);
            let buffer = full.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("filler"),
                size: VERTEX_BUFFER,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            full.queue.submit([]);
            let out = out_of_memory(guard).unwrap();
            if out {
                break;
            }
            filler.push(buffer);
        }
        eprintln!("the card took {} MB of buffers before it said it was full", filler.len() * 256);
        let frames = settles(&mut full, &mesh, &cam, u64::MAX);
        eprintln!("settled in {frames} frames, holding {} bytes, room for {}", full.holding(), full.card_bytes);
        assert!(read(&full) == want);
    }

    #[test]
    fn a_wireframe_on_a_card_that_holds_little_settles_on_the_picture_of_one_that_holds_all() {
        let Some(mut whole) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let Some(mut small) = headless() else { return };
        small.vertex_bytes = WIRE * 300;
        let room = 2 * WIRE * 300;
        small.card_bytes = room;
        let mut s = sample();
        s.execute("visual_style", &serde_json::json!({"style": "wireframe"})).unwrap();
        let wall = *s.model.elements.iter().find(|(_, e)| e.category() == "wall").unwrap().0;
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        assert!(mesh.wires.len() as u64 > 6 * 300, "far more than it holds: {} lines", mesh.wires.len());
        let flat = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let cam = scene.fit_from(Camera { lens: Some(bimcraft_core::view3d::LENS), ..flat }, &look);
        let tinted = [(wall, Rgb(255, 160, 0))];
        for (cam, tints, dark) in [(flat, &[][..], false), (flat, &tinted[..], false), (cam, &[][..], false), (flat, &tinted[..], true)] {
            (whole.swapped_ink, small.swapped_ink) = (dark, dark);
            assert!(whole.draw(&mesh, &cam, tints, PAPER).unwrap());
            let want = read(&whole);
            // Come to from another camera: what the card holds stands in, and the picture says it isn't exact.
            let turned = Camera { azimuth: cam.azimuth + 10.0, ..cam };
            assert!(!small.draw(&mesh, &turned, tints, PAPER).unwrap(), "past what it holds, not whole");
            assert!(small.holding() <= room, "{} bytes held, of {room}", small.holding());
            assert!(!small.draw(&mesh, &cam, tints, PAPER).unwrap(), "the camera moved: this frame stands in as well");
            let standing = read(&small);
            assert_ne!(standing, want, "what stands in is not all of it");
            let mut frames = 0;
            while !small.draw(&mesh, &cam, tints, PAPER).unwrap() {
                frames += 1;
                assert!(frames < 200, "it never settles");
                assert!(small.holding() <= room, "{} bytes held, of {room}", small.holding());
                assert_eq!(read(&small), standing, "the picture changed before the exact one was whole");
            }
            assert!(frames >= 3, "{frames} frames");
            assert!(read(&small) == want, "dark {dark}, {} tints: the same picture", tints.len());
            // Settled, drawing it again does nothing and is exact at once.
            assert!(small.draw(&mesh, &cam, tints, PAPER).unwrap());
            assert!(read(&small) == want);
        }
        // Past what it holds a cut box settles on the same as well.
        let cut = cut_through(&mut s, [0.6, 0.7, 0.45]);
        whole.swapped_ink = false;
        small.swapped_ink = false;
        whole.draw_cut(&mesh, &flat, &[], PAPER, Some(cut)).unwrap();
        let mut frames = 0;
        while !small.draw_cut(&mesh, &flat, &[], PAPER, Some(cut)).unwrap() {
            frames += 1;
            assert!(frames < 200, "it never settles");
        }
        assert!(read(&small) == read(&whole));
    }

    #[test]
    fn a_scan_on_a_card_that_holds_little_settles_on_the_picture_of_one_that_holds_all() {
        let Some(mut whole) = headless() else {
            eprintln!("no graphics adapter here: the card's picture is not compared");
            return;
        };
        let Some(mut small) = headless() else { return };
        small.vertex_bytes = CHUNK;
        small.card_bytes = 2 * CHUNK;
        let mut s = sample();
        scanned(&mut s);
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"roofs": {"hidden": true}}})).unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        assert!(mesh.dots.len() as u64 * DOT > 8 * CHUNK, "{} points", mesh.dots.len());
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        whole.draw(&mesh, &cam, &[], PAPER).unwrap();
        let turned = Camera { azimuth: cam.azimuth + 10.0, ..cam };
        small.draw(&mesh, &turned, &[], PAPER).unwrap();
        assert!(small.holding() <= 2 * CHUNK, "{} bytes held", small.holding());
        settles(&mut small, &mesh, &cam, 2 * CHUNK);
        let up = small.mesh.as_ref().unwrap();
        assert!(up.dots.held() < up.dots.buffers.len(), "{} of {} buffers of points held", up.dots.held(), up.dots.buffers.len());
        assert!(read(&small) == read(&whole), "the same picture, its points streamed through");
    }

    #[test]
    fn a_card_too_small_for_one_buffer_says_so_and_nothing_is_kept() {
        let Some(mut tiny) = headless() else { return };
        tiny.card_bytes = 16;
        let s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
        let err = tiny.draw(&mesh, &scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look), &[], PAPER).unwrap_err();
        assert!(err.contains("memory"), "{err}");
        assert!(tiny.mesh.is_none());
    }

    #[test]
    fn a_mesh_in_many_buffers_draws_the_pixels_of_one() {
        let Some(mut whole) = headless() else { return };
        let Some(mut split) = headless() else { return };
        // A few triangles to a buffer, so that many draws go across the line from what is opaque to what is seen through.
        split.vertex_bytes = STRIDE * 3 * 25;
        let mut s = sample();
        for (name, cam_lens) in [("parallel", None), ("perspective", Some(35.0))] {
            for seen_through in [false, true] {
                if seen_through {
                    s.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"walls": {"transparency": 50}}})).unwrap();
                }
                let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
                let mesh = Arc::new(Mesh::new(&scene, &look).unwrap());
                assert!(mesh.vertices.len() > 75 * 4, "enough for several buffers");
                let cam = Camera { lens: cam_lens, ..scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look) };
                let cam = scene.fit_from(cam, &look);
                let tints = [(mesh.owners[0].id, Rgb(0, 120, 215))];
                for gpu in [&mut whole, &mut split] {
                    gpu.draw(&mesh, &cam, &tints, PAPER).unwrap();
                    gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                }
                let up = split.mesh.as_ref().unwrap();
                assert!(up.vertices.buffers.len() > 3, "{} buffers", up.vertices.buffers.len());
                assert_eq!(whole.mesh.as_ref().unwrap().vertices.buffers.len(), 1);
                assert_eq!(read(&whole), read(&split), "{name}, seen through {seen_through}");
            }
        }
    }

    #[test]
    #[ignore]
    fn gpu_speed() {
        use std::time::Instant;
        let Some(mut gpu) = headless() else { return };
        let mut s = Session::new();
        s.execute("highrise", &serde_json::json!({})).unwrap();
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
        let stats = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            format!("median {:.2} ms, p95 {:.2} ms", v[v.len() / 2], v[(v.len() * 95).div_ceil(100) - 1])
        };
        let walls: Vec<Id> = s.model.elements.iter().filter(|(_, e)| e.category() == "wall").map(|(id, _)| *id).collect();
        let selected: Vec<(Id, Rgb)> = walls.iter().map(|id| (*id, Rgb(0, 120, 215))).collect();
        let mut cases = vec![("textured", s.model.clone())];
        let mut plain = Session::new();
        plain.execute("highrise", &serde_json::json!({})).unwrap();
        let names: Vec<String> = plain.model.materials.iter().filter(|(_, m)| m.texture.is_some()).map(|(n, _)| n.clone()).collect();
        for name in names {
            plain.execute("material", &serde_json::json!({"name": name, "texture": null})).unwrap();
        }
        cases.push(("untextured", plain.model.clone()));
        let mut clear = plain;
        clear.execute("graphics", &serde_json::json!({"view": "{3D}", "categories": {"windows": {"transparency": 60}}})).unwrap();
        cases.push(("windows see-through", clear.model.clone()));
        for (name, model) in cases {
            let (scene, look) = (Scene::new(&model), Look::of_3d(&model));
            let t = Instant::now();
            let Ok(mesh) = Mesh::new(&scene, &look).map(Arc::new) else {
                eprintln!("{name}: the card doesn't draw it");
                continue;
            };
            eprintln!("{name}: mesh of {} vertices in {:.1} ms", mesh.vertices.len(), ms(t));
            let cams: Vec<_> = (0..60).map(|i| scene.fit_in(AZIMUTH + f64::from(i) * 3.0, ELEVATION, 1920, 1080, &look)).collect();
            let t = Instant::now();
            gpu.draw(&mesh, &cams[0], &[], PAPER).unwrap();
            gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            eprintln!("  first frame (uploads the mesh): {:.1} ms", ms(t));
            for (what, tints) in [("nothing selected", &[][..]), ("every wall selected", &selected[..])] {
                let (mut submit, mut frame) = (Vec::new(), Vec::new());
                for (i, cam) in cams.iter().enumerate() {
                    let t = Instant::now();
                    gpu.draw(&mesh, cam, tints, PAPER).unwrap();
                    let sent = ms(t);
                    gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                    if i >= 5 {
                        submit.push(sent);
                        frame.push(ms(t));
                    }
                }
                eprintln!("  {what}: frame {}; of it, sending {}", stats(frame), stats(submit));
            }
            let cpu: Vec<f64> = cams[..9]
                .iter()
                .map(|cam| {
                    let t = Instant::now();
                    std::hint::black_box(scene.render_in(cam, &[], &look));
                    ms(t)
                })
                .collect();
            eprintln!("  processor: {}", stats(cpu));
            let t = Instant::now();
            let hit = mesh.pick(&cams[0], &[], 960.0, 540.0);
            eprintln!("  first pick (builds the hierarchy): {:.1} ms, {hit:?}", ms(t));
            let t = Instant::now();
            for i in 0..100 {
                std::hint::black_box(mesh.pick(&cams[0], &[], 400.0 + f64::from(i) * 10.0, 540.0));
            }
            eprintln!("  next picks: {:.3} ms each", ms(t) / 100.0);
        }
    }
}
