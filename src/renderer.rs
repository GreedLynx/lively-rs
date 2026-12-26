use std::ffi::c_void;
use std::path::Path;

use bytemuck::{Pod, Zeroable};
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetDC, ReleaseDC, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

use crate::config::{Config, DisplayMode};

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct Uniforms {
    resolution: [f32; 2],
    uv_scale: [f32; 2],
    mouse: [f32; 2],
    time: f32,
    fire_intensity: f32,
    flags: u32,
    _pad: [u32; 7],
}

#[allow(dead_code)]
pub struct Renderer {
    hwnd: HWND,
    width: u32,
    height: u32,
    render_w: u32,
    render_h: u32,
    padded_bytes_per_row: u32,
    device: wgpu::Device,
    queue: wgpu::Queue,
    render_texture: wgpu::Texture,
    render_view: wgpu::TextureView,
    staging_buffer: wgpu::Buffer,
    pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    bind_group_layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    sampler: wgpu::Sampler,
    img_size: [f32; 2],
}

#[allow(dead_code)]
impl Renderer {
    fn create_render_targets(
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> (u32, u32, u32, wgpu::Texture, wgpu::TextureView, wgpu::Buffer) {
        let render_w = width.clamp(1, 1920);
        let render_h = height.clamp(1, 1080);
        let padded_bytes_per_row = (render_w * 4 + 255) & !255;

        let render_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen_render_texture"),
            size: wgpu::Extent3d {
                width: render_w,
                height: render_h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let render_view = render_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let staging_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("staging_buffer"),
            size: (padded_bytes_per_row as u64) * (render_h as u64),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        (
            render_w,
            render_h,
            padded_bytes_per_row,
            render_texture,
            render_view,
            staging_buffer,
        )
    }

    pub fn new(
        hwnd: HWND,
        _hinstance: HINSTANCE,
        width: u32,
        height: u32,
        image_path: &Path,
    ) -> Result<Self, String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..Default::default()
        });

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok_or_else(|| "Failed to find a suitable GPU adapter".to_string())?;

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("lively-rs device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            },
            None,
        ))
        .map_err(|e| format!("Failed to request device: {e}"))?;

        let (render_w, render_h, padded_bytes_per_row, render_texture, render_view, staging_buffer) =
            Self::create_render_targets(&device, width, height);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("lively-rs shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("bg_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bind_group_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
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
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pipeline_layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("render_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Bgra8UnormSrgb,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let (bind_group, img_size) = Self::load_texture_bind_group(
            &device,
            &queue,
            &bind_group_layout,
            &uniform_buffer,
            &sampler,
            image_path,
        )?;

        Ok(Self {
            hwnd,
            width: width.max(1),
            height: height.max(1),
            render_w,
            render_h,
            padded_bytes_per_row,
            device,
            queue,
            render_texture,
            render_view,
            staging_buffer,
            pipeline,
            uniform_buffer,
            bind_group_layout,
            bind_group,
            sampler,
            img_size,
        })
    }

    fn load_texture_bind_group(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        uniform_buffer: &wgpu::Buffer,
        sampler: &wgpu::Sampler,
        image_path: &Path,
    ) -> Result<(wgpu::BindGroup, [f32; 2]), String> {
        let img = image::open(image_path)
            .map_err(|e| format!("Failed to open image {}: {e}", image_path.display()))?
            .to_rgba8();
        let (w, h) = img.dimensions();

        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bg_texture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &img,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * w),
                rows_per_image: Some(h),
            },
            size,
        );

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let mask_path = image_path
            .parent()
            .unwrap_or(Path::new("."))
            .join("motion_mask.png");
        let (mask_w, mask_h, mask_data): (u32, u32, Vec<u8>) = match image::open(&mask_path) {
            Ok(m_img) => {
                let rgba = m_img.to_rgba8();
                let (mw, mh) = rgba.dimensions();
                (mw, mh, rgba.into_raw())
            }
            Err(_) => (1, 1, vec![0u8, 0, 0, 255]),
        };
        let mask_size = wgpu::Extent3d {
            width: mask_w,
            height: mask_h,
            depth_or_array_layers: 1,
        };
        let mask_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("motion_mask_texture"),
            size: mask_size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &mask_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &mask_data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * mask_w),
                rows_per_image: Some(mask_h),
            },
            mask_size,
        );
        let mask_view = mask_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bg_bind_group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&mask_view),
                },
            ],
        });

        Ok((bind_group, [w as f32, h as f32]))
    }

    pub fn reload_image(&mut self, image_path: &Path) -> Result<(), String> {
        let (bind_group, img_size) = Self::load_texture_bind_group(
            &self.device,
            &self.queue,
            &self.bind_group_layout,
            &self.uniform_buffer,
            &self.sampler,
            image_path,
        )?;
        self.bind_group = bind_group;
        self.img_size = img_size;
        Ok(())
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.width = width;
        self.height = height;
        let (render_w, render_h, padded_bytes_per_row, render_texture, render_view, staging_buffer) =
            Self::create_render_targets(&self.device, width, height);
        self.render_w = render_w;
        self.render_h = render_h;
        self.padded_bytes_per_row = padded_bytes_per_row;
        self.render_texture = render_texture;
        self.render_view = render_view;
        self.staging_buffer = staging_buffer;
    }

    pub fn render(
        &mut self,
        time: f32,
        mouse_nx: f32,
        mouse_ny: f32,
        cfg: &Config,
    ) -> Result<(), String> {
        let mut flags = 0u32;
        if cfg.butterflies {
            flags |= 1;
        }
        if cfg.twinkle_stars {
            flags |= 2;
        }
        if cfg.mouse_parallax {
            flags |= 4;
        }

        let uniforms = Uniforms {
            resolution: [self.width as f32, self.height as f32],
            uv_scale: cfg.display_mode.unwrap_or(DisplayMode::Fill)
                .uv_scale(self.width, self.height, self.img_size),
            mouse: [mouse_nx, mouse_ny],
            time,
            fire_intensity: cfg.fire_intensity,
            flags,
            _pad: [0; 7],
        };
        self.queue
            .write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("render_encoder"),
            });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.render_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.render_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.staging_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_bytes_per_row),
                    rows_per_image: Some(self.render_h),
                },
            },
            wgpu::Extent3d {
                width: self.render_w,
                height: self.render_h,
                depth_or_array_layers: 1,
            },
        );

        self.queue.submit(Some(encoder.finish()));

        let buffer_slice = self.staging_buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer_slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| format!("Staging buffer map recv error: {e}"))?
            .map_err(|e| format!("Staging buffer map error: {e}"))?;

        {
            let data = buffer_slice.get_mapped_range();
            unsafe {
                let mut rc: RECT = std::mem::zeroed();
                let (dst_w, dst_h) = if GetClientRect(self.hwnd, &mut rc) != 0
                    && (rc.right - rc.left) > 0
                    && (rc.bottom - rc.top) > 0
                {
                    (rc.right - rc.left, rc.bottom - rc.top)
                } else {
                    (self.width as i32, self.height as i32)
                };

                let hdc = GetDC(self.hwnd);
                if !hdc.is_null() {
                    let mut bmi: BITMAPINFO = std::mem::zeroed();
                    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                    bmi.bmiHeader.biWidth = (self.padded_bytes_per_row / 4) as i32;
                    bmi.bmiHeader.biHeight = -(self.render_h as i32);
                    bmi.bmiHeader.biPlanes = 1;
                    bmi.bmiHeader.biBitCount = 32;
                    bmi.bmiHeader.biCompression = BI_RGB;

                    StretchDIBits(
                        hdc,
                        0,
                        0,
                        dst_w,
                        dst_h,
                        0,
                        0,
                        self.render_w as i32,
                        self.render_h as i32,
                        data.as_ptr() as *const c_void,
                        &bmi,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                    ReleaseDC(self.hwnd, hdc);
                }
            }
        }

        self.staging_buffer.unmap();
        Ok(())
    }
}
