//! Balão que aparece ao parar o ponteiro num arquivo: figura, tipo, tamanho, datas e detalhes.
use super::comum::*;
use super::{acoes, isolado};
use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::RefCell;

thread_local! {
    // O GTK pede o balão de novo a cada movimento: o mesmo arquivo devolve a mesma peça.
    static ULTIMO: RefCell<Option<(String, gtk::Box)>> = const { RefCell::new(None) };
}

fn linha(b: &gtk::Grid, k: &str, v: &str) {
    let n = b.observe_children().n_items() as i32 / 2;
    b.attach(&rotulo(k, "fraco"), 0, n, 1, 1);
    let r = rotulo(v, "");
    r.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    r.set_max_width_chars(34);
    b.attach(&r, 1, n, 1, 1);
}

pub fn de(a: &Arq) -> gtk::Box {
    let chave = format!("{}{}{}", a.file.uri(), a.modificado(), a.tamanho());
    if let Some(b) = ULTIMO.with_borrow(|u| u.as_ref().filter(|u| u.0 == chave).map(|u| u.1.clone())) {
        return b;
    }
    let b = caixa(gtk::Orientation::Horizontal, 14, "balao");
    let pilha = gtk::Stack::new();
    let i = gtk::Image::builder().pixel_size(72).build();
    if let Some(g) = a.info.icon() {
        i.set_from_gicon(&g);
        i.set_pixel_size(72);
    }
    pilha.add_named(&i, Some("i"));
    let foto = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).build();
    pilha.add_named(&foto, Some("f"));
    let m = moldura(&pilha, 96, 84);
    m.set_valign(gtk::Align::Center);
    b.append(&m);
    let v = caixa(gtk::Orientation::Vertical, 5, "");
    v.set_valign(gtk::Align::Center);
    let n = rotulo(&a.nome(), "forte");
    n.set_wrap(true);
    n.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    n.set_lines(3);
    n.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    n.set_max_width_chars(38);
    v.append(&n);
    let g = gtk::Grid::builder().column_spacing(12).row_spacing(2).build();
    v.append(&g);
    b.append(&v);
    linha(&g, "Tipo", &tipo(&a.mime(), a.pasta()));
    if !a.pasta() {
        linha(&g, "Tamanho", &tamanho(a.tamanho()));
    }
    if a.modificado() > 0 {
        linha(&g, "Modificado", &data(a.modificado()));
    }
    let e = acoes::etiquetas(a);
    if !e.is_empty() {
        linha(&g, "Etiqueta", &e.join(", "));
    }
    ULTIMO.with_borrow_mut(|u| *u = Some((chave, b.clone())));
    let Some(cam) = a.caminho().filter(|_| a.file.is_native()) else { return b };
    let (f, p) = (foto.downgrade(), pilha.downgrade());
    isolado::miniatura(&cam, &a.file.uri(), &a.mime(), a.modificado(), a.tamanho() as i64, 256, move |t| if let (Some(f), Some(p)) = (f.upgrade(), p.upgrade()) {
        f.set_paintable(Some(&t));
        p.set_visible_child_name("f");
    });
    let (m, g, pasta) = (a.mime(), g.downgrade(), a.pasta());
    glib::spawn_future_local(async move {
        let l = gio::spawn_blocking(move || {
            if pasta {
                let (mut p, mut a) = (0, 0);
                for e in std::fs::read_dir(&cam).into_iter().flatten().flatten().take(20_000) {
                    if e.file_type().is_ok_and(|t| t.is_dir()) { p += 1 } else { a += 1 }
                }
                return vec![("Dentro".to_string(), format!("{}, {}", plural(p, "pasta", "pastas"), plural(a, "arquivo", "arquivos")))];
            }
            let mut l = if ["image/", "video/", "audio/"].iter().any(|x| m.starts_with(x)) { isolado::midia(&cam) } else { vec![] };
            if m.starts_with("image/") {
                l.retain(|x| x.0 != "Duração");
            }
            if m == "application/pdf" {
                l.extend(isolado::paginas(&cam).map(|n| ("Páginas".into(), n.to_string())));
            }
            if let Some(s) = acoes::veio_de(&cam) {
                l.push(("Baixado de".into(), s));
            }
            l
        }).await.unwrap_or_default();
        if let Some(g) = g.upgrade() {
            l.iter().take(5).for_each(|(k, x)| linha(&g, k, x));
        }
    });
    b
}
