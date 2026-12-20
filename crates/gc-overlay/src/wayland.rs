//! Wayland registry, output tracking, and compositor capability binding.
//!
//! Connecting requires a live Wayland socket; the pure layout model in
//! [`crate::surfaces`] can be exercised without one.

use std::cell::RefCell;
use std::collections::HashSet;
use std::error::Error;
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::path::Path;
use std::rc::Rc;

use smithay_client_toolkit::compositor::{
    CompositorHandler, CompositorState, FrameCallbackData, Region,
};
use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::output::{OutputHandler, OutputInfo, OutputState};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::SeatState;
use smithay_client_toolkit::seat::pointer::cursor_shape::CursorShapeManager;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer as ProtocolLayer, LayerShell, LayerShellHandler,
    LayerSurface, LayerSurfaceConfigure,
};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::subcompositor::SubcompositorState;
use smithay_client_toolkit::{delegate_dispatch2, delegate_registry, registry_handlers};
use wayland_client::backend::ObjectId;
use wayland_client::backend::WaylandError;
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{
    wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_subsurface, wl_surface,
};
use wayland_client::{Connection, EventQueue, Proxy, QueueHandle};
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{
    Shape, WpCursorShapeDeviceV1,
};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1, wp_fractional_scale_v1,
};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};

mod popup;

pub use popup::{PointerKind, UiEvent};

use crate::input::Cursor;
use crate::monitor::{self, MonitorInfo};
use crate::shadow::{self, ShadowMap};
use crate::sprite::{CacheKey, CachedImage, PixelOrder, RenderCache};
use crate::surfaces::{self, RegionTracker, SurfaceTracking};
use crate::text::TextRenderer;

/// Prefer ABGR byte order when advertised, falling back to ARGB.
#[must_use]
pub fn choose_shm_format(formats: &[wl_shm::Format]) -> Option<(wl_shm::Format, PixelOrder)> {
    if formats.contains(&wl_shm::Format::Abgr8888) {
        Some((wl_shm::Format::Abgr8888, PixelOrder::Rgba))
    } else if formats.contains(&wl_shm::Format::Argb8888) {
        Some((wl_shm::Format::Argb8888, PixelOrder::Bgra))
    } else {
        None
    }
}

struct NoEvents;
struct Fractional(ObjectId);

struct State {
    registry: RegistryState,
    outputs: OutputState,
    compositor: CompositorState,
    subcompositor: SubcompositorState,
    shm: Shm,
    layer_shell: LayerShell,
    viewporter: wp_viewporter::WpViewporter,
    fractional: Option<wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1>,
    cursor_shape: Option<CursorShapeManager>,
    tracking: SurfaceTracking<ObjectId, wl_output::WlOutput>,
    changed: bool,
    configured: HashSet<ObjectId>,
    closed: HashSet<ObjectId>,
    seats: SeatState,
    seat: Option<wl_seat::WlSeat>,
    pointer: Option<wl_pointer::WlPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    cursor_device: Option<WpCursorShapeDeviceV1>,
    /// Cursor last requested since the pointer entered.
    cursor: Option<Cursor>,
    enter_serial: u32,
    wm_base: Option<popup::WmBase>,
    menu: Option<popup::Menu>,
    menu_text: Option<Rc<RefCell<TextRenderer>>>,
    menu_error: Option<String>,
    events: Vec<UiEvent>,
    preferred_output: Option<String>,
}

impl State {
    /// The bound output advertising this connector name.
    fn find_output(&self, name: &str) -> Option<wl_output::WlOutput> {
        self.outputs.outputs().find(|output| {
            self.outputs
                .info(output)
                .is_some_and(|info| info.name.as_deref() == Some(name))
        })
    }

    /// Logical size of the named output, when it is connected and reports one.
    fn output_logical_size(&self, name: &str) -> Option<(i32, i32)> {
        self.find_output(name)
            .and_then(|output| self.outputs.info(&output))
            .and_then(|info| info.logical_size)
    }

    fn set_cursor(&mut self, cursor: Cursor) {
        let Some(device) = &self.cursor_device else {
            return;
        };
        if self.cursor != Some(cursor) {
            let shape = match cursor {
                Cursor::Default => Shape::Default,
                Cursor::Pointer => Shape::Pointer,
                Cursor::Grab => Shape::Grab,
                Cursor::Grabbing => Shape::Grabbing,
            };
            device.set_shape(self.enter_serial, shape);
            self.cursor = Some(cursor);
        }
    }
}

/// A layer surface and its reusable shared-memory pool.
pub struct LayerWindow {
    surface: LayerSurface,
    viewport: wp_viewport::WpViewport,
    fractional_object: Option<wp_fractional_scale_v1::WpFractionalScaleV1>,
    pool: SlotPool,
    geometry: surfaces::Window,
    region: RegionTracker,
    generation: Option<u64>,
    /// Name of the output the layer surface was created on; `None` lets the compositor
    /// choose.
    bound_output: Option<String>,
}

struct ChildSurface {
    surface: wl_surface::WlSurface,
    sub: wl_subsurface::WlSubsurface,
    viewport: wp_viewport::WpViewport,
    pool: SlotPool,
}

impl LayerWindow {
    /// Identifier of the current surface, matching pointer and frame events.
    #[must_use]
    pub fn id(&self) -> ObjectId {
        self.surface.wl_surface().id()
    }

    /// Geometry last applied to this window.
    #[must_use]
    pub const fn geometry(&self) -> &surfaces::Window {
        &self.geometry
    }

