//! First nested implementation of Terminal's own Wayland compositor.
//!
//! This process owns a separate Wayland display. The host compositor only sees
//! this compositor's outer development window; child GUI applications connect
//! to the private socket created here and are rendered as Wayland surfaces.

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
    time::Instant,
};

use smithay::{
    backend::{
        input::{
            AbsolutePositionEvent, ButtonState, Event, InputEvent, KeyboardKeyEvent,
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
    desktop::{Space, Window},
    input::{
        Seat, SeatHandler, SeatState,
        keyboard::FilterResult,
        pointer::{ButtonEvent, MotionEvent},
    },
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::{
            Client, Display, ListeningSocket,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::{
                wl_buffer, wl_seat,
                wl_surface::{self, WlSurface},
            },
        },
        winit::platform::pump_events::PumpStatus,
    },
    utils::{Rectangle, SERIAL_COUNTER, Serial, Transform},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            CompositorClientState, CompositorHandler, CompositorState, SurfaceAttributes,
            TraversalAction, with_surface_tree_downward,
        },
        output::{OutputHandler, OutputManagerState},
        selection::{
            SelectionHandler,
            data_device::{
                ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
            },
        },
        shell::xdg::{
            PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
        },
        shm::{ShmHandler, ShmState},
    },
};

struct Compositor {
    compositor_state: CompositorState,
    xdg_shell_state: XdgShellState,
    shm_state: ShmState,
    seat_state: SeatState<Self>,
    data_device_state: DataDeviceState,
    output_manager_state: OutputManagerState,
    output: Option<Output>,
    space: Space<Window>,
    seat: Seat<Self>,
}

#[derive(Default)]
struct ClientState {
    compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}

    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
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
        let index = self.space.elements().len() as i32;
        let offset = 36 + (index % 8) * 28;
        self.space.map_element(Window::new_wayland_window(surface), (offset, offset), true);
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.space.elements().find(|window| {
            window.toplevel().is_some_and(|toplevel| toplevel.wl_surface() == surface.wl_surface())
        }).cloned() {
            self.space.unmap_elem(&window);
        }
    }

    fn new_popup(&mut self, _surface: PopupSurface, _positioner: PositionerState) {}

    fn grab(&mut self, _surface: PopupSurface, _seat: wl_seat::WlSeat, _serial: Serial) {}

    fn reposition_request(
        &mut self,
        _surface: PopupSurface,
        _positioner: PositionerState,
        _token: u32,
    ) {
    }
}

impl SelectionHandler for Compositor {
    type SelectionUserData = ();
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

    fn focus_changed(&mut self, _seat: &Seat<Self>, _focused: Option<&WlSurface>) {}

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
    let shm_state = ShmState::new::<Compositor>(&display_handle, vec![]);
    let mut seat_state = SeatState::new();
    let seat = seat_state.new_wl_seat(&display_handle, "terminal");
    let mut state = Compositor {
        compositor_state,
        xdg_shell_state: XdgShellState::new::<Compositor>(&display_handle),
        shm_state,
        seat_state,
        data_device_state: DataDeviceState::new::<Compositor>(&display_handle),
        output_manager_state: OutputManagerState::new_with_xdg_output::<Compositor>(
            &display_handle,
        ),
        output: None,
        space: Space::default(),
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
    let control_listener = UnixListener::bind(&control_path)?;
    control_listener.set_nonblocking(true)?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&control_path, std::fs::Permissions::from_mode(0o600))?;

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
    let start_time = Instant::now();
    let mut children = Vec::new();
    if !initial_command.is_empty() {
        children.push(spawn_application(
            &initial_command[0],
            &initial_command[1..],
            &socket_name,
        )?);
    }

