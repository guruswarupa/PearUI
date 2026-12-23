use std::{cell::Cell, ffi::OsString, sync::Arc, time::{Instant, SystemTime}};

use crate::{deco, element::WindowElement};

use smithay::{
    desktop::{PopupManager, Space, WindowSurfaceType, layer_map_for_output},
    input::{Seat, SeatState},
    reexports::{
        calloop::{EventLoop, Interest, LoopSignal, Mode, PostAction, generic::Generic},
        wayland_server::{
            Display, DisplayHandle,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::wl_surface::WlSurface,
        },
    },
    utils::{Logical, Point},
    wayland::{
        compositor::{CompositorClientState, CompositorState},
        output::OutputManagerState,
        selection::{data_device::DataDeviceState, wlr_data_control::DataControlState},
        shell::{
            wlr_layer::{Layer, WlrLayerShellState},
            xdg::{XdgShellState, decoration::XdgDecorationState},
        },
        shm::ShmState,
        socket::ListeningSocketSource,
    },
};

thread_local! {
    static DARK: Cell<bool> = const { Cell::new(true) };
}

/// Whether the desktop theme is dark (title bars follow it).
pub fn dark_theme() -> bool {
    DARK.with(Cell::get)
}

/// All compositor state. Smithay protocol handlers are implemented on this type.
pub struct PearWm {
    pub start_time: std::time::Instant,
    pub socket_name: OsString,
    pub display_handle: DisplayHandle,
    pub loop_signal: LoopSignal,
    /// Set whenever something visible may have changed; the render loop draws only when it is set.
    pub needs_redraw: bool,
    /// Set when a window or panel went away or appeared; the render loop then re-checks what is under the pointer.
    pub focus_dirty: bool,
    /// Last focused-app line written for the bar.
    pub published_focus: String,
    /// The icon a client wants shown under the pointer during a drag and drop.
    pub dnd_icon: Option<smithay::reexports::wayland_server::protocol::wl_surface::WlSurface>,
    /// Where the icon's top left is relative to the pointer (minus the hotspot the client gave).
    pub dnd_offset: smithay::utils::Point<i32, smithay::utils::Logical>,
    /// Last window list written for the Dock.
    pub published_windows: String,
    pub published_desktops: String,
    pub fullscreen_flag: bool,
    /// Settings, Performance: the genie and the snap preview animate.
    pub window_animations: bool,
    /// When `~/.config/pear/shortcuts` was last read.
    pub shortcuts_seen: Option<std::time::SystemTime>,
    pub shortcuts_checked: std::time::Instant,
    /// The app window that was focused last (a panel taking keyboard focus does not change it).
    pub active_toplevel: Option<smithay::reexports::wayland_server::protocol::wl_surface::WlSurface>,