    /// Connector name of the output this window was explicitly bound to, if any.
    #[must_use]
    pub fn bound_output(&self) -> Option<&str> {
        self.bound_output.as_deref()
    }
}

/// An uncommitted layer surface with its viewport and scale object.
struct NewLayer {
    surface: LayerSurface,
    viewport: wp_viewport::WpViewport,
    fractional: Option<wp_fractional_scale_v1::WpFractionalScaleV1>,
    bound_output: Option<String>,
}

/// Maps an output to a [`MonitorInfo`]; outputs without a connector name are skipped.
fn output_info_to_monitor(info: &OutputInfo) -> Option<MonitorInfo> {
    Some(MonitorInfo {
        name: info.name.clone()?,
        description: info.description.clone(),
        make: Some(info.make.clone()).filter(|make| !make.is_empty()),
        model: Some(info.model.clone()).filter(|model| !model.is_empty()),
        logical_position: info.logical_position,
        logical_size: info.logical_size,
        scale_factor: info.scale_factor,
    })
}

/// Output enumeration state for [`WaylandClient::list_outputs`]: registry and outputs only.
struct ListState {
    registry: RegistryState,
    outputs: OutputState,
}

impl OutputHandler for ListState {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}
impl ProvidesRegistryState for ListState {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}
delegate_registry!(ListState);
delegate_dispatch2!(ListState);

/// Sprite subsurface with a synchronized shadow child.
pub struct SpriteSurfaces {
    parent: ObjectId,
    sprite: ChildSurface,
    shadow: ChildSurface,
    key: Option<SpriteKey>,
}

#[derive(Clone, Copy, PartialEq)]
struct SpriteKey {
    generation: u64,
    size: (u32, u32),
    placement: surfaces::SpritePlacement,
    preset: Option<shadow::Preset>,
}

/// The cached sprite frame to present and its generation.
pub struct SpriteFrame<'a> {
    /// Source path, keying both the sprite and its shadow in the [`RenderCache`].
    pub path: &'a Path,
    /// Identifier changed whenever the pixels change.
    pub generation: u64,
}

/// Number of `wl_surface.commit` requests sent for each surface role.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CommitCounts {
    /// Character HUD layer surface.
    pub character: u64,
    /// Sprite subsurface.
    pub sprite: u64,
    /// Shadow subsurface.
    pub shadow: u64,
    /// Context ring layer surface.
    pub context: u64,
    /// Quota ring layer surface.
    pub quota: u64,
}

impl CommitCounts {
    fn window(&mut self, namespace: &str) {
        let count = match namespace {
            "gemini-chan-overlay-ctx" => &mut self.context,
            "gemini-chan-overlay-quota" => &mut self.quota,
            _ => &mut self.character,
        };
        *count += 1;
    }
}

/// Connected Wayland core with output and fractional-scale event tracking.
pub struct WaylandClient {
    commits: CommitCounts,
    connection: Connection,
    queue: EventQueue<State>,
    state: State,
}

impl WaylandClient {
    /// Connect and bind the compositor globals. The layer shell and viewporter are required.
    ///
    /// # Errors
    /// Returns an error when the socket or a required protocol is unavailable.
    pub fn connect() -> Result<Self, Box<dyn Error>> {
        let connection = Connection::connect_to_env()?;
        let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
        let qh = queue.handle();
        let compositor = CompositorState::bind(&globals, &qh)?;
        let subcompositor =
            SubcompositorState::bind(compositor.wl_compositor().clone(), &globals, &qh)?;
        let layer_shell = LayerShell::bind(&globals, &qh).map_err(|e| {
            io::Error::other(format!("required zwlr_layer_shell_v1 unavailable: {e}"))
        })?;
        let shm = Shm::bind(&globals, &qh)?;
        let viewporter = globals
            .bind(&qh, 1..=1, NoEvents)
            .map_err(|e| io::Error::other(format!("required wp_viewporter unavailable: {e}")))?;
        let fractional = globals.bind(&qh, 1..=1, NoEvents).ok();
        let cursor_shape = CursorShapeManager::bind(&globals, &qh).ok();
        let mut state = State {
            registry: RegistryState::new(&globals),
            outputs: OutputState::new(&globals, &qh),
            compositor,
            subcompositor,
            shm,
            layer_shell,
            viewporter,
            fractional,
            cursor_shape,
            tracking: SurfaceTracking::default(),
            changed: true,
            configured: HashSet::new(),
            closed: HashSet::new(),
            seats: SeatState::new(&globals, &qh),
            seat: None,
            pointer: None,
            keyboard: None,
            cursor_device: None,
            cursor: None,
            enter_serial: 0,
            wm_base: popup::WmBase::bind(&globals, &qh),
            menu: None,
            menu_text: None,
            menu_error: None,
            events: Vec::new(),
            preferred_output: None,
        };
        queue.roundtrip(&mut state)?;
        if choose_shm_format(state.shm.formats()).is_none() {
            return Err(io::Error::other("wl_shm supports neither ABGR8888 nor ARGB8888").into());
        }
        Ok(Self {
            commits: CommitCounts::default(),
            connection,
            queue,
            state,
        })
    }
    /// Draw menus with an already loaded font system instead of loading another.
    pub fn set_text_renderer(&mut self, text: Rc<RefCell<TextRenderer>>) {
        self.state.menu_text = Some(text);
    }
    /// Check that a compositor offers what the overlay needs, without creating
    /// any surface or buffer.
    ///
    /// # Errors
    /// Returns an error naming the missing socket or protocol.
    pub fn probe_layer_shell() -> Result<(), Box<dyn Error>> {
        let connection = Connection::connect_to_env()
            .map_err(|e| io::Error::other(format!("cannot connect to the Wayland display: {e}")))?;
        let (globals, queue) = registry_queue_init::<State>(&connection)?;
        let qh = queue.handle();
        LayerShell::bind(&globals, &qh).map_err(|e| {
            io::Error::other(format!("required zwlr_layer_shell_v1 unavailable: {e}"))
        })?;
        globals
            .bind::<wp_viewporter::WpViewporter, _, _>(&qh, 1..=1, NoEvents)
            .map_err(|e| io::Error::other(format!("required wp_viewporter unavailable: {e}")))?;
        Ok(())
    }
    /// Create a layer surface with the requested namespace and geometry.
    ///
    /// Its first pixel buffer must wait for a configure event; call [`Self::present`]
    /// again after processing events when it returns `false`.
    ///
    /// # Errors
    /// Returns a shared-memory allocation error.
    pub fn create_window(
        &mut self,
        geometry: &surfaces::Window,
    ) -> Result<LayerWindow, Box<dyn Error>> {
        let new = self.new_layer(geometry);
        if geometry.visible {
            new.surface.commit();
            self.commits.window(geometry.namespace);
        }
        Ok(LayerWindow {
            surface: new.surface,
            viewport: new.viewport,
            fractional_object: new.fractional,
            pool: SlotPool::new(4096, &self.state.shm)?,
            geometry: geometry.clone(),
            region: RegionTracker::default(),
            generation: None,
            bound_output: new.bound_output,
        })
    }

