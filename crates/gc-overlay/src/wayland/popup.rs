//! Context menu as a stack of `xdg_popup`s, plus seat and pointer plumbing.
//!
//! No buffer is attached to a popup or to the catcher before its first
//! configure, which SCTK acknowledges before calling the handlers.

use std::error::Error;
use std::io;

use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::error::GlobalError;
use smithay_client_toolkit::globals::{GlobalData, ProvidesBoundGlobal};
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind, PointerHandler};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerSurface,
};
use smithay_client_toolkit::shell::xdg::popup::{Popup, PopupConfigure, PopupHandler};
use smithay_client_toolkit::shell::xdg::{XdgPositioner, XdgShell};
use smithay_client_toolkit::shm::slot::SlotPool;
use wayland_client::backend::ObjectId;
use wayland_client::globals::GlobalList;
use wayland_client::protocol::{wl_keyboard, wl_pointer, wl_seat, wl_surface};
use wayland_client::{Connection, Proxy, QueueHandle, WEnum};
use wayland_protocols::wp::viewporter::client::wp_viewport;
use wayland_protocols::xdg::shell::client::xdg_positioner::{
    Anchor as PopupAnchor, ConstraintAdjustment, Gravity,
};
use wayland_protocols::xdg::shell::client::xdg_wm_base;

use super::{LayerWindow, NoEvents, State, WaylandClient, choose_shm_format, copy_pixels};
use crate::cli::MenuMode;
use crate::menu::MenuItem;
use crate::menu_ui::{self, Change, FocusTracker, Layout, MenuState};
use crate::text::TextRenderer;
use std::{cell::RefCell, rc::Rc};

/// evdev `KEY_ESC`; `wl_keyboard.key` carries evdev codes, so no keymap is needed.
const KEY_ESC: u32 = 1;
const BTN_LEFT: u32 = 0x110;

/// Input and menu activity for the event loop, in arrival order.
#[derive(Debug, Clone, PartialEq)]
pub enum UiEvent {
    /// Pointer activity on one of the overlay windows.
    Pointer {
        /// Surface of the window, comparable with [`LayerWindow::id`].
        window: ObjectId,
        /// Surface-local logical position.
        at: (f64, f64),
        /// What happened.
        kind: PointerKind,
    },
    /// A requested frame callback fired.
    Frame(ObjectId),
    /// A menu entry was chosen; the value is a bridge command.
    Menu(serde_json::Value),
}

/// Pointer event payload.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PointerKind {
    /// The pointer entered.
    Enter,
    /// The pointer left.
    Leave,
    /// The pointer moved.
    Motion,
    /// A button went down.
    Press {
        /// evdev button code.
        button: u32,
        /// Serial usable for a popup grab.
        serial: u32,
    },
    /// A button went up.
    Release {
        /// evdev button code.
        button: u32,
    },
    /// Vertical scrolling.
    Scroll {
        /// Wheel distance in units of 1/120 notch.
        value120: i32,
        /// Continuous distance in logical pixels.
        distance: f64,
    },
}

/// `xdg_wm_base` alone: SCTK's `XdgShell` would also bind toplevel decoration globals.
pub(super) struct WmBase(xdg_wm_base::XdgWmBase);

impl WmBase {
    pub(super) fn bind(globals: &GlobalList, qh: &QueueHandle<State>) -> Option<Self> {
        globals
            .bind(qh, 1..=XdgShell::API_VERSION_MAX, GlobalData)
            .ok()
            .map(Self)
    }
}

impl ProvidesBoundGlobal<xdg_wm_base::XdgWmBase, 5> for WmBase {
    fn bound_global(&self) -> Result<xdg_wm_base::XdgWmBase, GlobalError> {
        Ok(self.0.clone())
    }
}

impl ProvidesBoundGlobal<xdg_wm_base::XdgWmBase, { XdgShell::API_VERSION_MAX }> for WmBase {
    fn bound_global(&self) -> Result<xdg_wm_base::XdgWmBase, GlobalError> {
        Ok(self.0.clone())
    }
}

/// Full-screen transparent surface that parents the menu and catches outside clicks.
struct Catcher {
    layer: LayerSurface,
    viewport: wp_viewport::WpViewport,
    pool: SlotPool,
    mapped: bool,
}

impl Drop for Catcher {
    fn drop(&mut self) {
        self.viewport.destroy();
    }
}

struct PopupLevel {
    popup: Popup,
    viewport: wp_viewport::WpViewport,
    pool: SlotPool,
    layout: Layout,
}

impl Drop for PopupLevel {
    fn drop(&mut self) {
        self.viewport.destroy();
    }
}

