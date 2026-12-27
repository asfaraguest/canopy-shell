pub mod app_menu;
pub mod dock;
pub mod drawer;
pub mod renderer;
pub mod theme;
pub mod top_panel;

use crate::state::AppConfig;
use app_menu::AppMenu;
use dock::BottomDock;
use drawer::DrawerPanel;
use theme::{CanopyTheme, LayoutMetrics};
use top_panel::TopPanel;

/// Unified container for all Canopy Shell UI surfaces and theme state.
#[derive(Debug)]
pub struct CanopyUi {
    pub theme: CanopyTheme,
    pub top_panel: TopPanel,
    pub dock: BottomDock,
    pub drawer: DrawerPanel,
    pub app_menu: AppMenu,
}

impl CanopyUi {
    pub fn new(config: &AppConfig) -> Self {
        let theme = CanopyTheme {
            metrics: LayoutMetrics {
                top_panel_height: config.top_panel_height,
                dock_height: config.dock.height,
                drawer_width: config.drawer_width,
                ..LayoutMetrics::default()
            },
            ..CanopyTheme::default()
        };

        Self {
            theme,
            top_panel: TopPanel::new(),
            dock: BottomDock::new(&config.dock),
            drawer: DrawerPanel::new(),
            app_menu: AppMenu::new(),
        }
    }
}
