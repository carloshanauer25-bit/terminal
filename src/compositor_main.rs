//! First nested implementation of Terminal's own Wayland compositor.
//!
//! This process owns a separate Wayland display. The host compositor only sees
//! this compositor's outer development window; child GUI applications connect
//! to the private socket created here and are rendered as Wayland surfaces.

#[path = "compositor_main/grabs/move_grab.rs"]
mod move_grab;
#[path = "compositor_main/grabs/resize_grab.rs"]
mod resize_grab;

use std::{
    error::Error,
    io::{Read, Write},
    os::unix::{
        io::OwnedFd,
        net::{UnixListener, UnixStream},
        process::CommandExt,
    },
    path::PathBuf,
    process::{Child, Command},
    sync::Arc,
    time::{Duration, Instant},
};

use move_grab::MoveSurfaceGrab;
use resize_grab::{ResizeEdge as GrabResizeEdge, ResizeSurfaceGrab};
use smithay::{
    backend::{
        input::{
            AbsolutePositionEvent, ButtonState, Event, InputEvent, KeyState, KeyboardKeyEvent,
            PointerButtonEvent,
        },
        renderer::{
            Color32F, Frame, Renderer,
            element::{
                Kind,
                surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
            },
            gles::GlesRenderer,
            utils::{draw_render_elements, on_commit_buffer_handler},
        },
        winit::{self, WinitEvent},
    },
    desktop::{
        PopupKeyboardGrab, PopupKind, PopupManager, PopupPointerGrab, Space, Window,
        WindowSurfaceType, find_popup_root_surface, get_popup_toplevel_coords,
    },
    input::{
        Seat, SeatHandler, SeatState,
        keyboard::{FilterResult, keysyms},
        pointer::{ButtonEvent, Focus, GrabStartData as PointerGrabStartData, MotionEvent},
    },
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::{
        calloop::{EventLoop, LoopHandle},
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::{
            Client, Display, ListeningSocket, Resource,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::{
                wl_buffer, wl_seat,
                wl_surface::{self, WlSurface},
            },
        },
        winit::platform::pump_events::PumpStatus,
    },
    utils::{Logical, Point, Rectangle, SERIAL_COUNTER, Serial, Transform},
    wayland::{
        buffer::BufferHandler,
        compositor::with_states,
        compositor::{
            CompositorClientState, CompositorHandler, CompositorState, SurfaceAttributes,
            TraversalAction, with_surface_tree_downward,
        },
        output::{OutputHandler, OutputManagerState},
        seat::WaylandFocus,
        selection::{
            SelectionHandler,
            data_device::{
                ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
                clear_data_device_selection, request_data_device_client_selection,
                set_data_device_focus, set_data_device_selection,
            },
        },
        session_lock::{LockSurface, SessionLockHandler, SessionLockManagerState, SessionLocker},
        shell::xdg::{
            PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
            XdgToplevelSurfaceData,
        },
        shm::{ShmHandler, ShmState},
        xwayland_keyboard_grab::{XWaylandKeyboardGrabHandler, XWaylandKeyboardGrabState},
        xwayland_shell::{XWaylandShellHandler, XWaylandShellState},
    },
    xwayland::{
        X11Surface, X11Wm, XWayland, XWaylandEvent, XwmHandler,
        xwm::{Reorder, ResizeEdge as X11ResizeEdge, XwmId},
    },
};

struct Compositor {
    compositor_state: CompositorState,
    xdg_shell_state: XdgShellState,
    xwayland_shell_state: XWaylandShellState,
    xwayland_keyboard_grab_state: XWaylandKeyboardGrabState,
    calloop_handle: Option<LoopHandle<'static, Compositor>>,
    wayland_clipboard_mime_types: Option<Vec<String>>,
    x11_clipboard_owned: bool,
    xwm: Option<X11Wm>,
    xdisplay: Option<u32>,
    popups: PopupManager,
    shm_state: ShmState,
    seat_state: SeatState<Self>,
    data_device_state: DataDeviceState,
    display_handle: smithay::reexports::wayland_server::DisplayHandle,
    output_manager_state: OutputManagerState,
    output: Option<Output>,
    space: Space<Window>,
    windows: std::collections::HashMap<u64, ManagedWindow>,
    active_workspace: u32,
    workspace_layouts: std::collections::HashMap<u32, String>,
    focused_window: Option<u64>,
    next_window_id: u64,
    pointer_location: Point<f64, Logical>,
    should_exit: bool,
    session_lock_state: SessionLockManagerState,
    session_locked: bool,
    lock_surfaces: Vec<LockSurface>,
    pending_lock_confirmation: Option<SessionLocker>,
    idle_lock_timeout: Option<Duration>,
    last_activity: Instant,
    idle_lock_started: bool,
    seat: Seat<Self>,
}

impl Compositor {
    fn window_id(&self, window: &Window) -> Option<u64> {
        let surface = window.wl_surface()?;
        self.windows.iter().find_map(|(id, managed)| {
            managed
                .window
                .wl_surface()
                .filter(|candidate| candidate.as_ref() == surface.as_ref())
                .map(|_| *id)
        })
    }

    fn topmost_window_id(&self) -> Option<u64> {
        self.space.elements().rev().find_map(|window| {
            let id = self.window_id(window)?;
            (!self
                .windows
                .get(&id)
                .is_some_and(|managed| managed.is_desktop))
            .then_some(id)
        })
    }

    fn surface_under(
        &self,
        location: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        if self.session_locked {
            return self
                .lock_surfaces
                .first()
                .map(|lock_surface| (lock_surface.wl_surface().clone(), location));
        }
        self.space.elements().rev().find_map(|window| {
            let window_location = self.space.element_location(window)?;
            let local_location = location - window_location.to_f64();
            window
                .surface_under(local_location, WindowSurfaceType::ALL)
                .map(|(surface, surface_location)| {
                    (
                        surface,
                        surface_location.to_f64() + window_location.to_f64(),
                    )
                })
        })
    }

    fn window_under(&self, location: Point<f64, Logical>) -> Option<Window> {
        if self.session_locked {
            return None;
        }
        self.space.elements().rev().find_map(|window| {
            let window_location = self.space.element_location(window)?;
            window
                .surface_under(location - window_location.to_f64(), WindowSurfaceType::ALL)
                .map(|_| window.clone())
        })
    }

    fn window_id_for_surface(&self, surface: &WlSurface) -> Option<u64> {
        self.windows.iter().find_map(|(id, managed)| {
            managed
                .window
                .wl_surface()
                .filter(|candidate| candidate.as_ref() == surface)
                .map(|_| *id)
        })
    }

    fn unconstrain_popup(&self, popup: &PopupSurface) {
        let popup_kind = PopupKind::Xdg(popup.clone());
        let Ok(root_surface) = find_popup_root_surface(&popup_kind) else {
            return;
        };
        let Some(window) = self.space.elements().find(|window| {
            window
                .toplevel()
                .is_some_and(|toplevel| toplevel.wl_surface() == &root_surface)
        }) else {
            return;
        };
        let Some(window_location) = self.space.element_location(window) else {
            return;
        };
        let window_geometry = window.geometry();
        let window_global_geometry =
            Rectangle::new(window_location + window_geometry.loc, window_geometry.size);
        let Some(output_mode) = self.output.as_ref().and_then(Output::current_mode) else {
            return;
        };
        let mut target = Rectangle::from_size((output_mode.size.w, output_mode.size.h).into());
        target.loc -= get_popup_toplevel_coords(&popup_kind);
        target.loc -= window_global_geometry.loc;
        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }

    fn handle_surface_window_command(&mut self, command: &str, surface: &ToplevelSurface) {
        let Some(id) = self.window_id_for_surface(surface.wl_surface()) else {
            return;
        };
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let request = serde_json::json!({ "id": id });
        let _ = handle_window_command(command, &request, self, &keyboard);
    }

    fn place_desktop_surface(&mut self, surface: &ToplevelSurface) {
        let is_desktop = with_states(surface.wl_surface(), |states| {
            states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .and_then(|data| data.lock().ok())
                .and_then(|attributes| attributes.app_id.clone())
                .is_some_and(|app_id| app_id == "com.carloshanauer.terminal-desktop")
        });
        if !is_desktop {
            return;
        }

        if let Some(mode) = self.output.as_ref().and_then(Output::current_mode) {
            let size = (mode.size.w, mode.size.h).into();
            surface.with_pending_state(|pending| {
                pending.states.set(xdg_toplevel::State::Fullscreen);
                pending.states.unset(xdg_toplevel::State::Activated);
                pending.size = Some(size);
            });
            surface.send_configure();
        }

        let Some(id) = self.window_id_for_surface(surface.wl_surface()) else {
            return;
        };
        let Some(window) = self.windows.get(&id).map(|managed| managed.window.clone()) else {
            return;
        };
        if let Some(managed) = self.windows.get_mut(&id) {
            managed.is_desktop = true;
            managed.location = (0, 0).into();
        }

        // The desktop is a full-output background surface, not an ordinary
        // application window. Keep it below every app window and on every workspace.
        // Give the desktop the compositor's background z-index. Smithay sorts
        // Space elements by z-index, so app windows remain above it even when
        // workspace contents are remapped later.
        window.override_z_index(10);
        self.space.map_element(window.clone(), (0, 0), false);
        self.focused_window = self.topmost_window_id();
        let focused_surface = self
            .focused_window
            .and_then(|focused| self.windows.get(&focused))
            .and_then(|managed| managed.window.toplevel())
            .map(|toplevel| toplevel.wl_surface().clone());
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, focused_surface, SERIAL_COUNTER.next_serial());
        }
    }

    fn reflow_active_workspace(&mut self) {
        let layout = self.workspace_layouts.get(&self.active_workspace).cloned();
        if let Some(layout) = layout {
            if let Err(error) = self.arrange_workspace(&layout) {
                eprintln!("Terminal: automatic {layout} layout failed: {error}");
            }
        }
    }

    fn arrange_workspace(&mut self, layout: &str) -> Result<usize, String> {
        let mode = self
            .output
            .as_ref()
            .and_then(Output::current_mode)
            .ok_or_else(|| "compositor output has no current mode".to_owned())?;
        let mut windows = self
            .windows
            .iter()
            .filter(|(_, managed)| {
                !managed.is_desktop
                    && !managed.minimized
                    && !managed.maximized
                    && !managed.fullscreen
                    && managed.workspace == self.active_workspace
            })
            .map(|(id, managed)| (*id, managed.window.clone(), managed.location))
            .collect::<Vec<_>>();
        windows.sort_by_key(|(id, _, _)| *id);

        let rectangles = match layout {
            "horizontal" => horizontal_tile_rectangles(mode.size.w, mode.size.h, windows.len()),
            "cascade" => cascade_rectangles(mode.size.w, mode.size.h, windows.len()),
            _ => return Err("layout must be 'horizontal' or 'cascade'".to_owned()),
        };

        for ((id, window, _), rectangle) in windows.iter().zip(rectangles) {
            if let Some(surface) = window.x11_surface() {
                surface
                    .configure(rectangle)
                    .map_err(|error| error.to_string())?;
            } else if let Some(toplevel) = window.toplevel() {
                toplevel.with_pending_state(|pending| {
                    pending.size = Some(rectangle.size);
                });
                toplevel.send_configure();
            }

            if let Some(managed) = self.windows.get_mut(id) {
                managed.location = rectangle.loc;
            }
            self.space.map_element(window.clone(), rectangle.loc, false);
        }

        Ok(windows.len())
    }
}

