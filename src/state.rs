use std::time::Instant;

use crate::{
    dmabuf,
    input::{self, Input},
    render::Renderer,
};

use smithay::{
    backend::renderer::utils::with_renderer_surface_state,
    delegate_compositor, delegate_data_device, delegate_output, delegate_seat, delegate_shm, delegate_xdg_decoration,
    delegate_xdg_shell,
    desktop::Window,
    input::{Seat, SeatHandler, SeatState},
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::{
        wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as DecorationMode,
        wayland_server::{
            Client, DisplayHandle,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::{wl_buffer::WlBuffer, wl_seat::WlSeat, wl_surface::WlSurface},
        },
    },
    utils::Serial,
    wayland::{
        buffer::BufferHandler,
        compositor::{
            CompositorClientState, CompositorHandler, CompositorState, get_parent, with_states,
        },
        dmabuf::DmabufState,
        output::{OutputHandler, OutputManagerState},
        shell::xdg::{
            PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
            XdgToplevelSurfaceData,
            decoration::{XdgDecorationHandler, XdgDecorationState},
        },
        selection::{
            SelectionHandler,
            data_device::{ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler},
        },
        shm::{ShmHandler, ShmState},
    },
};

pub struct Toplevel {
    pub id: u32,
    pub window: Window,
    pub mapped: bool,
}

pub struct State {
    pub display_handle: DisplayHandle,
    pub start: Instant,
    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub shm_state: ShmState,
    pub dmabuf_state: DmabufState,
    pub data_device_state: DataDeviceState,
    pub seat_state: SeatState<State>,
    pub input: Input,
    pub toplevels: Vec<Toplevel>,
    pub next_id: u32,
    pub renderer: Renderer,
}

#[derive(Default)]
pub struct ClientState {
    compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _: ClientId) {}
    fn disconnected(&self, _: ClientId, _: DisconnectReason) {}
}

impl State {
    pub fn new(display: &DisplayHandle, size: (i32, i32), renderer: Renderer) -> Result<Self, Box<dyn std::error::Error>> {
        create_output(display, size);
        OutputManagerState::new_with_xdg_output::<State>(display);
        XdgDecorationState::new::<State>(display);
        let mut seat_state = SeatState::new();
        let mut seat = seat_state.new_wl_seat(display, "wayharness-seat");
        Ok(Self {
            display_handle: display.clone(),
            start: Instant::now(),
            compositor_state: CompositorState::new::<State>(display),
            xdg_shell_state: XdgShellState::new::<State>(display),
            shm_state: ShmState::new::<State>(display, vec![]),
            dmabuf_state: dmabuf::advertise(display, &renderer)?,
            data_device_state: DataDeviceState::new::<State>(display),
            seat_state,
            input: Input::new(&mut seat)?,
            toplevels: Vec::new(),
            next_id: 1,
            renderer,
        })
    }

    pub fn now_ms(&self) -> u32 {
        self.start.elapsed().as_millis() as u32
    }

    pub fn find(&self, id: u32) -> Option<&Toplevel> {
        self.toplevels.iter().find(|toplevel| toplevel.id == id)
    }

    fn focus_newly_mapped(&mut self, root: &WlSurface) {
        let has_buffer = with_renderer_surface_state(root, |state| state.buffer().is_some()).unwrap_or(false);
        let toplevel = self
            .toplevels
            .iter_mut()
            .find(|toplevel| !toplevel.mapped && toplevel.window.toplevel().is_some_and(|t| t.wl_surface() == root));
        if let Some(toplevel) = toplevel.filter(|_| has_buffer) {
            toplevel.mapped = true;
            let id = toplevel.id;
            input::focus_keyboard(self, id).ok();
        }
    }

