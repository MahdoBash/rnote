//! Clip native HWNDs to the visible GTK content when the GPU cannot composite alpha.
//! CSS alone cannot hide the black backing surface on affected Windows drivers.
use glib::translate::*;
use gtk4::{glib, prelude::*};
use std::{cell::Cell, ffi::c_void, rc::Rc};

type Handle = *mut c_void;
#[repr(C)]
#[derive(Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
#[repr(C)]
#[derive(Default)]
struct Point {
    x: i32,
    y: i32,
}

#[link(name = "gtk-4")]
unsafe extern "C" {
    fn gdk_win32_surface_get_handle(surface: *mut gtk4::gdk::ffi::GdkSurface) -> Handle;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn IsZoomed(window: Handle) -> i32;
    fn GetWindowRect(window: Handle, rect: *mut Rect) -> i32;
    fn GetClientRect(window: Handle, rect: *mut Rect) -> i32;
    fn ClientToScreen(window: Handle, point: *mut Point) -> i32;
    fn SetWindowRgn(window: Handle, region: Handle, redraw: i32) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateRoundRectRgn(
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        width: i32,
        height: i32,
    ) -> Handle;
    fn GetRgnBox(region: Handle, bounds: *mut Rect) -> i32;
    fn DeleteObject(object: Handle) -> i32;
}

pub(crate) fn window_handle(widget: &impl IsA<gtk4::Widget>) -> Option<Handle> {
    let surface = widget.as_ref().native()?.surface()?;
    let handle = unsafe { gdk_win32_surface_get_handle(surface.to_glib_none().0) };
    (!handle.is_null()).then_some(handle)
}

pub(crate) fn install() {
    // Installed once during GTK startup, before any application window is created.
    // A realization hook also covers lazy menus, dialogs and future windows.
    unsafe {
        // Registering a GType does not initialize its class or its signals.
        // Startup can reach here before the first GtkWidget is constructed.
        let widget_class =
            glib::gobject_ffi::g_type_class_ref(gtk4::Widget::static_type().into_glib());
        let signal = glib::gobject_ffi::g_signal_lookup(
            c"realize".as_ptr(),
            gtk4::Widget::static_type().into_glib(),
        );
        glib::gobject_ffi::g_signal_add_emission_hook(
            signal,
            0,
            Some(realized),
            std::ptr::null_mut(),
            None,
        );
        glib::gobject_ffi::g_type_class_unref(widget_class);
    }
}

unsafe extern "C" fn realized(
    _: *mut glib::gobject_ffi::GSignalInvocationHint,
    count: u32,
    values: *const glib::gobject_ffi::GValue,
    _: *mut c_void,
) -> glib::ffi::gboolean {
    if count == 0 {
        return 1;
    }
    // The first signal argument is the live widget; retain it only for this call.
    let widget: gtk4::Widget = unsafe {
        from_glib_none(glib::gobject_ffi::g_value_get_object(values) as *mut gtk4::ffi::GtkWidget)
    };
    if !widget.is::<gtk4::Window>() && !widget.is::<gtk4::Popover>() {
        return 1;
    }
    if let Some(popover) = widget.downcast_ref::<gtk4::Popover>() {
        // A rounded native region is rectangular; remove the external arrow rather
        // than leaving transparent pixels in a separate triangular surface area.
        popover.set_has_arrow(false);
    }
    if let Some(surface) = widget.native().and_then(|native| native.surface()) {
        // One cache for layout, map and state changes. A stale layout cache
        // must never suppress restoring the corners after maximization.
        let last = Rc::new(Cell::new(None));
        let weak = widget.downgrade();
        let cache = last.clone();
        surface.connect_layout(move |surface, _, _| {
            if let Some(widget) = weak.upgrade() {
                clip(&widget, surface, &cache);
            }
        });
        // Window state may change without changing the logical size. Also
        // recheck after GTK allocates the new CSS border and shadow margins.
        for property in ["mapped", "state", "scale"] {
            if !surface.has_property(property) {
                continue;
            }
            let weak = widget.downgrade();
            let cache = last.clone();
            surface.connect_notify_local(Some(property), move |surface, _| {
                if let Some(widget) = weak.upgrade() {
                    if surface.is_mapped() {
                        check_after_allocation(&widget, cache.clone());
                    }
                }
            });
        }
        check_after_allocation(&widget, last);
    }
    1
}

type Region = (i32, i32, i32, i32, i32);