fn cascade_rectangles(width: i32, height: i32, count: usize) -> Vec<Rectangle<i32, Logical>> {
    if count == 0 || width <= 0 || height <= 0 {
        return Vec::new();
    }

    let size = ((width * 2 / 3).max(1), (height * 2 / 3).max(1)).into();
    (0..count)
        .map(|index| {
            let offset = 36 + (index as i32 % 8) * 28;
            Rectangle::new((offset, offset).into(), size)
        })
        .collect()
}

fn horizontal_tile_rectangles(
    width: i32,
    height: i32,
    count: usize,
) -> Vec<Rectangle<i32, Logical>> {
    if count == 0 || width <= 0 || height <= 0 {
        return Vec::new();
    }

    (0..count)
        .map(|index| {
            let left = (i64::from(width) * index as i64 / count as i64) as i32;
            let right = (i64::from(width) * (index + 1) as i64 / count as i64) as i32;
            Rectangle::new((left, 0).into(), (right - left, height).into())
        })
        .collect()
}

struct ManagedWindow {
    window: Window,
    workspace: u32,
    location: Point<i32, Logical>,
    is_desktop: bool,
    minimized: bool,
    fullscreen: bool,
    maximized: bool,
    restore_geometry: Option<(Point<i32, Logical>, smithay::utils::Size<i32, Logical>)>,
    fullscreen_restore_geometry: Option<(Point<i32, Logical>, smithay::utils::Size<i32, Logical>)>,
}

#[derive(Default)]
struct ClientState {
    compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}

    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

impl XWaylandShellHandler for Compositor {
    fn xwayland_shell_state(&mut self) -> &mut XWaylandShellState {
        &mut self.xwayland_shell_state
    }
}

impl XWaylandKeyboardGrabHandler for Compositor {
    fn keyboard_focus_for_xsurface(&self, surface: &WlSurface) -> Option<Self::KeyboardFocus> {
        self.windows.values().find_map(|managed| {
            managed
                .window
                .x11_surface()
                .filter(|x11_surface| x11_surface.wl_surface().as_ref() == Some(surface))
                .map(|_| surface.clone())
        })
    }
}

impl XwmHandler for Compositor {
    fn xwm_state(&mut self, _xwm: XwmId) -> &mut X11Wm {
        self.xwm
            .as_mut()
            .expect("XWayland WM is initialized before X11 clients are accepted")
    }

    fn new_window(&mut self, _xwm: XwmId, _window: X11Surface) {}
    fn new_override_redirect_window(&mut self, _xwm: XwmId, _window: X11Surface) {}

    fn map_window_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        if surface.set_mapped(true).is_err() {
            return;
        }
        self.map_x11_window(surface);
    }

    fn mapped_override_redirect_window(&mut self, _xwm: XwmId, surface: X11Surface) {
        self.map_x11_window(surface);
    }

    fn unmapped_window(&mut self, _xwm: XwmId, surface: X11Surface) {
        self.remove_x11_window(&surface);
        if !surface.is_override_redirect() {
            let _ = surface.set_mapped(false);
        }
    }

    fn destroyed_window(&mut self, _xwm: XwmId, surface: X11Surface) {
        self.remove_x11_window(&surface);
    }

    fn maximize_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        if let Err(error) = self.set_x11_maximized(&surface, true) {
            eprintln!("Terminal: failed to maximize X11 window: {error}");
        }
    }

    fn unmaximize_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        if let Err(error) = self.set_x11_maximized(&surface, false) {
            eprintln!("Terminal: failed to restore X11 window: {error}");
        }
    }

    fn fullscreen_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        if let Err(error) = self.set_x11_fullscreen(&surface, true) {
            eprintln!("Terminal: failed to fullscreen X11 window: {error}");
        }
    }

    fn unfullscreen_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        if let Err(error) = self.set_x11_fullscreen(&surface, false) {
            eprintln!("Terminal: failed to leave X11 fullscreen: {error}");
        }
    }

    fn configure_request(
        &mut self,
        _xwm: XwmId,
        surface: X11Surface,
        _x: Option<i32>,
        _y: Option<i32>,
        width: Option<u32>,
        height: Option<u32>,
        _reorder: Option<Reorder>,
    ) {
        let mut geometry = surface.geometry();
        if let Some(width) = width {
            geometry.size.w = width as i32;
        }
        if let Some(height) = height {
            geometry.size.h = height as i32;
        }
        let _ = surface.configure(geometry);
    }

    fn configure_notify(
        &mut self,
        _xwm: XwmId,
        surface: X11Surface,
        geometry: Rectangle<i32, Logical>,
        _above: Option<smithay::xwayland::xwm::X11Window>,
    ) {
        if let Some((id, window)) = self.windows.iter().find_map(|(id, managed)| {
            managed
                .window
                .x11_surface()
                .is_some_and(|candidate| candidate == &surface)
                .then(|| (*id, managed.window.clone()))
        }) {
            self.space.map_element(window, geometry.loc, false);
            if let Some(managed) = self.windows.get_mut(&id) {
                managed.location = geometry.loc;
            }
        }
    }

    fn resize_request(
        &mut self,
        _xwm: XwmId,
        surface: X11Surface,
        _button: u32,
        edges: X11ResizeEdge,
    ) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let Some(start_data) = pointer.grab_start_data() else {
            return;
        };
        let Some(window) = self
            .space
            .elements()
            .find(|window| {
                window
                    .x11_surface()
                    .is_some_and(|candidate| candidate == &surface)
            })
            .cloned()
        else {
            return;
        };
        let Some(location) = self.space.element_location(&window) else {
            return;
        };
        let grab_edges = match edges {
            X11ResizeEdge::Top => GrabResizeEdge::TOP,
            X11ResizeEdge::Bottom => GrabResizeEdge::BOTTOM,
            X11ResizeEdge::Left => GrabResizeEdge::LEFT,
            X11ResizeEdge::TopLeft => GrabResizeEdge::TOP_LEFT,
            X11ResizeEdge::BottomLeft => GrabResizeEdge::BOTTOM_LEFT,
            X11ResizeEdge::Right => GrabResizeEdge::RIGHT,
            X11ResizeEdge::TopRight => GrabResizeEdge::TOP_RIGHT,
            X11ResizeEdge::BottomRight => GrabResizeEdge::BOTTOM_RIGHT,
        };
        let initial_rect = Rectangle::new(location, window.geometry().size);
        pointer.set_grab(
            self,
            ResizeSurfaceGrab::start_x11(start_data, window, surface, grab_edges, initial_rect),
            SERIAL_COUNTER.next_serial(),
            Focus::Clear,
        );
    }

    fn move_request(&mut self, _xwm: XwmId, surface: X11Surface, _button: u32) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let Some(start_data) = pointer.grab_start_data() else {
            return;
        };
        let Some(window) = self
            .space
            .elements()
            .find(|window| {
                window
                    .x11_surface()
                    .is_some_and(|candidate| candidate == &surface)
            })
            .cloned()
        else {
            return;
        };
        let Some(initial_window_location) = self.space.element_location(&window) else {
            return;
        };
        pointer.set_grab(
            self,
            MoveSurfaceGrab {
                start_data,
                window,
                initial_window_location,
            },
            SERIAL_COUNTER.next_serial(),
            Focus::Clear,
        );
    }

    fn allow_selection_access(
        &mut self,
        _xwm: XwmId,
        selection: smithay::wayland::selection::SelectionTarget,
    ) -> bool {
        selection == smithay::wayland::selection::SelectionTarget::Clipboard
            && self.wayland_clipboard_mime_types.is_some()
    }

    fn send_selection(
        &mut self,
        _xwm: XwmId,
        selection: smithay::wayland::selection::SelectionTarget,
        mime_type: String,
        fd: OwnedFd,
    ) {
        if selection != smithay::wayland::selection::SelectionTarget::Clipboard {
            return;
        }
        if let Err(error) = request_data_device_client_selection(&self.seat, mime_type, fd) {
            eprintln!("Terminal: failed to provide Wayland clipboard data to XWayland: {error}");
        }
    }

    fn new_selection(
        &mut self,
        _xwm: XwmId,
        selection: smithay::wayland::selection::SelectionTarget,
        mime_types: Vec<String>,
    ) {
        if selection != smithay::wayland::selection::SelectionTarget::Clipboard {
            return;
        }
        self.wayland_clipboard_mime_types = None;
        self.x11_clipboard_owned = true;
        set_data_device_selection(&self.display_handle, &self.seat, mime_types, ());
    }

    fn cleared_selection(
        &mut self,
        _xwm: XwmId,
        selection: smithay::wayland::selection::SelectionTarget,
    ) {
        if selection == smithay::wayland::selection::SelectionTarget::Clipboard
            && self.x11_clipboard_owned
        {
            self.x11_clipboard_owned = false;
            clear_data_device_selection(&self.display_handle, &self.seat);
        }
    }
}

