//! winit host: owns the transparent overlay window, the wgpu renderer, the tray icon and the
//! frame loop; all application logic lives in [`crate::runtime::AppState`].

use crate::runtime::{AppConfig, AppState};
use desktop_kents_characters::tray_icon_png;
use desktop_kents_core::geometry::Vec2;
use desktop_kents_engine::PointerState;
use desktop_kents_platform::{DesktopPlatform, Tray, TrayEvent, TrayState};
use desktop_kents_renderer::Renderer;
use desktop_kents_ui::SettingsTab;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{CursorIcon, Window, WindowId, WindowLevel};

/// Simulated-time-to-next-monitor-poll interval in seconds.
const MONITOR_POLL_INTERVAL: f32 = 2.0;
/// Target frame interval in eco mode (15 FPS).
const ECO_FRAME_INTERVAL: Duration = Duration::from_millis(66);

/// Runs the application: creates the event loop (which also sets DPI awareness on Windows),
/// boots the state, and runs the winit event loop until exit.
pub fn run(config: AppConfig) -> anyhow::Result<()> {
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let platform = desktop_kents_platform::current_platform();
    tracing::info!("platform adapter: {}", platform.name());
    let state = AppState::boot(config, &*platform);
    let mut app = App {
        state,
        platform,
        window: None,
        renderer: None,
        tray: None,
        prev_buttons: Default::default(),
        pending_wheel: 0.0,
        last_frame: Instant::now(),
        monitor_timer: 0.0,
        click_through: true,
        cursor_icon: CursorIcon::Default,
        tray_state: TrayState::default(),
        quitting: false,
    };
    event_loop.run_app(&mut app)?;
    Ok(())
}

struct App {
    state: AppState,
    platform: Box<dyn DesktopPlatform>,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    tray: Option<Tray>,
    prev_buttons: desktop_kents_platform::MouseButtons,
    pending_wheel: f32,
    last_frame: Instant,
    monitor_timer: f32,
    /// True while the overlay is transparent to mouse input (`set_cursor_hittest(false)`).
    click_through: bool,
    cursor_icon: CursorIcon,
    tray_state: TrayState,
    quitting: bool,
}

