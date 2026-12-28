//! Painel de informações e Visão rápida (tecla Espaço).
use super::acoes;
use super::comum::*;
use super::isolado;
use super::painel::Painel;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Prévia grande de um arquivo.
async fn figura(a: &Arq, lado: u32, pagina: u32) -> Option<gdk::Texture> {
    let (c, m) = (a.caminho()?, a.mime());
    if !isolado::tem_miniatura(&m) || !a.file.is_native() {
        return None;
    }
    gio::spawn_blocking(move || isolado::imagem(&c, &m, lado, pagina)).await.ok().flatten()
}

/// O que há numa pasta: nomes e tipos dos primeiros itens. Pastas vêm antes.
async fn conteudo_da_pasta(a: &Arq, max: usize) -> (Vec<Arq>, usize) {
    let Some(c) = a.caminho() else { return (vec![], 0) };
    let ocultos = super::config::cfg(|c| c.ocultos);
    let (v, n) = gio::spawn_blocking(move || {
        let mut v: Vec<(bool, String, std::path::PathBuf)> = std::fs::read_dir(c).into_iter().flatten().flatten().take(20_000)
            .filter(|e| ocultos || !e.file_name().as_encoded_bytes().starts_with(b".")).map(|e| (!e.file_type().is_ok_and(|t| t.is_dir()), e.file_name().to_string_lossy().to_lowercase(), e.path())).collect();
        v.sort();
        let n = v.len();
        (v.into_iter().take(max).map(|x| x.2).collect::<Vec<_>>(), n)
    }).await.unwrap_or_default();
    (v.iter().filter_map(|p| Arq::ler(&gio::File::for_path(p))).collect(), n)
}

/// Um item pequeno, com miniatura se houver.
fn miudo(a: &Arq, lado: i32) -> gtk::Stack {
    let pilha = gtk::Stack::new();
    let i = gtk::Image::new();
    if let Some(g) = a.info.icon() { i.set_from_gicon(&g) }
    i.set_pixel_size(lado);
    pilha.add_named(&i, Some("i"));
    let f = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).build();
    f.set_size_request(lado, lado);
    pilha.add_named(&f, Some("f"));
    if let Some(c) = a.caminho().filter(|_| !a.pasta() && super::config::cfg(|c| c.miniaturas)) {
        let p = pilha.downgrade();
        isolado::miniatura(&c, &a.file.uri(), &a.mime(), a.modificado(), a.tamanho() as i64, 256, move |t| {
            f.set_paintable(Some(&t));
            if let Some(p) = p.upgrade() { p.set_visible_child_name("f") }
        });
    }
    pilha
}

pub fn par(b: &gtk::Box, k: &str, v: &str) {
    let l = caixa(gtk::Orientation::Horizontal, 10, "par");
    let r = rotulo(k, "fraco");
    r.set_width_request(96);
    r.set_valign(gtk::Align::Start);
    l.append(&r);
    let t = rotulo(v, "");
    t.set_wrap(true);
    t.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    t.set_selectable(true);
    t.set_can_focus(false);
    t.set_hexpand(true);
    t.set_max_width_chars(60);
    t.set_width_chars(8);
    l.append(&t);
    b.append(&l);
}

fn com_miniatura(m: &str) -> bool {
    m.starts_with("video/") || m.starts_with("audio/") || m.starts_with("image/")
}

/// Lado direito da janela.
pub struct Info {
    pub raiz: gtk::Box,
    vez: Rc<Cell<u64>>,
    atual: RefCell<String>,
}