impl Compositor {
    fn set_x11_maximized(&mut self, surface: &X11Surface, maximized: bool) -> Result<(), String> {
        let id = self
            .windows
            .iter()
            .find_map(|(id, managed)| {
                managed
                    .window
                    .x11_surface()
                    .is_some_and(|candidate| candidate == surface)
                    .then_some(*id)
            })
            .ok_or_else(|| "unknown X11 window".to_owned())?;
        let (window, current_location, current_size, already_maximized, fullscreen) = {
            let managed = self.windows.get(&id).expect("validated window");
            (
                managed.window.clone(),
                self.space
                    .element_location(&managed.window)
                    .unwrap_or(managed.location),
                managed.window.geometry().size,
                managed.maximized,
                managed.fullscreen,
            )
        };
        if fullscreen {
            return Err("cannot maximize an X11 window while fullscreen".to_owned());
        }
        if maximized == already_maximized {
            return Ok(());
        }
        if maximized {
            let mode = self
                .output
                .as_ref()
                .and_then(Output::current_mode)
                .ok_or_else(|| "compositor output has no current mode".to_owned())?;
            surface
                .set_maximized(true)
                .map_err(|error| error.to_string())?;
            surface
                .configure(Rectangle::from_size((mode.size.w, mode.size.h).into()))
                .map_err(|error| error.to_string())?;
            let managed = self.windows.get_mut(&id).expect("validated window");
            managed.restore_geometry = Some((current_location, current_size));
            managed.maximized = true;
            managed.location = (0, 0).into();
            if managed.workspace == self.active_workspace && !managed.minimized {
                self.space.map_element(window, (0, 0), true);
            }
        } else {
            let (location, size) = self
                .windows
                .get_mut(&id)
                .expect("validated window")
                .restore_geometry
                .take()
                .ok_or_else(|| "X11 window has no saved geometry".to_owned())?;
            surface
                .set_maximized(false)
                .map_err(|error| error.to_string())?;
            surface
                .configure(Rectangle::new(location, size))
                .map_err(|error| error.to_string())?;
            let managed = self.windows.get_mut(&id).expect("validated window");
            managed.maximized = false;
            managed.location = location;
            if managed.workspace == self.active_workspace && !managed.minimized {
                self.space.map_element(window, location, true);
            }
        }
        Ok(())
    }

    fn set_x11_fullscreen(&mut self, surface: &X11Surface, fullscreen: bool) -> Result<(), String> {
        let id = self
            .windows
            .iter()
            .find_map(|(id, managed)| {
                managed
                    .window
                    .x11_surface()
                    .is_some_and(|candidate| candidate == surface)
                    .then_some(*id)
            })
            .ok_or_else(|| "unknown X11 window".to_owned())?;
        let (window, current_location, current_size, already_fullscreen, maximized) = {
            let managed = self.windows.get(&id).expect("validated window");
            (
                managed.window.clone(),
                self.space
                    .element_location(&managed.window)
                    .unwrap_or(managed.location),
                managed.window.geometry().size,
                managed.fullscreen,
                managed.maximized,
            )
        };
        if maximized {
            return Err("cannot fullscreen an X11 window while maximized".to_owned());
        }
        if fullscreen == already_fullscreen {
            return Ok(());
        }
        if fullscreen {
            let mode = self
                .output
                .as_ref()
                .and_then(Output::current_mode)
                .ok_or_else(|| "compositor output has no current mode".to_owned())?;
            surface
                .set_fullscreen(true)
                .map_err(|error| error.to_string())?;
            surface
                .configure(Rectangle::from_size((mode.size.w, mode.size.h).into()))
                .map_err(|error| error.to_string())?;
            let managed = self.windows.get_mut(&id).expect("validated window");
            managed.fullscreen_restore_geometry = Some((current_location, current_size));
            managed.fullscreen = true;
            managed.location = (0, 0).into();
            if managed.workspace == self.active_workspace && !managed.minimized {
                self.space.map_element(window, (0, 0), true);
            }
        } else {
            let (location, size) = self
                .windows
                .get_mut(&id)
                .expect("validated window")
                .fullscreen_restore_geometry
                .take()
                .ok_or_else(|| "X11 window has no saved fullscreen geometry".to_owned())?;
            surface
                .set_fullscreen(false)
                .map_err(|error| error.to_string())?;
            surface
                .configure(Rectangle::new(location, size))
                .map_err(|error| error.to_string())?;
            let managed = self.windows.get_mut(&id).expect("validated window");
            managed.fullscreen = false;
            managed.location = location;
            if managed.workspace == self.active_workspace && !managed.minimized {
                self.space.map_element(window, location, true);
            }
        }
        Ok(())
    }

    fn map_x11_window(&mut self, surface: X11Surface) {
        if self.windows.values().any(|managed| {
            managed
                .window
                .x11_surface()
                .is_some_and(|candidate| candidate == &surface)
        }) {
            return;
        }
        let geometry = surface.geometry();
        let window = Window::new_x11_window(surface);
        let id = self.next_window_id;
        self.next_window_id = self.next_window_id.saturating_add(1);
        let location = geometry.loc;
        self.space.map_element(window.clone(), location, true);
        self.windows.insert(
            id,
            ManagedWindow {
                window: window.clone(),
                workspace: self.active_workspace,
                location,
                is_desktop: false,
                minimized: false,
                fullscreen: false,
                maximized: false,
                restore_geometry: None,
                fullscreen_restore_geometry: None,
            },
        );
        self.focused_window = Some(id);
        self.reflow_active_workspace();
    }

    fn remove_x11_window(&mut self, surface: &X11Surface) {
        let id = self.windows.iter().find_map(|(id, managed)| {
            managed
                .window
                .x11_surface()
                .is_some_and(|candidate| candidate == surface)
                .then_some(*id)
        });
        if let Some(id) = id {
            if let Some(managed) = self.windows.remove(&id) {
                self.space.unmap_elem(&managed.window);
            }
            if self.focused_window == Some(id) {
                self.focused_window = self.topmost_window_id();
            }
            self.reflow_active_workspace();
        }
    }
}

impl BufferHandler for Compositor {
    fn buffer_destroyed(&mut self, _buffer: &wl_buffer::WlBuffer) {}
}