    pub space: Space<WindowElement>,
    /// Windows hidden by the yellow light, with where to put them back (restore with Alt+Z).
    pub minimized: Vec<(WindowElement, Point<i32, Logical>)>,
    /// Windows on the other virtual desktops (Win+1 ... Win+0): the window, where it was, which desktop.
    pub parked: Vec<(WindowElement, Point<i32, Logical>, usize)>,
    /// The desktop being shown, 1 to 10.
    pub desktop: usize,
    /// While Alt is held during Alt+Tab: the apps in order and the one chosen.
    pub switcher: Option<(Vec<WindowElement>, usize)>,
    /// While the Windows key is down: still true if nothing else was pressed (so letting go is a tap).
    pub super_tap: Option<bool>,
    /// What the genie animations are waiting to do (when, and what).
    pub pending: Vec<(Instant, crate::genie::Pending)>,
    pub genie_seq: u32,
    /// Where a window being dragged to a screen edge would snap (shown as a tinted area).
    pub snap_preview: Option<smithay::utils::Rectangle<i32, Logical>>,
    /// Where the snap area started from and when, so it can glide to its place.
    pub snap_from: smithay::utils::Rectangle<i32, Logical>,
    pub snap_t0: Instant,
    /// The glass picture of the snap area, kept while its size does not change.
    pub snap_glass: Option<((i32, i32), bool, smithay::backend::renderer::element::memory::MemoryRenderBuffer)>,
    /// The pointer is on a window's green button since then: the snap layouts flyout opens after a moment.
    pub snap_hover: Option<(std::time::Instant, WindowElement)>,
    pub snap_flyout_shown: bool,
    pub snap_seq: u32,
    pub left_down: bool,
    /// The screen is locked: all input goes to the `pear-lock` surface.
    pub locked: bool,
    pub lock_at: Option<std::time::Instant>,
    /// Stage Manager is on.
    pub stage_on: bool,
    /// Windows Stage Manager has tucked away (ids as in the window list).
    pub tucked: std::collections::HashSet<u32>,
    /// Stage Manager's strip is out (the pointer has been pushed against the left edge), and the timers that decide it.
    pub stage_reveal: bool,
    pub stage_edge_since: Option<Instant>,
    pub stage_away_since: Option<Instant>,
    pub pointer_pos: Point<f64, Logical>,
    /// What each hot corner does (top left, top right, bottom left, bottom right).
    pub corner_actions: [String; 4],
    /// The corner the pointer is in: which, since when, and whether its action has run.
    pub corner: Option<(usize, Instant, bool)>,
    /// The keyboard shortcuts in force.
    pub bindings: Vec<crate::keys::Binding>,
    pub last_title_click: Option<Instant>,
    theme_checked: Instant,
    theme_mtime: Option<SystemTime>,
    pub popups: PopupManager,

    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub layer_shell_state: WlrLayerShellState,
    pub xdg_decoration_state: XdgDecorationState,
    pub shm_state: ShmState,
    pub output_manager_state: OutputManagerState,
    pub seat_state: SeatState<PearWm>,
    pub data_device_state: DataDeviceState,
    /// Lets clipboard managers (`pear-clipd` via `wl-paste --watch`) see what is copied.
    pub data_control_state: DataControlState,
    pub seat: Seat<Self>,
}

impl PearWm {
    pub fn new(event_loop: &mut EventLoop<Self>, display: Display<Self>) -> Self {
        let dh = display.handle();

        let mut seat_state = SeatState::new();
        let mut seat: Seat<Self> = seat_state.new_wl_seat(&dh, "pear-seat");
        seat.add_keyboard(Default::default(), 200, 25).expect("keyboard");
        seat.add_pointer();

        let socket_name = Self::init_wayland_listener(display, event_loop);

        Self {
            start_time: std::time::Instant::now(),
            socket_name,
            loop_signal: event_loop.get_signal(),
            needs_redraw: true,
            focus_dirty: false,
            published_focus: String::from("\u{0}"),
            dnd_icon: None,
            dnd_offset: (0, 0).into(),
            published_windows: String::from("\u{0}"),
            published_desktops: String::from("\u{0}"),
            fullscreen_flag: false,
            window_animations: true,
            shortcuts_seen: None,
            shortcuts_checked: std::time::Instant::now(),
            active_toplevel: None,
            space: Space::default(),
            minimized: Vec::new(),
            parked: Vec::new(),
            desktop: 1,
            switcher: None,
            super_tap: None,
            pending: Vec::new(),
            snap_preview: None,
            snap_hover: None,
            snap_flyout_shown: false,
            snap_seq: 0,
            left_down: false,
            locked: false,
            lock_at: None,
            snap_from: smithay::utils::Rectangle::new((0, 0).into(), (1, 1).into()),
            snap_t0: Instant::now(),
            snap_glass: None,
            genie_seq: 0,
            stage_on: false,
            stage_reveal: false,
            stage_edge_since: None,
            stage_away_since: None,
            pointer_pos: (400.0, 400.0).into(),
            tucked: Default::default(),
            corner_actions: ["None".into(), "None".into(), "None".into(), "None".into()],
            corner: None,
            bindings: crate::keys::load(),
            last_title_click: None,
            theme_checked: Instant::now(),
            theme_mtime: None,
            popups: PopupManager::default(),
            compositor_state: CompositorState::new::<Self>(&dh),
            xdg_shell_state: XdgShellState::new::<Self>(&dh),
            layer_shell_state: WlrLayerShellState::new::<Self>(&dh),
            xdg_decoration_state: XdgDecorationState::new::<Self>(&dh),
            shm_state: ShmState::new::<Self>(&dh, vec![]),
            output_manager_state: OutputManagerState::new_with_xdg_output::<Self>(&dh),
            seat_state,
            data_device_state: DataDeviceState::new::<Self>(&dh),
            data_control_state: DataControlState::new::<Self, _>(&dh, None, |_| true),
            seat,
            display_handle: dh,
        }
    }

