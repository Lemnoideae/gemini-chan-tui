//! `StatusNotifierItem` tray backed by `ksni`; a missing session bus is not fatal.

use std::path::{Path, PathBuf};

use calloop::channel::Sender;
use ksni::blocking::TrayMethods;
use ksni::menu::{CheckmarkItem, RadioGroup, RadioItem, StandardItem, SubMenu};
use serde_json::Value;

use crate::menu::{MenuItem, MenuKind};
use crate::tray_icon;

const TITLE: &str = "Gemini-chan";

/// A user action on the tray.
#[derive(Debug, Clone, PartialEq)]
pub enum TrayEvent {
    /// Left click.
    Activate,
    /// Middle click.
    SecondaryActivate,
    /// A menu entry; the value is a bridge command.
    Command(Value),
}

/// The exported tray item.
pub struct Tray {
    menu: Vec<MenuItem>,
    icons: Vec<ksni::Icon>,
    tooltip: String,
    events: Sender<TrayEvent>,
}

impl Tray {
    /// A tray with no menu or icon yet.
    #[must_use]
    pub const fn new(events: Sender<TrayEvent>) -> Self {
        Self {
            menu: Vec::new(),
            icons: Vec::new(),
            tooltip: String::new(),
            events,
        }
    }

    /// Replace the published content.
    pub fn set(&mut self, menu: Vec<MenuItem>, icons: Vec<ksni::Icon>, tooltip: String) {
        self.menu = menu;
        self.icons = icons;
        self.tooltip = tooltip;
    }

    fn send(&self, event: TrayEvent) {
        // The receiver is gone only while shutting down.
        let _ = self.events.send(event);
    }

    fn command(&self, command: Option<&Value>) {
        if let Some(command) = command {
            self.send(TrayEvent::Command(command.clone()));
        }
    }
}

/// Underscores mark mnemonics in `dbusmenu` labels.
fn label(item: &MenuItem) -> String {
    item.label.replace('_', "__")
}

/// Convert a menu flattened to one submenu level; consecutive radio items form a group.
#[must_use]
pub fn compile_menu(items: &[MenuItem]) -> Vec<ksni::MenuItem<Tray>> {
    compile(items, true)
}

fn compile(items: &[MenuItem], nest: bool) -> Vec<ksni::MenuItem<Tray>> {
    let mut result = Vec::new();
    let mut rest = items;
    while let Some((item, tail)) = rest.split_first() {
        let command = item.command.clone();
        match item.kind {
            MenuKind::Separator => result.push(ksni::MenuItem::Separator),
            MenuKind::Submenu => result.push(
                SubMenu {
                    label: label(item),
                    enabled: nest,
                    submenu: if nest {
                        compile(&item.children, false)
                    } else {
                        Vec::new()
                    },
                    ..Default::default()
                }
                .into(),
            ),
            MenuKind::Normal => result.push(
                StandardItem {
                    label: label(item),
                    activate: Box::new(move |tray: &mut Tray| tray.command(command.as_ref())),
                    ..Default::default()
                }
                .into(),
            ),
            MenuKind::Check => result.push(
                CheckmarkItem {
                    label: label(item),
                    checked: item.checked,
                    activate: Box::new(move |tray: &mut Tray| tray.command(command.as_ref())),
                    ..Default::default()
                }
                .into(),
            ),
            MenuKind::Radio => {
                let length = rest
                    .iter()
                    .take_while(|item| item.kind == MenuKind::Radio)
                    .count();
                let (group, after) = rest.split_at(length);
                let commands: Vec<_> = group.iter().map(|item| item.command.clone()).collect();
                result.push(
                    RadioGroup {
                        // Out of range means nothing is selected.
                        selected: group
                            .iter()
                            .position(|item| item.checked)
                            .unwrap_or(usize::MAX),
                        options: group
                            .iter()
                            .map(|item| RadioItem {
                                label: label(item),
                                ..Default::default()
                            })
                            .collect(),
                        select: Box::new(move |tray: &mut Tray, choice| {
                            tray.command(commands.get(choice).and_then(Option::as_ref));
                        }),
                    }
                    .into(),
                );
                rest = after;
                continue;
            }
        }
        rest = tail;
    }
    result
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "gemini-chan-overlay".to_owned()
    }
    fn title(&self) -> String {
        TITLE.to_owned()
    }
    fn icon_name(&self) -> String {
        tray_icon::icon_name(&self.icons).to_owned()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icons.clone()
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            icon_name: tray_icon::icon_name(&self.icons).to_owned(),
            icon_pixmap: self.icons.clone(),
            title: TITLE.to_owned(),
            description: self.tooltip.clone(),
        }
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        compile_menu(&self.menu)
    }
    fn activate(&mut self, _x: i32, _y: i32) {
        self.send(TrayEvent::Activate);
    }
    fn secondary_activate(&mut self, _x: i32, _y: i32) {
        self.send(TrayEvent::SecondaryActivate);
    }
}

#[derive(PartialEq)]
struct Published {
    menu: Vec<MenuItem>,
    logo: Option<PathBuf>,
    tooltip: String,
}

/// Owner of the tray service, or a no-op without one.
pub struct TrayHandle {
    handle: Option<ksni::blocking::Handle<Tray>>,
    published: Option<Published>,
    icons: Vec<ksni::Icon>,
}

impl TrayHandle {
    /// A handle that publishes nothing.
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            handle: None,
            published: None,
            icons: Vec::new(),
        }
    }

    /// Start the tray service. A watcher that appears later is picked up then.
    #[must_use]
    pub fn spawn(events: Sender<TrayEvent>) -> Self {
        match Tray::new(events).assume_sni_available(true).spawn() {
            Ok(handle) => Self {
                handle: Some(handle),
                ..Self::disabled()
            },
            Err(error) => {
                eprintln!("tray unavailable: {error}");
                Self::disabled()
            }
        }
    }

    /// Whether a tray service is running.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.handle.is_some()
    }

    /// Publish changed content; returns whether anything differed from the last call.
    pub fn sync(&mut self, menu: &[MenuItem], logo: Option<&Path>, tooltip: &str) -> bool {
        let next = Published {
            menu: menu.to_vec(),
            logo: logo.map(Path::to_owned),
            tooltip: tooltip.to_owned(),
        };
        if self.published.as_ref() == Some(&next) {
            return false;
        }
        if self
            .published
            .as_ref()
            .is_none_or(|old| old.logo != next.logo)
        {
            self.icons = tray_icon::load(logo);
        }
        if let Some(handle) = &self.handle {
            let (menu, icons, tooltip) =
                (next.menu.clone(), self.icons.clone(), next.tooltip.clone());
            handle.update(move |tray| tray.set(menu, icons, tooltip));
        }
        self.published = Some(next);
        true
    }

    /// Ask the service to stop without waiting for the bus.
    pub fn shutdown(&mut self) {
        if let Some(handle) = self.handle.take() {
            // Waiting could block on a hung bus; the daemon drops our name on disconnect.
            drop(handle.shutdown());
        }
    }
}