impl XdgShellHandler for Compositor {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        if let Some(output) = &self.output {
            output.enter(surface.wl_surface());
        }
        surface.with_pending_state(|state| {
            state.states.set(xdg_toplevel::State::Activated);
        });
        surface.send_configure();
        let index = self.windows.len() as i32;
        let offset = 36 + (index % 8) * 28;
        let window = Window::new_wayland_window(surface);
        self.place_desktop_surface(&window.toplevel().expect("Wayland window has a toplevel"));
        let id = self.next_window_id;
        self.next_window_id = self.next_window_id.saturating_add(1);
        self.space
            .map_element(window.clone(), (offset, offset), true);
        self.windows.insert(
            id,
            ManagedWindow {
                window,
                workspace: self.active_workspace,
                location: (offset, offset).into(),
                is_desktop: false,
                minimized: false,
                fullscreen: false,
                maximized: false,
                restore_geometry: None,
                fullscreen_restore_geometry: None,
            },
        );
        self.focused_window = Some(id);
        self.reflow_active_workspace();
        if !self
            .windows
            .get(&id)
            .is_some_and(|managed| managed.is_desktop)
        {
            if let (Some(keyboard), Some(surface)) = (
                self.seat.get_keyboard(),
                self.windows
                    .get(&id)
                    .and_then(|managed| managed.window.toplevel())
                    .map(|toplevel| toplevel.wl_surface().clone()),
            ) {
                keyboard.set_focus(self, Some(surface), SERIAL_COUNTER.next_serial());
            }
        }
    }

    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        self.place_desktop_surface(&surface);
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        if let Some(id) = self.windows.iter().find_map(|(id, managed)| {
            managed
                .window
                .toplevel()
                .is_some_and(|toplevel| toplevel.wl_surface() == surface.wl_surface())
                .then_some(*id)
        }) {
            if let Some(managed) = self.windows.remove(&id) {
                self.space.unmap_elem(&managed.window);
            }
            if self.focused_window == Some(id) {
                self.focused_window = self.topmost_window_id();
                let surface = self
                    .space
                    .elements()
                    .next_back()
                    .and_then(|window| window.toplevel())
                    .map(|toplevel| toplevel.wl_surface().clone());
                if let Some(keyboard) = self.seat.get_keyboard() {
                    keyboard.set_focus(self, surface, SERIAL_COUNTER.next_serial());
                }
            }
            self.reflow_active_workspace();
        }
    }

    fn move_request(&mut self, surface: ToplevelSurface, seat: wl_seat::WlSeat, serial: Serial) {
        let seat = Seat::from_resource(&seat).unwrap();
        let wl_surface = surface.wl_surface();
        let Some(start_data) = check_grab(&seat, wl_surface, serial) else {
            return;
        };
        let Some(pointer) = seat.get_pointer() else {
            return;
        };
        let Some(window) = self
            .space
            .elements()
            .find(|window| {
                window
                    .toplevel()
                    .is_some_and(|toplevel| toplevel.wl_surface() == wl_surface)
            })
            .cloned()
        else {
            return;
        };
        let Some(initial_window_location) = self.space.element_location(&window) else {
            return;
        };
        pointer.set_grab(
            self,
            MoveSurfaceGrab {
                start_data,
                window,
                initial_window_location,
            },
            serial,
            Focus::Clear,
        );
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        seat: wl_seat::WlSeat,
        serial: Serial,
        edges: xdg_toplevel::ResizeEdge,
    ) {
        let seat = Seat::from_resource(&seat).unwrap();
        let wl_surface = surface.wl_surface();
        let Some(start_data) = check_grab(&seat, wl_surface, serial) else {
            return;
        };
        let Some(pointer) = seat.get_pointer() else {
            return;
        };
        let Some(window) = self
            .space
            .elements()
            .find(|window| {
                window
                    .toplevel()
                    .is_some_and(|toplevel| toplevel.wl_surface() == wl_surface)
            })
            .cloned()
        else {
            return;
        };
        let Some(initial_window_location) = self.space.element_location(&window) else {
            return;
        };
        let initial_window_size = window.geometry().size;
        surface.with_pending_state(|state| {
            state.states.set(xdg_toplevel::State::Resizing);
        });
        surface.send_pending_configure();
        let grab = ResizeSurfaceGrab::start(
            start_data,
            window,
            edges.into(),
            Rectangle::new(initial_window_location, initial_window_size),
        );
        pointer.set_grab(self, grab, serial, Focus::Clear);
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        let maximized = self
            .window_id_for_surface(surface.wl_surface())
            .and_then(|id| self.windows.get(&id))
            .is_some_and(|managed| managed.maximized);
        if !maximized {
            self.handle_surface_window_command("maximize", &surface);
        }
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        if self
            .window_id_for_surface(surface.wl_surface())
            .and_then(|id| self.windows.get(&id))
            .is_some_and(|managed| managed.maximized)
        {
            self.handle_surface_window_command("maximize", &surface);
        }
    }

    fn fullscreen_request(
        &mut self,
        surface: ToplevelSurface,
        _output: Option<smithay::reexports::wayland_server::protocol::wl_output::WlOutput>,
    ) {
        let fullscreen = self
            .window_id_for_surface(surface.wl_surface())
            .and_then(|id| self.windows.get(&id))
            .is_some_and(|managed| managed.fullscreen);
        if !fullscreen {
            self.handle_surface_window_command("fullscreen", &surface);
        }
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        if self
            .window_id_for_surface(surface.wl_surface())
            .and_then(|id| self.windows.get(&id))
            .is_some_and(|managed| managed.fullscreen)
        {
            self.handle_surface_window_command("fullscreen", &surface);
        }
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        let minimized = self
            .window_id_for_surface(surface.wl_surface())
            .and_then(|id| self.windows.get(&id))
            .is_some_and(|managed| managed.minimized);
        if !minimized {
            self.handle_surface_window_command("minimize", &surface);
        }
    }

    fn new_popup(&mut self, surface: PopupSurface, positioner: PositionerState) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        self.unconstrain_popup(&surface);
        let _ = self.popups.track_popup(PopupKind::Xdg(surface));
    }

    fn grab(&mut self, surface: PopupSurface, seat: wl_seat::WlSeat, serial: Serial) {
        let seat = Seat::from_resource(&seat).unwrap();
        let popup = PopupKind::Xdg(surface);
        let Ok(root_surface) = find_popup_root_surface(&popup) else {
            return;
        };
        let Ok(grab) = self.popups.grab_popup(root_surface, popup, &seat, serial) else {
            return;
        };
        if let Some(keyboard) = seat.get_keyboard() {
            keyboard.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
        }
        if let Some(pointer) = seat.get_pointer() {
            pointer.set_grab(self, PopupPointerGrab::new(&grab), serial, Focus::Clear);
        }
    }

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        self.unconstrain_popup(&surface);
        surface.send_repositioned(token);
    }
}

impl SelectionHandler for Compositor {
    type SelectionUserData = ();

    fn new_selection(
        &mut self,
        selection: smithay::wayland::selection::SelectionTarget,
        source: Option<smithay::wayland::selection::SelectionSource>,
        _seat: Seat<Self>,
    ) {
        if selection != smithay::wayland::selection::SelectionTarget::Clipboard {
            return;
        }
        let mime_types = source.map(|source| source.mime_types());
        self.wayland_clipboard_mime_types = mime_types.clone();
        self.x11_clipboard_owned = false;
        if let Some(xwm) = self.xwm.as_mut() {
            if let Err(error) = xwm.new_selection(selection, mime_types) {
                eprintln!("Terminal: failed to publish Wayland clipboard to XWayland: {error}");
            }
        }
    }

    fn send_selection(
        &mut self,
        selection: smithay::wayland::selection::SelectionTarget,
        mime_type: String,
        fd: OwnedFd,
        _seat: Seat<Self>,
        _user_data: &Self::SelectionUserData,
    ) {
        if selection != smithay::wayland::selection::SelectionTarget::Clipboard {
            return;
        }
        let Some(loop_handle) = self.calloop_handle.as_ref() else {
            return;
        };
        if let Some(xwm) = self.xwm.as_mut() {
            if let Err(error) = xwm.send_selection(selection, mime_type, fd, loop_handle.clone()) {
                eprintln!("Terminal: failed to read XWayland clipboard into Wayland: {error}");
            }
        }
    }
}

impl DataDeviceHandler for Compositor {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device_state
    }
}

impl ClientDndGrabHandler for Compositor {}

impl ServerDndGrabHandler for Compositor {
    fn send(&mut self, _mime_type: String, _fd: OwnedFd, _seat: Seat<Self>) {}
}

impl OutputHandler for Compositor {}

impl CompositorHandler for Compositor {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client
            .get_data::<ClientState>()
            .expect("client state")
            .compositor_state
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        self.popups.commit(surface);
        if let Some(PopupKind::Xdg(popup)) = self.popups.find_popup(surface) {
            if !popup.is_initial_configure_sent() {
                let _ = popup.send_configure();
            }
        }
        if let Some(window) = self
            .windows
            .values()
            .find(|managed| {
                managed
                    .window
                    .toplevel()
                    .is_some_and(|toplevel| toplevel.wl_surface() == surface)
            })
            .map(|managed| managed.window.clone())
        {
            window.on_commit();
        }
        if let Some((window, location)) = resize_grab::handle_commit(&mut self.space, surface) {
            if let Some(id) = self.window_id(&window) {
                if let Some(managed) = self.windows.get_mut(&id) {
                    managed.location = location;
                }
            }
        }
    }
}

impl ShmHandler for Compositor {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl SeatHandler for Compositor {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seat_state
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        // Keep wl_data_device selection delivery synchronized with keyboard focus.
        // This enables native Wayland clients hosted by Terminal to copy/paste
        // between one another without routing data through a terminal PTY.
        let client = focused.and_then(|surface| self.display_handle.get_client(surface.id()).ok());
        set_data_device_focus(&self.display_handle, seat, client);
    }

    fn cursor_image(
        &mut self,
        _seat: &Seat<Self>,
        _image: smithay::input::pointer::CursorImageStatus,
    ) {
    }
}

smithay::delegate_xdg_shell!(Compositor);
smithay::delegate_output!(Compositor);
smithay::delegate_compositor!(Compositor);
smithay::delegate_shm!(Compositor);
smithay::delegate_seat!(Compositor);
smithay::delegate_data_device!(Compositor);
smithay::delegate_xwayland_shell!(Compositor);
smithay::delegate_xwayland_keyboard_grab!(Compositor);
smithay::delegate_session_lock!(Compositor);

impl SessionLockHandler for Compositor {
    fn lock_state(&mut self) -> &mut SessionLockManagerState {
        &mut self.session_lock_state
    }