    fn init_wayland_listener(display: Display<PearWm>, event_loop: &mut EventLoop<Self>) -> OsString {
        let socket = ListeningSocketSource::new_auto().expect("wayland socket");
        let name = socket.socket_name().to_os_string();
        let handle = event_loop.handle();

        handle
            .insert_source(socket, |stream, _, state| {
                state
                    .display_handle
                    .insert_client(stream, Arc::new(ClientState::default()))
                    .expect("insert client");
            })
            .expect("socket source");

        handle
            .insert_source(Generic::new(display, Interest::READ, Mode::Level), |_, display, state| {
                // Safety: the display is never dropped while the loop runs.
                unsafe { display.get_mut().dispatch_clients(state).expect("dispatch") };
                Ok(PostAction::Continue)
            })
            .expect("display source");

        name
    }

    /// The surface under `pos`, honouring layer order: overlay, top, windows, bottom, background.
    /// Re-reads the theme when the config file changes, and restyles every title bar.
    pub fn refresh_theme(&mut self) {
        if self.theme_checked.elapsed() < std::time::Duration::from_millis(400) {
            return;
        }
        self.theme_checked = Instant::now();
        let mtime = std::fs::metadata(pear_core::Config::path()).and_then(|m| m.modified()).ok();
        if mtime == self.theme_mtime && self.theme_mtime.is_some() {
            return;
        }
        let first = self.theme_mtime.is_none();
        self.theme_mtime = mtime;
        self.refresh_desktop_config();
        let cfg = pear_core::Config::load();
        let dark = cfg.theme.is_dark();
        let right = cfg.window_buttons == "Right";
        if right != deco::lights_right() {
            deco::set_lights_right(right);
            for w in self.space.elements() {
                w.redraw_bar();
            }
            self.needs_redraw = true;
        }
        if first || dark != dark_theme() {
            DARK.with(|d| d.set(dark));
            for w in self.space.elements() {
                w.set_dark(dark);
            }
            self.needs_redraw = true;
        }
    }

    pub fn surface_under(&self, pos: Point<f64, Logical>) -> Option<(WlSurface, Point<f64, Logical>)> {
        if let Some(hit) = self.layer_surface_under(pos, &[Layer::Overlay, Layer::Top]) {
            return Some(hit);
        }
        let window_hit = self.space.element_under(pos).and_then(|(window, location)| {
            window
                .surface_under(pos - location.to_f64(), WindowSurfaceType::ALL)
                .map(|(s, p)| (s, (p + location).to_f64()))
        });
        window_hit.or_else(|| self.layer_surface_under(pos, &[Layer::Bottom, Layer::Background]))
    }

    /// Hit-test the given layer-shell layers (front to back) on the first output.
    pub fn layer_surface_under(
        &self,
        pos: Point<f64, Logical>,
        layers: &[Layer],
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let output = self.space.outputs().next()?;
        let out_loc = self.space.output_geometry(output)?.loc.to_f64();
        let local = pos - out_loc;
        let map = layer_map_for_output(output);
        for layer in layers {
            let Some(surface) = map.layer_under(*layer, local) else { continue };
            let geo = map.layer_geometry(surface)?;
            if let Some((wl, p)) = surface.surface_under(local - geo.loc.to_f64(), WindowSurfaceType::ALL) {
                return Some((wl, (p + geo.loc).to_f64() + out_loc));
            }
        }
        None
    }
}

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}
