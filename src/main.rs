use canopy_shell::config::{apply_cli_overrides, default_config_path, load_config};
use canopy_shell::state::AppConfig;

fn load_runtime_config() -> AppConfig {
    let args: Vec<String> = std::env::args().collect();
    let mut cfg = load_config(&default_config_path());
    apply_cli_overrides(&mut cfg, &args);
    cfg
}

#[cfg(not(windows))]
fn main() {
    let cfg = load_runtime_config();
    let state = canopy_shell::state::ShellRuntimeState::new(cfg);
    println!(
        "canopy-shell: Linux host build (mode={:?}, top_panel={}px, dock={}px). Run on Windows 11 for the Win32/Direct2D shell.",
        state.config.mode, state.config.top_panel_height, state.config.dock.height
    );
}

#[cfg(windows)]
fn main() {
    if let Err(err) = win_main::run(load_runtime_config()) {
        eprintln!("canopy-shell fatal error: {err}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod win_main {
    use std::cell::RefCell;
    use std::rc::Rc;

    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW,
        PostQuitMessage, RegisterClassExW, SetForegroundWindow, SetTimer, SetWindowPos,
        ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, HWND_TOPMOST, MSG, SWP_NOACTIVATE,
        SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, WM_CHAR, WM_DESTROY, WM_ERASEBKGND,
        WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_TIMER,
        WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };

    use canopy_shell::hotkey::{
        command_for_hotkey, register_shell_hotkeys, unregister_shell_hotkeys,
    };
    use canopy_shell::komorebi::KomorebiClient;
    use canopy_shell::state::{AppConfig, RectI, ShellCommand, ShellRuntimeState};
    use canopy_shell::ui::app_menu::launch_with_shell_execute;
    use canopy_shell::ui::drawer::WindowsAudioEndpoint;
    use canopy_shell::ui::renderer::D2DRenderer;
    use canopy_shell::ui::theme::{
        app_menu_rect, apply_window_backdrop, dock_rect, drawer_rect, top_panel_rect,
        BackdropStyle,
    };
    use canopy_shell::ui::top_panel::{poll_system_status, SystemStatus};
    use canopy_shell::ui::CanopyUi;
    use canopy_shell::win32::appbar::TopAppBar;
    use canopy_shell::win32::desktop_window::{win_impl, HybridShellGuard};
    use canopy_shell::win32::system_status::{
        handle_quick_settings_command, SystemStatusPoller,
    };
    use canopy_shell::win32::{launch_shell_target, primary_monitor_rect};

    const TIMER_TICK_ID: usize = 1;
    const WM_MOUSELEAVE: u32 = 0x02A3;
    const VK_ESCAPE: u32 = 0x1B;
    const VK_BACK: u32 = 0x08;
    const VK_RETURN: u32 = 0x0D;
    const VK_UP: u32 = 0x26;
    const VK_DOWN: u32 = 0x28;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum SurfaceKind {
        TopPanel,
        Dock,
        Drawer,
        AppMenu,
    }

    struct ShellApp {
        state: ShellRuntimeState,
        ui: CanopyUi,
        komorebi: KomorebiClient,
        audio: Option<WindowsAudioEndpoint>,
        status_poller: SystemStatusPoller,
        sys_status: SystemStatus,
        screen: RectI,
        hybrid_guard: HybridShellGuard,
        app_bar: Option<TopAppBar>,
        top_hwnd: HWND,
        dock_hwnd: HWND,
        drawer_hwnd: HWND,
        menu_hwnd: HWND,
        top_renderer: D2DRenderer,
        dock_renderer: D2DRenderer,
        drawer_renderer: D2DRenderer,
        menu_renderer: D2DRenderer,
        hotkey_ids: Vec<i32>,
    }

    impl ShellApp {
        fn sync_komorebi(&mut self) {
            self.state.komorebi = self.komorebi.snapshot();
        }

        fn sync_audio(&mut self) {
            if let Some(audio) = &self.audio {
                if let Ok((vol, muted)) = audio.get_volume_and_mute() {
                    self.state.master_volume = vol;
                    self.state.muted = muted;
                }
            }
        }

        fn sync_quick_settings(&mut self) {
            self.state.quick_settings = self.status_poller.poll(&self.state.quick_settings);
        }

        fn dispatch(&mut self, cmd: ShellCommand) {
            if handle_quick_settings_command(&mut self.state.quick_settings, &cmd) {
                self.invalidate_all();
                return;
            }
            match cmd {
                ShellCommand::FocusWorkspace(idx) => {
                    let _ = self.komorebi.focus_workspace(idx);
                }
                ShellCommand::CycleLayout => {
                    let _ = self.komorebi.cycle_layout();
                }
                ShellCommand::ToggleFloat => {
                    let _ = self.komorebi.toggle_float();
                }
                ShellCommand::Retile => {
                    let _ = self.komorebi.retile();
                }
                ShellCommand::TogglePause => {
                    let _ = self.komorebi.toggle_pause();
                }
                ShellCommand::ToggleDrawer => {
                    self.set_drawer_open(!self.state.drawer_open);
                }
                ShellCommand::SetDrawerOpen(open) => {
                    self.set_drawer_open(open);
                }
                ShellCommand::ToggleAppMenu => {
                    self.set_app_menu_open(!self.state.app_menu_open);
                }
                ShellCommand::SetAppMenuOpen(open) => {
                    self.set_app_menu_open(open);
                }
                ShellCommand::LaunchApp { exec, args } => {
                    let joined = args.join(" ");
                    if launch_with_shell_execute(&exec, &joined).is_err() {
                        let _ = launch_shell_target(&exec, &args);
                    }
                    self.set_app_menu_open(false);
                }
                ShellCommand::OpenFileManager => {
                    let cmd = self.state.config.file_manager_cmd.clone();
                    let _ = launch_shell_target(&cmd, &[]);
                }
                ShellCommand::OpenWindowsSettings => {
                    let _ = launch_shell_target("ms-settings:", &[]);
                }
                ShellCommand::SetMasterVolume(vol) => {
                    let clamped = vol.clamp(0.0, 1.0);
                    self.state.master_volume = clamped;
                    if let Some(audio) = &self.audio {
                        let _ = audio.set_volume(clamped);
                    }
                }
                ShellCommand::ToggleMute => {
                    let next = !self.state.muted;
                    self.state.muted = next;
                    if let Some(audio) = &self.audio {
                        let _ = audio.set_mute(next);
                    }
                }
                ShellCommand::ToggleWifi
                | ShellCommand::ToggleBluetooth
                | ShellCommand::ToggleAirplaneMode
                | ShellCommand::ToggleBatterySaver
                | ShellCommand::ToggleNightLight
                | ShellCommand::ToggleDnd
                | ShellCommand::SetBrightness(_)
                | ShellCommand::OpenQuickSettingsUri(_) => {}
                ShellCommand::EmergencyExit => {
                    self.shutdown();
                    unsafe { PostQuitMessage(0) };
                }
            }
            self.invalidate_all();
        }

        fn set_drawer_open(&mut self, open: bool) {
            self.state.drawer_open = open;
            if open {
                self.state.app_menu_open = false;
                let _ = unsafe { ShowWindow(self.menu_hwnd, SW_HIDE) };
                let _ = unsafe { ShowWindow(self.drawer_hwnd, SW_SHOWNOACTIVATE) };
            } else {
                let _ = unsafe { ShowWindow(self.drawer_hwnd, SW_HIDE) };
            }
        }

        fn set_app_menu_open(&mut self, open: bool) {
            self.state.app_menu_open = open;
            if open {
                self.state.drawer_open = false;
                self.ui.app_menu.clear_query();
                let _ = unsafe { ShowWindow(self.drawer_hwnd, SW_HIDE) };
                let _ = unsafe { ShowWindow(self.menu_hwnd, SW_SHOW) };
                let _ = unsafe { SetForegroundWindow(self.menu_hwnd) };
            } else {
                let _ = unsafe { ShowWindow(self.menu_hwnd, SW_HIDE) };
            }
        }

        fn update_dock_position(&mut self) {
            let mut pt = POINT::default();
            let cursor = if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                Some((pt.x, pt.y))
            } else {
                None
            };
            let vis = self.ui.dock.update_visibility(
                self.screen,
                &self.ui.theme.metrics,
                &self.state,
                cursor,
            );
            let visible = vis != canopy_shell::ui::dock::DockVisibility::Hidden;

            if visible {
                let actual = dock_rect(
                    self.screen,
                    &self.ui.theme.metrics,
                    self.state.config.dock.pinned_apps.len(),
                    true,
                );
                unsafe {
                    let _ = SetWindowPos(
                        self.dock_hwnd,
                        HWND_TOPMOST,
                        actual.left,
                        actual.top,
                        actual.width(),
                        actual.height(),
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            } else {
                unsafe {
                    let _ = ShowWindow(self.dock_hwnd, SW_HIDE);
                }
            }
        }

        fn invalidate_all(&self) {
            unsafe {
                let _ = InvalidateRect(self.top_hwnd, None, false);
                let _ = InvalidateRect(self.dock_hwnd, None, false);
                if self.state.drawer_open {
                    let _ = InvalidateRect(self.drawer_hwnd, None, false);
                }
                if self.state.app_menu_open {
                    let _ = InvalidateRect(self.menu_hwnd, None, false);
                }
            }
        }

        fn shutdown(&mut self) {
            unregister_shell_hotkeys(self.top_hwnd, &self.hotkey_ids);
            self.hotkey_ids.clear();
            if let Some(mut bar) = self.app_bar.take() {
                bar.unregister();
            }
            self.komorebi.stop();
            self.hybrid_guard.restore();
        }
    }

    thread_local! {
        static APP_STATE: RefCell<Option<Rc<RefCell<ShellApp>>>> = const { RefCell::new(None) };
    }

    fn with_app<F, R>(f: F) -> Option<R>
    where
        F: FnOnce(&mut ShellApp) -> R,
    {
        APP_STATE.with(|cell| {
            let opt = cell.borrow();
            opt.as_ref().map(|rc| f(&mut rc.borrow_mut()))
        })
    }

    pub fn run(config: AppConfig) -> Result<(), String> {
        let screen = primary_monitor_rect();
        let hybrid_guard = HybridShellGuard::enter(config.mode);

        let komorebi = KomorebiClient::new(config.komorebi_pipe_name.clone(), None);
        komorebi.start();

        let mut state = ShellRuntimeState::new(config.clone());
        if let Ok(initial) = KomorebiClient::fetch_state() {
            state.komorebi = initial;
        }

        let ui = CanopyUi::new(&config);
        let audio = WindowsAudioEndpoint::new().ok();
        if let Some(ref ep) = audio {
            if let Ok((v, m)) = ep.get_volume_and_mute() {
                state.master_volume = v;
                state.muted = m;
            }
        }

        let _desktop_hwnd = win_impl::create_desktop_layer_window(screen)?;

        let top_r = top_panel_rect(screen, &ui.theme.metrics);
        let dock_r = dock_rect(
            screen,
            &ui.theme.metrics,
            state.config.dock.pinned_apps.len(),
            true,
        );
        let drawer_r = drawer_rect(screen, &ui.theme.metrics);
        let menu_r = app_menu_rect(screen, &ui.theme.metrics);

        let top_hwnd = create_surface_window(
            w!("CanopyTopPanelWnd"),
            w!("Canopy Top Panel"),
            top_r,
            SurfaceKind::TopPanel,
            true,
        )?;
        let dock_hwnd = create_surface_window(
            w!("CanopyDockWnd"),
            w!("Canopy Dock"),
            dock_r,
            SurfaceKind::Dock,
            true,
        )?;
        let drawer_hwnd = create_surface_window(
            w!("CanopyDrawerWnd"),
            w!("Canopy Quick Drawer"),
            drawer_r,
            SurfaceKind::Drawer,
            false,
        )?;
        let menu_hwnd = create_surface_window(
            w!("CanopyAppMenuWnd"),
            w!("Canopy Menu"),
            menu_r,
            SurfaceKind::AppMenu,
            false,
        )?;

        let dark = ui.theme.is_dark();
        let _ = apply_window_backdrop(top_hwnd, BackdropStyle::Acrylic, dark, false);
        let _ = apply_window_backdrop(dock_hwnd, BackdropStyle::Acrylic, dark, true);
        let _ = apply_window_backdrop(drawer_hwnd, BackdropStyle::Acrylic, dark, false);
        let _ = apply_window_backdrop(menu_hwnd, BackdropStyle::Acrylic, dark, true);

        let app_bar = TopAppBar::register(top_hwnd, screen, config.top_panel_height);
        let hotkey_ids = register_shell_hotkeys(top_hwnd);

        let mut status_poller = SystemStatusPoller::new();
        state.quick_settings = status_poller.poll(&state.quick_settings);

        let app = Rc::new(RefCell::new(ShellApp {
            state,
            ui,
            komorebi,
            audio,
            status_poller,
            sys_status: poll_system_status(),
            screen,
            hybrid_guard,
            app_bar: Some(app_bar),
            top_hwnd,
            dock_hwnd,
            drawer_hwnd,
            menu_hwnd,
            top_renderer: D2DRenderer::new().map_err(|e| e.to_string())?,
            dock_renderer: D2DRenderer::new().map_err(|e| e.to_string())?,
            drawer_renderer: D2DRenderer::new().map_err(|e| e.to_string())?,
            menu_renderer: D2DRenderer::new().map_err(|e| e.to_string())?,
            hotkey_ids,
        }));

        APP_STATE.with(|cell| {
            *cell.borrow_mut() = Some(app.clone());
        });

        unsafe {
            SetTimer(top_hwnd, TIMER_TICK_ID, 120, None);
        }

        let mut msg = MSG::default();
        unsafe {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        app.borrow_mut().shutdown();
        APP_STATE.with(|cell| {
            *cell.borrow_mut() = None;
        });

        Ok(())
    }

    fn create_surface_window(
        class_name: PCWSTR,
        title: PCWSTR,
        rect: RectI,
        kind: SurfaceKind,
        show: bool,
    ) -> Result<HWND, String> {
        let wndproc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT = match kind {
            SurfaceKind::TopPanel => top_panel_wndproc,
            SurfaceKind::Dock => dock_wndproc,
            SurfaceKind::Drawer => drawer_wndproc,
            SurfaceKind::AppMenu => app_menu_wndproc,
        };

        unsafe {
            let hinstance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wndproc),
                hInstance: hinstance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let ex_style = match kind {
                SurfaceKind::AppMenu => WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                _ => WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            };

            let hwnd = CreateWindowExW(
                ex_style,
                class_name,
                title,
                WS_POPUP,
                rect.left,
                rect.top,
                rect.width().max(1),
                rect.height().max(1),
                None,
                None,
                hinstance,
                None,
            )
            .map_err(|e| e.to_string())?;

            if show {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            Ok(hwnd)
        }
    }

    fn track_mouse_leave(hwnd: HWND) {
        let mut tme = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        let _ = unsafe { TrackMouseEvent(&mut tme) };
    }

    fn lparam_xy(lparam: LPARAM) -> (f32, f32) {
        let x = (lparam.0 & 0xFFFF) as i16 as f32;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
        (x, y)
    }

    unsafe extern "system" fn top_panel_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_TIMER if wparam.0 == TIMER_TICK_ID => {
                with_app(|app| {
                    app.sync_komorebi();
                    app.sync_audio();
                    app.sync_quick_settings();
                    app.sys_status = poll_system_status();
                    app.update_dock_position();
                    app.invalidate_all();
                });
                LRESULT(0)
            }
            WM_HOTKEY => {
                if let Some(cmd) = command_for_hotkey(wparam.0 as i32) {
                    with_app(|app| app.dispatch(cmd));
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                track_mouse_leave(hwnd);
                let (x, y) = lparam_xy(lparam);
                with_app(|app| {
                    app.ui.top_panel.on_mouse_move(x, y);
                    let _ = InvalidateRect(hwnd, None, false);
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                with_app(|app| {
                    app.ui.top_panel.on_mouse_leave();
                    let _ = InvalidateRect(hwnd, None, false);
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = lparam_xy(lparam);
                with_app(|app| {
                    let rect = top_panel_rect(app.screen, &app.ui.theme.metrics);
                    let layout = app.ui.top_panel.compute_layout(
                        rect,
                        &app.state,
                        &app.sys_status,
                    );
                    if let Some(cmd) = app.ui.top_panel.on_click(&layout, x, y) {
                        app.dispatch(cmd);
                    }
                });
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                with_app(|app| {
                    let rect = top_panel_rect(app.screen, &app.ui.theme.metrics);
                    if app
                        .top_renderer
                        .ensure_target(hwnd, rect.width() as u32, rect.height() as u32)
                        .is_ok()
                    {
                        let layout = app.ui.top_panel.compute_layout(
                            rect,
                            &app.state,
                            &app.sys_status,
                        );
                        app.top_renderer.begin_draw(app.ui.theme.palette.panel_bg);
                        app.ui.top_panel.render(&app.top_renderer, &layout, &app.ui.theme);
                        let _ = app.top_renderer.end_draw();
                    }
                });
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe extern "system" fn dock_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_MOUSEMOVE => {
                track_mouse_leave(hwnd);
                let (x, y) = lparam_xy(lparam);
                with_app(|app| {
                    app.ui.dock.on_mouse_move(x, y);
                    let _ = InvalidateRect(hwnd, None, false);
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                with_app(|app| {
                    app.ui.dock.on_mouse_leave();
                    let _ = InvalidateRect(hwnd, None, false);
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = lparam_xy(lparam);
                with_app(|app| {
                    let layout = app.ui.dock.compute_layout(
                        app.screen,
                        &app.ui.theme.metrics,
                        &app.state,
                    );
                    if let Some(cmd) = app.ui.dock.on_click(&layout, x, y) {
                        app.dispatch(cmd);
                    }
                });
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                with_app(|app| {
                    let layout = app.ui.dock.compute_layout(
                        app.screen,
                        &app.ui.theme.metrics,
                        &app.state,
                    );
                    let w = layout.bounds.width().ceil().max(1.0) as u32;
                    let h = layout.bounds.height().ceil().max(1.0) as u32;
                    if app.dock_renderer.ensure_target(hwnd, w, h).is_ok() {
                        app.dock_renderer.begin_draw(app.ui.theme.palette.panel_bg);
                        app.ui.dock.render(&app.dock_renderer, &layout, &app.ui.theme);
                        let _ = app.dock_renderer.end_draw();
                    }
                });
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe extern "system" fn drawer_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_MOUSEMOVE => {
                let (x, y) = lparam_xy(lparam);
                with_app(|app| {
                    let rect = drawer_rect(app.screen, &app.ui.theme.metrics);
                    let layout = app.ui.drawer.compute_layout(rect, &app.state, &app.ui.theme);
                    if let Some(cmd) = app.ui.drawer.on_mouse_move(&layout, x, y) {
                        app.dispatch(cmd);
                    } else {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                with_app(|app| app.ui.drawer.on_mouse_up());
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = lparam_xy(lparam);
                with_app(|app| {
                    let rect = drawer_rect(app.screen, &app.ui.theme.metrics);
                    let layout = app.ui.drawer.compute_layout(rect, &app.state, &app.ui.theme);
                    let outcome = app.ui.drawer.on_mouse_down(
                        &layout,
                        x,
                        y,
                        &mut app.ui.theme,
                        &mut app.state.notifications,
                    );
                    if let Some(cmd) = outcome.command {
                        app.dispatch(cmd);
                    } else if outcome.theme_toggled {
                        let dark = app.ui.theme.is_dark();
                        let _ = apply_window_backdrop(app.top_hwnd, BackdropStyle::Acrylic, dark, false);
                        let _ = apply_window_backdrop(app.dock_hwnd, BackdropStyle::Acrylic, dark, true);
                        let _ = apply_window_backdrop(app.drawer_hwnd, BackdropStyle::Acrylic, dark, false);
                        let _ = apply_window_backdrop(app.menu_hwnd, BackdropStyle::Acrylic, dark, true);
                        app.invalidate_all();
                    } else {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                });
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                with_app(|app| {
                    let rect = drawer_rect(app.screen, &app.ui.theme.metrics);
                    if app
                        .drawer_renderer
                        .ensure_target(hwnd, rect.width() as u32, rect.height() as u32)
                        .is_ok()
                    {
                        let layout =
                            app.ui.drawer.compute_layout(rect, &app.state, &app.ui.theme);
                        app.drawer_renderer.begin_draw(app.ui.theme.palette.surface_dark);
                        app.ui.drawer.render(
                            &app.drawer_renderer,
                            &layout,
                            &app.ui.theme,
                        );
                        let _ = app.drawer_renderer.end_draw();
                    }
                });
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe extern "system" fn app_menu_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_MOUSEMOVE => {
                let (x, y) = lparam_xy(lparam);
                with_app(|app| {
                    app.ui.app_menu.on_mouse_move(x, y);
                    let _ = InvalidateRect(hwnd, None, false);
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = lparam_xy(lparam);
                with_app(|app| {
                    let rect = app_menu_rect(app.screen, &app.ui.theme.metrics);
                    let layout = app.ui.app_menu.compute_layout(rect);
                    if let Some(cmd) = app.ui.app_menu.on_click(&layout, x, y) {
                        app.dispatch(cmd);
                    }
                });
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u32;
                with_app(|app| match vk {
                    VK_ESCAPE => app.dispatch(ShellCommand::SetAppMenuOpen(false)),
                    VK_UP => {
                        app.ui.app_menu.move_selection(-1);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    VK_DOWN => {
                        app.ui.app_menu.move_selection(1);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    VK_RETURN => {
                        if let Some(cmd) = app.ui.app_menu.activate_selected() {
                            app.dispatch(cmd);
                        }
                    }
                    VK_BACK => {
                        app.ui.app_menu.pop_char();
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    _ => {}
                });
                LRESULT(0)
            }
            WM_CHAR => {
                if let Some(ch) = char::from_u32(wparam.0 as u32) {
                    if !ch.is_control() {
                        with_app(|app| {
                            app.ui.app_menu.push_char(ch);
                            let _ = InvalidateRect(hwnd, None, false);
                        });
                    }
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                with_app(|app| {
                    let rect = app_menu_rect(app.screen, &app.ui.theme.metrics);
                    if app
                        .menu_renderer
                        .ensure_target(hwnd, rect.width() as u32, rect.height() as u32)
                        .is_ok()
                    {
                        let layout = app.ui.app_menu.compute_layout(rect);
                        app.menu_renderer.begin_draw(app.ui.theme.palette.surface_dark);
                        app.ui.app_menu.render(&app.menu_renderer, &layout, &app.ui.theme);
                        let _ = app.menu_renderer.end_draw();
                    }
                });
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