    /// Build an uncommitted layer surface with its viewport and scale object.
    ///
    /// It is bound to the preferred output only when that output is connected.
    fn new_layer(&mut self, geometry: &surfaces::Window) -> NewLayer {
        let qh = self.queue.handle();
        let surface = self.state.compositor.create_surface(&qh);
        let viewport = self.state.viewporter.get_viewport(&surface, &qh, NoEvents);
        let id = surface.id();
        self.state.tracking.register(id.clone());
        let fractional = self
            .state
            .fractional
            .as_ref()
            .map(|manager| manager.get_fractional_scale(&surface, &qh, Fractional(id)));
        let bound = self.state.preferred_output.as_deref().and_then(|name| {
            self.state
                .find_output(name)
                .map(|output| (name.to_owned(), output))
        });
        let (bound_output, output) = match bound {
            Some((name, output)) => (Some(name), Some(output)),
            None => (None, None),
        };
        let layer = self.state.layer_shell.create_layer_surface(
            &qh,
            surface,
            protocol_layer(geometry.layer),
            Some(geometry.namespace),
            output.as_ref(),
        );
        configure_layer(&layer, geometry);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_exclusive_zone(0);
        NewLayer {
            surface: layer,
            viewport,
            fractional,
            bound_output,
        }
    }

    /// Unmap a window by replacing its layer surface with a fresh, uncommitted one.
    ///
    /// Compositors (COSMIC among them) need not configure a layer surface again after
    /// a null-buffer unmap, so showing it again starts from a new surface.
    fn replace_layer(&mut self, window: &mut LayerWindow, geometry: &surfaces::Window) {
        self.swap_layer(window, geometry);
    }

    /// Replace the layer surface of `window` with a new uncommitted one and forget the
    /// old surface's tracking, configure and menu state. Returns the old surface id.
    fn swap_layer(&mut self, window: &mut LayerWindow, geometry: &surfaces::Window) -> ObjectId {
        let id = window.surface.wl_surface().id();
        self.state.close_menu_of(&id);
        self.state.tracking.remove_surface(&id);
        self.state.configured.remove(&id);
        let new = self.new_layer(geometry);
        if let Some(old) = std::mem::replace(&mut window.fractional_object, new.fractional) {
            old.destroy();
        }
        std::mem::replace(&mut window.viewport, new.viewport).destroy();
        window.surface = new.surface;
        window.bound_output = new.bound_output;
        window.generation = None;
        window.region.invalidate();
        id
    }

    /// Move a window to the output now preferred by recreating its layer surface.
    ///
    /// The caller must drop the window's [`SpriteSurfaces`] first and create them again
    /// afterwards. The new surface is committed at once when visible: without that
    /// commit the compositor never sends a configure and the window stays blank.
    pub fn rebind_window(&mut self, window: &mut LayerWindow, geometry: &surfaces::Window) {
        let old = self.swap_layer(window, geometry);
        self.state.closed.remove(&old);
        window.geometry = geometry.clone();
        if geometry.visible {
            window.surface.commit();
            self.commits.window(geometry.namespace);
        }
    }

    /// Forget the output a window remembers after that output disappeared, without
    /// recreating its surface.
    pub fn clear_bound_output(&mut self, window: &mut LayerWindow) {
        window.bound_output = None;
    }

    /// Destroy a layer window and forget its per-surface state.
    ///
    /// Drop its [`SpriteSurfaces`] first. A window dropped without this call keeps
    /// its tracking entries until the client is dropped.
    pub fn destroy_window(&mut self, window: LayerWindow) {
        let id = window.surface.wl_surface().id();
        self.state.close_menu_of(&id);
        self.state.tracking.remove_surface(&id);
        self.state.configured.remove(&id);
        self.state.closed.remove(&id);
        drop(window);
    }

    /// Create a desynchronized sprite child with a synchronized shadow below it.
    ///
    /// # Errors
    /// Returns an error if the empty input region or shared-memory pool cannot be created.
    pub fn create_sprite_surfaces(
        &mut self,
        parent: &LayerWindow,
    ) -> Result<SpriteSurfaces, Box<dyn Error>> {
        let sprite = self.create_child(parent.surface.wl_surface())?;
        sprite.sub.set_desync();
        let shadow = self.create_child(&sprite.surface)?;
        shadow.sub.place_below(&sprite.surface);
        Ok(SpriteSurfaces {
            parent: parent.surface.wl_surface().id(),
            sprite,
            shadow,
            key: None,
        })
    }

