//! Transparent overlay renderer (9, 10, 17): a single `wgpu` pipeline that draws a
//! renderer-agnostic [`DrawList`] as premultiplied-alpha textured quads from one runtime atlas.
//!
//! * The surface is the winit overlay window; the swap chain uses a non-sRGB `Bgra8Unorm` /
//!   `Rgba8Unorm` format and the `PreMultiplied` alpha mode (so the window background stays fully
//!   transparent and only drawn pixels are visible).
//! * Sprites, rectangles, pixel-font text, speech bubbles and the UI are converted to vertices by
//!   [`build::VertexBuilder`] and composited in global `z` order.
//! * The atlas ([`atlas::Atlas`]) packs sprite sheets, item sprites, UI sprites and rasterized
//!   glyphs; atlas keys are `"{pack_id}:{animation}"`, `"{pack_id}:{sprite}"` and `"ui:{name}"`.
//! * No GPU work happens outside [`Renderer::render`]; frames are only drawn when the host asks.

pub mod atlas;
pub mod build;

pub use atlas::{Atlas, DirtyRect, GlyphEntry, SheetEntry};
pub use build::{Vertex, VertexBuilder, baseline_offset, bubble_palette, premul};

use bytemuck::{Pod, Zeroable};
use desktop_kents_core::characters::{CharacterPack, CharacterRegistry};
use desktop_kents_core::geometry::Vec2;
use desktop_kents_core::view::DrawList;
use std::collections::HashSet;
use std::sync::Arc;
use winit::window::Window;