/// Where the menu was opened from.
struct Origin {
    layer: LayerSurface,
    at: (i32, i32),
    anchor_top: bool,
    anchor_right: bool,
    margins: (i32, i32),
    size: (i32, i32),
}

pub(super) struct Menu {
    state: MenuState,
    /// Root first; destroyed from the end so children go before parents.
    popups: Vec<PopupLevel>,
    catcher: Option<Catcher>,
    origin: Origin,
    scale120: u32,
    grab: Option<u32>,
    focus: FocusTracker,
}

impl Drop for Menu {
    fn drop(&mut self) {
        while self.popups.pop().is_some() {}
        // The root popup's parent goes last.
        self.catcher = None;
    }
}

impl State {
    pub(super) fn close_menu(&mut self) {
        let Some(menu) = self.menu.take() else {
            return;
        };
        if menu.catcher.is_none() {
            menu.origin
                .layer
                .set_keyboard_interactivity(KeyboardInteractivity::None);
            menu.origin.layer.commit();
        }
    }

    /// Close the menu if it belongs to a window that is going away.
    pub(super) fn close_menu_of(&mut self, window: &ObjectId) {
        if self
            .menu
            .as_ref()
            .is_some_and(|menu| menu.origin.layer.wl_surface().id() == *window)
        {
            self.close_menu();
        }
    }

    pub(super) fn menu_after_dispatch(&mut self) {
        if self.menu.as_ref().is_some_and(|menu| menu.focus.lost()) {
            self.close_menu();
        }
    }

    fn menu_level(&self, surface: &wl_surface::WlSurface) -> Option<usize> {
        self.menu
            .as_ref()?
            .popups
            .iter()
            .position(|level| level.popup.wl_surface() == surface)
    }

    fn is_catcher(&self, surface: &wl_surface::WlSurface) -> bool {
        self.menu
            .as_ref()
            .and_then(|menu| menu.catcher.as_ref())
            .is_some_and(|catcher| catcher.layer.wl_surface() == surface)
    }

    fn open_menu(
        &mut self,
        qh: &QueueHandle<Self>,
        window: &LayerWindow,
        items: Vec<MenuItem>,
        at: (i32, i32),
        serial: Option<u32>,
        mode: MenuMode,
    ) -> Result<(), Box<dyn Error>> {
        self.close_menu();
        if self.wm_base.is_none() {
            return Err(io::Error::other("compositor has no xdg_wm_base").into());
        }
        let geometry = &window.geometry;
        let origin = Origin {
            layer: window.surface.clone(),
            at,
            anchor_top: geometry.anchor.top,
            anchor_right: geometry.anchor.right,
            margins: geometry.margins,
            size: geometry.size,
        };
        let id = window.id();
        let catcher = if mode == MenuMode::Catcher {
            let surface = self.compositor.create_surface(qh);
            let viewport = self.viewporter.get_viewport(&surface, qh, NoEvents);
            // Same output as the window, so the catcher shares its coordinates.
            let entered = self.tracking.entered(&id).first().cloned().or_else(|| {
                window
                    .bound_output()
                    .and_then(|name| self.find_output(name))
            });
            let layer = self.layer_shell.create_layer_surface(
                qh,
                surface,
                Layer::Overlay,
                Some("gemini-chan-overlay-catcher"),
                entered.as_ref(),
            );
            // Exclusive zone 0 like the overlay windows, so both share the usable area.
            layer.set_anchor(Anchor::all());
            layer.set_size(0, 0);
            layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
            layer.commit();
            Some(Catcher {
                layer,
                viewport,
                pool: SlotPool::new(64, &self.shm)?,
                mapped: false,
            })
        } else {
            origin
                .layer
                .set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
            origin.layer.commit();
            None
        };
        let grab = serial.filter(|_| mode == MenuMode::FocusGrab);
        self.menu = Some(Menu {
            state: MenuState::new(items),
            popups: Vec::new(),
            catcher,
            origin,
            scale120: self.tracking.scale120(&id),
            grab,
            focus: FocusTracker::default(),
        });
        if mode == MenuMode::FocusGrab {
            let at = (at.0, at.1, 1, 1);
            self.open_popup(qh, at)?;
        }
        Ok(())
    }

