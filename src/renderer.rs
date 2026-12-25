use std::collections::HashMap;
use std::mem::size_of;

use fontdue::Font;
use pixels::wgpu;
use terminal::{Color, Screen};

const CELL_WIDTH: usize = 10;
const CELL_HEIGHT: usize = 20;
const FONT_SIZE: f32 = 16.0;
const ATLAS_SIZE: u32 = 2048;
const MAX_GLYPHS: usize = 4096;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GlyphVertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
}

#[derive(Clone, Copy)]
struct GlyphInfo {
    width: u32,
    height: u32,
    xmin: i32,
    ymin: i32,
    atlas_x: u32,
    atlas_y: u32,
}

#[derive(Default)]
struct AtlasAllocator {
    x: u32,
    y: u32,
    row_height: u32,
}

impl AtlasAllocator {
    fn allocate(&mut self, width: u32, height: u32) -> Option<(u32, u32)> {
        let width = width.checked_add(2)?;
        let height = height.checked_add(2)?;
        if width > ATLAS_SIZE || height > ATLAS_SIZE {
            return None;
        }

        if self.x + width > ATLAS_SIZE {
            self.x = 0;
            self.y = self.y.checked_add(self.row_height)?;
            self.row_height = 0;
        }
        if self.y + height > ATLAS_SIZE {
            return None;
        }

        let position = (self.x + 1, self.y + 1);
        self.x += width;
        self.row_height = self.row_height.max(height);
        Some(position)
    }
}

/// GPU cell renderer with a cached glyph atlas.
///
/// Cell backgrounds, glyphs, underlines, and the cursor are drawn as GPU
/// quads; glyph coverage is sampled from a wgpu texture atlas.
pub struct GpuGlyphRenderer {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    atlas: wgpu::Texture,
    allocator: AtlasAllocator,
    glyphs: HashMap<char, GlyphInfo>,
    vertex_buffer: wgpu::Buffer,
    vertex_capacity: u64,
    vertices: Vec<GlyphVertex>,
    background_vertices: Vec<GlyphVertex>,
    glyph_vertices: Vec<GlyphVertex>,
    decoration_vertices: Vec<GlyphVertex>,
    white_pixel_ready: bool,
    srgb_output: bool,
}