    fn create_child(&self, parent: &wl_surface::WlSurface) -> Result<ChildSurface, Box<dyn Error>> {
        let qh = self.queue.handle();
        let (sub, surface) = self
            .state
            .subcompositor
            .create_subsurface(parent.clone(), &qh);
        let viewport = self.state.viewporter.get_viewport(&surface, &qh, NoEvents);
        let empty = Region::new(&self.state.compositor)?;
        surface.set_input_region(Some(empty.wl_region()));
        Ok(ChildSurface {
            surface,
            sub,
            viewport,
            pool: SlotPool::new(4096, &self.state.shm)?,
        })
    }

    /// Present an original-resolution sprite and a low-resolution shadow.
    ///
    /// The sprite must already be in `cache`; its shadow map is built there once
    /// per geometry. `generation` must change when sprite pixels change, and
    /// repeated identical keys do not reattach buffers.
    ///
    /// # Errors
    /// Returns an error for inconsistent dimensions or a buffer allocation failure.
    pub fn present_sprite(
        &mut self,
        parent: &LayerWindow,
        children: &mut SpriteSurfaces,
        frame: &SpriteFrame<'_>,
        placement: surfaces::SpritePlacement,
        preset: Option<shadow::Preset>,
        cache: &mut RenderCache,
    ) -> Result<bool, Box<dyn Error>> {
        // Committing an unmapped parent would request a configure too early.
        if !parent.geometry.visible
            || !self
                .state
                .configured
                .contains(&parent.surface.wl_surface().id())
        {
            return Ok(false);
        }
        if children.parent != parent.surface.wl_surface().id() {
            *children = self.create_sprite_surfaces(parent)?;
        }
        // An unchanged presentation is not a use of the cached frame.
        let frame_size = cache
            .peek_sprite(frame.path)
            .ok_or_else(|| io::Error::other("sprite frame is not cached"))?
            .dimensions();
        let key = SpriteKey {
            generation: frame.generation,
            size: frame_size,
            placement,
            preset,
        };
        if children.key == Some(key) {
            return Ok(false);
        }
        let Some(CachedImage::Sprite(sprite)) = cache.get_sprite(frame.path) else {
            return Err(io::Error::other("sprite frame is not cached").into());
        };
        let (format, order) =
            choose_shm_format(self.state.shm.formats()).ok_or("unsupported wl_shm format")?;
        let (x, y, w, h) = placement.destination;
        children.sprite.sub.set_position(x, y);
        children.sprite.viewport.set_source(
            placement.source.0,
            placement.source.1,
            placement.source.2,
            placement.source.3,
        );
        children.sprite.viewport.set_destination(w, h);
        upload(&mut children.sprite, frame_size, format, |canvas| {
            sprite.write_pixels(canvas, order)
        })?;
        if let (Some(preset), Some(rect)) = (preset, placement.shadow) {
            present_shadow(
                &mut children.shadow,
                frame_size,
                placement,
                rect,
                preset,
                (format, order),
                (frame.path, cache),
            )?;
        } else {
            children.shadow.surface.attach(None, 0, 0);
            children.shadow.surface.commit();
        }
        self.commits.shadow += 1;
        children.sprite.surface.commit();
        self.commits.sprite += 1;
        // Only the sprite position is parent state; animation frames leave the HUD alone.
        let moved = children
            .key
            .is_none_or(|old| (old.placement.destination.0, old.placement.destination.1) != (x, y));
        if moved {
            parent.surface.commit();
            self.commits.window(parent.geometry.namespace);
        }
        children.key = Some(key);
        Ok(true)
    }

    /// Remove a previously displayed sprite and shadow.
    pub fn clear_sprite(&mut self, parent: &LayerWindow, children: &mut SpriteSurfaces) {
        if children.key.take().is_some() {
            children.shadow.surface.attach(None, 0, 0);
            children.shadow.surface.commit();
            children.sprite.surface.attach(None, 0, 0);
            children.sprite.surface.commit();
            self.commits.shadow += 1;
            self.commits.sprite += 1;
            if parent.geometry.visible
                && self
                    .state
                    .configured
                    .contains(&parent.surface.wl_surface().id())
            {
                parent.surface.commit();
                self.commits.window(parent.geometry.namespace);
            }
        }
    }

    /// Apply changed layer properties and present a premultiplied RGBA pixmap.
    ///
    /// Returns `false` while hidden or waiting for the initial configure. An unchanged
    /// generation is not reattached. Geometry and input changes are committed separately.
    ///
    /// # Errors
    /// Returns an error for a closed surface, invalid dimensions, or a shared-memory failure.
    pub fn present(
        &mut self,
        window: &mut LayerWindow,
        geometry: &surfaces::Window,
        pixmap: &tiny_skia::Pixmap,
        generation: u64,
    ) -> Result<bool, Box<dyn Error>> {
        self.apply(window, geometry, Some(pixmap), generation)
    }

    /// Like [`Self::present`] without pixels, for a window that needs none:
    /// it is hidden, or [`Self::holds`] the current generation.
    ///
    /// # Errors
    /// Returns an error for a closed surface or a Wayland allocation failure.
    pub fn present_retained(
        &mut self,
        window: &mut LayerWindow,
        geometry: &surfaces::Window,
        generation: u64,
    ) -> Result<bool, Box<dyn Error>> {
        self.apply(window, geometry, None, generation)
    }