/// Errors of renderer initialisation.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("cannot create a surface for the window: {0}")]
    Surface(#[from] wgpu::CreateSurfaceError),
    #[error("no suitable graphics adapter: {0}")]
    Adapter(#[from] wgpu::RequestAdapterError),
    #[error("cannot create a graphics device: {0}")]
    Device(#[from] wgpu::RequestDeviceError),
    #[error("the window surface is not supported by the selected adapter")]
    UnsupportedSurface,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Globals {
    screen_size: [f32; 2],
    _pad: [f32; 2],
}

/// GPU state of the overlay renderer.
pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    alpha_mode: wgpu::CompositeAlphaMode,
    pipeline: wgpu::RenderPipeline,
    globals_buffer: wgpu::Buffer,
    globals_bind_group: wgpu::BindGroup,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    atlas: Atlas,
    atlas_texture: wgpu::Texture,
    atlas_view: wgpu::TextureView,
    atlas_texture_size: (u32, u32),
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    vertex_capacity: u64,
    index_capacity: u64,
    /// World coordinates of the overlay window's top-left corner.
    view_origin: Vec2,
    /// World size of the overlay window.
    view_size: Vec2,
    missing_sheets: HashSet<String>,
    clear_color: wgpu::Color,
    globals_dirty: bool,
    last_index_count: u32,
    acquire_warned: bool,
    first_frame_logged: bool,
}

impl Renderer {
    /// Creates the renderer for `window` (the overlay window, already created with transparency).
    pub fn new(window: Arc<Window>) -> Result<Self, RenderError> {
        // On Windows DX12 must be preferred: the Vulkan/Windows surface only exposes the opaque
        // composite alpha mode, while DX12 supports premultiplied-alpha composition needed for a
        // transparent overlay. Other backends remain as a fallback when DX12 is unavailable.
        let backend_candidates: &[wgpu::Backends] = if cfg!(windows) {
            &[wgpu::Backends::DX12, wgpu::Backends::all()]
        } else {
            &[wgpu::Backends::all()]
        };
        let mut chosen: Option<(wgpu::Surface<'static>, wgpu::Adapter)> = None;
        let mut last_error: Option<RenderError> = None;
        for backends in backend_candidates {
            let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
            desc.backends = *backends;
            if cfg!(windows) && *backends == wgpu::Backends::DX12 {
                // DirectComposition visual swapchain: the only DX12 presentation mode that
                // supports per-pixel transparency (premultiplied alpha) on a layered overlay.
                desc.backend_options.dx12.presentation_system =
                    wgpu::Dx12SwapchainKind::DxgiFromVisual;
            }
            let instance = wgpu::Instance::new(desc);
            let surface = match instance.create_surface(window.clone()) {
                Ok(surface) => surface,
                Err(err) => {
                    last_error = Some(RenderError::Surface(err));
                    continue;
                }
            };
            match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                ..Default::default()
            })) {
                Ok(adapter) => {
                    chosen = Some((surface, adapter));
                    break;
                }
                Err(err) => {
                    tracing::debug!("renderer: no adapter for backends {backends:?}: {err}");
                    last_error = Some(RenderError::Adapter(err));
                }
            }
        }
        let (surface, adapter) = match chosen {
            Some(pair) => pair,
            None => return Err(last_error.unwrap_or(RenderError::UnsupportedSurface)),
        };

        let mut device_desc = wgpu::DeviceDescriptor::default();
        device_desc.label = Some("desktop-kents-device");
        device_desc.required_features = wgpu::Features::empty();
        device_desc.required_limits = adapter.limits();
        let (device, queue) = pollster::block_on(adapter.request_device(&device_desc))?;

        let caps = surface.get_capabilities(&adapter);
        let adapter_info = adapter.get_info();
        tracing::info!(
            "renderer: adapter '{}' backend={:?} type={:?} alpha_modes={:?} formats={:?}",
            adapter_info.name,
            adapter_info.backend,
            adapter_info.device_type,
            caps.alpha_modes,
            caps.formats
        );
        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);

        // Non-sRGB 8-bit format preferred: colours are authored directly for an sRGB-less target.
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
            .or_else(|| {
                caps.formats.iter().copied().find(|f| {
                    !matches!(
                        f,
                        wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Rgba8UnormSrgb
                    )
                })
            })
            .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);

        // Premultiplied alpha keeps the transparent background intact on the desktop compositor.
        let alpha_mode = [
            wgpu::CompositeAlphaMode::PreMultiplied,
            wgpu::CompositeAlphaMode::Inherit,
            wgpu::CompositeAlphaMode::PostMultiplied,
            wgpu::CompositeAlphaMode::Opaque,
        ]
        .into_iter()
        .find(|m| caps.alpha_modes.contains(m))
        .unwrap_or(caps.alpha_modes[0]);

        let mut config = surface
            .get_default_config(&adapter, width, height)
            .ok_or(RenderError::UnsupportedSurface)?;
        config.format = format;
        config.alpha_mode = alpha_mode;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        config.desired_maximum_frame_latency = 2;
        config.view_formats = vec![];
        surface.configure(&device, &config);

        tracing::info!(
            "renderer: format={format:?} alpha_mode={alpha_mode:?} present={:?} size={width}x{height}",
            config.present_mode
        );

        // --- Bind group layout: globals uniform + atlas texture + sampler -------------------------
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("desktop-kents-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("desktop-kents-globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("desktop-kents-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        // Atlas texture (initial size from the CPU atlas; empty until filled).
        let atlas = Atlas::new();
        let atlas_texture_size = (atlas.width(), atlas.height());
        let atlas_texture = create_atlas_texture(&device, atlas_texture_size.0, atlas_texture_size.1);
        let atlas_view = atlas_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let globals_bind_group = create_bind_group(
            &device,
            &bind_group_layout,
            &globals_buffer,
            &atlas_view,
            &sampler,
        );

        // --- Pipeline --------------------------------------------------------------------------
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("desktop-kents-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("desktop-kents-pipeline-layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        const ATTRS: [wgpu::VertexAttribute; 3] =
            wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4];
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &ATTRS,
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("desktop-kents-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(vertex_layout)],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let vertex_capacity = 16 * 1024;
        let index_capacity = 48 * 1024;
        let vertex_buffer = create_vertex_buffer(&device, vertex_capacity);
        let index_buffer = create_index_buffer(&device, index_capacity);

        Ok(Self {
            surface,
            device,
            queue,
            config,
            alpha_mode,
            pipeline,
            globals_buffer,
            globals_bind_group,
            bind_group_layout,
            sampler,
            atlas,
            atlas_texture,
            atlas_view,
            atlas_texture_size,
            vertex_buffer,
            index_buffer,
            vertex_capacity,
            index_capacity,
            view_origin: Vec2::ZERO,
            view_size: Vec2::new(width as f32, height as f32),
            missing_sheets: HashSet::new(),
            clear_color: debug_clear_color(),
            globals_dirty: true,
            last_index_count: 0,
            acquire_warned: false,
            first_frame_logged: false,
        })
    }

    /// Surface format selected for the overlay.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.config.format
    }

    /// Alpha mode selected for the overlay (premultiplied when supported).
    pub fn alpha_mode(&self) -> wgpu::CompositeAlphaMode {
        self.alpha_mode
    }

    /// Current surface size in physical pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Reconfigures the surface after a window resize.
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        if self.config.width == width && self.config.height == height {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.view_size = Vec2::new(width as f32, height as f32);
        self.globals_dirty = true;
    }

    /// Sets the world coordinates of the overlay window's top-left corner (the union bounds of
    /// all monitor work areas may have a negative origin).
    pub fn set_view(&mut self, origin: Vec2, size: Vec2) {
        if self.view_origin != origin {
            self.view_origin = origin;
        }
        if size.x > 0.0 && size.y > 0.0 {
            self.view_size = size;
        }
    }

    /// World-space rectangle covered by the overlay window.
    pub fn view_bounds(&self) -> desktop_kents_core::geometry::Rect {
        desktop_kents_core::geometry::Rect::new(
            self.view_origin.x,
            self.view_origin.y,
            self.view_size.x,
            self.view_size.y,
        )
    }

    /// Registers all sprite sheets, item sprites and optional UI sprites of one character pack
    /// (see [`atlas::register_pack_assets`] for the key scheme).
    pub fn register_pack(&mut self, pack: &CharacterPack) {
        atlas::register_pack_assets(&mut self.atlas, pack);
    }

    /// Registers every pack of the registry.
    pub fn register_registry(&mut self, registry: &CharacterRegistry) {
        for pack in registry.packs() {
            self.register_pack(pack);
        }
    }

    /// Registers UI sprites (`"ui:{name}"`) from `(name, png_bytes)` pairs.
    pub fn register_ui_assets(&mut self, assets: &[(&str, &[u8])]) {
        atlas::register_ui_assets(&mut self.atlas, assets);
    }

    /// Number of sprite sheets currently in the atlas (diagnostics / tests).
    pub fn sheet_count(&self) -> usize {
        self.atlas.sheet_count()
    }

    /// True when a sheet key is present in the atlas.
    pub fn has_sheet(&self, key: &str) -> bool {
        self.atlas.has_sheet(key)
    }

    /// Uploads dirty atlas regions to the GPU texture, recreating the texture after growth.
    fn upload_atlas(&mut self) {
        let (aw, ah) = (self.atlas.width(), self.atlas.height());
        if self.atlas.full_dirty || self.atlas_texture_size != (aw, ah) {
            if self.atlas_texture_size != (aw, ah) {
                self.atlas_texture = create_atlas_texture(&self.device, aw, ah);
                self.atlas_view = self.atlas_texture.create_view(&wgpu::TextureViewDescriptor::default());
                self.atlas_texture_size = (aw, ah);
                self.globals_bind_group = create_bind_group(
                    &self.device,
                    &self.bind_group_layout,
                    &self.globals_buffer,
                    &self.atlas_view,
                    &self.sampler,
                );
            }
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas_texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &self.atlas.pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(aw * 4),
                    rows_per_image: Some(ah),
                },
                wgpu::Extent3d {
                    width: aw,
                    height: ah,
                    depth_or_array_layers: 1,
                },
            );
            self.atlas.full_dirty = false;
            let _ = self.atlas.take_dirty();
        } else if let Some(d) = self.atlas.take_dirty() {
            let stride = self.atlas.width() as usize * 4;
            let mut staging = Vec::with_capacity((d.w * d.h * 4) as usize);
            for row in 0..d.h as usize {
                let start = (d.y as usize + row) * stride + d.x as usize * 4;
                staging.extend_from_slice(&self.atlas.pixels[start..start + d.w as usize * 4]);
            }
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas_texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: d.x, y: d.y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &staging,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(d.w * 4),
                    rows_per_image: Some(d.h),
                },
                wgpu::Extent3d {
                    width: d.w,
                    height: d.h,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    fn ensure_buffers(&mut self, vertex_count: usize, index_count: usize) {
        let vbytes = (vertex_count.max(1) as u64) * std::mem::size_of::<Vertex>() as u64;
        if vbytes > self.vertex_capacity {
            let cap = vbytes.next_power_of_two().max(16 * 1024);
            self.vertex_buffer = create_vertex_buffer(&self.device, cap);
            self.vertex_capacity = cap;
        }
        let ibytes = (index_count.max(1) as u64) * std::mem::size_of::<u32>() as u64;
        if ibytes > self.index_capacity {
            let cap = ibytes.next_power_of_two().max(48 * 1024);
            self.index_buffer = create_index_buffer(&self.device, cap);
            self.index_capacity = cap;
        }
    }

    /// Builds vertices for `list` without touching the GPU (diagnostics / tests).
    pub fn build_vertices(&mut self, list: &DrawList) -> (Vec<Vertex>, Vec<u32>) {
        let mut missing = std::mem::take(&mut self.missing_sheets);
        let builder = VertexBuilder::new(
            &mut self.atlas,
            self.view_origin,
            self.view_size.x,
            self.view_size.y,
            &mut missing,
        );
        let out = builder.build(list);
        self.missing_sheets = missing;
        out
    }

    /// Renders one frame: uploads the atlas, builds geometry, clears the surface to transparent
    /// and draws all primitives of `list`.
    pub fn render(&mut self, list: &DrawList) {
        self.upload_atlas();
        let (vertices, indices) = self.build_vertices(list);
        let (w, h) = (self.config.width, self.config.height);
        if self.globals_dirty {
            let globals = Globals {
                screen_size: [w as f32, h as f32],
                _pad: [0.0, 0.0],
            };
            self.queue.write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));
            self.globals_dirty = false;
        }
        self.ensure_buffers(vertices.len(), indices.len());
        if !vertices.is_empty() {
            self.queue.write_buffer(&self.vertex_buffer, 0, bytemuck::cast_slice(&vertices));
        }
        if !indices.is_empty() {
            self.queue.write_buffer(&self.index_buffer, 0, bytemuck::cast_slice(&indices));
        }

        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                // Still draw this frame; the surface is reconfigured on the next resize/outdated.
                frame
            }
            other => {
                if !self.acquire_warned {
                    self.acquire_warned = true;
                    tracing::warn!("renderer: surface acquire did not return a frame: {other:?}");
                }
                match other {
                    wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                        self.surface.configure(&self.device, &self.config);
                        self.globals_dirty = true;
                    }
                    _ => {}
                }
                self.last_index_count = 0;
                return;
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("desktop-kents-encoder"),
            });
        let index_count = indices.len() as u32;
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("desktop-kents-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(self.clear_color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            if index_count > 0 {
                pass.draw_indexed(0..index_count, 0, 0..1);
            }
            self.last_index_count = index_count;
        }
        self.queue.submit(Some(encoder.finish()));
        // wgpu 31 requires an explicit present on the queue (dropping a SurfaceTexture discards it).
        self.queue.present(frame);
        if !self.first_frame_logged {
            self.first_frame_logged = true;
            tracing::info!(
                "renderer: first frame drawn: {} vertices, {} indices, surface {}x{}",
                vertices.len(),
                index_count,
                w,
                h
            );
        }
    }

    /// Index count of the most recently rendered frame (0 when nothing visible was drawn).
    pub fn last_index_count(&self) -> u32 {
        self.last_index_count
    }
}

/// Clear colour of the overlay: fully transparent, so only drawn pixels are visible.
/// `DESKTOP_KENTS_DEBUG_CLEAR=1` forces an opaque magenta clear for diagnostics.
fn debug_clear_color() -> wgpu::Color {
    match std::env::var("DESKTOP_KENTS_DEBUG_CLEAR").as_deref() {
        Ok("1") | Ok("magenta") => wgpu::Color { r: 1.0, g: 0.0, b: 1.0, a: 1.0 },
        _ => wgpu::Color::TRANSPARENT,
    }
}

fn create_atlas_texture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("desktop-kents-atlas"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn create_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    globals: &wgpu::Buffer,
    atlas_view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("desktop-kents-bind-group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(atlas_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn create_vertex_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("desktop-kents-vertices"),
        size,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn create_index_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("desktop-kents-indices"),
        size,
        usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