    fn configure_new_popup(&self, surface: &WlSurface) {
        let popups = self.xdg_shell_state.popup_surfaces();
        let popup = popups.iter().find(|popup| popup.wl_surface() == surface);
        if let Some(popup) = popup.filter(|popup| !popup.is_initial_configure_sent()) {
            popup.send_configure().ok();
        }
    }
}

fn create_output(display: &DisplayHandle, (width, height): (i32, i32)) {
    let output = Output::new(
        "wayharness-0".into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "wayharness".into(),
            model: "virtual".into(),
        },
    );
    let mode = Mode { size: (width, height).into(), refresh: 60_000 };
    output.change_current_state(Some(mode), None, None, Some((0, 0).into()));
    output.set_preferred(mode);
    output.create_global::<State>(display);
}

pub fn toplevel_strings(toplevel: &ToplevelSurface) -> (String, String) {
    with_states(toplevel.wl_surface(), |states| {
        let data = states.data_map.get::<XdgToplevelSurfaceData>().unwrap().lock().unwrap();
        (data.app_id.clone().unwrap_or_default(), data.title.clone().unwrap_or_default())
    })
}

impl CompositorHandler for State {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor_state
    }

    fn commit(&mut self, surface: &WlSurface) {
        smithay::backend::renderer::utils::on_commit_buffer_handler::<Self>(surface);
        self.configure_new_popup(surface);
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        let Some(toplevel) = self
            .toplevels
            .iter()
            .find(|toplevel| toplevel.window.toplevel().is_some_and(|t| *t.wl_surface() == root))
        else {
            return;
        };
        toplevel.window.on_commit();
        let top = toplevel.window.toplevel().unwrap();
        let configured = with_states(&root, |states| {
            states.data_map.get::<XdgToplevelSurfaceData>().unwrap().lock().unwrap().initial_configure_sent
        });
        if !configured {
            top.send_configure();
        }
        self.focus_newly_mapped(&root);
    }
}

impl BufferHandler for State {
    fn buffer_destroyed(&mut self, _: &WlBuffer) {}
}

impl ShmHandler for State {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl OutputHandler for State {}

impl SelectionHandler for State {
    type SelectionUserData = ();
}

impl DataDeviceHandler for State {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device_state
    }
}

impl ClientDndGrabHandler for State {}

impl ServerDndGrabHandler for State {}

impl SeatHandler for State {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<State> {
        &mut self.seat_state
    }

    fn focus_changed(&mut self, _: &Seat<Self>, focused: Option<&WlSurface>) {
        for toplevel in &self.toplevels {
            let surface = toplevel.window.toplevel().unwrap();
            if toplevel.window.set_activated(Some(surface.wl_surface()) == focused) && surface.is_initial_configure_sent() {
                surface.send_pending_configure();
            }
        }
    }
}

impl XdgDecorationHandler for State {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        self.request_mode(toplevel, DecorationMode::ServerSide);
    }

    fn request_mode(&mut self, toplevel: ToplevelSurface, _: DecorationMode) {
        toplevel.with_pending_state(|state| state.decoration_mode = Some(DecorationMode::ServerSide));
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        self.request_mode(toplevel, DecorationMode::ServerSide);
    }
}

impl XdgShellHandler for State {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        let id = self.next_id;
        self.next_id += 1;
        self.toplevels.push(Toplevel { id, window: Window::new_wayland_window(surface), mapped: false });
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.toplevels.retain(|toplevel| toplevel.window.toplevel() != Some(&surface));
    }

    fn new_popup(&mut self, _: PopupSurface, _: PositionerState) {}

    fn grab(&mut self, _: PopupSurface, _: WlSeat, _: Serial) {}

    fn reposition_request(&mut self, popup: PopupSurface, positioner: PositionerState, token: u32) {
        popup.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        popup.send_repositioned(token);
    }
}

delegate_compositor!(State);
delegate_seat!(State);
delegate_shm!(State);
delegate_data_device!(State);
delegate_output!(State);
delegate_xdg_shell!(State);
delegate_xdg_decoration!(State);