    /// Create the popup for the newest level of the menu state.
    fn open_popup(
        &mut self,
        qh: &QueueHandle<Self>,
        anchor: (i32, i32, i32, i32),
    ) -> Result<(), Box<dyn Error>> {
        let wm_base = self.wm_base.as_ref().ok_or("missing xdg_wm_base")?;
        let menu = self.menu.as_mut().ok_or("no menu")?;
        let level = menu.popups.len();
        let text = match &self.menu_text {
            Some(text) => text,
            None => self
                .menu_text
                .insert(Rc::new(RefCell::new(TextRenderer::new()?))),
        };
        let layout = Layout::new(menu.state.items(level), |label| {
            menu_ui::measure(&mut text.borrow_mut(), label)
        });
        let leftward = menu.state.levels().get(level).is_some_and(|l| l.leftward);
        let placement = menu_ui::placement(level > 0, leftward);
        let positioner = XdgPositioner::new(wm_base)?;
        positioner.set_size(layout.width, layout.height);
        positioner.set_anchor_rect(anchor.0, anchor.1, anchor.2, anchor.3);
        positioner.set_anchor(if placement.anchor_right {
            PopupAnchor::TopRight
        } else {
            PopupAnchor::TopLeft
        });
        positioner.set_gravity(if placement.gravity_left {
            Gravity::BottomLeft
        } else {
            Gravity::BottomRight
        });
        positioner.set_constraint_adjustment(
            ConstraintAdjustment::FlipX
                | ConstraintAdjustment::FlipY
                | ConstraintAdjustment::SlideX
                | ConstraintAdjustment::SlideY,
        );
        let surface = self.compositor.create_surface(qh);
        let viewport = self.viewporter.get_viewport(&surface, qh, NoEvents);
        let parent = level
            .checked_sub(1)
            .and_then(|i| menu.popups.get(i))
            .map(|open| open.popup.xdg_surface().clone());
        let popup = Popup::from_surface(parent.as_ref(), &positioner, qh, surface, wm_base)?;
        if level == 0 {
            menu.catcher
                .as_ref()
                .map_or(&menu.origin.layer, |catcher| &catcher.layer)
                .get_popup(popup.xdg_popup());
        }
        if let (Some(seat), Some(serial)) = (&self.seat, menu.grab) {
            popup.xdg_popup().grab(seat, serial);
        }
        popup.wl_surface().commit();
        menu.popups.push(PopupLevel {
            popup,
            viewport,
            pool: SlotPool::new(4096, &self.shm)?,
            layout,
        });
        Ok(())
    }

    fn draw_menu(&mut self, level: usize) -> Result<(), Box<dyn Error>> {
        let (format, order) =
            choose_shm_format(self.shm.formats()).ok_or("unsupported wl_shm format")?;
        let Some(menu) = self.menu.as_mut() else {
            return Ok(());
        };
        if !menu.state.can_draw(level) {
            return Ok(());
        }
        let (Some(open), Some(text)) = (menu.popups.get_mut(level), self.menu_text.as_ref()) else {
            return Ok(());
        };
        let scale = f32::from(u16::try_from(menu.scale120)?) / 120.0;
        let hover = menu.state.levels().get(level).and_then(|l| l.hover);
        let pixmap = menu_ui::paint(
            &mut text.borrow_mut(),
            menu.state.items(level),
            &open.layout,
            hover,
            scale,
        )
        .ok_or("menu allocation failed")?;
        let width = i32::try_from(pixmap.width())?;
        let height = i32::try_from(pixmap.height())?;
        let (buffer, canvas) = open.pool.create_buffer(width, height, width * 4, format)?;
        copy_pixels(pixmap.data(), canvas, order)?;
        let surface = open.popup.wl_surface();
        buffer.attach_to(surface)?;
        surface.damage_buffer(0, 0, width, height);
        open.viewport
            .set_destination(open.layout.width, open.layout.height);
        surface.commit();
        Ok(())
    }

    fn apply_changes(&mut self, qh: &QueueHandle<Self>, level: usize, changes: Vec<Change>) {
        for change in changes {
            let result = match change {
                Change::Redraw(level) => self.draw_menu(level),
                Change::CloseFrom(from) => {
                    if let Some(menu) = self.menu.as_mut() {
                        while menu.popups.len() > from {
                            menu.popups.pop();
                        }
                    }
                    Ok(())
                }
                Change::Open => {
                    let anchor = self.menu.as_ref().and_then(|menu| {
                        let row = *menu.state.levels().get(level + 1)?.path.last()?;
                        Some(menu.popups.get(level)?.layout.submenu_anchor(row))
                    });
                    anchor.map_or(Ok(()), |anchor| self.open_popup(qh, anchor))
                }
                Change::Run(command) => {
                    self.events.push(UiEvent::Menu(command));
                    self.close_menu();
                    Ok(())
                }
            };
            if let Err(error) = result {
                self.menu_error = Some(error.to_string());
                self.close_menu();
            }
        }
    }

