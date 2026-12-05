use std::{
    error::Error,
    fs::{self, File},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use smithay::backend::{
    allocator::gbm::GbmDevice,
    egl::{EGLContext, EGLDisplay},
    renderer::gles::GlesRenderer,
};

pub struct GpuRenderer {
    pub gles: GlesRenderer,
    pub device_id: libc::dev_t,
}

impl GpuRenderer {
    pub fn open() -> Result<Self, String> {
        require_egl_library()?;
        let mut failure = "no render node in /dev/dri".to_string();
        for path in render_nodes() {
            match Self::open_node(&path) {
                Ok(renderer) => return Ok(renderer),
                Err(error) => failure = format!("{}: {error}", path.display()),
            }
        }
        Err(failure)
    }

    fn open_node(path: &Path) -> Result<Self, Box<dyn Error>> {
        let node = File::options().read(true).write(true).open(path)?;
        let device_id = node.metadata()?.rdev();
        let display = unsafe { EGLDisplay::new(GbmDevice::new(node)?)? };
        let context = EGLContext::new(&display)?;
        let gles = unsafe { GlesRenderer::new(context)? };
        Ok(Self { gles, device_id })
    }
}

// smithay panics instead of returning an error when libEGL cannot be loaded
fn require_egl_library() -> Result<(), String> {
    unsafe { libloading::Library::new("libEGL.so.1") }.map(drop).map_err(|e| e.to_string())
}

fn render_nodes() -> Vec<PathBuf> {
    let mut nodes: Vec<PathBuf> = fs::read_dir("/dev/dri")
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("renderD"))
        .map(|entry| entry.path())
        .collect();
    nodes.sort();
    nodes
}