impl App {
    fn create_overlay(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Box<dyn std::error::Error>> {
        let bounds = self.state.engine.geometry().bounds();
        let attrs = Window::default_attributes()
            .with_title("Desktop Kents")
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_maximized(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_inner_size(PhysicalSize::new(
                bounds.w.max(1.0) as u32,
                bounds.h.max(1.0) as u32,
            ))
            .with_position(PhysicalPosition::new(bounds.x as i32, bounds.y as i32))
            .with_visible(false);
        #[cfg(windows)]
        let attrs = {
            use winit::platform::windows::WindowAttributesExtWindows;
            // No redirection bitmap: the overlay is presented through a DirectComposition visual
            // (premultiplied-alpha swapchain), which sits below the window's GDI surface.
            attrs.with_skip_taskbar(true).with_no_redirection_bitmap(true)
        };
        let window = Arc::new(event_loop.create_window(attrs)?);

        let mut renderer = Renderer::new(window.clone())?;
        renderer.register_registry(&self.state.registry);
        renderer.register_ui_assets(crate::runtime::builtin_ui_assets());
        renderer.set_view(
            Vec2::new(bounds.x, bounds.y),
            Vec2::new(window.inner_size().width as f32, window.inner_size().height as f32),
        );
        tracing::info!(
            "overlay window created: bounds=({:.0},{:.0}) {:.0}x{:.0}",
            bounds.x,
            bounds.y,
            bounds.w,
            bounds.h
        );

        // Tray icon (optional: the app keeps working without it).
        match Tray::from_png(tray_icon_png(), "Desktop Kents — виртуальный кент") {
            Ok(tray) => {
                tray.refresh(self.tray_state);
                self.tray = Some(tray);
            }
            Err(err) => tracing::warn!("system tray is unavailable: {err}"),
        }

        // Make the window visible first: winit re-applies its own window flags when showing, so
        // the adapter-specific overlay styles are applied afterwards to stick.
        window.set_visible(true);
        if let Err(err) = self.platform.prepare_overlay_window(&window) {
            tracing::warn!("cannot apply overlay window styles: {err}");
        }
        // Start click-through: only interactive pixels (UI, characters, items) capture the mouse.
        if let Err(err) = self.platform.set_click_through(&window, true) {
            tracing::warn!("cannot enable initial click-through: {err}");
        }
        self.window = Some(window);
        self.renderer = Some(renderer);
        self.last_frame = Instant::now();
        Ok(())
    }

    fn handle_tray_events(&mut self, event_loop: &ActiveEventLoop) {
        let Some(tray) = &self.tray else {
            return;
        };
        let events: Vec<TrayEvent> = tray.poll();
        for event in events {
            match event {
                TrayEvent::OpenSettings => self.state.open_settings(SettingsTab::Main),
                TrayEvent::OpenCharacters => self.state.open_settings(SettingsTab::Characters),
                TrayEvent::ToggleHideAll => {
                    self.state.toggle_hide_all();
                }
                TrayEvent::TogglePause => {
                    self.state.toggle_pause();
                }
                TrayEvent::Quit => {
                    tracing::info!("quit requested from tray");
                    self.quitting = true;
                    self.state.shutdown();
                    event_loop.exit();
                    return;
                }
            }
        }
    }

    /// One frame: tray, monitor check, input, simulation, scene + UI rendering, click-through.
    fn draw(&mut self, event_loop: &ActiveEventLoop) {
        let Some(window) = self.window.clone() else {
            return;
        };
        if self.quitting {
            return;
        }
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0, 0.25);
        self.last_frame = now;

        self.handle_tray_events(event_loop);
        if self.quitting {
            return;
        }
        if self.state.engine.is_paused() {
            // While paused the simulation does not advance, but the UI stays interactive.
        }

        // --- Monitor hot-plug / DPI change ----------------------------------------------------
        self.monitor_timer += dt;
        if self.monitor_timer >= MONITOR_POLL_INTERVAL {
            self.monitor_timer = 0.0;
            let monitors = self.platform.monitors();
            if self.state.refresh_monitors(monitors) {
                let bounds = self.state.engine.geometry().bounds();
                let size = PhysicalSize::new(bounds.w.max(1.0) as u32, bounds.h.max(1.0) as u32);
                let _ = window.request_inner_size(size);
                window.set_outer_position(PhysicalPosition::new(bounds.x as i32, bounds.y as i32));
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.resize(size.width, size.height);
                }
            }
        }

        // --- Global input polling ---------------------------------------------------------------
        let cursor = self.platform.cursor_position();
        let buttons = self.platform.mouse_buttons();
        let left_pressed = buttons.left && !self.prev_buttons.left;
        let left_released = !buttons.left && self.prev_buttons.left;
        let right_pressed = buttons.right && !self.prev_buttons.right;
        self.prev_buttons = buttons;
        let wheel = std::mem::take(&mut self.pending_wheel);
        self.state
            .process_input(cursor, left_pressed, left_released, right_pressed, wheel, &*self.platform);

        // --- Housekeeping + fixed-step simulation -------------------------------------------------
        self.state.tick(dt, &*self.platform);
        let steps = self.state.engine.advance(dt);
        if steps > 0 {
            self.state.play_new_sounds();
        }

        // --- Scene + UI -> draw list -> GPU --------------------------------------------------------
        let data = self.state.data();
        self.state.ui.sync(&data);
        let mut ui_frame = self.state.ui.build(&data);
        let mut list = self.state.engine.build_scene();
        list.sprites.append(&mut ui_frame.draw.sprites);
        list.rects.append(&mut ui_frame.draw.rects);
        list.texts.append(&mut ui_frame.draw.texts);
        list.bubbles.append(&mut ui_frame.draw.bubbles);
        list.sort();

        let geo = self.state.engine.geometry();
        let bounds = geo.bounds();
        if let Some(renderer) = self.renderer.as_mut() {
            let size = renderer.size();
            renderer.set_view(
                Vec2::new(bounds.x, bounds.y),
                Vec2::new(size.0 as f32, size.1 as f32),
            );
            renderer.render(&list);
        }

        // --- Click-through & cursor shape ----------------------------------------------------------
        let cursor_world = cursor.unwrap_or(Vec2::new(f32::MIN / 4.0, f32::MIN / 4.0));
        let over_ui = self.state.ui.wants_global_pointer() || ui_frame.is_over_ui(cursor_world);
        let interactive = over_ui || self.state.engine.is_dragging() || self.state.engine.is_hovering_interactive();
        let click_through = !interactive;
        if click_through != self.click_through {
            match self.platform.set_click_through(&window, click_through) {
                Ok(()) => self.click_through = click_through,
                Err(err) => tracing::warn!("cannot toggle click-through: {err}"),
            }
        }

        let icon = if ui_frame.region_at(cursor_world).is_some() {
            CursorIcon::Pointer
        } else if self.state.ui.move_mode_active() {
            CursorIcon::Crosshair
        } else if self.state.engine.is_dragging() {
            CursorIcon::Grabbing
        } else {
            let hover = self
                .state
                .engine
                .world
                .get_resource::<PointerState>()
                .and_then(|ps| ps.hover.clone());
            match hover {
                Some(desktop_kents_engine::HitTarget::Item(_)) => CursorIcon::Grab,
                Some(_) => CursorIcon::Pointer,
                None => CursorIcon::Default,
            }
        };
        if icon != self.cursor_icon {
            window.set_cursor(icon);
            self.cursor_icon = icon;
        }

        // --- Tray labels ---------------------------------------------------------------------------
        if let Some(tray) = &self.tray {
            let tray_state = TrayState {
                all_hidden: self.state.all_hidden(),
                paused: self.state.engine.is_paused(),
            };
            if tray_state != self.tray_state {
                tray.refresh(tray_state);
                self.tray_state = tray_state;
            }
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        if let Err(err) = self.create_overlay(event_loop) {
            tracing::error!("cannot create the overlay: {err}");
            self.state.shutdown();
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _window_id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.quitting = true;
                self.state.shutdown();
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.resize(size.width, size.height);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.pending_wheel += match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(pos) => pos.y as f32 / 40.0,
                };
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed
                    && matches!(event.logical_key, Key::Named(NamedKey::Escape))
                {
                    self.state.ui.key_escape();
                }
            }
            WindowEvent::RedrawRequested => {
                self.draw(event_loop);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        let Some(window) = &self.window else {
            return;
        };
        if self.quitting {
            return;
        }
        if self.state.settings.eco_mode {
            let elapsed = self.last_frame.elapsed();
            if elapsed < ECO_FRAME_INTERVAL {
                std::thread::sleep(ECO_FRAME_INTERVAL - elapsed);
            }
        }
        window.request_redraw();
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.state.shutdown();
        // Drop the tray icon before the process exits so the notification area is refreshed.
        self.tray = None;
    }
}