    fn hover_menu(&mut self, qh: &QueueHandle<Self>, level: usize, row: Option<usize>) {
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        let changes = menu.state.hover(level, row);
        self.apply_changes(qh, level, changes);
    }

    /// Returns whether the event belonged to the menu.
    fn menu_pointer(&mut self, qh: &QueueHandle<Self>, event: &PointerEvent) -> bool {
        if self.is_catcher(&event.surface) {
            if matches!(event.kind, PointerEventKind::Press { .. }) {
                self.close_menu();
            }
            return true;
        }
        let Some(level) = self.menu_level(&event.surface) else {
            return false;
        };
        let row = self.menu.as_ref().and_then(|menu| {
            menu.popups.get(level)?.layout.hit(
                menu.state.items(level),
                event.position.0,
                event.position.1,
            )
        });
        match event.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                self.hover_menu(qh, level, row);
            }
            PointerEventKind::Leave { .. } => self.hover_menu(qh, level, None),
            PointerEventKind::Release {
                button: BTN_LEFT, ..
            } => {
                if let (Some(row), Some(menu)) = (row, self.menu.as_mut()) {
                    let changes = menu.state.activate(level, row);
                    self.apply_changes(qh, level, changes);
                }
            }
            _ => {}
        }
        true
    }

    /// Configure of the catcher; `false` when `layer` is another surface.
    pub(super) fn catcher_configured(
        &mut self,
        qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        size: (u32, u32),
    ) -> bool {
        if !self.is_catcher(layer.wl_surface()) {
            return false;
        }
        if let Err(error) = self.map_catcher(qh, size) {
            self.menu_error = Some(error.to_string());
            self.close_menu();
        }
        true
    }

    fn map_catcher(
        &mut self,
        qh: &QueueHandle<Self>,
        size: (u32, u32),
    ) -> Result<(), Box<dyn Error>> {
        let (format, _) =
            choose_shm_format(self.shm.formats()).ok_or("unsupported wl_shm format")?;
        let Some(menu) = self.menu.as_mut() else {
            return Ok(());
        };
        let Some(catcher) = menu.catcher.as_mut() else {
            return Ok(());
        };
        let output = (i32::try_from(size.0)?, i32::try_from(size.1)?);
        catcher.viewport.set_destination(output.0, output.1);
        if catcher.mapped {
            catcher.layer.commit();
            return Ok(());
        }
        let (buffer, canvas) = catcher.pool.create_buffer(1, 1, 4, format)?;
        canvas.fill(0);
        let surface = catcher.layer.wl_surface();
        buffer.attach_to(surface)?;
        surface.damage_buffer(0, 0, 1, 1);
        surface.commit();
        catcher.mapped = true;
        let origin = &menu.origin;
        let corner = menu_ui::window_origin(
            output,
            origin.anchor_top,
            origin.anchor_right,
            origin.margins,
            origin.size,
        );
        let anchor = (corner.0 + origin.at.0, corner.1 + origin.at.1, 1, 1);
        self.open_popup(qh, anchor)
    }

    /// Close of the catcher; `false` when `layer` is another surface.
    pub(super) fn catcher_closed(&mut self, layer: &LayerSurface) -> bool {
        let catcher = self.is_catcher(layer.wl_surface());
        if catcher {
            self.close_menu();
        }
        catcher
    }
}

impl WaylandClient {
    /// Open the context menu of `window` at a surface-local point.
    ///
    /// `serial` is the latest press serial; it is used only in `FocusGrab` mode.
    ///
    /// # Errors
    /// Returns an error if the compositor lacks `xdg_wm_base` or allocation fails.
    pub fn open_menu(
        &mut self,
        window: &LayerWindow,
        items: Vec<MenuItem>,
        at: (i32, i32),
        serial: Option<u32>,
        mode: MenuMode,
    ) -> Result<(), Box<dyn Error>> {
        let qh = self.queue.handle();
        self.state.open_menu(&qh, window, items, at, serial, mode)
    }

    /// Close the context menu if open.
    pub fn close_menu(&mut self) {
        self.state.close_menu();
    }

    /// Whether a menu is open or opening.
    #[must_use]
    pub const fn menu_is_open(&self) -> bool {
        self.state.menu.is_some()
    }