    loop {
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
                keyboard.input::<(), _>(
                    &mut state,
                    event.key_code(),
                    event.state(),
                    0.into(),
                    event.time() as u32,
                    |_, _, _| FilterResult::Forward,
                );
            }
            WinitEvent::Input(InputEvent::PointerMotionAbsolute { event, .. }) => {
                let logical_size: smithay::utils::Size<i32, smithay::utils::Logical> =
                    (output_size.w, output_size.h).into();
                let location = event.position_transformed(logical_size);
                let serial = SERIAL_COUNTER.next_serial();
                let pointer = state.seat.get_pointer().expect("pointer capability");
                let focus = state.space.elements().next_back()
                    .and_then(|window| window.toplevel())
                    .map(|toplevel| (toplevel.wl_surface().clone(), location));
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
                let pointer = state.seat.get_pointer().expect("pointer capability");
                let serial = SERIAL_COUNTER.next_serial();
                if event.state() == ButtonState::Pressed {
                    let focused_surface = state.space.elements().next_back()
                        .and_then(|window| window.toplevel())
                        .map(|toplevel| toplevel.wl_surface().clone());
                    if let Some(surface) = focused_surface {
                        keyboard.set_focus(&mut state, Some(surface), serial);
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

        loop {
            match control_listener.accept() {
                Ok((mut stream, _)) => {
                    handle_launch_request(&mut stream, &mut children, &socket_name);
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error.into()),
            }
        }

        children.retain_mut(|child| !matches!(child.try_wait(), Ok(Some(_)) | Err(_)));

        let size = backend.window_size();
        let damage = Rectangle::from_size(size);
        {
            let (renderer, mut framebuffer) = backend.bind()?;
            let elements = state.space.elements().flat_map(|window| {
                let location = state.space.element_location(window).unwrap_or((0, 0).into());
                render_elements_from_surface_tree(
                    renderer,
                    window.toplevel().expect("mapped Wayland window").wl_surface(),
                    (location.x, location.y),
                    1.0,
                    1.0,
                    Kind::Unspecified,
                )
            }).collect::<Vec<WaylandSurfaceRenderElement<GlesRenderer>>>();

            let mut frame = renderer.render(&mut framebuffer, size, Transform::Flipped180)?;
            frame.clear(Color32F::new(0.055, 0.065, 0.085, 1.0), &[damage])?;
            draw_render_elements(&mut frame, 1.0, &elements, &[damage])?;
            frame.finish()?;

            for window in state.space.elements() {
                if let Some(toplevel) = window.toplevel() {
                    send_frame_callbacks(toplevel.wl_surface(), start_time.elapsed().as_millis() as u32);
                }
            }

            if let Some(stream) = listener.accept()? {
                let client = display
                    .handle()
                    .insert_client(stream, Arc::new(ClientState::default()))?;
                clients.push(client);
            }

            display.dispatch_clients(&mut state)?;
            display.flush_clients()?;
        }

        backend.submit(Some(&[damage]))?;
    }

    for child in &mut children {
        let _ = child.kill();
    }
    let _ = std::fs::remove_file(&control_path);
    Ok(())
}

fn spawn_application(
    executable: &std::ffi::OsStr,
    arguments: &[std::ffi::OsString],
    wayland_display: &std::ffi::OsStr,
) -> std::io::Result<Child> {
    let mut command = Command::new(executable);
    command.args(arguments);
    command
        .env("WAYLAND_DISPLAY", wayland_display)
        .env("GDK_BACKEND", "wayland")
        .env("QT_QPA_PLATFORM", "wayland")
        .env("SDL_VIDEODRIVER", "wayland")
        .env("MOZ_ENABLE_WAYLAND", "1")
        .env("ELECTRON_OZONE_PLATFORM_HINT", "auto")
        .env_remove("DISPLAY");
    command.process_group(0);
    command.spawn()
}

fn handle_launch_request(
    stream: &mut UnixStream,
    children: &mut Vec<Child>,
    wayland_display: &std::ffi::OsStr,
) {
    let result = (|| -> Result<i32, String> {
        let mut request = String::new();
        stream
            .read_to_string(&mut request)
            .map_err(|error| error.to_string())?;
        let value: serde_json::Value =
            serde_json::from_str(&request).map_err(|error| error.to_string())?;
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
        )
        .map_err(|error| error.to_string())?;
        let process_group = child.id() as i32;
        children.push(child);
        Ok(process_group)
    })();

    let response = match result {
        Ok(process_group) => serde_json::json!({
            "ok": true,
            "process_group": process_group,
        }),
        Err(error) => serde_json::json!({
            "ok": false,
            "error": error,
        }),
    };
    let _ = stream.write_all(response.to_string().as_bytes());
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