    fn lock(&mut self, confirmation: SessionLocker) {
        self.session_locked = true;
        self.lock_surfaces.clear();
        self.pending_lock_confirmation = Some(confirmation);
        self.focused_window = None;
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, None, SERIAL_COUNTER.next_serial());
        }
        if let Some(pointer) = self.seat.get_pointer() {
            pointer.motion(
                self,
                None,
                &MotionEvent {
                    location: self.pointer_location,
                    serial: SERIAL_COUNTER.next_serial(),
                    time: 0,
                },
            );
            pointer.frame(self);
        }
    }

    fn unlock(&mut self) {
        self.session_locked = false;
        self.last_activity = Instant::now();
        self.idle_lock_started = false;
        self.lock_surfaces.clear();
        self.pending_lock_confirmation = None;
        self.focused_window = self.topmost_window_id();
        let focused = self
            .focused_window
            .and_then(|id| self.windows.get(&id))
            .and_then(|managed| managed.window.wl_surface())
            .map(|surface| surface.into_owned());
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, focused, SERIAL_COUNTER.next_serial());
        }
    }

    fn new_surface(
        &mut self,
        surface: LockSurface,
        _output: smithay::reexports::wayland_server::protocol::wl_output::WlOutput,
    ) {
        let lock_size = self
            .output
            .as_ref()
            .and_then(Output::current_mode)
            .map(|mode| (mode.size.w as u32, mode.size.h as u32).into());
        surface.with_pending_state(|pending| pending.size = lock_size);
        let wl_surface = surface.wl_surface().clone();
        self.lock_surfaces.push(surface);
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, Some(wl_surface.clone()), SERIAL_COUNTER.next_serial());
        }
        if let Some(pointer) = self.seat.get_pointer() {
            let focus = Some((wl_surface, self.pointer_location));
            pointer.motion(
                self,
                focus,
                &MotionEvent {
                    location: self.pointer_location,
                    serial: SERIAL_COUNTER.next_serial(),
                    time: 0,
                },
            );
            pointer.frame(self);
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let initial_command: Vec<_> = std::env::args_os().skip(1).collect();
    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| {
            std::io::Error::other("XDG_RUNTIME_DIR is required to run the nested compositor")
        })?;
    let control_path = runtime_dir.join("terminal-compositor-control");
    if UnixStream::connect(&control_path).is_err() {
        let _ = std::fs::remove_file(&control_path);
    } else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AddrInUse,
            "Terminal compositor is already running",
        )
        .into());
    }

    let mut display: Display<Compositor> = Display::new()?;
    let display_handle = display.handle();
    let compositor_state = CompositorState::new::<Compositor>(&display_handle);
    let session_lock_state =
        SessionLockManagerState::new::<Compositor, _>(&display_handle, |_| true);
    let idle_lock_timeout = std::env::var("TERMINAL_LOCK_TIMEOUT_SECS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|seconds| *seconds > 0)
        .map(Duration::from_secs);
    let shm_state = ShmState::new::<Compositor>(&display_handle, vec![]);
    let mut seat_state = SeatState::new();
    let seat = seat_state.new_wl_seat(&display_handle, "terminal");
    let mut state = Compositor {
        compositor_state,
        xdg_shell_state: XdgShellState::new::<Compositor>(&display_handle),
        xwayland_shell_state: XWaylandShellState::new::<Compositor>(&display_handle),
        xwayland_keyboard_grab_state: XWaylandKeyboardGrabState::new::<Compositor>(&display_handle),
        calloop_handle: None,
        wayland_clipboard_mime_types: None,
        x11_clipboard_owned: false,
        xwm: None,
        xdisplay: None,
        popups: PopupManager::default(),
        shm_state,
        seat_state,
        data_device_state: DataDeviceState::new::<Compositor>(&display_handle),
        display_handle: display_handle.clone(),
        output_manager_state: OutputManagerState::new_with_xdg_output::<Compositor>(
            &display_handle,
        ),
        output: None,
        space: Space::default(),
        windows: std::collections::HashMap::new(),
        active_workspace: 1,
        workspace_layouts: std::collections::HashMap::new(),
        focused_window: None,
        next_window_id: 1,
        pointer_location: (0.0, 0.0).into(),
        should_exit: false,
        session_lock_state,
        session_locked: false,
        lock_surfaces: Vec::new(),
        pending_lock_confirmation: None,
        idle_lock_timeout,
        last_activity: Instant::now(),
        idle_lock_started: false,
        seat,
    };

    let keyboard = state.seat.add_keyboard(Default::default(), 200, 200)?;
    state.seat.add_pointer();
    let listener = ListeningSocket::bind_auto("terminal-wayland", 1..64)?;
    let socket_name = listener
        .socket_name()
        .expect("a named Wayland socket was requested")
        .to_os_string();

    // Keep this process connected to the host display for its nested output.
    // Only child GUI applications receive Terminal's private WAYLAND_DISPLAY.

    let (mut backend, mut winit) = winit::init::<GlesRenderer>()?;
    let mode = Mode {
        size: backend.window_size(),
        refresh: 60_000,
    };
    let output = Output::new(
        "Terminal".to_owned(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "Terminal".into(),
            model: "Nested".into(),
        },
    );
    let _output_global = output.create_global::<Compositor>(&display_handle);
    state.output = Some(output.clone());
    output.change_current_state(
        Some(mode),
        Some(Transform::Flipped180),
        None,
        Some((0, 0).into()),
    );
    output.set_preferred(mode);

    let mut clients = Vec::new();
    let mut calloop: EventLoop<'static, Compositor> = EventLoop::try_new()?;
    let calloop_handle = calloop.handle();
    state.calloop_handle = Some(calloop_handle.clone());
    let xwayland_spawned = match XWayland::spawn(
        &display_handle,
        None,
        std::iter::empty::<(String, String)>(),
        true,
        std::process::Stdio::null(),
        std::process::Stdio::null(),
        |_| (),
    ) {
        Ok((xwayland, xwayland_client)) => {
            let xwm_handle = calloop_handle.clone();
            calloop_handle.insert_source(xwayland, move |event, _, compositor| match event {
                XWaylandEvent::Ready {
                    x11_socket,
                    display_number,
                } => match X11Wm::start_wm(xwm_handle.clone(), x11_socket, xwayland_client.clone())
                {
                    Ok(wm) => {
                        compositor.xwm = Some(wm);
                        compositor.xdisplay = Some(display_number);
                        if let Some(mime_types) = compositor.wayland_clipboard_mime_types.clone() {
                            if let Some(xwm) = compositor.xwm.as_mut() {
                                if let Err(error) = xwm.new_selection(
                                    smithay::wayland::selection::SelectionTarget::Clipboard,
                                    Some(mime_types),
                                ) {
                                    eprintln!("Terminal: failed to synchronize clipboard with XWayland: {error}");
                                }
                            }
                        }
                    }
                    Err(error) => {
                        eprintln!("Terminal: failed to initialize XWayland window manager: {error}")
                    }
                },
                XWaylandEvent::Error => eprintln!("Terminal: XWayland failed to start"),
            })?;
            true
        }
        Err(error) => {
            eprintln!("Terminal: XWayland is unavailable; X11 apps are disabled: {error}");
            false
        }
    };
    if xwayland_spawned {
        let startup_deadline = Instant::now() + std::time::Duration::from_secs(3);
        while state.xdisplay.is_none() && Instant::now() < startup_deadline {
            calloop.dispatch(std::time::Duration::from_millis(20), &mut state)?;
        }
    }
    // Publish the control socket only after XWayland has had a chance to become
    // ready. The first X11 app launch can then inherit Terminal's DISPLAY rather
    // than racing the X server startup or escaping to the host display.
    let control_listener = UnixListener::bind(&control_path)?;
    control_listener.set_nonblocking(true)?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&control_path, std::fs::Permissions::from_mode(0o600))?;

    let start_time = Instant::now();
    let mut children = Vec::new();
    if !initial_command.is_empty() {
        children.push(spawn_application(
            &initial_command[0],
            &initial_command[1..],
            &socket_name,
            state.xdisplay,
        )?);
    }

    'running: loop {
        let output_size = backend.window_size();
        let status = winit.dispatch_new_events(|event| match event {
            WinitEvent::Resized { size, .. } => {
                output.change_current_state(
                    Some(Mode {
                        size,
                        refresh: 60_000,
                    }),
                    None,
                    None,
                    None,
                );
            }
            WinitEvent::Input(InputEvent::Keyboard { event }) => {
                if !state.session_locked {
                    state.last_activity = Instant::now();
                    state.idle_lock_started = false;
                }
                let state_value = event.state();
                let mut shortcut: Option<(String, Option<u32>)> = None;
                let lock_requested = keyboard.input::<(), _>(
                    &mut state,
                    event.key_code(),
                    state_value,
                    0.into(),
                    event.time() as u32,
                    |_, modifiers, key| {
                        if state_value != KeyState::Pressed || !modifiers.logo {
                            return FilterResult::Forward;
                        }
                        let symbol = key.modified_sym();
                        let workspace = match symbol {
                            value if value == keysyms::KEY_1.into() => Some(1),
                            value if value == keysyms::KEY_2.into() => Some(2),
                            value if value == keysyms::KEY_3.into() => Some(3),
                            value if value == keysyms::KEY_4.into() => Some(4),
                            value if value == keysyms::KEY_5.into() => Some(5),
                            value if value == keysyms::KEY_6.into() => Some(6),
                            value if value == keysyms::KEY_7.into() => Some(7),
                            value if value == keysyms::KEY_8.into() => Some(8),
                            _ => None,
                        };
                        let command = if symbol == keysyms::KEY_l.into() {
                            Some(("lock".to_owned(), None))
                        } else if symbol == keysyms::KEY_q.into() {
                            Some(("close".to_owned(), None))
                        } else if symbol == keysyms::KEY_f.into() {
                            Some(("fullscreen".to_owned(), None))
                        } else if symbol == keysyms::KEY_m.into() {
                            Some(("minimize".to_owned(), None))
                        } else if symbol == keysyms::KEY_t.into() {
                            Some(("toggle_layout".to_owned(), None))
                        } else if let Some(workspace) = workspace {
                            Some((
                                if modifiers.alt {
                                    "move_workspace"
                                } else {
                                    "workspace"
                                }
                                .to_owned(),
                                Some(workspace),
                            ))
                        } else {
                            None
                        };
                        if let Some(command) = command {
                            shortcut = Some(command);
                            FilterResult::Intercept(())
                        } else {
                            FilterResult::Forward
                        }
                    },
                );
                if lock_requested.is_some() {
                    if let Some((command, workspace)) = shortcut {
                        if command == "lock" {
                            if !state.session_locked {
                                match spawn_lock_client(&socket_name) {
                                    Ok(child) => children.push(child),
                                    Err(error) => eprintln!(
                                        "Terminal: Super+L could not start swaylock: {error}"
                                    ),
                                }
                            }
                        } else {
                            let id = state.focused_window;
                            let request = match command.as_str() {
                                "workspace" => {
                                    serde_json::json!({ "workspace": workspace.unwrap() })
                                }
                                "move_workspace" => {
                                    serde_json::json!({ "id": id, "workspace": workspace.unwrap() })
                                }
                                "toggle_layout" => serde_json::json!({}),
                                _ => serde_json::json!({ "id": id }),
                            };
                            if command == "workspace"
                                || command == "toggle_layout"
                                || id.is_some()
                            {
                                if let Err(error) =
                                    handle_window_command(&command, &request, &mut state, &keyboard)
                                {
                                    eprintln!("Terminal: shortcut {command} failed: {error}");
                                }
                            }
                        }
                    }
                }
            }
            WinitEvent::Input(InputEvent::PointerMotionAbsolute { event, .. }) => {
                if !state.session_locked {
                    state.last_activity = Instant::now();
                    state.idle_lock_started = false;
                }
                let logical_size: smithay::utils::Size<i32, smithay::utils::Logical> =
                    (output_size.w, output_size.h).into();
                let location = event.position_transformed(logical_size);
                let serial = SERIAL_COUNTER.next_serial();
                let pointer = state.seat.get_pointer().expect("pointer capability");
                state.pointer_location = location;
                let focus = state.surface_under(location);
                pointer.motion(
                    &mut state,
                    focus,
                    &MotionEvent {
                        location,
                        serial,
                        time: event.time() as u32,
                    },
                );
                pointer.frame(&mut state);
            }
            WinitEvent::Input(InputEvent::PointerButton { event, .. }) => {
                if !state.session_locked {
                    state.last_activity = Instant::now();
                    state.idle_lock_started = false;
                }
                let pointer = state.seat.get_pointer().expect("pointer capability");
                let serial = SERIAL_COUNTER.next_serial();
                if event.state() == ButtonState::Pressed {
                    if let Some(window) = state.window_under(state.pointer_location) {
                        if let Some(id) = state.window_id(&window) {
                            state.space.raise_element(&window, true);
                            state.focused_window = Some(id);
                            let surface = window.wl_surface().map(|surface| surface.into_owned());
                            keyboard.set_focus(&mut state, surface, serial);
                        }
                    }
                }
                pointer.button(
                    &mut state,
                    &ButtonEvent {
                        button: event.button_code(),
                        state: event.state(),
                        serial,
                        time: event.time() as u32,
                    },
                );
                pointer.frame(&mut state);
            }
            _ => {}
        });
        if matches!(status, PumpStatus::Exit(_)) {
            break;
        }
        calloop.dispatch(std::time::Duration::ZERO, &mut state)?;

        loop {
            match control_listener.accept() {
                Ok((mut stream, _)) => {
                    handle_control_request(
                        &mut stream,
                        &mut state,
                        &keyboard,
                        &mut children,
                        &socket_name,
                    );
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error.into()),
            }
        }
        if state.should_exit {
            break 'running;
        }

        if !state.session_locked && !state.idle_lock_started {
            if state
                .idle_lock_timeout
                .is_some_and(|timeout| state.last_activity.elapsed() >= timeout)
            {
                state.idle_lock_started = true;
                match spawn_lock_client(&socket_name) {
                    Ok(child) => children.push(child),
                    Err(error) => {
                        eprintln!("Terminal: idle lock could not start swaylock: {error}")
                    }
                }
            }
        }

        children.retain_mut(|child| !matches!(child.try_wait(), Ok(Some(_)) | Err(_)));

        let size = backend.window_size();
        let damage = Rectangle::from_size(size);
        let rendered_locked = state.session_locked && !state.lock_surfaces.is_empty();
        {
            let (renderer, mut framebuffer) = backend.bind()?;
            let elements = if state.session_locked {
                state
                    .lock_surfaces
                    .iter()
                    .flat_map(|lock_surface| {
                        render_elements_from_surface_tree(
                            renderer,
                            lock_surface.wl_surface(),
                            (0, 0),
                            1.0,
                            1.0,
                            Kind::Unspecified,
                        )
                    })
                    .collect::<Vec<WaylandSurfaceRenderElement<GlesRenderer>>>()
            } else {
                state
                    .space
                    .elements()
                    .flat_map(|window| {
                        let location = state
                            .space
                            .element_location(window)
                            .unwrap_or((0, 0).into());
                        let Some(surface) = window.wl_surface() else {
                            return Vec::new();
                        };
                        let surface = surface.as_ref();
                        let mut elements = render_elements_from_surface_tree(
                            renderer,
                            surface,
                            (location.x, location.y),
                            1.0,
                            1.0,
                            Kind::Unspecified,
                        );
                        for (popup, popup_location) in PopupManager::popups_for_surface(surface) {
                            let popup_offset =
                                window.geometry().loc + popup_location - popup.geometry().loc;
                            let mut popup_elements = render_elements_from_surface_tree(
                                renderer,
                                popup.wl_surface(),
                                (location.x + popup_offset.x, location.y + popup_offset.y),
                                1.0,
                                1.0,
                                Kind::Unspecified,
                            );
                            elements.append(&mut popup_elements);
                        }
                        elements
                    })
                    .collect::<Vec<WaylandSurfaceRenderElement<GlesRenderer>>>()
            };

            let mut frame = renderer.render(&mut framebuffer, size, Transform::Flipped180)?;
            frame.clear(Color32F::new(0.055, 0.065, 0.085, 1.0), &[damage])?;
            draw_render_elements(&mut frame, 1.0, &elements, &[damage])?;
            frame.finish()?;

            if !state.session_locked {
                for window in state.space.elements() {
                    if let Some(surface) = window.wl_surface() {
                        let surface = surface.as_ref();
                        let frame_time = start_time.elapsed().as_millis() as u32;
                        send_frame_callbacks(surface, frame_time);
                        for (popup, _) in PopupManager::popups_for_surface(surface) {
                            send_frame_callbacks(popup.wl_surface(), frame_time);
                        }
                    }
                }
            } else {
                for lock_surface in &state.lock_surfaces {
                    send_frame_callbacks(
                        lock_surface.wl_surface(),
                        start_time.elapsed().as_millis() as u32,
                    );
                }
            }

            if let Some(stream) = listener.accept()? {
                let client = display
                    .handle()
                    .insert_client(stream, Arc::new(ClientState::default()))?;
                clients.push(client);
            }

            display.dispatch_clients(&mut state)?;
            state.popups.cleanup();
            display.flush_clients()?;
        }

        backend.submit(Some(&[damage]))?;
        if rendered_locked {
            if let Some(confirmation) = state.pending_lock_confirmation.take() {
                confirmation.lock();
            }
        }
    }

    for child in &mut children {
        let _ = child.kill();
    }
    let _ = std::fs::remove_file(&control_path);
    Ok(())
}

