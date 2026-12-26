//! Menus do botão direito, no desenho da skill: ícone, texto e atalho, com submenus ao lado.
use super::acoes::{self, ETIQUETAS};
use super::comum::*;
use super::config::{cfg, mudar, Ordem};
use super::operacoes::{self, Trabalho};
use super::painel::Painel;
use super::{dialogos, servicos, visao};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::rc::Rc;

pub struct Menu {
    pub pop: gtk::Popover,
    caixa: gtk::Box,
}

impl Menu {
    pub fn novo() -> Self {
        let pop = gtk::Popover::builder().has_arrow(false).autohide(true).build();
        pop.add_css_class("gf");
        let caixa = caixa(gtk::Orientation::Vertical, 0, "");
        caixa.set_width_request(230);
        pop.set_child(Some(&caixa));
        Menu { pop, caixa }
    }
    fn botao(&self, ic: Option<gtk::Image>, t: &str, atalho: &str) -> gtk::Button {
        let b = gtk::Button::new();
        b.add_css_class("mi");
        let l = caixa(gtk::Orientation::Horizontal, 10, "");
        l.append(&ic.unwrap_or_else(|| simbolo("vazio")));
        let r = rotulo(t, "");
        r.set_hexpand(true);
        r.set_ellipsize(gtk::pango::EllipsizeMode::End);
        r.set_max_width_chars(38);
        l.append(&r);
        if !atalho.is_empty() {
            l.append(&rotulo(atalho, "fraco"));
        }
        b.set_child(Some(&l));
        self.caixa.append(&b);
        b
    }
    pub fn item(&self, ic: &str, t: &str, atalho: &str, f: impl Fn() + 'static) -> gtk::Button {
        self.com_imagem(Some(simbolo(ic)), t, atalho, f)
    }
    pub fn com_imagem(&self, ic: Option<gtk::Image>, t: &str, atalho: &str, f: impl Fn() + 'static) -> gtk::Button {
        let b = self.botao(ic, t, atalho);
        let p = self.pop.downgrade();
        b.connect_clicked(move |_| {
            // Fecha o menu inteiro, inclusive os de fora.
            let mut w = p.upgrade().map(|p| p.upcast::<gtk::Widget>());
            while let Some(x) = w {
                let pai = x.parent();
                if let Some(p) = x.downcast_ref::<gtk::Popover>() {
                    p.popdown();
                }
                w = pai;
            }
            f();
        });
        b
    }
    pub fn marca(&self, sim: bool, t: &str, f: impl Fn() + 'static) {
        self.com_imagem(Some(simbolo(if sim { "dialog-ok-apply" } else { "vazio" })), t, "", f);
    }
    pub fn risco(&self) {
        if self.caixa.last_child().is_some_and(|c| !c.is::<gtk::Separator>()) {
            self.caixa.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        }
    }
    pub fn rotulo(&self, t: &str) {
        self.caixa.append(&rotulo(&t.to_uppercase(), "rot"));
    }
    pub fn sub(&self, ic: Option<gtk::Image>, t: &str, montar: impl FnOnce(&Menu)) {
        let b = self.botao(ic, t, "›");
        let m = Menu::novo();
        montar(&m);
        m.pop.set_position(gtk::PositionType::Right);
        m.pop.set_parent(&b);
        // Os outros submenus deste menu fecham quando este abre.
        let (p, irmaos) = (m.pop.downgrade(), self.caixa.downgrade());
        let abrir = Rc::new(move || {
            let (Some(p), Some(c)) = (p.upgrade(), irmaos.upgrade()) else { return };
            let mut f = c.first_child();
            while let Some(x) = f {
                let mut g = x.first_child();
                while let Some(y) = g {
                    if let Some(o) = y.downcast_ref::<gtk::Popover>() {
                        if *o != p {
                            o.popdown();
                        }
                    }
                    g = y.next_sibling();
                }
                f = x.next_sibling();
            }
            p.popup();
        });
        let a = abrir.clone();
        b.connect_clicked(move |_| a());
        let e = gtk::EventControllerMotion::new();
        let quando = Rc::new(std::cell::Cell::new(0u32));
        let (q, a) = (quando.clone(), abrir);
        e.connect_enter(move |_, _, _| {
            let n = q.get() + 1;
            q.set(n);
            let (q, a) = (q.clone(), a.clone());
            glib::timeout_add_local_once(std::time::Duration::from_millis(180), move || if q.get() == n { a() });
        });
        e.connect_leave(move |_| quando.set(quando.get() + 1));
        b.add_controller(e);
        let p = m.pop.clone();
        b.connect_destroy(move |_| if p.parent().is_some() { p.unparent() });
    }
    pub fn abrir(self, onde: &gtk::Widget, x: f64, y: f64) {
        if let Some(s) = self.caixa.last_child().filter(|c| c.is::<gtk::Separator>()) {
            self.caixa.remove(&s);
        }
        self.pop.set_parent(onde);
        self.pop.set_halign(gtk::Align::Start);
        self.pop.set_position(gtk::PositionType::Bottom);
        self.pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        self.pop.connect_closed(|p| {
            // Depois do clique ser entregue.
            let p = p.clone();
            glib::idle_add_local_once(move || if p.parent().is_some() { p.unparent() });
        });
        self.pop.popup();
    }
}