    /// Whether the window's surface already received the buffer of this generation.
    #[must_use]
    pub fn holds(&self, window: &LayerWindow, generation: u64) -> bool {
        window.generation == Some(generation)
    }

    fn apply(
        &mut self,
        window: &mut LayerWindow,
        geometry: &surfaces::Window,
        pixmap: Option<&tiny_skia::Pixmap>,
        generation: u64,
    ) -> Result<bool, Box<dyn Error>> {
        let id = window.surface.wl_surface().id();
        if self.state.closed.contains(&id) {
            return Err(io::Error::other("layer surface closed by compositor").into());
        }
        let mut dirty = false;
        let mut resized = false;
        if window.geometry != *geometry {
            let replace = surfaces::replaces_surface(&window.geometry, geometry);
            window.geometry = geometry.clone();
            if replace {
                self.replace_layer(window, geometry);
                return Ok(false);
            }
            configure_layer(&window.surface, geometry);
            // A hidden surface is never committed until it is shown.
            if !geometry.visible {
                return Ok(false);
            }
            if self.state.configured.contains(&id) {
                // Commit together with the matching buffer below.
                dirty = true;
                resized = true;
            } else {
                window.surface.commit();
                self.commits.window(geometry.namespace);
            }
        }
        if !geometry.visible || !self.state.configured.contains(&id) {
            return Ok(false);
        }
        if pixmap.is_some_and(|pixmap| (pixmap.width(), pixmap.height()) != geometry.buffer_size) {
            return Err(io::Error::other("pixmap size does not match layer buffer size").into());
        }
        let surface = window.surface.wl_surface();
        if window.region.update(&geometry.input) {
            let region = Region::new(&self.state.compositor)?;
            for &(x, y, w, h) in &geometry.input {
                if w > 0 && h > 0 {
                    region.add(x, y, w, h);
                }
            }
            surface.set_input_region(Some(region.wl_region()));
            dirty = true;
        }
        if let Some(pixmap) = pixmap
            && window.generation != Some(generation)
        {
            let width = i32::try_from(pixmap.width())?;
            let height = i32::try_from(pixmap.height())?;
            let stride = width.checked_mul(4).ok_or("pixmap stride overflow")?;
            let (format, order) =
                choose_shm_format(self.state.shm.formats()).ok_or("unsupported wl_shm format")?;
            let (buffer, canvas) = window.pool.create_buffer(width, height, stride, format)?;
            copy_pixels(pixmap.data(), canvas, order)?;
            buffer.attach_to(surface)?;
            surface.damage_buffer(0, 0, width, height);
            window.generation = Some(generation);
            dirty = true;
            resized = true;
        }
        if resized {
            window
                .viewport
                .set_destination(geometry.size.0, geometry.size.1);
        }
        if dirty {
            window.surface.commit();
            self.commits.window(geometry.namespace);
        }
        Ok(true)
    }

    /// Pin windows created from now on to the output with this connector name.
    ///
    /// Unknown or unset names leave the choice to the compositor.
    pub fn set_preferred_output(&mut self, name: Option<&str>) {
        self.state.preferred_output = name.map(str::to_owned);
    }
    /// Ask for a [`UiEvent::Frame`] after the next commit of this window.
    pub fn request_frame(&self, window: &LayerWindow) {
        let surface = window.surface.wl_surface();
        surface.frame(&self.queue.handle(), FrameCallbackData(surface.clone()));
    }
    /// Request a pointer cursor shape; ignored without `wp_cursor_shape_v1`.
    pub fn set_cursor(&mut self, cursor: Cursor) {
        self.state.set_cursor(cursor);
    }
    /// Round-trip the Wayland queue and dispatch all received events.
    ///
    /// # Errors
    /// Returns a transport or dispatch error.
    pub fn roundtrip(&mut self) -> Result<usize, Box<dyn Error>> {
        Ok(self.queue.roundtrip(&mut self.state)?)
    }