impl GpuGlyphRenderer {
    pub fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("terminal-glyph-atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let atlas_view = atlas.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("terminal-glyph-atlas-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("terminal-glyph-bind-group-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("terminal-glyph-bind-group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("terminal-glyph-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("glyph.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("terminal-glyph-pipeline-layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });
        const ATTRIBUTES: [wgpu::VertexAttribute; 3] =
            wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terminal-glyph-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: size_of::<GlyphVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &ATTRIBUTES,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        let vertex_capacity = 1024;
        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("terminal-glyph-vertices"),
            size: vertex_capacity,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let srgb_output = matches!(
            target_format,
            wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Rgba8UnormSrgb
        );

        Self {
            pipeline,
            bind_group,
            atlas,
            allocator: AtlasAllocator::default(),
            glyphs: HashMap::with_capacity(256),
            vertex_buffer,
            vertex_capacity,
            vertices: Vec::with_capacity(4096),
            background_vertices: Vec::with_capacity(4096),
            glyph_vertices: Vec::with_capacity(4096),
            decoration_vertices: Vec::with_capacity(1024),
            white_pixel_ready: false,
            srgb_output,
        }
    }

    pub fn render(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &Screen,
        font: &Font,
        pixel_width: usize,
        pixel_height: usize,
    ) {
        let width = pixel_width.max(1) as f32;
        let height = pixel_height.max(1) as f32;
        self.vertices.clear();
        self.background_vertices.clear();
        self.glyph_vertices.clear();
        self.decoration_vertices.clear();

        if !self.white_pixel_ready {
            queue.write_texture(
                wgpu::ImageCopyTexture {
                    texture: &self.atlas,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: 0, y: 0, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &[255],
                wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(1),
                    rows_per_image: Some(1),
                },
                wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
            self.white_pixel_ready = true;
        }

        let white_uv = 0.5 / ATLAS_SIZE as f32;
        let solid_uv = [white_uv, white_uv, white_uv, white_uv];

        for row in 0..screen.height() {
            let Some(cells) = screen.display_row(row) else {
                continue;
            };
            for (column, cell) in cells.iter().enumerate() {
                let mut style = cell.style;
                if style.inverse {
                    std::mem::swap(&mut style.foreground, &mut style.background);
                }

                let cell_x = column as f32 * CELL_WIDTH as f32;
                let cell_y = row as f32 * CELL_HEIGHT as f32;
                let cell_pixel_width = CELL_WIDTH * usize::from(cell.width.max(1));
                let background = color_to_rgba(style.background, false, false, self.srgb_output);
                push_quad(
                    &mut self.background_vertices,
                    cell_x,
                    cell_y,
                    cell_x + cell_pixel_width as f32,
                    cell_y + CELL_HEIGHT as f32,
                    solid_uv,
                    background,
                    width,
                    height,
                );

                let foreground =
                    color_to_rgba(style.foreground, style.bold, true, self.srgb_output);
                if style.underline {
                    push_quad(
                        &mut self.decoration_vertices,
                        cell_x,
                        cell_y + CELL_HEIGHT as f32 - 1.0,
                        cell_x + cell_pixel_width as f32,
                        cell_y + CELL_HEIGHT as f32,
                        solid_uv,
                        foreground,
                        width,
                        height,
                    );
                }

                if cell.width == 0 || cell.character == ' ' || cell.character.is_control() {
                    continue;
                }

                let Some(glyph) = self.glyph_for(queue, font, cell.character) else {
                    continue;
                };
                if glyph.width == 0 || glyph.height == 0 {
                    continue;
                }

                let glyph_offset = cell_pixel_width.saturating_sub(glyph.width as usize) / 2;
                let x = cell_x + glyph.xmin as f32 + glyph_offset as f32;
                let baseline = cell_y + CELL_HEIGHT as f32 - 3.0;
                let y = baseline - glyph.height as f32 - glyph.ymin as f32;
                let u0 = glyph.atlas_x as f32 / ATLAS_SIZE as f32;
                let v0 = glyph.atlas_y as f32 / ATLAS_SIZE as f32;
                let u1 = (glyph.atlas_x + glyph.width) as f32 / ATLAS_SIZE as f32;
                let v1 = (glyph.atlas_y + glyph.height) as f32 / ATLAS_SIZE as f32;

                push_quad(
                    &mut self.glyph_vertices,
                    x,
                    y,
                    x + glyph.width as f32,
                    y + glyph.height as f32,
                    [u0, v0, u1, v1],
                    foreground,
                    width,
                    height,
                );
            }
        }

        if screen.cursor_visible() && screen.scrollback_offset() == 0 {
            let cursor = screen.cursor();
            if cursor.column < screen.width() && cursor.row < screen.height() {
                let x = cursor.column as f32 * CELL_WIDTH as f32;
                let y = cursor.row as f32 * CELL_HEIGHT as f32;
                push_quad(
                    &mut self.decoration_vertices,
                    x,
                    y,
                    x + 2.0,
                    y + CELL_HEIGHT as f32,
                    solid_uv,
                    [
                        srgb_channel(0.88, self.srgb_output),
                        srgb_channel(0.91, self.srgb_output),
                        srgb_channel(0.96, self.srgb_output),
                        0.9,
                    ],
                    width,
                    height,
                );
            }
        }

        self.vertices.extend_from_slice(&self.background_vertices);
        self.vertices.extend_from_slice(&self.glyph_vertices);
        self.vertices.extend_from_slice(&self.decoration_vertices);
        if self.vertices.is_empty() {
            return;
        }

        let bytes = bytemuck::cast_slice(&self.vertices);
        let required = bytes.len() as u64;
        if required > self.vertex_capacity {
            self.vertex_capacity = required.next_power_of_two();
            self.vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("terminal-glyph-vertices"),
                size: self.vertex_capacity,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        queue.write_buffer(&self.vertex_buffer, 0, bytes);

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("terminal-cell-and-glyph-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: f64::from(srgb_channel(16.0 / 255.0, self.srgb_output)),
                        g: f64::from(srgb_channel(19.0 / 255.0, self.srgb_output)),
                        b: f64::from(srgb_channel(27.0 / 255.0, self.srgb_output)),
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.draw(0..self.vertices.len() as u32, 0..1);
    }

    fn glyph_for(
        &mut self,
        queue: &wgpu::Queue,
        font: &Font,
        character: char,
    ) -> Option<GlyphInfo> {
        if let Some(glyph) = self.glyphs.get(&character) {
            return Some(*glyph);
        }
        if self.glyphs.len() >= MAX_GLYPHS {
            return None;
        }

        let (metrics, bitmap) = font.rasterize(character, FONT_SIZE);
        let width = metrics.width as u32;
        let height = metrics.height as u32;
        if width == 0 || height == 0 {
            return None;
        }
        let (atlas_x, atlas_y) = self.allocator.allocate(width, height)?;

        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &self.atlas,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: atlas_x,
                    y: atlas_y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &bitmap,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(width),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        let glyph = GlyphInfo {
            width,
            height,
            xmin: metrics.xmin,
            ymin: metrics.ymin,
            atlas_x,
            atlas_y,
        };
        self.glyphs.insert(character, glyph);
        Some(glyph)
    }
}

fn push_quad(
    vertices: &mut Vec<GlyphVertex>,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    uv: [f32; 4],
    color: [f32; 4],
    viewport_width: f32,
    viewport_height: f32,
) {
    let x0 = left * 2.0 / viewport_width - 1.0;
    let x1 = right * 2.0 / viewport_width - 1.0;
    let y0 = 1.0 - top * 2.0 / viewport_height;
    let y1 = 1.0 - bottom * 2.0 / viewport_height;
    let [u0, v0, u1, v1] = uv;

    vertices.extend_from_slice(&[
        GlyphVertex {
            position: [x0, y0],
            uv: [u0, v0],
            color,
        },
        GlyphVertex {
            position: [x0, y1],
            uv: [u0, v1],
            color,
        },
        GlyphVertex {
            position: [x1, y0],
            uv: [u1, v0],
            color,
        },
        GlyphVertex {
            position: [x1, y0],
            uv: [u1, v0],
            color,
        },
        GlyphVertex {
            position: [x0, y1],
            uv: [u0, v1],
            color,
        },
        GlyphVertex {
            position: [x1, y1],
            uv: [u1, v1],
            color,
        },
    ]);
}

fn srgb_channel(value: f32, srgb_output: bool) -> f32 {
    if !srgb_output {
        return value;
    }
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn color_to_rgba(color: Color, bold: bool, foreground: bool, srgb_output: bool) -> [f32; 4] {
    let value = match color {
        Color::Default => {
            if foreground {
                0xD8DEE9
            } else {
                0x10131B
            }
        }
        Color::Rgb { r, g, b } => (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b),
        Color::Indexed(index) => {
            const ANSI: [u32; 16] = [
                0x282C34, 0xE06C75, 0x98C379, 0xE5C07B, 0x61AFEF, 0xC678DD, 0x56B6C2, 0xABB2BF,
                0x5C6370, 0xE06C75, 0x98C379, 0xE5C07B, 0x61AFEF, 0xC678DD, 0x56B6C2, 0xFFFFFF,
            ];
            match index {
                0..=15 => {
                    ANSI[if foreground && bold && index < 8 {
                        index as usize + 8
                    } else {
                        index as usize
                    }]
                }
                16..=231 => {
                    let value = index - 16;
                    let component = |value: u8| {
                        if value == 0 {
                            0
                        } else {
                            55 + u32::from(value) * 40
                        }
                    };
                    let red = component(value / 36);
                    let green = component((value % 36) / 6);
                    let blue = component(value % 6);
                    (red << 16) | (green << 8) | blue
                }
                _ => {
                    let gray = 8 + u32::from(index - 232) * 10;
                    (gray << 16) | (gray << 8) | gray
                }
            }
        }
    };

    [
        srgb_channel(((value >> 16) & 0xff) as f32 / 255.0, srgb_output),
        srgb_channel(((value >> 8) & 0xff) as f32 / 255.0, srgb_output),
        srgb_channel((value & 0xff) as f32 / 255.0, srgb_output),
        1.0,
    ]
}
