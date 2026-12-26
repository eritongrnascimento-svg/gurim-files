//! Pede ao KWin o desfoque atrás da janela (org_kde_kwin_blur). Onde não existe, o app usa o acabamento opaco.
use gdk4_wayland::prelude::*;
use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_compositor::WlCompositor, wl_region::WlRegion, wl_registry::WlRegistry};
use wayland_client::{delegate_noop, Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols_plasma::blur::client::{org_kde_kwin_blur::OrgKdeKwinBlur, org_kde_kwin_blur_manager::OrgKdeKwinBlurManager};

struct Nada;
impl Dispatch<WlRegistry, GlobalListContents> for Nada {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
delegate_noop!(Nada: WlCompositor);
delegate_noop!(Nada: WlRegion);
delegate_noop!(Nada: OrgKdeKwinBlurManager);
delegate_noop!(Nada: OrgKdeKwinBlur);

struct Pecas {
    fila: EventQueue<Nada>,
    comp: WlCompositor,
    ger: OrgKdeKwinBlurManager,
    feitos: HashMap<gtk::Window, ((i32, i32, bool), OrgKdeKwinBlur)>,
}

thread_local! {
    static P: RefCell<Option<Option<Pecas>>> = const { RefCell::new(None) };
}

fn procurar() -> Option<Pecas> {
    let tela = gtk::gdk::Display::default()?.downcast::<gdk4_wayland::WaylandDisplay>().ok()?;
    let con = Connection::from_backend(tela.wl_display()?.backend().upgrade()?);
    let (g, fila) = registry_queue_init::<Nada>(&con).ok()?;
    let q = fila.handle();
    Some(Pecas { comp: g.bind(&q, 1..=4, ()).ok()?, ger: g.bind(&q, 1..=1, ()).ok()?, fila, feitos: HashMap::new() })
}

pub fn disponivel() -> bool {
    P.with_borrow_mut(|p| p.get_or_insert_with(procurar).is_some())
}

const RAIO: i32 = 14;

pub fn aplicar(w: &gtk::Window, sim: bool) {
    P.with_borrow_mut(|p| {
        let Some(Some(p)) = p else { return };
        let sup = w.surface().and_then(|s| s.downcast::<gdk4_wayland::WaylandSurface>().ok()).and_then(|s| s.wl_surface());
        let (Some(sup), true) = (sup, w.is_mapped()) else { return };
        if !sim {
            if let Some((_, b)) = p.feitos.remove(w) {
                p.ger.unset(&sup);
                b.release();
                w.queue_draw();
            }
            let _ = p.fila.flush();
            return;
        }
        let reto = w.is_maximized() || w.is_fullscreen() || w.has_css_class("ssd");
        let (l, a) = (w.width(), w.height());
        if l < 2 || a < 2 || p.feitos.get(w).is_some_and(|(x, _)| *x == (l, a, reto)) {
            return;
        }
        let q = p.fila.handle();
        let reg = p.comp.create_region(&q, ());
        let r = if reto { 0 } else { RAIO.min(l / 2).min(a / 2) };
        reg.add(0, r, l, a - 2 * r);
        for n in 0..r {
            let d = r as f64 - (n as f64 + 0.5);
            let x = ((r as f64 - ((r * r) as f64 - d * d).max(0.0).sqrt() - 0.5).ceil() as i32).max(0);
            reg.add(x, n, l - 2 * x, 1);
            reg.add(x, a - 1 - n, l - 2 * x, 1);
        }
        let b = p.ger.create(&sup, &q, ());
        b.set_region(Some(&reg));
        b.commit();
        reg.destroy();
        if let Some((_, velho)) = p.feitos.insert(w.clone(), ((l, a, reto), b)) {
            velho.release();
        }
        let _ = p.fila.flush();
        w.queue_draw();
    })
}

/// Acompanha o tamanho da janela.
pub fn acompanhar(w: &gtk::Window) {
    w.connect_map(|w| {
        super::estilo::vestir(w);
        if let Some(s) = w.surface() {
            let f = w.downgrade();
            s.connect_layout(move |_, _, _| {
                let f = f.clone();
                gtk::glib::idle_add_local_once(move || {
                    if let Some(w) = f.upgrade() {
                        super::estilo::vestir(&w);
                    }
                });
            });
        }
    });
    w.connect_unmap(|w| {
        P.with_borrow_mut(|p| {
            if let Some(Some(p)) = p {
                if let Some((_, b)) = p.feitos.remove(w) {
                    b.release();
                    let _ = p.fila.flush();
                }
            }
        })
    });
}