    /// Dispatch pending Wayland events without blocking.
    ///
    /// # Errors
    /// Returns the Wayland dispatch error.
    pub fn dispatch_pending(&mut self) -> Result<usize, Box<dyn Error>> {
        let count = self.queue.dispatch_pending(&mut self.state)?;
        self.state.menu_after_dispatch();
        Ok(count)
    }
    /// Duplicate the connection socket for readiness polling by an event loop.
    ///
    /// Call [`Self::dispatch_pending`] and [`Self::flush`] before blocking, and
    /// [`Self::read_events`] when the descriptor becomes readable.
    ///
    /// # Errors
    /// Returns an error if the descriptor cannot be duplicated.
    pub fn poll_fd(&self) -> io::Result<OwnedFd> {
        self.connection.as_fd().try_clone_to_owned()
    }
    /// Read from the compositor socket without blocking and dispatch the events.
    ///
    /// # Errors
    /// Returns a transport or dispatch error.
    pub fn read_events(&mut self) -> Result<usize, Box<dyn Error>> {
        if let Some(guard) = self.queue.prepare_read() {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(error.into()),
            }
        }
        self.dispatch_pending()
    }
    /// Whether a mapped window already shows the buffer of this generation.
    #[must_use]
    pub fn is_current(&self, window: &LayerWindow, generation: u64) -> bool {
        self.is_mapped(window) && window.generation == Some(generation)
    }
    /// Whether the compositor closed this window's layer surface, e.g. because its
    /// output disappeared. Destroy it and create a new one.
    #[must_use]
    pub fn is_closed(&self, window: &LayerWindow) -> bool {
        self.state.closed.contains(&window.id())
    }
    /// Whether a window is shown and the compositor has configured it.
    #[must_use]
    pub fn is_mapped(&self, window: &LayerWindow) -> bool {
        window.geometry.visible
            && self
                .state
                .configured
                .contains(&window.surface.wl_surface().id())
    }
    /// Preferred scale of a window in units of 1/120; 120 until the compositor reports one.
    #[must_use]
    pub fn window_scale120(&self, window: &LayerWindow) -> u32 {
        self.state
            .tracking
            .scale120(&window.surface.wl_surface().id())
    }
    /// Logical size of the output a window is on. In order: the first output it entered
    /// that reports a size, the output it is bound to, the preferred output, and the
    /// first known output.
    #[must_use]
    pub fn window_output_size(&self, window: &LayerWindow) -> Option<(i32, i32)> {
        self.state
            .tracking
            .entered(&window.id())
            .iter()
            .find_map(|output| {
                self.state
                    .outputs
                    .info(output)
                    .and_then(|info| info.logical_size)
            })
            .or_else(|| {
                let bound = window.bound_output.as_deref()?;
                self.state.output_logical_size(bound)
            })
            .or_else(|| self.first_output_size())
    }
    /// Logical size of the preferred output when connected, else of the first known
    /// output, for layout before a window exists.
    #[must_use]
    pub fn first_output_size(&self) -> Option<(i32, i32)> {
        self.state
            .preferred_output
            .as_deref()
            .and_then(|name| self.state.output_logical_size(name))
            .or_else(|| {
                self.state.outputs.outputs().find_map(|output| {
                    self.state
                        .outputs
                        .info(&output)
                        .and_then(|info| info.logical_size)
                })
            })
    }
    /// Logical size of the named output, or [`Self::first_output_size`] when `name` is
    /// `None` or not connected.
    #[must_use]
    pub fn output_size(&self, name: Option<&str>) -> Option<(i32, i32)> {
        name.and_then(|name| self.state.output_logical_size(name))
            .or_else(|| self.first_output_size())
    }
    /// The bound output with this connector name.
    #[must_use]
    pub fn find_output(&self, name: &str) -> Option<wl_output::WlOutput> {
        self.state.find_output(name)
    }
    /// Connected outputs that report a connector name, in [`monitor::sort_monitors`] order.
    #[must_use]
    pub fn connected_monitors(&self) -> Vec<MonitorInfo> {
        let mut monitors: Vec<_> = self
            .state
            .outputs
            .outputs()
            .filter_map(|output| self.state.outputs.info(&output))
            .filter_map(|info| output_info_to_monitor(&info))
            .collect();
        monitor::sort_monitors(&mut monitors);
        monitors
    }
    /// Name of the first output the window entered that reports one.
    #[must_use]
    pub fn window_entered_output(&self, window: &LayerWindow) -> Option<String> {
        self.state
            .tracking
            .entered(&window.id())
            .iter()
            .find_map(|output| self.state.outputs.info(output)?.name)
    }
    /// List the connected outputs without creating any surface, buffer or lock.
    ///
    /// # Errors
    /// Returns an error when the Wayland socket is unavailable or the connection fails.
    pub fn list_outputs() -> Result<Vec<MonitorInfo>, Box<dyn Error>> {
        let connection = Connection::connect_to_env()
            .map_err(|e| io::Error::other(format!("cannot connect to the Wayland display: {e}")))?;
        let (globals, mut queue) = registry_queue_init::<ListState>(&connection)?;
        let qh = queue.handle();
        let mut state = ListState {
            registry: RegistryState::new(&globals),
            outputs: OutputState::new(&globals, &qh),
        };
        // The first round trip binds the outputs; the second delivers their details.
        queue.roundtrip(&mut state)?;
        queue.roundtrip(&mut state)?;
        let mut monitors: Vec<_> = state
            .outputs
            .outputs()
            .filter_map(|output| state.outputs.info(&output))
            .filter_map(|info| output_info_to_monitor(&info))
            .collect();
        monitor::sort_monitors(&mut monitors);
        Ok(monitors)
    }
    /// Commit requests sent since the client connected.
    #[must_use]
    pub const fn commit_counts(&self) -> CommitCounts {
        self.commits
    }
    /// Return and clear the output/scale change flag.
    pub fn take_layout_change(&mut self) -> bool {
        std::mem::take(&mut self.state.changed)
    }
    /// Whether the compositor advertises fractional scaling.
    #[must_use]
    pub const fn supports_fractional_scale(&self) -> bool {
        self.state.fractional.is_some()
    }
    /// Whether the compositor advertises cursor-shape requests.
    #[must_use]
    pub const fn supports_cursor_shape(&self) -> bool {
        self.state.cursor_shape.is_some()
    }
    /// Flush pending requests to the compositor.
    ///
    /// # Errors
    /// Returns a transport error if flushing fails.
    pub fn flush(&self) -> Result<(), Box<dyn Error>> {
        self.connection.flush()?;
        Ok(())
    }
}

impl Drop for ChildSurface {
    fn drop(&mut self) {
        self.viewport.destroy();
        self.sub.destroy();
        self.surface.destroy();
    }
}
impl Drop for LayerWindow {
    fn drop(&mut self) {
        if let Some(fractional) = &self.fractional_object {
            fractional.destroy();
        }
        self.viewport.destroy();
    }
}

