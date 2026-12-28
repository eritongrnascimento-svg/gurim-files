//! Cor de pasta, favoritos e a pasta desenhada com o que tem dentro.
use super::comum::*;
use super::config::{cfg, mudar};
use super::isolado;
use gtk::prelude::*;
use gtk::{gdk, gio, glib, graphene, gsk};
use std::cell::RefCell;
use std::rc::Rc;

pub const CORES: [(&str, &str, &str); 8] = [("vermelho", "Vermelho", "#e5484d"), ("laranja", "Laranja", "#f08a24"), ("amarelo", "Amarelo", "#f6b800"), ("verde", "Verde", "#30a46c"),
    ("azul", "Azul", "#3b82f6"), ("roxo", "Roxo", "#8b5cf6"), ("rosa", "Rosa", "#e25aa0"), ("cinza", "Cinza", "#8b93a5")];

pub fn cor_de(a: &Arq) -> Option<&'static str> {
    let n = a.info.attribute_string("xattr::gurim.cor").map(|s| s.to_string()).or_else(|| cfg(|c| if c.cores.is_empty() { None } else { c.cores.get(a.file.uri().as_str()).cloned() }))?;
    CORES.iter().find(|c| c.0 == n).map(|c| c.2)
}

/// Guarda a cor junto do arquivo; num disco que não aceita, guarda nas preferências.
pub fn colorir(v: &[Arq], cor: &str) {
    let v: Vec<_> = v.iter().filter_map(|a| Some((a.caminho()?, a.file.uri().to_string()))).collect();
    let cor = cor.to_string();
    glib::spawn_future_local(async move {
        // O disco pode demorar: a janela não espera por ele.
        let c = cor.clone();
        let feitos = gio::spawn_blocking(move || v.into_iter().map(|(p, u)| {
            let r = if c.is_empty() { rustix::fs::removexattr(&p, "user.gurim.cor") } else { rustix::fs::setxattr(&p, "user.gurim.cor", c.as_bytes(), rustix::fs::XattrFlags::empty()) };
            (u, r.is_ok())
        }).collect::<Vec<_>>()).await.unwrap_or_default();
        mudar(|k| for (u, foi) in feitos {
            if !foi && !cor.is_empty() { k.cores.insert(u, cor.clone()); } else { k.cores.remove(&u); }
        });
        super::remontar();
    });
}

pub fn favorito(f: &gio::File) -> bool {
    cfg(|c| !c.fixados.is_empty() && c.fixados.iter().any(|u| *u == f.uri()))
}

/// Põe na lateral, na posição pedida (no fim, sem ela). Se já estava, muda de lugar.
pub fn favoritar(v: &[gio::File], onde: Option<usize>) {
    mudar(|c| {
        let mut k = onde.unwrap_or(c.fixados.len()).min(c.fixados.len());
        for f in v {
            let u = f.uri().to_string();
            if let Some(i) = c.fixados.iter().position(|x| *x == u) {
                c.fixados.remove(i);
                if i < k { k -= 1 }
            }
            c.fixados.insert(k, u);
            k += 1;
        }
    });
    super::refazer_laterais();
    super::remontar();
}
pub fn desfavoritar(v: &[gio::File]) {
    mudar(|c| c.fixados.retain(|u| !v.iter().any(|f| *u == f.uri())));
    super::refazer_laterais();
    super::remontar();
}

thread_local! {
    static PRONTAS: RefCell<Guardados<gdk::Paintable>> = RefCell::default();
}

/// A pasta do tema, com a cor escolhida e até três figuras do conteúdo.
fn desenhar(icone: &gdk::Paintable, lado: f32, cor: Option<&str>, fotos: &[gdk::Texture]) -> Option<gdk::Paintable> {
    let s = gtk::Snapshot::new();
    if let Some(c) = cor.and_then(|c| gdk::RGBA::parse(c).ok()) {
        let area = graphene::Rect::new(0.0, 0.0, lado, lado);
        s.push_mask(gsk::MaskMode::Alpha);
        icone.snapshot(&s, lado as f64, lado as f64);
        s.pop();
        s.push_blend(gsk::BlendMode::Color);
        icone.snapshot(&s, lado as f64, lado as f64);
        s.pop();
        s.append_color(&c, &area);
        s.pop();
        s.pop();
    } else {
        icone.snapshot(&s, lado as f64, lado as f64);
    }
    let n = fotos.len() as f32;
    if n > 0.0 {
        let (l, passo) = (lado * if n < 2.0 { 0.52 } else { 0.42 }, lado * 0.17);
        let total = l + passo * (n - 1.0);
        for (k, t) in fotos.iter().enumerate() {
            s.save();
            s.translate(&graphene::Point::new((lado - total) / 2.0 + passo * k as f32, lado * 0.40));
            let a = l * 0.78;
            let r = graphene::Rect::new(0.0, 0.0, l, a);
            let redondo = gsk::RoundedRect::from_rect(r, lado * 0.025);
            s.append_outset_shadow(&redondo, &gdk::RGBA::new(0.0, 0.0, 0.0, 0.45), 0.0, 1.0, 0.0, lado * 0.03);
            s.push_rounded_clip(&redondo);
            s.append_color(&gdk::RGBA::WHITE, &r);
            // Enche a moldura, cortando a sobra.
            let (tl, ta) = (t.width().max(1) as f32, t.height().max(1) as f32);
            let e = (l / tl).max(a / ta);
            s.append_texture(t, &graphene::Rect::new((l - tl * e) / 2.0, (a - ta * e) / 2.0, tl * e, ta * e));
            s.pop();
            s.append_border(&redondo, &[1.0; 4], &[gdk::RGBA::new(1.0, 1.0, 1.0, 0.85); 4]);
            s.restore();
        }
    }
    s.to_paintable(Some(&graphene::Size::new(lado, lado)))
}

