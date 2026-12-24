use ruffle_render::bitmap::PixelRegion;
use ruffle_render_wgpu::{
    target::{RenderTarget, RenderTargetFrame},
    utils::{BufferDimensions, GL_RGBA, capture_image, gl_read_format, read_gl_texture},
    wgpu,
};
use std::cell::RefCell;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

#[derive(Debug)]
enum Readback {
    Direct { format: u32 },
    Buffer(wgpu::Buffer, BufferDimensions),
}

#[derive(Debug)]
pub struct Screen {
    texture: wgpu::Texture,
    size: wgpu::Extent3d,
    readback: Readback,
    shot: RefCell<Option<wgpu::SubmissionIndex>>,
}

#[derive(Debug)]
pub struct View(wgpu::TextureView);

impl RenderTargetFrame for View {
    fn into_view(self) -> wgpu::TextureView {
        self.0
    }
    fn view(&self) -> &wgpu::TextureView {
        &self.0
    }
}

fn swap_red_and_blue(pixels: &mut [u32]) {
    for pixel in pixels {
        *pixel = (*pixel & 0xff) << 16 | *pixel & 0xff00 | *pixel >> 16 & 0xff;
    }
}

impl Screen {
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            view_formats: &[FORMAT],
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
        });
        let direct = gl_read_format(device).map(|format| Readback::Direct { format });
        let readback = direct.unwrap_or_else(|| {
            let dimensions = BufferDimensions::new(width as usize, height as usize, FORMAT);
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: dimensions.size(),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            Readback::Buffer(buffer, dimensions)
        });
        Self { texture, size, readback, shot: RefCell::new(None) }
    }

    pub fn take_shot(&self) -> Option<wgpu::SubmissionIndex> {
        self.shot.take()
    }

    pub fn develop(&self, device: &wgpu::Device, shot: wgpu::SubmissionIndex, pixels: &mut [u32]) {
        match &self.readback {
            Readback::Direct { format } => {
                let area = PixelRegion::for_whole_size(self.size.width, self.size.height);
                let (_, bytes, _) = unsafe { pixels.align_to_mut::<u8>() };
                assert!(read_gl_texture(device, &self.texture, area, *format, bytes));
                let _ = device.poll(wgpu::PollType::Poll);
                if *format == GL_RGBA {
                    swap_red_and_blue(pixels);
                }
            }
            Readback::Buffer(buffer, dimensions) => {
                capture_image(device, buffer, dimensions, Some(shot), |rgba, pitch| {
                    for (from, to) in rgba.chunks(pitch as usize).zip(pixels.chunks_exact_mut(dimensions.width)) {
                        for (rgba, pixel) in from.as_chunks::<4>().0.iter().zip(to) {
                            *pixel = u32::from_be_bytes([0, rgba[0], rgba[1], rgba[2]]);
                        }
                    }
                });
            }
        }
    }
}

impl RenderTarget for Screen {
    type Frame = View;

    fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        *self = Self::new(device, width, height);
    }
    fn format(&self) -> wgpu::TextureFormat {
        FORMAT
    }
    fn width(&self) -> u32 {
        self.size.width
    }
    fn height(&self) -> u32 {
        self.size.height
    }
    fn get_next_texture(&mut self) -> Option<View> {
        Some(View(self.texture.create_view(&Default::default())))
    }
    fn submit<I: IntoIterator<Item = wgpu::CommandBuffer>>(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        command_buffers: I,
        _: View,
    ) -> wgpu::SubmissionIndex {
        let submission = match &self.readback {
            Readback::Direct { .. } => queue.submit(command_buffers),
            Readback::Buffer(buffer, dimensions) => {
                let mut encoder = device.create_command_encoder(&Default::default());
                encoder.copy_texture_to_buffer(
                    self.texture.as_image_copy(),
                    wgpu::TexelCopyBufferInfo {
                        buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(dimensions.padded_bytes_per_row),
                            rows_per_image: None,
                        },
                    },
                    self.size,
                );
                queue.submit(command_buffers.into_iter().chain(Some(encoder.finish())))
            }
        };
        self.shot.replace(Some(submission.clone()));
        submission
    }
}