/// Attach a new buffer whose pixels `fill` writes directly into shared memory.
fn upload(
    child: &mut ChildSurface,
    dimensions: (u32, u32),
    format: wl_shm::Format,
    fill: impl FnOnce(&mut [u8]) -> bool,
) -> Result<(), Box<dyn Error>> {
    let width = i32::try_from(dimensions.0)?;
    let height = i32::try_from(dimensions.1)?;
    let stride = width.checked_mul(4).ok_or("sprite stride overflow")?;
    let (buffer, canvas) = child.pool.create_buffer(width, height, stride, format)?;
    if !fill(canvas) {
        return Err(io::Error::other("invalid pixel buffer length").into());
    }
    buffer.attach_to(&child.surface)?;
    child.surface.damage_buffer(0, 0, width, height);
    Ok(())
}

/// Tint a shadow alpha map with [`shadow::SHADOW_COLOR`] as premultiplied pixels.
fn tint_shadow(alphas: &[u8], opacity: f64, order: PixelOrder, dst: &mut [u8]) -> bool {
    let Some(image) = dst.get_mut(..alphas.len() * 4) else {
        return false;
    };
    let table = tint_table(opacity, order);
    for (pixel, alpha) in image.as_chunks_mut::<4>().0.iter_mut().zip(alphas) {
        *pixel = table[usize::from(*alpha)];
    }
    true
}

/// Premultiplied shadow pixels for every alpha value.
type TintTable = [[u8; 4]; 256];

/// The table of the last used opacity and order; presets rarely change.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "shadow alpha is clamped to the byte range"
)]
fn tint_table(opacity: f64, order: PixelOrder) -> Rc<TintTable> {
    thread_local! {
        static LAST: RefCell<Option<(u64, PixelOrder, Rc<TintTable>)>> =
            const { RefCell::new(None) };
    }
    LAST.with_borrow_mut(|last| {
        if let Some((bits, previous, table)) = last
            && *bits == opacity.to_bits()
            && *previous == order
        {
            return Rc::clone(table);
        }
        let table: Rc<TintTable> = Rc::new(std::array::from_fn(|index| {
            let alpha = u8::try_from(index).unwrap_or(u8::MAX);
            let a = (f64::from(alpha) * opacity).round().clamp(0.0, 255.0) as u8;
            let [r, g, b] = shadow::SHADOW_COLOR.map(|component| {
                u8::try_from((u16::from(component) * u16::from(a) + 127) / 255).unwrap_or(u8::MAX)
            });
            match order {
                PixelOrder::Rgba => [r, g, b, a],
                PixelOrder::Bgra => [b, g, r, a],
            }
        }));
        *last = Some((opacity.to_bits(), order, Rc::clone(&table)));
        table
    })
}

/// Attach the shadow of a frame, building its map in the cache only on a miss.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "sprite scales are small and positive"
)]
fn present_shadow(
    child: &mut ChildSurface,
    dimensions: (u32, u32),
    placement: surfaces::SpritePlacement,
    rect: surfaces::Rect,
    preset: shadow::Preset,
    (format, order): (wl_shm::Format, PixelOrder),
    (path, cache): (&Path, &mut RenderCache),
) -> Result<(), Box<dyn Error>> {
    let scale_x = f64::from(dimensions.0) / f64::from(placement.untrimmed_size.0);
    let scale_y = f64::from(dimensions.1) / f64::from(placement.untrimmed_size.1);
    let pad =
        shadow::sprite_shadow_pad(preset, scale_x, scale_y).ok_or("invalid shadow padding")?;
    let draw_size = [
        u32::try_from(placement.untrimmed_size.0)?,
        u32::try_from(placement.untrimmed_size.1)?,
    ];
    let scale_milli = ((scale_x * 1000.0) as u32, (scale_y * 1000.0) as u32);
    let size = if let Some(CachedImage::Shadow {
        width,
        height,
        alpha,
    }) = cache.get_shadow(path, preset, draw_size, scale_milli)
    {
        let size = (*width, *height);
        upload(child, size, format, |canvas| {
            tint_shadow(alpha, preset.alpha, order, canvas)
        })?;
        size
    } else {
        let Some(sprite) = cache.peek_sprite(path) else {
            return Err(io::Error::other("sprite frame is not cached").into());
        };
        let map = ShadowMap::build_from_sprite(sprite, (pad.x, pad.y), preset)
            .ok_or("invalid shadow map")?;
        let size = (map.width, map.height);
        upload(child, size, format, |canvas| {
            tint_shadow(&map.alpha, preset.alpha, order, canvas)
        })?;
        cache.insert(
            CacheKey::Shadow {
                path: path.to_path_buf(),
                preset: format!("{}/{}", preset.radius, preset.downscale),
                draw_size: (draw_size[0], draw_size[1]),
                scale_milli,
            },
            CachedImage::Shadow {
                width: map.width,
                height: map.height,
                alpha: map.alpha,
            },
        );
        size
    };
    child.sub.set_position(
        rect.0 - placement.destination.0,
        rect.1 - placement.destination.1,
    );
    let full_logical_width = f64::from(placement.untrimmed_size.0) + 2.0 * f64::from(pad.logical);
    let source_width = f64::from(size.0) * f64::from(rect.2) / full_logical_width;
    child
        .viewport
        .set_source(0.0, 0.0, source_width, f64::from(size.1));
    child.viewport.set_destination(rect.2, rect.3);
    child.surface.commit();
    Ok(())
}

