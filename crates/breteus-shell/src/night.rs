//! Night light. Graphics chips can shift colours by themselves; for those that cannot, a warm film lies over the screen.
use breteus_ui::{gtk, gtk::{cairo, gdk, gio, glib, prelude::*}};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::{cell::{Cell, RefCell}, rc::Rc};

/// Drivers of virtual screens. Most of them have no colour tables, and VMware's and VirtualBox's accepts one without using it.
const PLAIN: [&str; 9] = ["vmwgfx", "vboxvideo", "virtio_gpu", "virtio-pci", "qxl", "bochs-drm", "cirrus", "hyperv_drm", "simple-framebuffer"];

fn plain_screen() -> bool {
    let drivers: Vec<String> = std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten().filter(|e| { let n = e.file_name(); let n = n.to_string_lossy(); n.starts_with("card") && !n.contains('-') })
        .filter_map(|e| Some(std::fs::canonicalize(e.path().join("device/driver")).ok()?.file_name()?.to_string_lossy().into_owned())).collect();
    drivers.iter().all(|d| PLAIN.contains(&d.as_str()))
}

/// How much of the film's colour covers the screen: none at daylight, more the warmer.
fn strength(kelvin: u32) -> f64 { (6500f64 - kelvin as f64).max(0.0) / 2500.0 * 0.36 }

#[derive(Default)]
pub struct Night { kelvin: Cell<Option<u32>>, helper: RefCell<Option<gio::Subprocess>>, films: RefCell<Vec<gtk::Window>> }

impl Night {
    pub fn new() -> Rc<Self> {
        let this = Rc::new(Self::default());
        if let Some(d) = gdk::Display::default() { d.monitors().connect_items_changed(glib::clone!(#[weak] this, move |_, _, _, _| if !this.films.borrow().is_empty() { this.film(); })); }
        this
    }

    pub fn set(self: &Rc<Self>, kelvin: Option<u32>) {
        if self.kelvin.replace(kelvin) == kelvin { return; }
        if let Some(p) = self.helper.take() { p.send_signal(15); }
        let Some(k) = kelvin else { return self.film() };
        if plain_screen() { return self.film(); }
        let k = k.to_string();
        match gio::Subprocess::newv(&["gammastep", "-m", "wayland", "-P", "-O", &k].map(std::ffi::OsStr::new), gio::SubprocessFlags::STDERR_PIPE) {
            Ok(p) => {
                self.helper.replace(Some(p.clone()));
                let messages = gio::DataInputStream::new(&p.stderr_pipe().expect("asked for above"));
                // It goes on running without any effect when no screen has colour tables, and only says so. Then the film takes over.
                glib::spawn_future_local(glib::clone!(#[weak(rename_to = this)] self, async move {
                    let mut works = true;
                    while let Ok(Some(line)) = messages.read_line_utf8_future(glib::Priority::DEFAULT).await {
                        eprintln!("gammastep: {line}");
                        if line.contains("Zero outputs support") { works = false; break; }
                    }
                    if this.helper.borrow().as_ref() != Some(&p) { return; }
                    if works && p.wait_future().await.is_ok() && p.is_successful() || this.helper.borrow().as_ref() != Some(&p) { return; }
                    this.helper.take();
                    p.send_signal(15);
                    this.film();
                }));
            }
            Err(e) => { eprintln!("cannot start gammastep: {e}"); self.film(); }
        }
    }

    /// Cover every screen, or none when the night light is off.
    fn film(&self) {
        for w in self.films.take() { w.destroy(); }
        let Some(alpha) = self.kelvin.get().map(strength).filter(|a| *a > 0.0) else { return };
        let Some(monitors) = gdk::Display::default().map(|d| d.monitors()) else { return };
        let app = gio::Application::default().and_downcast::<gtk::Application>();
        let films = monitors.iter::<gdk::Monitor>().flatten().map(|m| {
            let area = gtk::DrawingArea::new();
            area.set_draw_func(move |_, c, _, _| { c.set_source_rgba(0.3, 0.12, 0.0, alpha); let _ = c.paint(); });
            let w = gtk::Window::builder().css_classes(["clear"]).child(&area).build();
            w.set_application(app.as_ref());
            w.init_layer_shell();
            w.set_monitor(Some(&m));
            w.set_layer(Layer::Overlay);
            w.set_namespace(Some("breteus-night"));
            w.set_keyboard_mode(KeyboardMode::None);
            w.set_exclusive_zone(-1);
            for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] { w.set_anchor(e, true); }
            // The pointer goes through to whatever is below.
            w.connect_map(|w| if let Some(s) = w.surface() { s.set_input_region(Some(&cairo::Region::create())); });
            w.present();
            w
        }).collect();
        self.films.replace(films);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn warmer_is_stronger() {
        assert_eq!(super::strength(6500), 0.0);
        assert!((super::strength(4000) - 0.36).abs() < 1e-9);
        assert!(super::strength(1000) < 0.8);
    }
}