fn spawn_lock_client(wayland_display: &std::ffi::OsStr) -> std::io::Result<Child> {
    Command::new("swaylock")
        .env("WAYLAND_DISPLAY", wayland_display)
        .env("XDG_SESSION_TYPE", "wayland")
        .spawn()
}

fn spawn_application(
    executable: &std::ffi::OsStr,
    arguments: &[std::ffi::OsString],
    wayland_display: &std::ffi::OsStr,
    x11_display: Option<u32>,
) -> std::io::Result<Child> {
    let mut command = Command::new(executable);
    command.args(arguments);
    command
        .env("WAYLAND_DISPLAY", wayland_display)
        .env("GDK_BACKEND", "wayland,x11")
        .env("QT_QPA_PLATFORM", "wayland;xcb")
        .env("SDL_VIDEODRIVER", "wayland,x11")
        .env("MOZ_ENABLE_WAYLAND", "1")
        .env("ELECTRON_OZONE_PLATFORM_HINT", "auto")
        .env_remove("DISPLAY");
    if let Some(display) = x11_display {
        command.env("DISPLAY", format!(":{display}"));
    }
    command.process_group(0);
    command.spawn()
}

fn check_grab(
    seat: &Seat<Compositor>,
    surface: &WlSurface,
    serial: Serial,
) -> Option<PointerGrabStartData<Compositor>> {
    let pointer = seat.get_pointer()?;
    if !pointer.has_grab(serial) {
        return None;
    }
    let start_data = pointer.grab_start_data()?;
    let (focus, _) = start_data.focus.as_ref()?;
    if !focus.id().same_client_as(&surface.id()) {
        return None;
    }
    Some(start_data)
}

fn handle_control_request(
    stream: &mut UnixStream,
    state: &mut Compositor,
    keyboard: &smithay::input::keyboard::KeyboardHandle<Compositor>,
    children: &mut Vec<Child>,
    wayland_display: &std::ffi::OsStr,
) {
    let result = (|| -> Result<serde_json::Value, String> {
        let mut request = String::new();
        stream
            .read_to_string(&mut request)
            .map_err(|error| error.to_string())?;
        let value: serde_json::Value =
            serde_json::from_str(&request).map_err(|error| error.to_string())?;
        let protocol = value
            .get("protocol")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(1);
        if protocol != 1 {
            return Err(format!(
                "unsupported compositor protocol version {protocol}"
            ));
        }
        let command = value
            .get("command")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("launch");
        if command == "ping" {
            return Ok(serde_json::json!({
                "service": "terminal-compositor",
                "wayland_display": wayland_display.to_string_lossy(),
            }));
        }
        if command == "shutdown" {
            state.should_exit = true;
            return Ok(serde_json::json!({ "shutting_down": true }));
        }
        if command == "launch" {
            let executable = value
                .get("executable")
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| "launch request is missing executable".to_owned())?;
            let arguments = value
                .get("args")
                .and_then(serde_json::Value::as_array)
                .map(|values| {
                    values
                        .iter()
                        .map(|value| {
                            value
                                .as_str()
                                .map(std::ffi::OsString::from)
                                .ok_or_else(|| "launch arguments must be strings".to_owned())
                        })
                        .collect::<Result<Vec<_>, _>>()
                })
                .transpose()?
                .unwrap_or_default();
            let child = spawn_application(
                std::ffi::OsStr::new(executable),
                &arguments,
                wayland_display,
                state.xdisplay,
            )
            .map_err(|error| error.to_string())?;
            let process_group = child.id() as i32;
            children.push(child);
            return Ok(serde_json::json!({ "process_group": process_group }));
        }
        handle_window_command(command, &value, state, keyboard)
    })();
    let mut response = match result {
        Ok(mut value) => {
            value["ok"] = serde_json::Value::Bool(true);
            value
        }
        Err(error) => serde_json::json!({ "ok": false, "error": error }),
    };
    response["protocol"] = serde_json::json!(1);
    let _ = stream.write_all(response.to_string().as_bytes());
}