impl Info {
    pub fn novo() -> Self {
        let raiz = caixa(gtk::Orientation::Vertical, 0, "prev");
        raiz.set_hexpand(false);
        raiz.set_width_request(220);
        Info { raiz, vez: Default::default(), atual: Default::default() }
    }
    pub fn mostrar(&self, p: &Rc<Painel>, sel: &[Arq], colunas: bool) {
        let chave = format!("{:?}{}", sel.iter().take(50).map(|a| (a.file.uri(), a.modificado(), a.tamanho(), acoes::etiquetas(a))).collect::<Vec<_>>(), if sel.is_empty() { p.local().uri().to_string() + &p.total().to_string() } else { sel.len().to_string() });
        if *self.atual.borrow() == chave {
            return;
        }
        *self.atual.borrow_mut() = chave;
        let vez = self.vez.get() + 1;
        self.vez.set(vez);
        limpar(&self.raiz);
        let cab = caixa(gtk::Orientation::Horizontal, 0, "cab");
        cab.set_margin_start(-10);
        let t = rotulo(if colunas { "PRÉVIA" } else { "INFORMAÇÕES" }, "mono");
        t.set_hexpand(true);
        cab.append(&t);
        let x = botao("window-close", "Ocultar este painel (F11)", |_| { super::config::virar_painel(); super::atualizar_todas() });
        x.set_valign(gtk::Align::Center);
        cab.append(&x);
        self.raiz.append(&cab);
        let corpo = caixa(gtk::Orientation::Vertical, 0, "");
        let rol = gtk::ScrolledWindow::builder().child(&corpo).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
        self.raiz.append(&rol);
        let pilha = gtk::Stack::new();
        let ic = gtk::Image::builder().pixel_size(112).build();
        pilha.add_named(&ic, Some("i"));
        let foto = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).build();
        foto.add_css_class("foto");
        pilha.add_named(&foto, Some("f"));
        corpo.append(&moldura(&pilha, -1, 210));
        let titulo = |t: &str| {
            let l = rotulo(t, "h2");
            l.set_wrap(true);
            l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            l.set_margin_top(12);
            l.set_margin_bottom(8);
            l.set_max_width_chars(60);
            corpo.append(&l);
        };
        let [a] = sel else {
            if sel.is_empty() && e_pagina(&p.local()) {
                ic.set_from_gicon(&gio::ThemedIcon::from_names(&[if p.local().has_uri_scheme("rede") { "network-workgroup" } else { "computer" }, "folder"]));
                ic.set_pixel_size(112);
                titulo(&nome_do_local(&p.local()));
                let t = rotulo(if p.local().has_uri_scheme("rede") { "Escolha um aparelho encontrado ou conecte pelo endereço. A senha pode ficar no cofre do sistema." } else { "Clique com o botão direito num disco para verificar, corrigir, otimizar, testar ou formatar." }, "suave");
                t.set_wrap(true);
                corpo.append(&t);
            } else if sel.is_empty() {
                ic.set_icon_name(Some(if na_lixeira(&p.local()) { "user-trash" } else { "folder" }));
                titulo(&nome_do_local(&p.local()));
                par(&corpo, "Itens", &p.total().to_string());
                if let Some(c) = super::admin::comum(&p.local()).path() {
                    par(&corpo, "Lugar", &c.to_string_lossy());
                }
            } else {
                ic.set_icon_name(Some("folder-documents"));
                titulo(&format!("{} itens", sel.len()));
                par(&corpo, "Pastas", &sel.iter().filter(|a| a.pasta()).count().to_string());
                par(&corpo, "Arquivos", &sel.iter().filter(|a| !a.pasta()).count().to_string());
                par(&corpo, "Tamanho", &tamanho(sel.iter().filter(|a| !a.pasta()).map(|a| a.tamanho()).sum()));
            }
            return;
        };
        match a.info.icon() {
            Some(i) => ic.set_from_gicon(&i),
            None => ic.set_icon_name(Some("text-x-generic")),
        }
        ic.set_pixel_size(112);
        titulo(&a.nome());
        par(&corpo, "Tipo", &tipo(&a.mime(), a.pasta()));
        if !a.pasta() {
            par(&corpo, "Tamanho", &tamanho(a.tamanho()));
        }
        par(&corpo, "Modificado", &data(a.modificado()));
        if let Some(o) = a.info.attribute_byte_string("trash::orig-path") {
            par(&corpo, "Estava em", &o);
        }
        let e = acoes::etiquetas(a);
        if !e.is_empty() {
            par(&corpo, "Etiqueta", &e.join(", "));
        }
        let bts = caixa(gtk::Orientation::Horizontal, 8, "");
        bts.set_margin_top(10);
        if !na_lixeira(&a.file) {
            let (p1, a1) = (p.clone(), a.clone());
            let b = bt("Abrir", "pri", move |_| p1.abrir(std::slice::from_ref(&a1)));
            b.set_hexpand(true);
            bts.append(&b);
            if !a.pasta() {
                let (p1, a1) = (p.clone(), a.clone());
                bts.append(&bt("Ver grande", "", move |_| abrir(&p1, &a1)));
                if a.toca() && a.file.is_native() {
                    let (p1, a1) = (p.clone(), a.clone());
                    bts.append(&botao("media-playback-start", "Tocar no mini player", move |_| if let Some(j) = p1.janela() { j.tocar(&p1, &a1) }));
                }
            }
        }
        self.raiz.append(&bts);
        let (a, v, c) = (a.clone(), self.vez.clone(), corpo.downgrade());
        glib::spawn_future_local(async move {
            // Passar rápido pela lista não abre uma prévia para cada arquivo.
            glib::timeout_future(std::time::Duration::from_millis(120)).await;
            if v.get() != vez {
                return;
            }
            if a.pasta() && a.file.is_native() && !na_lixeira(&a.file) {
                // Prévia da pasta: o que há dentro, em miniaturas.
                let (l, n) = conteudo_da_pasta(&a, 12).await;
                if let (Some(c), true) = (c.upgrade(), v.get() == vez) {
                    par(&c, "Dentro", &if n == 0 { "Pasta vazia".into() } else { plural(n, "item", "itens") });
                    let g = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).max_children_per_line(6).min_children_per_line(3).homogeneous(true).row_spacing(6).build();
                    g.set_margin_top(10);
                    for x in &l {
                        let b = caixa(gtk::Orientation::Vertical, 3, "");
                        b.append(&miudo(x, 52));
                        let t = rotulo(&x.nome(), "suave");
                        t.set_halign(gtk::Align::Center);
                        t.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
                        t.set_max_width_chars(9);
                        b.append(&t);
                        b.set_tooltip_text(Some(&x.nome()));
                        g.append(&b);
                    }
                    c.append(&g);
                }
                return;
            }
            if let Some(t) = figura(&a, 720, 1).await {
                if v.get() == vez {
                    foto.set_paintable(Some(&t));
                    pilha.set_visible_child_name("f");
                }
            }
            if com_miniatura(&a.mime()) && a.file.is_native() {
                if let Some(cam) = a.caminho() {
                    let l = gio::spawn_blocking(move || isolado::midia(&cam)).await.unwrap_or_default();
                    if let (Some(c), true) = (c.upgrade(), v.get() == vez) {
                        let foto = a.mime().starts_with("image/");
                        l.iter().filter(|(k, _)| !(foto && k == "Duração")).for_each(|(k, x)| par(&c, k, x));
                    }
                }
            }
        });
    }
}