fn protocol_layer(layer: surfaces::Layer) -> ProtocolLayer {
    match layer {
        surfaces::Layer::Top => ProtocolLayer::Top,
        surfaces::Layer::Overlay => ProtocolLayer::Overlay,
    }
}
fn configure_layer(layer: &LayerSurface, geometry: &surfaces::Window) {
    let anchor = (if geometry.anchor.top {
        Anchor::TOP
    } else {
        Anchor::BOTTOM
    }) | (if geometry.anchor.right {
        Anchor::RIGHT
    } else {
        Anchor::LEFT
    });
    layer.set_anchor(anchor);
    layer.set_margin(
        if geometry.anchor.top {
            geometry.margins.1
        } else {
            0
        },
        if geometry.anchor.right {
            geometry.margins.0
        } else {
            0
        },
        if geometry.anchor.top {
            0
        } else {
            geometry.margins.1
        },
        if geometry.anchor.right {
            0
        } else {
            geometry.margins.0
        },
    );
    layer.set_layer(protocol_layer(geometry.layer));
    layer.set_size(
        u32::try_from(geometry.size.0).unwrap_or(1),
        u32::try_from(geometry.size.1).unwrap_or(1),
    );
}
fn copy_pixels(source: &[u8], dest: &mut [u8], order: PixelOrder) -> Result<(), io::Error> {
    // `SlotPool` rounds slots up to 64 bytes, so the canvas may have a tail.
    let dest = dest
        .get_mut(..source.len())
        .filter(|_| source.len().is_multiple_of(4))
        .ok_or_else(|| io::Error::other("invalid pixel buffer length"))?;
    dest.copy_from_slice(source);
    if order == PixelOrder::Bgra {
        for pixel in dest.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
    }
    Ok(())
}

impl CompositorHandler for State {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        scale: i32,
    ) {
        if self.fractional.is_none()
            && let Ok(scale) = u32::try_from(scale)
        {
            self.changed |= self
                .tracking
                .set_scale(&surface.id(), scale.saturating_mul(120));
        }
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        self.events.push(UiEvent::Frame(surface.id()));
    }
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        output: &wl_output::WlOutput,
    ) {
        self.changed |= self.tracking.enter(&surface.id(), output.clone());
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        output: &wl_output::WlOutput,
    ) {
        self.changed |= self.tracking.leave(&surface.id(), output);
    }
}
impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.changed = true;
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.changed = true;
    }
    fn output_destroyed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        self.tracking.remove_output(&output);
        self.changed = true;
    }
}
impl LayerShellHandler for State {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if self.catcher_closed(layer) {
            return;
        }
        self.closed.insert(layer.wl_surface().id());
        self.changed = true;
    }
    fn configure(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        if self.catcher_configured(qh, layer, configure.new_size) {
            return;
        }
        self.configured.insert(layer.wl_surface().id());
        self.changed = true;
    }
}
impl ShmHandler for State {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}
impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}
impl Dispatch2<wp_viewporter::WpViewporter, State> for NoEvents {
    fn event(
        &self,
        _: &mut State,
        _: &wp_viewporter::WpViewporter,
        _: wp_viewporter::Event,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
    }
}
impl Dispatch2<wp_viewport::WpViewport, State> for NoEvents {
    fn event(
        &self,
        _: &mut State,
        _: &wp_viewport::WpViewport,
        _: wp_viewport::Event,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
    }
}
impl Dispatch2<wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1, State> for NoEvents {
    fn event(
        &self,
        _: &mut State,
        _: &wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
        _: wp_fractional_scale_manager_v1::Event,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
    }
}
impl Dispatch2<wp_fractional_scale_v1::WpFractionalScaleV1, State> for Fractional {
    fn event(
        &self,
        state: &mut State,
        _: &wp_fractional_scale_v1::WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            state.changed |= state.tracking.set_scale(&self.0, scale);
        }
    }
}
delegate_registry!(State);
delegate_dispatch2!(State);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow_tint_is_premultiplied_in_the_requested_order() {
        let [r, g, b] = shadow::SHADOW_COLOR;
        let mut canvas = [7_u8; 12];
        assert!(tint_shadow(&[255, 0], 1.0, PixelOrder::Rgba, &mut canvas));
        assert_eq!(canvas, [r, g, b, 255, 0, 0, 0, 0, 7, 7, 7, 7]);
        assert!(tint_shadow(&[255], 1.0, PixelOrder::Bgra, &mut canvas));
        assert_eq!(canvas[..4], [b, g, r, 255]);
        assert!(!tint_shadow(&[0; 4], 1.0, PixelOrder::Rgba, &mut canvas));
    }

    #[test]
    fn probe_fails_without_a_compositor() -> Result<(), Box<dyn Error>> {
        const CHILD: &str = "GC_PROBE_NO_COMPOSITOR_CHILD";
        if std::env::var_os(CHILD).is_some() {
            assert!(WaylandClient::probe_layer_shell().is_err());
            return Ok(());
        }
        // The environment cannot be changed in-process here, so run again in a child.
        let runtime = tempfile::tempdir()?;
        let status = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "wayland::tests::probe_fails_without_a_compositor",
            ])
            .env(CHILD, "1")
            .env("XDG_RUNTIME_DIR", runtime.path())
            .env("WAYLAND_DISPLAY", "gc-no-such-display")
            .env_remove("WAYLAND_SOCKET")
            .status()?;
        assert!(status.success());
        Ok(())
    }

    #[test]
    fn copy_fills_only_the_image_part_of_a_rounded_slot() -> io::Result<()> {
        let mut canvas = [9_u8; 8];
        copy_pixels(&[1, 2, 3, 4], &mut canvas, PixelOrder::Bgra)?;
        assert_eq!(canvas, [3, 2, 1, 4, 9, 9, 9, 9]);
        assert!(copy_pixels(&[0; 12], &mut canvas, PixelOrder::Rgba).is_err());
        Ok(())
    }
}