fn check_after_allocation(widget: &gtk4::Widget, last: Rc<Cell<Option<Region>>>) {
    let frames = Cell::new(0);
    widget.add_tick_callback(move |widget, _| {
        if let Some(surface) = widget.native().and_then(|native| native.surface()) {
            clip(widget, &surface, &last);
        }
        // Tick callbacks precede allocation. The next frame sees the final bounds.
        frames.set(frames.get() + 1);
        if frames.get() >= 2 {
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    });
}

fn clip(
    widget: &gtk4::Widget,
    surface: &gtk4::gdk::Surface,
    last: &Cell<Option<Region>>,
) {
    let Some(native) = widget.native() else {
        return;
    };
    let (tx, ty) = native.surface_transform();
    let mut bounds =
        gtk4::graphene::Rect::new(0.0, 0.0, widget.width() as f32, widget.height() as f32);
    if widget.is::<gtk4::Popover>() {
        // Use GTK's actual content allocation, excluding all external shadow space.
        let mut child = widget.first_child();
        while let Some(current) = child {
            if current.css_name() == "contents" {
                if let Some(rect) = current.compute_bounds(widget) {
                    bounds = rect;
                }
                break;
            }
            child = current.next_sibling();
        }
    }
    if bounds.width() <= 0.0 || bounds.height() <= 0.0 || surface.width() <= 0 {
        return;
    }
    let square = widget
        .downcast_ref::<gtk4::Window>()
        .is_some_and(|w| w.is_maximized() || w.is_fullscreen());
    // HWND regions use physical window coordinates, not logical client coordinates.
    unsafe {
        let window = gdk_win32_surface_get_handle(surface.to_glib_none().0);
        if window.is_null() {
            return;
        }
        // The whole native window belongs to Windows in either state. Even
        // a "square" region computed from GTK's rounded allocation can leave
        // one physical column uncovered. NULL removes the region entirely.
        let scale = surface.scale();
        if square || (widget.is::<gtk4::Window>() && IsZoomed(window) != 0) {
            let full = (0, 0, 0, 0, 0);
            if last.get() != Some(full) && SetWindowRgn(window, std::ptr::null_mut(), 1) != 0 {
                last.set(Some(full));
                crate::window_shadow_win::update(window, false, false, scale, [0; 4]);
            }
            return;
        }
        let mut outer = Rect::default();
        let mut client = Rect::default();
        let mut origin = Point::default();
        if GetWindowRect(window, &mut outer) == 0
            || GetClientRect(window, &mut client) == 0
            || ClientToScreen(window, &mut origin) == 0
        {
            return;
        }
        // Round each edge once in device pixels. Inferring scale from a
        // rounded width introduces an error on the other axis at odd sizes.
        let left = origin.x - outer.left;
        let top = origin.y - outer.top;
        let x0 = bounds.x() as f64 + tx;
        let y0 = bounds.y() as f64 + ty;
        let x = left + (x0 * scale).round() as i32;
        let y = top + (y0 * scale).round() as i32;
        let right = left + (((x0 + bounds.width() as f64) * scale).round() as i32)
            .min(client.right - client.left);
        let bottom = top + (((y0 + bounds.height() as f64) * scale).round() as i32)
            .min(client.bottom - client.top);
        if right <= x || bottom <= y {
            return;
        }
        let diameter = (24.0 * scale).round() as i32;
        let key = (x, y, right, bottom, diameter);
        if last.get() == Some(key) {
            return;
        }
        let region = CreateRoundRectRgn(x, y, right + 1, bottom + 1, diameter, diameter);
        if region.is_null() {
            return;
        }
        // CreateRoundRectRgn's far coordinates are not the actual extents
        // of the rasterized shape. Measure it before SetWindowRgn takes
        // ownership, otherwise desktop pixels can show before the shadow.
        let mut visible = Rect::default();
        let shadow_bounds = if widget.is::<gtk4::Window>() && GetRgnBox(region, &mut visible) > 1 {
            [visible.left, visible.top, visible.right, visible.bottom]
        } else {
            [x, y, right, bottom]
        };
        let result = SetWindowRgn(window, region, 1);
        if std::env::var_os("RNOTE_TRACE_WINDOWS_REGIONS").is_some() {
            eprintln!("Native region: hwnd={window:?}, bounds={key:?}, result={result}");
        }
        if result == 0 {
            DeleteObject(region);
        } else {
            // On success Windows owns the region. Do not delete it.
            last.set(Some(key));
            if let Some(top) = widget.downcast_ref::<gtk4::Window>() {
                crate::window_shadow_win::update(window, true, top.is_resizable(), scale, shadow_bounds);
            }
        }
    }
}