/// Entrega o desenho da pasta quando ela tem cor ou figuras. Sem isso, a pasta comum do tema continua.
pub fn pasta(a: &Arq, w: &impl IsA<gtk::Widget>, lado: i32, com_fotos: bool, pronto: impl Fn(&gdk::Paintable) + 'static) {
    let cor = cor_de(a);
    let com_fotos = com_fotos && cfg(|c| c.miniaturas && c.prev_pastas) && a.file.is_native() && lado >= 48;
    if cor.is_none() && !com_fotos {
        return;
    }
    let tema = gtk::IconTheme::for_display(&w.display());
    let chave = format!("{}\0{}\0{lado}\0{cor:?}\0{}", a.file.uri(), a.modificado(), tema.theme_name());
    if let Some(p) = PRONTAS.with_borrow(|m| m.ver(&chave)) {
        return pronto(&p);
    }
    let Some(ic) = a.info.icon() else { return };
    let icone: gdk::Paintable = tema.lookup_by_gicon(&ic, lado, w.scale_factor(), gtk::TextDirection::Ltr, gtk::IconLookupFlags::empty()).upcast();
    if cor.is_some() {
        if let Some(p) = desenhar(&icone, lado as f32, cor, &[]) {
            pronto(&p);
        }
    }
    let Some(cam) = a.caminho().filter(|_| com_fotos) else { return };
    glib::spawn_future_local(async move {
        let v = gio::spawn_blocking(move || dentro(&cam)).await.unwrap_or_default();
        if v.is_empty() {
            return;
        }
        let (falta, fotos): (_, Rc<RefCell<Vec<gdk::Texture>>>) = (Rc::new(std::cell::Cell::new(3usize)), Default::default());
        let pronto = Rc::new(pronto);
        let icone = Rc::new(icone);
        for (p, mime, mudou, tam) in v {
            let (falta, fotos, pronto, icone, chave) = (falta.clone(), fotos.clone(), pronto.clone(), icone.clone(), chave.clone());
            let u = gio::File::for_path(&p).uri();
            isolado::miniatura(&p, &u, &mime, mudou, tam, 256, move |t| {
                if falta.get() == 0 {
                    return;
                }
                falta.set(falta.get() - 1);
                fotos.borrow_mut().push(t);
                if let Some(p) = desenhar(&icone, lado as f32, cor, &fotos.borrow()) {
                    let b = fotos.borrow().iter().map(|t| t.width() as usize * t.height() as usize * 4).sum();
                    PRONTAS.with_borrow_mut(|m| m.por(chave, p.clone(), b, 64 << 20));
                    pronto(&p);
                }
            });
        }
    });
}

/// Até três fotos ou vídeos de dentro da pasta. Olha só o começo dela, para não pesar.
fn dentro(p: &std::path::Path) -> Vec<(std::path::PathBuf, String, i64, i64)> {
    use std::os::unix::fs::MetadataExt;
    let mut v: Vec<_> = std::fs::read_dir(p).into_iter().flatten().flatten().take(300).filter(|e| e.file_type().is_ok_and(|t| t.is_file()) && !e.file_name().as_encoded_bytes().starts_with(b"."))
        .filter_map(|e| {
            let m = gio::content_type_guess(Some(e.path()), None::<&[u8]>).0.to_string();
            (previa_ligada(&m) && isolado::tem_previa(&m)).then(|| (e.path(), m))
        }).collect();
    v.sort_by_key(|(p, m)| (!m.starts_with("image/"), !m.starts_with("video/"), p.clone()));
    v.into_iter().take(3).filter_map(|(p, m)| { let i = p.metadata().ok()?; Some((p, m, i.mtime(), i.len() as i64)) }).collect()
}

/// Aqui não dá para ler as preferências (outra linha): só os tipos leves entram na figura da pasta.
fn previa_ligada(m: &str) -> bool {
    m.starts_with("image/") || m.starts_with("video/") || m == "application/pdf"
}

/// Bolinha de cor usada nos menus e no canto dos arquivos.
pub fn bolinha(cor: &str, lado: i32) -> gtk::Widget {
    let c = gdk::RGBA::parse(cor).unwrap_or(gdk::RGBA::WHITE);
    let d = gtk::DrawingArea::builder().content_width(lado).content_height(lado).valign(gtk::Align::Center).halign(gtk::Align::Center).build();
    d.set_draw_func(move |_, cr, l, a| {
        cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, 1.0);
        cr.arc(l as f64 / 2.0, a as f64 / 2.0, l.min(a) as f64 / 2.0 - 1.0, 0.0, std::f64::consts::TAU);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.7);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
    });
    d.upcast()
}