fn handle_window_command(
    command: &str,
    request: &serde_json::Value,
    state: &mut Compositor,
    keyboard: &smithay::input::keyboard::KeyboardHandle<Compositor>,
) -> Result<serde_json::Value, String> {
    let id = request.get("id").and_then(serde_json::Value::as_u64);
    match command {
        "ping" => Ok(serde_json::json!({ "service": "terminal-compositor", "protocol": 1 })),
        "list" => {
            let mut windows = state.windows.iter().filter(|(_, managed)| !managed.is_desktop).map(|(id, managed)| {
                let (title, app_id) = if let Some(toplevel) = managed.window.toplevel() {
                    with_states(toplevel.wl_surface(), |states| {
                        states.data_map.get::<XdgToplevelSurfaceData>()
                            .and_then(|data| data.lock().ok())
                            .map(|attrs| (attrs.title.clone().unwrap_or_default(), attrs.app_id.clone().unwrap_or_default()))
                            .unwrap_or_default()
                    })
                } else if let Some(surface) = managed.window.x11_surface() {
                    (surface.title(), format!("{}.{}", surface.instance(), surface.class()))
                } else {
                    (String::new(), String::new())
                };
                serde_json::json!({
                    "id": id, "title": title, "app_id": app_id,
                    "workspace": managed.workspace, "minimized": managed.minimized, "fullscreen": managed.fullscreen, "maximized": managed.maximized,
                    "focused": state.focused_window == Some(*id),
                    "x": managed.location.x, "y": managed.location.y,
                })
            }).collect::<Vec<_>>();
            windows.sort_by_key(|window| window["id"].as_u64().unwrap_or_default());
            Ok(
                serde_json::json!({ "windows": windows, "active_workspace": state.active_workspace }),
            )
        }
        "focus" => {
            let id = id.ok_or_else(|| "focus requires a window id".to_owned())?;
            let managed = state
                .windows
                .get(&id)
                .ok_or_else(|| format!("unknown window {id}"))?;
            if managed.minimized || managed.workspace != state.active_workspace {
                return Err(format!(
                    "window {id} is not visible on the active workspace"
                ));
            }
            let window = managed.window.clone();
            state.space.raise_element(&window, true);
            state.focused_window = Some(id);
            if let Some(surface) = window
                .toplevel()
                .map(|toplevel| toplevel.wl_surface().clone())
            {
                keyboard.set_focus(state, Some(surface), SERIAL_COUNTER.next_serial());
            }
            Ok(serde_json::json!({ "id": id }))
        }
        "close" => {
            let id = id.ok_or_else(|| "close requires a window id".to_owned())?;
            let managed = state
                .windows
                .get(&id)
                .ok_or_else(|| format!("unknown window {id}"))?;
            if let Some(toplevel) = managed.window.toplevel() {
                toplevel.send_close();
            } else if let Some(surface) = managed.window.x11_surface() {
                surface.close().map_err(|error| error.to_string())?;
            } else {
                return Err("window has no closeable surface".to_owned());
            }
            Ok(serde_json::json!({ "id": id, "close_requested": true }))
        }
        "minimize" => {
            let id = id.ok_or_else(|| "minimize requires a window id".to_owned())?;
            let window = state
                .windows
                .get(&id)
                .ok_or_else(|| format!("unknown window {id}"))?
                .window
                .clone();
            state.space.unmap_elem(&window);
            state
                .windows
                .get_mut(&id)
                .expect("validated window")
                .minimized = true;
            if state.focused_window == Some(id) {
                state.focused_window = state.topmost_window_id();
                let surface = state
                    .space
                    .elements()
                    .next_back()
                    .and_then(|window| window.toplevel())
                    .map(|toplevel| toplevel.wl_surface().clone());
                keyboard.set_focus(state, surface, SERIAL_COUNTER.next_serial());
            }
            state.reflow_active_workspace();
            Ok(serde_json::json!({ "id": id, "minimized": true }))
        }
        "restore" => {
            let id = id.ok_or_else(|| "restore requires a window id".to_owned())?;
            let (window, location, workspace, minimized) = {
                let managed = state
                    .windows
                    .get(&id)
                    .ok_or_else(|| format!("unknown window {id}"))?;
                (
                    managed.window.clone(),
                    managed.location,
                    managed.workspace,
                    managed.minimized,
                )
            };
            if minimized {
                state
                    .windows
                    .get_mut(&id)
                    .expect("validated window")
                    .minimized = false;
                if workspace == state.active_workspace {
                    state.space.map_element(window, location, true);
                    state.focused_window = Some(id);
                    if let Some(surface) = state
                        .windows
                        .get(&id)
                        .and_then(|managed| managed.window.toplevel())
                        .map(|toplevel| toplevel.wl_surface().clone())
                    {
                        keyboard.set_focus(state, Some(surface), SERIAL_COUNTER.next_serial());
                    }
                }
            }
            state.reflow_active_workspace();
            Ok(serde_json::json!({ "id": id, "minimized": false }))
        }
        "move" => {
            let id = id.ok_or_else(|| "move requires a window id".to_owned())?;
            let x = request
                .get("x")
                .and_then(serde_json::Value::as_i64)
                .ok_or_else(|| "move requires integer x".to_owned())? as i32;
            let y = request
                .get("y")
                .and_then(serde_json::Value::as_i64)
                .ok_or_else(|| "move requires integer y".to_owned())? as i32;
            let (window, workspace, minimized) = {
                let managed = state
                    .windows
                    .get_mut(&id)
                    .ok_or_else(|| format!("unknown window {id}"))?;
                managed.location = (x, y).into();
                (managed.window.clone(), managed.workspace, managed.minimized)
            };
            if !minimized && workspace == state.active_workspace {
                state.space.map_element(window, (x, y), false);
            }
            Ok(serde_json::json!({ "id": id, "x": x, "y": y }))
        }
        "maximize" => {
            let id = id.ok_or_else(|| "maximize requires a window id".to_owned())?;
            let (window, maximized, workspace, minimized, fullscreen, current_location) = {
                let managed = state
                    .windows
                    .get(&id)
                    .ok_or_else(|| format!("unknown window {id}"))?;
                (
                    managed.window.clone(),
                    managed.maximized,
                    managed.workspace,
                    managed.minimized,
                    managed.fullscreen,
                    managed.location,
                )
            };
            if fullscreen {
                return Err(
                    "cannot change maximize state while the window is fullscreen".to_owned(),
                );
            }
            let visible = workspace == state.active_workspace && !minimized;
            if let Some(surface) = window.x11_surface().cloned() {
                state.set_x11_maximized(&surface, !maximized)?;
                return Ok(serde_json::json!({ "id": id, "maximized": !maximized }));
            }
            let toplevel = window
                .toplevel()
                .cloned()
                .ok_or_else(|| "window has no Wayland toplevel".to_owned())?;
            if maximized {
                let restore = state
                    .windows
                    .get_mut(&id)
                    .expect("validated window")
                    .restore_geometry
                    .take()
                    .ok_or_else(|| "window has no saved geometry to restore".to_owned())?;
                let (location, size) = restore;
                let managed = state.windows.get_mut(&id).expect("validated window");
                managed.maximized = false;
                managed.location = location;
                toplevel.with_pending_state(|pending| {
                    pending.states.unset(xdg_toplevel::State::Maximized);
                    pending.size = Some(size);
                });
                if visible {
                    state.space.map_element(window, location, true);
                    state.focused_window = Some(id);
                }
            } else {
                let output_mode = state
                    .output
                    .as_ref()
                    .and_then(Output::current_mode)
                    .ok_or_else(|| "compositor output has no current mode".to_owned())?;
                let size = window.geometry().size;
                let logical_size = (output_mode.size.w, output_mode.size.h).into();
                let managed = state.windows.get_mut(&id).expect("validated window");
                managed.restore_geometry = Some((current_location, size));
                managed.maximized = true;
                managed.location = (0, 0).into();
                toplevel.with_pending_state(|pending| {
                    pending.states.set(xdg_toplevel::State::Maximized);
                    pending.size = Some(logical_size);
                });
                if visible {
                    state.space.map_element(window, (0, 0), true);
                    state.focused_window = Some(id);
                }
            }
            toplevel.send_configure();
            Ok(serde_json::json!({ "id": id, "maximized": !maximized }))
        }
        "fullscreen" => {
            let id = id.ok_or_else(|| "fullscreen requires a window id".to_owned())?;
            let (window, fullscreen, workspace, minimized, location) = {
                let managed = state
                    .windows
                    .get(&id)
                    .ok_or_else(|| format!("unknown window {id}"))?;
                (
                    managed.window.clone(),
                    managed.fullscreen,
                    managed.workspace,
                    managed.minimized,
                    managed.location,
                )
            };
            let visible = workspace == state.active_workspace && !minimized;
            if let Some(surface) = window.x11_surface().cloned() {
                state.set_x11_fullscreen(&surface, !fullscreen)?;
                return Ok(serde_json::json!({ "id": id, "fullscreen": !fullscreen }));
            }
            let toplevel = window
                .toplevel()
                .cloned()
                .ok_or_else(|| "window has no Wayland toplevel".to_owned())?;
            if fullscreen {
                let (restore_location, restore_size) = state
                    .windows
                    .get_mut(&id)
                    .expect("validated window")
                    .fullscreen_restore_geometry
                    .take()
                    .ok_or_else(|| "window has no saved fullscreen geometry".to_owned())?;
                let managed = state.windows.get_mut(&id).expect("validated window");
                managed.fullscreen = false;
                managed.location = restore_location;
                toplevel.with_pending_state(|pending| {
                    pending.states.unset(xdg_toplevel::State::Fullscreen);
                    pending.size = Some(restore_size);
                });
                if visible {
                    state.space.map_element(window, restore_location, true);
                    state.focused_window = Some(id);
                }
            } else {
                let output_mode = state
                    .output
                    .as_ref()
                    .and_then(Output::current_mode)
                    .ok_or_else(|| "compositor output has no current mode".to_owned())?;
                let size = window.geometry().size;
                let fullscreen_size = (output_mode.size.w, output_mode.size.h).into();
                let managed = state.windows.get_mut(&id).expect("validated window");
                managed.fullscreen_restore_geometry = Some((location, size));
                managed.fullscreen = true;
                managed.location = (0, 0).into();
                toplevel.with_pending_state(|pending| {
                    pending.states.set(xdg_toplevel::State::Fullscreen);
                    pending.size = Some(fullscreen_size);
                });
                if visible {
                    state.space.map_element(window, (0, 0), true);
                    state.focused_window = Some(id);
                }
            }
            toplevel.send_configure();
            Ok(serde_json::json!({ "id": id, "fullscreen": !fullscreen }))
        }
        "resize" => {
            let id = id.ok_or_else(|| "resize requires a window id".to_owned())?;
            let width = request
                .get("width")
                .and_then(serde_json::Value::as_i64)
                .filter(|v| *v > 0 && *v <= i32::MAX as i64)
                .ok_or_else(|| "resize requires a positive width".to_owned())?
                as i32;
            let height = request
                .get("height")
                .and_then(serde_json::Value::as_i64)
                .filter(|v| *v > 0 && *v <= i32::MAX as i64)
                .ok_or_else(|| "resize requires a positive height".to_owned())?
                as i32;
            let window = state
                .windows
                .get(&id)
                .ok_or_else(|| format!("unknown window {id}"))?
                .window
                .clone();
            if let Some(surface) = window.x11_surface() {
                let mut geometry = surface.geometry();
                geometry.size = (width, height).into();
                surface
                    .configure(geometry)
                    .map_err(|error| error.to_string())?;
                return Ok(serde_json::json!({ "id": id, "width": width, "height": height }));
            }
            let toplevel = window
                .toplevel()
                .ok_or_else(|| "window has no Wayland toplevel".to_owned())?;
            toplevel.with_pending_state(|pending| pending.size = Some((width, height).into()));
            toplevel.send_configure();
            Ok(serde_json::json!({ "id": id, "width": width, "height": height }))
        }
        "arrange" => {
            let layout = request
                .get("layout")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("horizontal");
            let arranged = state.arrange_workspace(layout)?;
            state
                .workspace_layouts
                .insert(state.active_workspace, layout.to_owned());
            Ok(serde_json::json!({ "layout": layout, "arranged": arranged, "automatic": true }))
        }
        "toggle_layout" => {
            let current = state
                .workspace_layouts
                .get(&state.active_workspace)
                .map(String::as_str);
            if current == Some("horizontal") {
                state.workspace_layouts.remove(&state.active_workspace);
                Ok(serde_json::json!({ "layout": "floating", "automatic": false }))
            } else {
                let arranged = state.arrange_workspace("horizontal")?;
                state
                    .workspace_layouts
                    .insert(state.active_workspace, "horizontal".to_owned());
                Ok(
                    serde_json::json!({ "layout": "horizontal", "arranged": arranged, "automatic": true }),
                )
            }
        }
        "workspace" => {
            let workspace = request
                .get("workspace")
                .and_then(serde_json::Value::as_u64)
                .filter(|v| *v > 0 && *v <= u32::MAX as u64)
                .ok_or_else(|| "workspace requires a positive integer".to_owned())?
                as u32;
            let visible = state
                .windows
                .values()
                .filter(|w| (w.is_desktop || w.workspace == workspace) && !w.minimized)
                .map(|w| (w.window.clone(), w.location))
                .collect::<Vec<_>>();
            let mapped = state.space.elements().cloned().collect::<Vec<_>>();
            for window in mapped {
                state.space.unmap_elem(&window);
            }
            state.active_workspace = workspace;
            for (window, location) in visible {
                state.space.map_element(window, location, false);
            }
            state.focused_window = state.topmost_window_id();
            let focused_surface = state
                .space
                .elements()
                .next_back()
                .and_then(|window| window.toplevel())
                .map(|toplevel| toplevel.wl_surface().clone());
            keyboard.set_focus(state, focused_surface, SERIAL_COUNTER.next_serial());
            state.reflow_active_workspace();
            Ok(serde_json::json!({ "active_workspace": workspace }))
        }
        "move_workspace" => {
            let id = id.ok_or_else(|| "move_workspace requires a window id".to_owned())?;
            let workspace = request
                .get("workspace")
                .and_then(serde_json::Value::as_u64)
                .filter(|v| *v > 0 && *v <= u32::MAX as u64)
                .ok_or_else(|| "move_workspace requires a positive integer".to_owned())?
                as u32;
            if state
                .windows
                .get(&id)
                .is_some_and(|managed| managed.is_desktop)
            {
                return Err("the desktop surface is pinned to every workspace".to_owned());
            }
            let (window, old_workspace, minimized, location) = {
                let managed = state
                    .windows
                    .get_mut(&id)
                    .ok_or_else(|| format!("unknown window {id}"))?;
                let old = managed.workspace;
                managed.workspace = workspace;
                (
                    managed.window.clone(),
                    old,
                    managed.minimized,
                    managed.location,
                )
            };
            if old_workspace == state.active_workspace
                && workspace != state.active_workspace
                && !minimized
            {
                state.space.unmap_elem(&window);
                if state.focused_window == Some(id) {
                    state.focused_window = state.topmost_window_id();
                    let surface = state
                        .space
                        .elements()
                        .next_back()
                        .and_then(|window| window.toplevel())
                        .map(|toplevel| toplevel.wl_surface().clone());
                    keyboard.set_focus(state, surface, SERIAL_COUNTER.next_serial());
                }
            }
            if workspace == state.active_workspace && !minimized {
                state.space.map_element(window, location, true);
                state.focused_window = Some(id);
                if let Some(surface) = state
                    .windows
                    .get(&id)
                    .and_then(|managed| managed.window.toplevel())
                    .map(|toplevel| toplevel.wl_surface().clone())
                {
                    keyboard.set_focus(state, Some(surface), SERIAL_COUNTER.next_serial());
                }
            }
            state.reflow_active_workspace();
            Ok(serde_json::json!({ "id": id, "workspace": workspace }))
        }
        _ => Err(format("unsupported compositor command '{command}'")),
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn horizontal_layout_covers_one_window() {
        let rectangles = horizontal_tile_rectangles(1200, 800, 1);
        assert_eq!(rectangles.len(), 1);
        assert_eq!(rectangles[0].loc, (0, 0).into());
        assert_eq!(rectangles[0].size, (1200, 800).into());
    }

    #[test]
    fn horizontal_layout_divides_output_without_gaps_or_overlap() {
        let rectangles = horizontal_tile_rectangles(1000, 700, 3);
        assert_eq!(rectangles.len(), 3);
        assert_eq!(rectangles[0].loc.x, 0);
        assert_eq!(rectangles[0].size.w, 333);
        assert_eq!(rectangles[1].loc.x, 333);
        assert_eq!(rectangles[1].size.w, 333);
        assert_eq!(rectangles[2].loc.x, 666);
        assert_eq!(rectangles[2].size.w, 334);
        assert_eq!(
            rectangles.last().unwrap().loc.x + rectangles.last().unwrap().size.w,
            1000
        );
        assert!(
            rectangles
                .iter()
                .all(|rectangle| rectangle.loc.y == 0 && rectangle.size.h == 700)
        );
    }

    #[test]
    fn cascade_layout_staggers_windows_at_a_readable_size() {
        let rectangles = cascade_rectangles(1200, 900, 3);
        assert_eq!(rectangles.len(), 3);
        assert_eq!(rectangles[0].size, (800, 600).into());
        assert_eq!(rectangles[1].loc, (64, 64).into());
        assert_eq!(rectangles[2].loc, (92, 92).into());
    }

    #[test]
    fn horizontal_layout_handles_empty_and_invalid_outputs() {
        assert!(horizontal_tile_rectangles(1000, 700, 0).is_empty());
        assert!(horizontal_tile_rectangles(0, 700, 2).is_empty());
        assert!(horizontal_tile_rectangles(1000, 0, 2).is_empty());
    }
}

fn send_frame_callbacks(surface: &wl_surface::WlSurface, time: u32) {
    with_surface_tree_downward(
        surface,
        (),
        |_, _, &()| TraversalAction::DoChildren(()),
        |_surface, states, &()| {
            for callback in states
                .cached_state
                .get::<SurfaceAttributes>()
                .current()
                .frame_callbacks
                .drain(..)
            {
                callback.done(time);
            }
        },
        |_, _, &()| true,
    );
}
