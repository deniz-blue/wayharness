use smithay::{
    backend::allocator::dmabuf::Dmabuf,
    delegate_dmabuf,
    reexports::wayland_server::DisplayHandle,
    wayland::dmabuf::{DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier},
};

use crate::{render::Renderer, state::State};

pub fn advertise(display: &DisplayHandle, renderer: &Renderer) -> std::io::Result<DmabufState> {
    let mut dmabuf_state = DmabufState::new();
    if let Some(feedback) = renderer.dmabuf_feedback()? {
        dmabuf_state.create_global_with_default_feedback::<State>(display, &feedback);
    }
    Ok(dmabuf_state)
}

impl DmabufHandler for State {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf_state
    }

    fn dmabuf_imported(&mut self, _: &DmabufGlobal, dmabuf: Dmabuf, notifier: ImportNotifier) {
        match self.renderer.import_dmabuf(&dmabuf) {
            Ok(()) => {
                notifier.successful::<State>().ok();
            }
            Err(error) => {
                eprintln!("dmabuf import failed: {error}");
                notifier.failed();
            }
        }
    }
}

delegate_dmabuf!(State);
