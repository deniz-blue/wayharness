mod gpu;
mod window;

use clap::ValueEnum;
use serde::Serialize;
use smithay::{
    backend::{
        allocator::dmabuf::Dmabuf,
        renderer::{ImportDma, Renderer as _, gles::GlesRenderbuffer, pixman::PixmanRenderer},
    },
    desktop::Window,
    wayland::dmabuf::{DmabufFeedback, DmabufFeedbackBuilder},
};

use gpu::GpuRenderer;
pub use window::Image;

#[derive(Clone, Copy, ValueEnum)]
pub enum RendererChoice {
    Auto,
    Gpu,
    Cpu,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RendererKind {
    Gpu,
    Cpu,
}

pub enum Renderer {
    Gpu(GpuRenderer),
    Cpu(PixmanRenderer),
}

impl Renderer {
    pub fn open(choice: RendererChoice) -> Result<Self, String> {
        match choice {
            RendererChoice::Gpu => Self::open_gpu(),
            RendererChoice::Cpu => Self::open_cpu(),
            RendererChoice::Auto => Self::open_gpu().or_else(|error| {
                eprintln!("{error}");
                Self::open_cpu()
            }),
        }
    }

    fn open_gpu() -> Result<Self, String> {
        GpuRenderer::open().map(Self::Gpu).map_err(|error| format!("gpu renderer unavailable: {error}"))
    }

    fn open_cpu() -> Result<Self, String> {
        PixmanRenderer::new().map(Self::Cpu).map_err(|error| error.to_string())
    }

    pub fn kind(&self) -> RendererKind {
        match self {
            Self::Gpu(_) => RendererKind::Gpu,
            Self::Cpu(_) => RendererKind::Cpu,
        }
    }

    pub fn screenshot(&mut self, window: &Window) -> Result<Image, String> {
        match self {
            Self::Gpu(gpu) => window::draw_to_image::<_, GlesRenderbuffer>(&mut gpu.gles, window),
            Self::Cpu(pixman) => window::draw_to_image::<_, pixman::Image<'static, 'static>>(pixman, window),
        }
    }

    pub fn dmabuf_feedback(&self) -> std::io::Result<Option<DmabufFeedback>> {
        match self {
            Self::Gpu(gpu) => DmabufFeedbackBuilder::new(gpu.device_id, gpu.gles.dmabuf_formats()).build().map(Some),
            Self::Cpu(_) => Ok(None),
        }
    }

    pub fn import_dmabuf(&mut self, dmabuf: &Dmabuf) -> Result<(), String> {
        match self {
            Self::Gpu(gpu) => gpu.gles.import_dmabuf(dmabuf, None).map(drop).map_err(|e| e.to_string()),
            Self::Cpu(pixman) => pixman.import_dmabuf(dmabuf, None).map(drop).map_err(|e| e.to_string()),
        }
    }

    pub fn cleanup_texture_cache(&mut self) -> Result<(), String> {
        match self {
            Self::Gpu(gpu) => gpu.gles.cleanup_texture_cache().map_err(|e| e.to_string()),
            Self::Cpu(pixman) => pixman.cleanup_texture_cache().map_err(|e| e.to_string()),
        }
    }
}