fn icone_do_tema(n: &str) -> Option<gtk::Image> {
    let i = gtk::Image::from_icon_name(n);
    i.set_pixel_size(17);
    Some(i)
}

/// Clique em um ou mais itens.
pub fn itens(p: &Rc<Painel>, a: Vec<Arq>, onde: &gtk::Widget, x: f64, y: f64) {
    let (Some(um), Some(j)) = (a.first().cloned(), p.janela()) else { return };
    let m = Menu::novo();
    let w = j.win.clone();
    if na_lixeira(&um.file) {
        let f: Vec<_> = a.iter().map(|a| a.file.clone()).collect();
        m.item("edit-undo", "Restaurar", "", move || operacoes::por("Restaurando da lixeira".into(), Trabalho::Restaurar(f.clone()), None));
        m.risco();
        let (a2, w2) = (a.clone(), w.clone());
        m.item("edit-delete", "Apagar para sempre…", "", move || acoes::apagar(&a2, w2.upcast_ref()));
        return m.abrir(onde, x, y);
    }
    let so = a.len() == 1;
    let (p1, a1) = (p.clone(), a.clone());
    m.item("document-open", "Abrir", "Enter", move || p1.abrir(&a1));
    if so && um.pasta() {
        let (j1, f) = (j.clone(), um.file.clone());
        m.item("tab-new", "Abrir em nova aba", "Ctrl+T", move || j1.nova_aba(&f));
        let (j1, f) = (j.clone(), um.file.clone());
        m.item("view-split-left-right", "Abrir ao lado", "F3", move || j1.dividir(Some(&f)));
    }
    if !um.pasta() && cfg(|c| c.menu_abrir_com) {
        let (a1, w1) = (a.clone(), w.clone());
        m.sub(Some(simbolo("document-open")), "Abrir com", move |s| {
            for app in gio::AppInfo::recommended_for_type(&a1[0].mime()).into_iter().take(8) {
                let im = app.icon().map(|i| { let g = gtk::Image::from_gicon(&i); g.set_pixel_size(17); g });
                let a = a1.clone();
                s.com_imagem(im, app.name().as_ref(), "", move || acoes::abrir_com(&app, &a));
            }
            s.risco();
            s.item("list-add", "Outro aplicativo…", "", move || dialogos::abrir_com(&a1, w1.upcast_ref()));
        });
    }
    if so && !um.pasta() {
        let (p1, a1) = (p.clone(), um.clone());
        m.item("view-preview", "Visão rápida", "Espaço", move || visao::abrir(&p1, &a1));
    }
    m.risco();
    let a1 = a.clone();
    m.item("edit-cut", "Recortar", "Ctrl+X", move || acoes::copiar(&a1, true));
    let a1 = a.clone();
    m.item("edit-copy", "Copiar", "Ctrl+C", move || acoes::copiar(&a1, false));
    if so && um.pasta() {
        let f = um.file.clone();
        m.item("edit-paste", "Colar dentro", "", move || acoes::colar(&f)).set_sensitive(acoes::pode_colar());
    }
    let (p1, a1) = (p.clone(), a.clone());
    m.item("edit-rename", if so { "Renomear…" } else { "Renomear vários…" }, "F2", move || dialogos::renomear(&p1, &a1));
    m.risco();
    if cfg(|c| c.menu_gurim) {
        servicos::por_no_menu(&m, &a);
    }
    let a1 = a.clone();
    m.sub(Some(simbolo("bookmark-new")), "Etiqueta", move |s| {
        for (n, _) in ETIQUETAS {
            let a = a1.clone();
            s.marca(a.iter().all(|a| acoes::etiquetas(a).iter().any(|t| t == n)), n, move || acoes::etiquetar(&a, n));
        }
    });
    if so && um.pasta() {
        let u = um.file.uri().to_string();
        let ja = cfg(|c| c.fixados.contains(&u));
        m.item("pin", if ja { "Tirar da lateral" } else { "Fixar na lateral" }, "", move || {
            mudar(|c| if ja { c.fixados.retain(|x| *x != u) } else { c.fixados.push(u.clone()) });
            super::refazer_laterais();
        });
        if let (true, Some(c)) = (cfg(|c| c.menu_terminal), um.caminho()) {
            m.item("utilities-terminal", "Abrir terminal aqui", "F4", move || acoes::terminal(&c));
        }
    }
    let t = a.iter().filter_map(|a| a.caminho()).map(|c| c.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n");
    m.item("link", "Copiar caminho", "Ctrl+Shift+C", move || acoes::copiar_texto(&t));
    m.risco();
    let (a1, w1) = (a.clone(), w.clone());
    m.item("user-trash", "Mover para a lixeira", "Del", move || acoes::lixeira(&a1, w1.upcast_ref()));
    let (a1, w1) = (a.clone(), w.clone());
    m.item("edit-delete", "Apagar para sempre…", "Shift+Del", move || acoes::apagar(&a1, w1.upcast_ref()));
    m.risco();
    m.item("document-properties", "Propriedades", "Alt+Enter", move || dialogos::propriedades(&a, w.upcast_ref()));
    m.abrir(onde, x, y);
}

/// Clique no espaço vazio da pasta.
pub fn fundo(p: &Rc<Painel>, local: &gio::File, onde: &gtk::Widget, x: f64, y: f64) {
    let Some(j) = p.janela() else { return };
    let m = Menu::novo();
    let w = j.win.clone();
    if na_lixeira(local) {
        m.item("edit-delete", "Esvaziar a lixeira…", "", move || dialogos::esvaziar(w.upcast_ref()));
        return m.abrir(onde, x, y);
    }
    let (p1, f) = (p.clone(), local.clone());
    m.item("folder-new", "Criar pasta…", "F10", move || dialogos::criar(&p1, &f, true));
    let (p1, f) = (p.clone(), local.clone());
    m.item("document-new", "Criar arquivo de texto…", "", move || dialogos::criar(&p1, &f, false));
    m.risco();
    let f = local.clone();
    m.item("edit-paste", "Colar", "Ctrl+V", move || acoes::colar(&f)).set_sensitive(acoes::pode_colar());
    m.item("edit-undo", "Desfazer", "Ctrl+Z", operacoes::desfazer).set_sensitive(operacoes::pode_desfazer());
    let p1 = p.clone();
    m.item("edit-select-all", "Selecionar tudo", "Ctrl+A", move || p1.selecionar_tudo());
    m.risco();
    m.sub(Some(simbolo("view-sort-ascending")), "Ordenar por", |s| {
        let (o, inv, pp) = cfg(|c| (c.ordem, c.inverso, c.pastas_primeiro));
        for (n, v) in [("Nome", Ordem::Nome), ("Data", Ordem::Data), ("Tamanho", Ordem::Tamanho), ("Tipo", Ordem::Tipo)] {
            s.marca(o == v, n, move || { mudar(|c| c.ordem = v); super::reordenar() });
        }
        s.risco();
        s.marca(inv, "Ordem inversa", move || { mudar(|c| c.inverso = !inv); super::reordenar() });
        s.marca(pp, "Pastas primeiro", move || { mudar(|c| c.pastas_primeiro = !pp); super::reordenar() });
    });
    let oc = cfg(|c| c.ocultos);
    m.marca(oc, "Mostrar ocultos", move || { mudar(|c| c.ocultos = !oc); super::reordenar() });
    if let (true, Some(c)) = (cfg(|c| c.menu_terminal), local.path()) {
        m.item("utilities-terminal", "Abrir terminal aqui", "F4", move || acoes::terminal(&c));
    }
    m.risco();
    let f = local.clone();
    m.item("document-properties", "Propriedades da pasta", "", move || if let Some(a) = Arq::ler(&f) { dialogos::propriedades(&[a], w.upcast_ref()) });
    m.abrir(onde, x, y);
}

/// Arquivos soltos em uma pasta: sempre pergunta, para nada mudar de lugar sem querer.
pub fn soltar(destino: &gio::File, f: Vec<gio::File>, onde: &gtk::Widget, x: f64, y: f64) {
    let Some(d) = destino.path() else { return };
    if f.iter().any(|a| a.equal(destino)) {
        return;
    }
    let m = Menu::novo();
    m.rotulo(&nome_do_local(destino));
    let (d1, f1) = (d.clone(), f.clone());
    m.item("edit-copy", "Copiar para cá", "", move || if let Some(c) = acoes::caminhos(&f1) { operacoes::levar(crate::motor::Tipo::Copiar, c, d1.clone()) });
    if !f.iter().all(|a| a.parent().is_some_and(|p| p.equal(destino))) {
        m.item("go-next", "Mover para cá", "", move || if let Some(c) = acoes::caminhos(&f) { operacoes::levar(crate::motor::Tipo::Mover, c, d.clone()) });
    }
    m.risco();
    m.item("window-close", "Cancelar", "Esc", || {});
    m.abrir(onde, x, y);
}

pub fn icone(n: &str) -> Option<gtk::Image> {
    icone_do_tema(n)
}
