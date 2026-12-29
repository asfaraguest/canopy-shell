#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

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
    use canopy_shell::state::ShellMode;
    use canopy_shell::win32::{desktop_window, fall_back_to_explorer};

    if std::env::args().any(|a| a == "--restore") {
        desktop_window::force_restore();
        return;
    }
    canopy_shell::win32::enable_dpi_awareness();
    let cfg = load_runtime_config();
    let true_shell = cfg.mode == ShellMode::TrueShell;

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default_hook(info);
        if std::thread::current().name() == Some("main") {
            desktop_window::restore_if_stale();
            if true_shell {
                fall_back_to_explorer();
            }
        }
    }));

    if let Err(err) = win_main::run(cfg) {
        eprintln!("canopy-shell fatal error: {err}");
        if true_shell {
            fall_back_to_explorer();
        }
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
        ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    };
    use windows::Win32::UI::Shell::{ABN_FULLSCREENAPP, ABN_POSCHANGED};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW,
        PostQuitMessage, RegisterClassExW, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow,
        TranslateMessage, CS_HREDRAW, CS_VREDRAW, HWND_BOTTOM, HWND_TOPMOST, MSG, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE,
        WM_CAPTURECHANGED, WM_CHAR, WM_DESTROY, WM_DISPLAYCHANGE, WM_ERASEBKGND, WM_HOTKEY,
        WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SIZE, WM_TIMER,
        WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };

    use canopy_shell::hotkey::{
        command_for_hotkey, register_shell_hotkeys, unregister_shell_hotkeys,
    };
    use canopy_shell::komorebi::KomorebiClient;
    use canopy_shell::state::{AppConfig, RectI, ShellCommand, ShellRuntimeState};
    use canopy_shell::ui::app_menu::launch_with_shell_execute;
    use canopy_shell::ui::dock::DockVisibility;
    use canopy_shell::ui::drawer::WindowsAudioEndpoint;
    use canopy_shell::ui::renderer::D2DRenderer;
    use canopy_shell::ui::theme::{
        app_menu_rect, apply_window_backdrop, dock_rect, drawer_rect, top_panel_rect, BackdropStyle,
    };
    use canopy_shell::ui::top_panel::{poll_system_status, SystemStatus};
    use canopy_shell::ui::CanopyUi;
    use canopy_shell::win32::appbar::{TopAppBar, APPBAR_CALLBACK_MSG};
    use canopy_shell::win32::desktop_window::{win_impl, HybridShellGuard};
    use canopy_shell::win32::system_status::{handle_quick_settings_command, SystemStatusPoller};
    use canopy_shell::win32::{
        dpi_scale, format_windows_args, launch_shell_target, primary_monitor_rect, to_logical,
        to_physical, validate_no_nul,
    };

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

    /// Deferred Win32 side-effects executed after dropping the `RefCell` borrow,
    /// preventing `BorrowMutError` if Windows dispatches synchronous messages.
    enum PendingAction {
        ShowWindow(HWND, i32),
        SetForeground(HWND),
        SetWindowRect(HWND, RectI, bool),
        SetTopmostZOrder {
            top: HWND,
            dock: HWND,
            fullscreen_active: bool,
        },
        Invalidate(HWND),
        ApplyBackdrops {
            top: HWND,
            dock: HWND,
            drawer: HWND,
            menu: HWND,
            dark: bool,
        },
        LaunchApp {
            exec: String,
            args: Vec<String>,
            prefer_shell_execute: bool,
        },
        CaptureMouse(HWND),
        ReleaseMouse,
        PostQuit,
    }

    struct ShellApp {
        state: ShellRuntimeState,
        ui: CanopyUi,
        komorebi: KomorebiClient,
        audio: Option<WindowsAudioEndpoint>,
        status_poller: SystemStatusPoller,
        sys_status: SystemStatus,
        screen: RectI,
        last_relayout_screen: RectI,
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
            if let Some(audio) = &mut self.audio {
                if let Ok((vol, muted)) = audio.get_volume_and_mute() {
                    self.state.master_volume = vol;
                    self.state.muted = muted;
                }
            }
        }

        fn sync_quick_settings(&mut self) {
            self.state.quick_settings = self.status_poller.poll(&self.state.quick_settings);
        }

        fn queue_invalidate_all(&self, actions: &mut Vec<PendingAction>) {
            actions.push(PendingAction::Invalidate(self.top_hwnd));
            actions.push(PendingAction::Invalidate(self.dock_hwnd));
            if self.state.drawer_open {
                actions.push(PendingAction::Invalidate(self.drawer_hwnd));
            }
            if self.state.app_menu_open {
                actions.push(PendingAction::Invalidate(self.menu_hwnd));
            }
        }

        fn dispatch(&mut self, cmd: ShellCommand, actions: &mut Vec<PendingAction>) {
            if handle_quick_settings_command(
                &mut self.state.quick_settings,
                &cmd,
                Some(&self.status_poller),
            ) {
                self.queue_invalidate_all(actions);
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
                    self.set_drawer_open(!self.state.drawer_open, actions);
                }
                ShellCommand::SetDrawerOpen(open) => {
                    self.set_drawer_open(open, actions);
                }
                ShellCommand::ToggleAppMenu => {
                    self.set_app_menu_open(!self.state.app_menu_open, actions);
                }
                ShellCommand::SetAppMenuOpen(open) => {
                    self.set_app_menu_open(open, actions);
                }
                ShellCommand::LaunchApp { exec, args } => {
                    actions.push(PendingAction::LaunchApp {
                        exec,
                        args,
                        prefer_shell_execute: true,
                    });
                    self.set_app_menu_open(false, actions);
                }
                ShellCommand::OpenFileManager => {
                    actions.push(PendingAction::LaunchApp {
                        exec: self.state.config.file_manager_cmd.clone(),
                        args: Vec::new(),
                        prefer_shell_execute: false,
                    });
                }
                ShellCommand::OpenWindowsSettings => {
                    actions.push(PendingAction::LaunchApp {
                        exec: "ms-settings:".to_string(),
                        args: Vec::new(),
                        prefer_shell_execute: false,
                    });
                }
                ShellCommand::SetMasterVolume(vol) => {
                    let clamped = vol.clamp(0.0, 1.0);
                    self.state.master_volume = clamped;
                    if let Some(audio) = &mut self.audio {
                        let _ = audio.set_volume(clamped);
                    }
                }
                ShellCommand::ToggleMute => {
                    let next = !self.state.muted;
                    self.state.muted = next;
                    if let Some(audio) = &mut self.audio {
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
                    actions.push(PendingAction::PostQuit);
                }
            }
            self.queue_invalidate_all(actions);
        }

        fn set_drawer_open(&mut self, open: bool, actions: &mut Vec<PendingAction>) {
            self.state.drawer_open = open;
            if open {
                self.state.app_menu_open = false;
                self.sync_audio();
                actions.push(PendingAction::ShowWindow(self.menu_hwnd, SW_HIDE.0));
                actions.push(PendingAction::ShowWindow(
                    self.drawer_hwnd,
                    SW_SHOWNOACTIVATE.0,
                ));
            } else {
                actions.push(PendingAction::ShowWindow(self.drawer_hwnd, SW_HIDE.0));
            }
        }

        fn set_app_menu_open(&mut self, open: bool, actions: &mut Vec<PendingAction>) {
            self.state.app_menu_open = open;
            if open {
                self.state.drawer_open = false;
                self.ui.app_menu.rescan();
                self.ui.app_menu.clear_query();
                actions.push(PendingAction::ShowWindow(self.drawer_hwnd, SW_HIDE.0));
                actions.push(PendingAction::ShowWindow(self.menu_hwnd, SW_SHOW.0));
                actions.push(PendingAction::SetForeground(self.menu_hwnd));
            } else {
                actions.push(PendingAction::ShowWindow(self.menu_hwnd, SW_HIDE.0));
            }
        }

        fn compute_dock_action(&mut self, cursor: Option<(i32, i32)>) -> PendingAction {
            let vis = self.ui.dock.update_visibility(
                self.screen,
                &self.ui.theme.metrics,
                &self.state,
                cursor,
            );
            if vis != DockVisibility::Hidden {
                let actual = dock_rect(
                    self.screen,
                    &self.ui.theme.metrics,
                    self.state.config.dock.pinned_apps.len(),
                    true,
                );
                PendingAction::SetWindowRect(self.dock_hwnd, actual, true)
            } else {
                PendingAction::ShowWindow(self.dock_hwnd, SW_HIDE.0)
            }
        }

        fn relayout_for_display(&mut self, force: bool, actions: &mut Vec<PendingAction>) {
            let new_screen = primary_monitor_rect();
            if !force && new_screen == self.last_relayout_screen {
                return;
            }
            self.screen = new_screen;
            self.last_relayout_screen = new_screen;
            let top_r = if let Some(bar) = &mut self.app_bar {
                bar.update_pos(self.screen, self.state.config.top_panel_height)
            } else {
                top_panel_rect(self.screen, &self.ui.theme.metrics)
            };
            let drawer_r = drawer_rect(self.screen, &self.ui.theme.metrics);
            let menu_r = app_menu_rect(self.screen, &self.ui.theme.metrics);

            actions.push(PendingAction::SetWindowRect(self.top_hwnd, top_r, true));
            actions.push(PendingAction::SetWindowRect(
                self.drawer_hwnd,
                drawer_r,
                self.state.drawer_open,
            ));
            actions.push(PendingAction::SetWindowRect(
                self.menu_hwnd,
                menu_r,
                self.state.app_menu_open,
            ));
            self.queue_invalidate_all(actions);
        }

        fn shutdown(&mut self) {
            unregister_shell_hotkeys(self.top_hwnd, &self.hotkey_ids);
            self.hotkey_ids.clear();
            if let Some(mut bar) = self.app_bar.take() {
                bar.unregister();
            }
            self.status_poller.stop();
            self.komorebi.stop();
            self.hybrid_guard.restore();
        }
    }

    thread_local! {
        static APP_STATE: RefCell<Option<Rc<RefCell<ShellApp>>>> = const { RefCell::new(None) };
    }

    fn with_app_actions<F>(f: F)
    where
        F: FnOnce(&mut ShellApp, &mut Vec<PendingAction>),
    {
        let mut actions = Vec::new();
        APP_STATE.with(|cell| {
            let opt = cell.borrow();
            if let Some(rc) = opt.as_ref() {
                if let Ok(mut app) = rc.try_borrow_mut() {
                    f(&mut app, &mut actions);
                } else {
                    eprintln!("canopy-shell: warning: skipped re-entrant ShellApp borrow");
                }
            }
        });
        execute_actions(actions);
    }

    fn execute_actions(actions: Vec<PendingAction>) {
        use windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD;

        for action in actions {
            match action {
                PendingAction::ShowWindow(hwnd, cmd) => unsafe {
                    let _ = ShowWindow(hwnd, SHOW_WINDOW_CMD(cmd));
                },
                PendingAction::SetForeground(hwnd) => unsafe {
                    let _ = SetForegroundWindow(hwnd);
                },
                PendingAction::SetWindowRect(hwnd, rect, show) => unsafe {
                    let flags = if show {
                        SWP_NOACTIVATE | SWP_SHOWWINDOW
                    } else {
                        SWP_NOACTIVATE
                    };
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        to_physical(rect.left),
                        to_physical(rect.top),
                        to_physical(rect.width()).max(1),
                        to_physical(rect.height()).max(1),
                        flags,
                    );
                },
                PendingAction::SetTopmostZOrder {
                    top,
                    dock,
                    fullscreen_active,
                } => unsafe {
                    let z = if fullscreen_active {
                        HWND_BOTTOM
                    } else {
                        HWND_TOPMOST
                    };
                    let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
                    let _ = SetWindowPos(top, z, 0, 0, 0, 0, flags);
                    let _ = SetWindowPos(dock, z, 0, 0, 0, 0, flags);
                },
                PendingAction::Invalidate(hwnd) => unsafe {
                    let _ = InvalidateRect(hwnd, None, false);
                },
                PendingAction::ApplyBackdrops {
                    top,
                    dock,
                    drawer,
                    menu,
                    dark,
                } => {
                    let _ = apply_window_backdrop(top, BackdropStyle::Acrylic, dark, false);
                    let _ = apply_window_backdrop(dock, BackdropStyle::Acrylic, dark, true);
                    let _ = apply_window_backdrop(drawer, BackdropStyle::Acrylic, dark, false);
                    let _ = apply_window_backdrop(menu, BackdropStyle::Acrylic, dark, true);
                }
                PendingAction::LaunchApp {
                    exec,
                    args,
                    prefer_shell_execute,
                } => {
                    if prefer_shell_execute {
                        if let (Ok(()), Ok(formatted)) =
                            (validate_no_nul(&exec, "exec"), format_windows_args(&args))
                        {
                            if launch_with_shell_execute(&exec, &formatted).is_err() {
                                let _ = launch_shell_target(&exec, &args);
                            }
                        }
                    } else {
                        let _ = launch_shell_target(&exec, &args);
                    }
                }
                PendingAction::CaptureMouse(hwnd) => unsafe {
                    let _ = SetCapture(hwnd);
                },
                PendingAction::ReleaseMouse => unsafe {
                    let _ = ReleaseCapture();
                },
                PendingAction::PostQuit => unsafe {
                    PostQuitMessage(0);
                },
            }
        }
    }

    pub fn run(config: AppConfig) -> Result<(), String> {
        let screen = primary_monitor_rect();
        let hybrid_guard = HybridShellGuard::enter(config.mode);

        let komorebi = KomorebiClient::new(config.komorebi_pipe_name.clone(), None);
        komorebi.start();

        let mut state = ShellRuntimeState::new(config.clone());

        let ui = CanopyUi::new(&config);
        let mut audio = WindowsAudioEndpoint::new().ok();
        if let Some(ref mut ep) = audio {
            if let Ok((v, m)) = ep.get_volume_and_mute() {
                state.master_volume = v;
                state.muted = m;
            }
        }

        let _desktop_hwnd = win_impl::create_desktop_layer_window(RectI::new(
            0,
            0,
            to_physical(screen.right),
            to_physical(screen.bottom),
        ))?;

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

        let status_poller = SystemStatusPoller::new();
        state.quick_settings = status_poller.poll(&state.quick_settings);

        let app = Rc::new(RefCell::new(ShellApp {
            state,
            ui,
            komorebi,
            audio,
            status_poller,
            sys_status: poll_system_status(),
            screen,
            last_relayout_screen: screen,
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

        if let Ok(mut guard) = app.try_borrow_mut() {
            guard.shutdown();
        }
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
                to_physical(rect.left),
                to_physical(rect.top),
                to_physical(rect.width()).max(1),
                to_physical(rect.height()).max(1),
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
        (x / dpi_scale(), y / dpi_scale())
    }

    unsafe extern "system" fn top_panel_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_TIMER if wparam.0 == TIMER_TICK_ID => {
                let mut pt = POINT::default();
                let cursor = if GetCursorPos(&mut pt).is_ok() {
                    Some((to_logical(pt.x), to_logical(pt.y)))
                } else {
                    None
                };
                with_app_actions(|app, actions| {
                    let before = (
                        app.state.komorebi.clone(),
                        app.state.master_volume,
                        app.state.muted,
                        app.state.quick_settings.clone(),
                        app.sys_status.clone(),
                    );
                    app.sync_komorebi();
                    app.sync_audio();
                    app.sync_quick_settings();
                    app.sys_status = poll_system_status();
                    actions.push(app.compute_dock_action(cursor));
                    let after = (
                        app.state.komorebi.clone(),
                        app.state.master_volume,
                        app.state.muted,
                        app.state.quick_settings.clone(),
                        app.sys_status.clone(),
                    );
                    if before != after {
                        app.queue_invalidate_all(actions);
                    }
                });
                LRESULT(0)
            }
            APPBAR_CALLBACK_MSG => {
                let code = wparam.0 as u32;
                if code == ABN_POSCHANGED {
                    with_app_actions(|app, actions| {
                        app.relayout_for_display(true, actions);
                    });
                } else if code == ABN_FULLSCREENAPP {
                    let fullscreen_active = lparam.0 != 0;
                    with_app_actions(|app, actions| {
                        actions.push(PendingAction::SetTopmostZOrder {
                            top: app.top_hwnd,
                            dock: app.dock_hwnd,
                            fullscreen_active,
                        });
                    });
                }
                LRESULT(0)
            }
            WM_DISPLAYCHANGE | WM_SIZE => {
                with_app_actions(|app, actions| {
                    app.relayout_for_display(false, actions);
                });
                LRESULT(0)
            }
            WM_HOTKEY => {
                if let Some(cmd) = command_for_hotkey(wparam.0 as i32) {
                    with_app_actions(|app, actions| app.dispatch(cmd, actions));
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                track_mouse_leave(hwnd);
                let (x, y) = lparam_xy(lparam);
                with_app_actions(|app, actions| {
                    app.ui.top_panel.on_mouse_move(x, y);
                    actions.push(PendingAction::Invalidate(hwnd));
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                with_app_actions(|app, actions| {
                    app.ui.top_panel.on_mouse_leave();
                    actions.push(PendingAction::Invalidate(hwnd));
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = lparam_xy(lparam);
                with_app_actions(|app, actions| {
                    let rect = top_panel_rect(app.screen, &app.ui.theme.metrics);
                    let layout = app
                        .ui
                        .top_panel
                        .compute_layout(rect, &app.state, &app.sys_status);
                    if let Some(cmd) = app.ui.top_panel.on_click(&layout, x, y) {
                        app.dispatch(cmd, actions);
                    }
                });
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                with_app_actions(|app, _actions| {
                    let rect = top_panel_rect(app.screen, &app.ui.theme.metrics);
                    if app
                        .top_renderer
                        .ensure_target(hwnd, rect.width() as u32, rect.height() as u32)
                        .is_ok()
                    {
                        let layout =
                            app.ui
                                .top_panel
                                .compute_layout(rect, &app.state, &app.sys_status);
                        app.top_renderer.begin_draw(app.ui.theme.palette.panel_bg);
                        app.ui
                            .top_panel
                            .render(&app.top_renderer, &layout, &app.ui.theme);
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
                with_app_actions(|app, actions| {
                    app.ui.dock.on_mouse_move(x, y);
                    actions.push(PendingAction::Invalidate(hwnd));
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                with_app_actions(|app, actions| {
                    app.ui.dock.on_mouse_leave();
                    actions.push(PendingAction::Invalidate(hwnd));
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = lparam_xy(lparam);
                with_app_actions(|app, actions| {
                    let layout =
                        app.ui
                            .dock
                            .compute_layout(app.screen, &app.ui.theme.metrics, &app.state);
                    if let Some(cmd) = app.ui.dock.on_click(&layout, x, y) {
                        app.dispatch(cmd, actions);
                    }
                });
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                with_app_actions(|app, _actions| {
                    let layout =
                        app.ui
                            .dock
                            .compute_layout(app.screen, &app.ui.theme.metrics, &app.state);
                    let w = layout.bounds.width().ceil().max(1.0) as u32;
                    let h = layout.bounds.height().ceil().max(1.0) as u32;
                    if app.dock_renderer.ensure_target(hwnd, w, h).is_ok() {
                        app.dock_renderer.begin_draw(app.ui.theme.palette.panel_bg);
                        app.ui
                            .dock
                            .render(&app.dock_renderer, &layout, &app.ui.theme);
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
                with_app_actions(|app, actions| {
                    let rect = drawer_rect(app.screen, &app.ui.theme.metrics);
                    let layout = app
                        .ui
                        .drawer
                        .compute_layout(rect, &app.state, &app.ui.theme);
                    if let Some(cmd) = app.ui.drawer.on_mouse_move(&layout, x, y) {
                        app.dispatch(cmd, actions);
                    } else {
                        actions.push(PendingAction::Invalidate(hwnd));
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                with_app_actions(|app, actions| {
                    app.ui.drawer.on_mouse_up();
                    actions.push(PendingAction::ReleaseMouse);
                });
                LRESULT(0)
            }
            WM_CAPTURECHANGED => {
                with_app_actions(|app, _actions| {
                    app.ui.drawer.on_mouse_up();
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = lparam_xy(lparam);
                with_app_actions(|app, actions| {
                    let rect = drawer_rect(app.screen, &app.ui.theme.metrics);
                    let layout = app
                        .ui
                        .drawer
                        .compute_layout(rect, &app.state, &app.ui.theme);
                    let outcome = app.ui.drawer.on_mouse_down(
                        &layout,
                        x,
                        y,
                        &mut app.ui.theme,
                        &mut app.state.notifications,
                    );
                    if app.ui.drawer.dragging_volume || app.ui.drawer.dragging_brightness {
                        actions.push(PendingAction::CaptureMouse(hwnd));
                    }
                    if let Some(cmd) = outcome.command {
                        app.dispatch(cmd, actions);
                    } else if outcome.theme_toggled {
                        actions.push(PendingAction::ApplyBackdrops {
                            top: app.top_hwnd,
                            dock: app.dock_hwnd,
                            drawer: app.drawer_hwnd,
                            menu: app.menu_hwnd,
                            dark: app.ui.theme.is_dark(),
                        });
                        app.queue_invalidate_all(actions);
                    } else {
                        actions.push(PendingAction::Invalidate(hwnd));
                    }
                });
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                with_app_actions(|app, _actions| {
                    let rect = drawer_rect(app.screen, &app.ui.theme.metrics);
                    if app
                        .drawer_renderer
                        .ensure_target(hwnd, rect.width() as u32, rect.height() as u32)
                        .is_ok()
                    {
                        let layout = app
                            .ui
                            .drawer
                            .compute_layout(rect, &app.state, &app.ui.theme);
                        app.drawer_renderer
                            .begin_draw(app.ui.theme.palette.surface_dark);
                        app.ui
                            .drawer
                            .render(&app.drawer_renderer, &layout, &app.ui.theme);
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
                with_app_actions(|app, actions| {
                    app.ui.app_menu.on_mouse_move(x, y);
                    actions.push(PendingAction::Invalidate(hwnd));
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = lparam_xy(lparam);
                with_app_actions(|app, actions| {
                    let rect = app_menu_rect(app.screen, &app.ui.theme.metrics);
                    let layout = app.ui.app_menu.compute_layout(rect);
                    if let Some(cmd) = app.ui.app_menu.on_click(&layout, x, y) {
                        app.dispatch(cmd, actions);
                    }
                });
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u32;
                with_app_actions(|app, actions| match vk {
                    VK_ESCAPE => app.dispatch(ShellCommand::SetAppMenuOpen(false), actions),
                    VK_UP => {
                        app.ui.app_menu.move_selection(-1);
                        actions.push(PendingAction::Invalidate(hwnd));
                    }
                    VK_DOWN => {
                        app.ui.app_menu.move_selection(1);
                        actions.push(PendingAction::Invalidate(hwnd));
                    }
                    VK_RETURN => {
                        if let Some(cmd) = app.ui.app_menu.activate_selected() {
                            app.dispatch(cmd, actions);
                        }
                    }
                    VK_BACK => {
                        app.ui.app_menu.pop_char();
                        actions.push(PendingAction::Invalidate(hwnd));
                    }
                    _ => {}
                });
                LRESULT(0)
            }
            WM_CHAR => {
                if let Some(ch) = char::from_u32(wparam.0 as u32) {
                    if !ch.is_control() {
                        with_app_actions(|app, actions| {
                            app.ui.app_menu.push_char(ch);
                            actions.push(PendingAction::Invalidate(hwnd));
                        });
                    }
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                with_app_actions(|app, _actions| {
                    let rect = app_menu_rect(app.screen, &app.ui.theme.metrics);
                    if app
                        .menu_renderer
                        .ensure_target(hwnd, rect.width() as u32, rect.height() as u32)
                        .is_ok()
                    {
                        let layout = app.ui.app_menu.compute_layout(rect);
                        app.menu_renderer
                            .begin_draw(app.ui.theme.palette.surface_dark);
                        app.ui
                            .app_menu
                            .render(&app.menu_renderer, &layout, &app.ui.theme);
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