struct Rapida {
    win: gtk::Window,
    corpo: gtk::Box,
    titulo: gtk::Label,
    pe: gtk::Label,
    itens: Vec<Arq>,
    k: Cell<usize>,
    pag: Cell<u32>,
    pags: Cell<u32>,
    vez: Cell<u64>,
    virar: gtk::Box,
}

pub fn abrir(p: &Rc<Painel>, a: &Arq) {
    let Some(j) = p.janela() else { return };
    let mut itens = p.vizinhos();
    let k = itens.iter().position(|x| x.file.equal(&a.file)).unwrap_or_else(|| { itens = vec![a.clone()]; 0 });
    let (win, corpo) = super::dialogos::base(&a.nome(), Some(j.win.upcast_ref()), 1040, 680);
    corpo.set_margin_top(0);
    let titulo = win.titlebar().and_then(|t| t.first_child()).and_then(|b| b.first_child()).and_downcast::<gtk::Label>().unwrap();
    let area = caixa(gtk::Orientation::Vertical, 0, "");
    area.set_vexpand(true);
    corpo.append(&area);
    let pe = rotulo("", "suave");
    pe.set_hexpand(true);
    pe.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let baixo = caixa(gtk::Orientation::Horizontal, 8, "");
    baixo.set_margin_top(12);
    let virar = caixa(gtk::Orientation::Horizontal, 6, "");
    virar.set_visible(false);
    baixo.append(&pe);
    baixo.append(&virar);
    corpo.append(&baixo);
    let r = Rc::new(Rapida { win: win.clone(), corpo: area, titulo, pe, itens, k: Cell::new(k), pag: Cell::new(1), pags: Cell::new(1), vez: Cell::new(0), virar: virar.clone() });
    let r1 = r.clone();
    virar.append(&bt("Página anterior", "", move |_| r1.pagina(-1)));
    let r1 = r.clone();
    virar.append(&bt("Próxima página", "", move |_| r1.pagina(1)));
    let r1 = r.clone();
    baixo.append(&botao("go-previous", "Arquivo anterior", move |_| r1.andar(-1)));
    let r1 = r.clone();
    baixo.append(&botao("go-next", "Próximo arquivo", move |_| r1.andar(1)));
    let (r1, p1) = (r.clone(), p.clone());
    baixo.append(&bt("Abrir", "pri", move |_| {
        let a = r1.itens[r1.k.get()].clone();
        r1.win.close();
        p1.abrir(&[a]);
    }));
    let t = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
    let r1 = Rc::downgrade(&r);
    t.connect_key_pressed(move |_, k, _, _| {
        let Some(r) = r1.upgrade() else { return glib::Propagation::Proceed };
        match k {
            gdk::Key::space => r.win.close(),
            gdk::Key::Left | gdk::Key::Up => r.andar(-1),
            gdk::Key::Right | gdk::Key::Down => r.andar(1),
            gdk::Key::Page_Down => r.pagina(1),
            gdk::Key::Page_Up => r.pagina(-1),
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    });
    win.add_controller(t);
    r.mostrar();
    win.present();
}

impl Rapida {
    fn andar(self: &Rc<Self>, d: i32) {
        let n = self.itens.len() as i32;
        self.k.set((self.k.get() as i32 + d).rem_euclid(n) as usize);
        self.pag.set(1);
        self.pags.set(1);
        self.mostrar();
    }
    fn pagina(self: &Rc<Self>, d: i32) {
        let p = (self.pag.get() as i32 + d).clamp(1, self.pags.get() as i32) as u32;
        if p != self.pag.replace(p) {
            self.mostrar();
        }
    }
    fn mostrar(self: &Rc<Self>) {
        let vez = self.vez.get() + 1;
        self.vez.set(vez);
        let a = self.itens[self.k.get()].clone();
        self.titulo.set_label(&a.nome());
        self.pe.set_label(&format!("{} · {} · {} de {}", tipo(&a.mime(), false), tamanho(a.tamanho()), self.k.get() + 1, self.itens.len()));
        self.virar.set_visible(false);
        let r = self.clone();
        glib::spawn_future_local(async move {
            let w = r.conteudo(&a).await;
            if r.vez.get() == vez {
                limpar(&r.corpo);
                w.set_vexpand(true);
                r.corpo.append(&w);
                if r.pags.get() > 1 {
                    r.virar.set_visible(true);
                    r.pe.set_label(&format!("{} · página {} de {}", tamanho(a.tamanho()), r.pag.get(), r.pags.get()));
                }
            }
        });
    }
    async fn conteudo(&self, a: &Arq) -> gtk::Widget {
        let m = a.mime();
        let Some(c) = a.caminho() else { return self.simples(a, &[]) };
        if m == "application/pdf" && self.pags.get() == 1 {
            let c = c.clone();
            self.pags.set(gio::spawn_blocking(move || isolado::paginas(&c)).await.ok().flatten().unwrap_or(1));
        }
        if isolado::e_texto(&m) && m != "image/svg+xml" {
            let c = c.clone();
            if let Some(t) = gio::spawn_blocking(move || isolado::texto(&c)).await.ok().flatten() {
                let v = gtk::TextView::builder().editable(false).cursor_visible(false).wrap_mode(gtk::WrapMode::WordChar).left_margin(14).right_margin(14).top_margin(10).bottom_margin(10).build();
                v.buffer().set_text(&t);
                let r = gtk::ScrolledWindow::builder().child(&v).build();
                r.add_css_class("cartao");
                return r.upcast();
            }
        }
        if let Some(t) = figura(a, 1600, self.pag.get()).await {
            let f = gtk::Picture::builder().paintable(&t).content_fit(gtk::ContentFit::ScaleDown).build();
            return f.upcast();
        }
        let cx = |m: &str| ["zip", "7z", "rar", "tar", "compressed", "gzip", "xz", "zstd"].iter().any(|x| m.contains(x)) && !m.contains("opendocument") && !m.contains("openxml");
        if cx(&m) {
            let c = c.clone();
            if let Some(l) = gio::spawn_blocking(move || isolado::compactado(&c)).await.ok().flatten().filter(|l| !l.is_empty()) {
                let b = caixa(gtk::Orientation::Vertical, 0, "cartao");
                b.append(&rotulo(&format!("{} DENTRO DO ARQUIVO", if l.len() > 2000 { "MAIS DE 2.000".into() } else { plural(l.len(), "ITEM", "ITENS") }), "mono"));
                for (n, t, p) in l.iter().take(300) {
                    let h = caixa(gtk::Orientation::Horizontal, 10, "par");
                    h.append(&simbolo(if *p { "folder" } else { "document-new" }));
                    let r = rotulo(n, "");
                    r.set_hexpand(true);
                    r.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
                    h.append(&r);
                    h.append(&rotulo(&if *p { String::new() } else { tamanho(*t) }, "fraco"));
                    b.append(&h);
                }
                return gtk::ScrolledWindow::builder().child(&b).build().upcast();
            }
        }
        if a.toca() {
            let l = gio::spawn_blocking(move || isolado::midia(&c)).await.unwrap_or_default();
            return self.simples(a, &l);
        }
        self.simples(a, &[])
    }
    fn simples(&self, a: &Arq, l: &[(String, String)]) -> gtk::Widget {
        let b = caixa(gtk::Orientation::Vertical, 0, "");
        b.set_halign(gtk::Align::Center);
        b.set_valign(gtk::Align::Center);
        let i = gtk::Image::builder().pixel_size(128).build();
        if let Some(g) = a.info.icon() {
            i.set_from_gicon(&g);
            i.set_pixel_size(128);
        }
        b.append(&i);
        let t = rotulo(&a.nome(), "h2");
        t.set_halign(gtk::Align::Center);
        t.set_margin_top(14);
        t.set_margin_bottom(10);
        t.set_wrap(true);
        b.append(&t);
        l.iter().for_each(|(k, v)| par(&b, k, v));
        if l.is_empty() {
            b.append(&rotulo("Este tipo de arquivo não tem visão rápida.", "suave"));
        }
        b.upcast()
    }
}