    /// Highlight the entry `id` of an already drawn level, opening its submenu.
    ///
    /// Returns `false` if that level is not drawn yet or has no such entry.
    pub fn menu_hover(&mut self, level: usize, id: &str) -> bool {
        let row = self.state.menu.as_ref().and_then(|menu| {
            menu.state
                .can_draw(level)
                .then(|| {
                    menu.state
                        .items(level)
                        .iter()
                        .position(|item| item.id == id)
                })
                .flatten()
        });
        let found = row.is_some();
        if found {
            let qh = self.queue.handle();
            self.state.hover_menu(&qh, level, row);
        }
        found
    }

    /// Take the queued input events.
    pub fn take_events(&mut self) -> Vec<UiEvent> {
        std::mem::take(&mut self.state.events)
    }

    /// Take the last menu drawing failure.
    pub fn take_menu_error(&mut self) -> Option<String> {
        self.state.menu_error.take()
    }
}

impl PopupHandler for State {
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        popup: &Popup,
        config: PopupConfigure,
    ) {
        let Some(level) = self.menu_level(popup.wl_surface()) else {
            return;
        };
        if let Some(menu) = self.menu.as_mut() {
            menu.state.configure(level, config.position.0);
        }
        if let Err(error) = self.draw_menu(level) {
            self.menu_error = Some(error.to_string());
            self.close_menu();
        }
    }

    fn done(&mut self, _: &Connection, _: &QueueHandle<Self>, popup: &Popup) {
        match self.menu_level(popup.wl_surface()) {
            Some(0) => self.close_menu(),
            Some(level) => {
                if let Some(menu) = self.menu.as_mut() {
                    menu.state.truncate(level);
                    while menu.popups.len() > level {
                        menu.popups.pop();
                    }
                }
            }
            None => {}
        }
    }
}

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        match capability {
            Capability::Pointer if self.pointer.is_none() => {
                if let Ok(pointer) = self.seats.get_pointer(qh, &seat) {
                    self.cursor_device = self
                        .cursor_shape
                        .as_ref()
                        .map(|manager| manager.get_shape_device(&pointer, qh));
                    self.pointer = Some(pointer);
                }
            }
            Capability::Keyboard if self.keyboard.is_none() => {
                self.keyboard = Some(seat.get_keyboard(qh, Keyboard));
            }
            _ => {}
        }
        self.seat = Some(seat);
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        match capability {
            Capability::Pointer => {
                if let Some(device) = self.cursor_device.take() {
                    device.destroy();
                }
                if let Some(pointer) = self.pointer.take() {
                    pointer.release();
                }
            }
            Capability::Keyboard => {
                if let Some(keyboard) = self.keyboard.take() {
                    keyboard.release();
                }
            }
            _ => {}
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {
        self.seat = None;
    }
}

impl PointerHandler for State {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            if let PointerEventKind::Enter { serial } = event.kind {
                self.enter_serial = serial;
                self.cursor = None;
            }
            if self.menu_pointer(qh, event) {
                if matches!(event.kind, PointerEventKind::Enter { .. }) {
                    self.set_cursor(crate::input::Cursor::Default);
                }
                continue;
            }
            let kind = match event.kind {
                PointerEventKind::Enter { .. } => PointerKind::Enter,
                PointerEventKind::Leave { .. } => PointerKind::Leave,
                PointerEventKind::Motion { .. } => PointerKind::Motion,
                PointerEventKind::Press { button, serial, .. } => {
                    PointerKind::Press { button, serial }
                }
                PointerEventKind::Release { button, .. } => PointerKind::Release { button },
                PointerEventKind::Axis { vertical, .. } => PointerKind::Scroll {
                    value120: if vertical.value120 == 0 {
                        vertical.discrete.saturating_mul(120)
                    } else {
                        vertical.value120
                    },
                    distance: vertical.absolute,
                },
            };
            self.events.push(UiEvent::Pointer {
                window: event.surface.id(),
                at: event.position,
                kind,
            });
        }
    }
}

/// Raw `wl_keyboard` user data: SCTK's keyboard helper needs xkbcommon.
struct Keyboard;

impl Dispatch2<wl_keyboard::WlKeyboard, State> for Keyboard {
    fn event(
        &self,
        state: &mut State,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        let Some(menu) = state.menu.as_mut() else {
            return;
        };
        match event {
            wl_keyboard::Event::Enter { .. } => menu.focus.enter(),
            // Without a catcher, an outside click only shows up as lost focus.
            wl_keyboard::Event::Leave { .. } if menu.catcher.is_none() => menu.focus.leave(),
            wl_keyboard::Event::Key {
                key: KEY_ESC,
                state: WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } => match menu.state.escape(menu.popups.len()) {
                Some(keep) => menu.popups.truncate(keep),
                None => state.close_menu(),
            },
            _ => {}
        }
    }
}
