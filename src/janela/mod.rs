//! A janela principal: barra, abas, lateral, painéis e rodapé.
mod acoes;
mod aparencia;
mod comum;
mod config;
mod desfoque;
mod dialogos;
mod estilo;
mod isolado;
mod lateral;
mod lista;
mod menu;
mod operacoes;
mod painel;
mod pasta;
mod preferencias;
mod servicos;
mod visao;

use comum::*;
use config::{cfg, mudar, Exibicao, Modo};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use painel::Painel;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

pub const ID: &str = "io.github.gurim.Files";

/// "0.1.0-beta.1" vira "0.1.0 beta 1".
pub fn versao() -> String {
    env!("CARGO_PKG_VERSION").replace("-beta.", " beta ")
}

struct Aba {
    raiz: gtk::Paned,
    paineis: RefCell<Vec<Rc<Painel>>>,
    ativo: Cell<usize>,
}

pub struct Janela {
    pub win: gtk::ApplicationWindow,
    pilha: gtk::Stack,
    abas: RefCell<Vec<Rc<Aba>>>,
    atual: Cell<usize>,
    faixa_abas: gtk::Box,
    caminho: gtk::Stack,
    migalhas: gtk::Box,
    endereco: gtk::Entry,
    nav: [gtk::Button; 3],
    modos: gtk::Box,
    formas: gtk::Box,
    busca: gtk::Box,
    procurar: gtk::Entry,
    fundo: gtk::CheckButton,
    lateral: lateral::Lateral,
    info: visao::Info,
    pe: gtk::Label,
    livre: gtk::Label,
    andamento: gtk::Button,
    recado: Cell<u64>,
    zoom: gtk::Scale,
}

thread_local! {
    static JANELAS: RefCell<Vec<Rc<Janela>>> = const { RefCell::new(vec![]) };
}

fn cada(f: impl Fn(&Rc<Janela>)) {
    let v = JANELAS.with_borrow(|j| j.clone());
    v.iter().for_each(f);
}
fn cada_painel(f: impl Fn(&Rc<Painel>)) {
    cada(|j| { let abas = j.abas.borrow().clone(); abas.iter().for_each(|a| { let p = a.paineis.borrow().clone(); p.iter().for_each(&f) }) });
}
pub fn app() -> Option<gtk::Application> {
    gio::Application::default().and_downcast()
}
pub fn redesenhar() {
    cada_painel(|p| p.refazer());
}
pub fn reordenar() {
    redesenhar();
}
pub fn remontar() {
    cada_painel(|p| p.montar());
}
pub fn atualizar_todas() {
    cada(|j| j.atualizar());
}
pub fn refazer_laterais() {
    cada(|j| j.lateral.refazer(j));
}
/// Mensagem curta no rodapé.
pub fn recado(t: &str) {
    cada(|j| {
        let n = j.recado.get() + 1;
        j.recado.set(n);
        j.pe.set_label(t);
        let j = Rc::downgrade(j);
        glib::timeout_add_seconds_local_once(9, move || {
            if let Some(j) = j.upgrade().filter(|j| j.recado.get() == n) {
                j.recado.set(0);
                j.atualizar();
            }
        });
    });
}

/// Pasta dos ícones do programa. Em teste, a do código-fonte.
fn icones() -> std::path::PathBuf {
    #[cfg(debug_assertions)]
    if let Some(p) = std::env::var_os("GURIM_FILES_DADOS") {
        return std::path::Path::new(&p).join("icones");
    }
    "/usr/share/gurim-files/icones".into()
}

pub fn rodar() -> glib::ExitCode {
    glib::set_application_name("Gurim Files");
    glib::set_prgname(Some(ID));
    let app = gtk::Application::builder().application_id(ID).flags(gio::ApplicationFlags::HANDLES_OPEN).build();
    app.connect_startup(|_| {
        if let Some(t) = gdk::Display::default() {
            gtk::IconTheme::for_display(&t).add_search_path(icones());
        }
        gtk::Window::set_default_icon_name("gurim-files");
        estilo::iniciar();
        isolado::limpar_antigas();
        operacoes::ouvir(|x| {
            cada(|j| match &x {
                Some((t, f)) => {
                    j.andamento.set_label(&format!("{t} · {:.0}%", f * 100.0));
                    j.andamento.set_visible(true);
                }
                None => j.andamento.set_visible(false),
            })
        });
    });
    let primeira = Rc::new(Cell::new(true));
    let abrir = Rc::new(move |app: &gtk::Application, f: &gio::File| {
        Janela::nova(app, f);
        if primeira.replace(false) {
            glib::idle_add_local_once(operacoes::conferir_interrompidas);
        }
    });
    let a = abrir.clone();
    app.connect_activate(move |app| a(app, &gio::File::for_path(glib::home_dir())));
    app.connect_open(move |app, fs, _| {
        for f in fs {
            let pasta = f.query_file_type(gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE) == gio::FileType::Directory;
            if pasta {
                abrir(app, f);
            } else if let Some(p) = f.parent() {
                abrir(app, &p);
                cada(|j| if j.painel().local().equal(&p) { j.painel().destacar(f) });
            }
        }
    });
    app.run()
}

impl Janela {
    pub fn nova(app: &gtk::Application, local: &gio::File) -> Rc<Self> {
        let (l, a) = cfg(|c| (c.largura.clamp(760, 3000), c.altura.clamp(480, 2000)));
        let win = gtk::ApplicationWindow::builder().application(app).title("Gurim Files").default_width(l).default_height(a).build();
        win.add_css_class("gf");
        win.set_size_request(760, 480);
        let nada = |_: &gtk::Button| {};
        let nav = [botao("go-previous", "Voltar (Alt+←)", nada), botao("go-next", "Avançar (Alt+→)", nada), botao("go-up", "Pasta acima (Alt+↑)", nada)];
        let j = Rc::new(Janela {
            win: win.clone(), pilha: gtk::Stack::new(), abas: Default::default(), atual: Cell::new(0),
            faixa_abas: caixa(gtk::Orientation::Horizontal, 0, "abas"), caminho: gtk::Stack::builder().hexpand(true).valign(gtk::Align::Center).build(),
            migalhas: caixa(gtk::Orientation::Horizontal, 0, ""), endereco: gtk::Entry::new(), nav,
            modos: caixa(gtk::Orientation::Horizontal, 0, "seg"), formas: caixa(gtk::Orientation::Horizontal, 0, "seg"),
            busca: caixa(gtk::Orientation::Horizontal, 10, "barra"), procurar: gtk::Entry::builder().placeholder_text("Procurar nesta pasta").hexpand(true).build(),
            fundo: gtk::CheckButton::with_label("Procurar também nas subpastas"), lateral: lateral::Lateral::nova(), info: visao::Info::novo(),
            pe: rotulo("", ""), livre: rotulo("", ""), andamento: gtk::Button::new(), recado: Cell::new(0),
            zoom: gtk::Scale::with_range(gtk::Orientation::Horizontal, 48.0, 176.0, 8.0),
        });
        j.montar();
        JANELAS.with_borrow_mut(|v| v.push(j.clone()));
        j.nova_aba(local);
        j.lateral.refazer(&j);
        desfoque::acompanhar(win.upcast_ref());
        win.present();
        j
    }

    fn montar(self: &Rc<Self>) {
        let fraca = Rc::downgrade(self);
        let com = move |f: fn(&Rc<Janela>)| { let j = fraca.clone(); move |_: &gtk::Button| if let Some(j) = j.upgrade() { f(&j) } };
        let barra = caixa(gtk::Orientation::Horizontal, 10, "barra");
        for (b, f) in self.nav.iter().zip([(|j| j.painel().voltar()) as fn(&Rc<Janela>), |j| j.painel().avancar(), |j| j.painel().subir()]) {
            b.connect_clicked(com(f));
        }
        let n = caixa(gtk::Orientation::Horizontal, 2, "");
        n.set_valign(gtk::Align::Center);
        self.nav.iter().for_each(|b| n.append(b));
        barra.append(&n);

        self.caminho.add_css_class("cam");
        let area = caixa(gtk::Orientation::Horizontal, 4, "");
        area.append(&simbolo("user-home"));
        self.migalhas.set_hexpand(true);
        area.append(&self.migalhas);
        self.caminho.add_named(&area, Some("m"));
        self.endereco.add_css_class("nu");
        self.caminho.add_named(&self.endereco, Some("e"));
        let g = gtk::GestureClick::new();
        let j = Rc::downgrade(self);
        g.connect_released(move |_, _, _, _| if let Some(j) = j.upgrade() { j.editar_caminho() });
        area.add_controller(g);
        let j = Rc::downgrade(self);
        self.endereco.connect_activate(move |e| {
            let Some(j) = j.upgrade() else { return };
            let t = e.text().trim().to_string();
            let t = if t == "~" || t.starts_with("~/") { glib::home_dir().to_string_lossy().into_owned() + &t[1..] } else { t };
            let f = if t.starts_with('/') || t.starts_with("trash:") { gio::File::for_parse_name(&t) } else { j.painel().local().resolve_relative_path(&t) };
            if f.query_file_type(gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE) == gio::FileType::Directory {
                j.caminho.set_visible_child_name("m");
                j.painel().ir(&f);
            } else {
                recado("Não achei essa pasta.");
            }
        });
        let foco = gtk::EventControllerFocus::new();
        let c = self.caminho.downgrade();
        foco.connect_leave(move |_| if let Some(c) = c.upgrade() { c.set_visible_child_name("m") });
        self.endereco.add_controller(foco);
        barra.append(&self.caminho);

        for (k, (ic, t)) in [("view-list-icons", "Tradicional"), ("view-file-columns", "Colunas")].into_iter().enumerate() {
            let b = gtk::Button::new();
            let l = caixa(gtk::Orientation::Horizontal, 7, "");
            l.append(&simbolo(ic));
            l.append(&rotulo(t, ""));
            b.set_child(Some(&l));
            b.set_tooltip_text(Some(if k == 0 { "Modo Tradicional" } else { "Modo Colunas (Ctrl+4)" }));
            b.connect_clicked(com(if k == 0 { |j| j.modo(Modo::Tradicional, None) } else { |j| j.modo(Modo::Colunas, None) }));
            self.modos.append(&b);
        }
        self.modos.set_valign(gtk::Align::Center);
        barra.append(&self.modos);
        for (ic, t, f) in [("view-list-icons", "Ícones (Ctrl+1)", (|j| j.modo(Modo::Tradicional, Some(Exibicao::Icones))) as fn(&Rc<Janela>)),
            ("view-list-details", "Compacto (Ctrl+2)", |j| j.modo(Modo::Tradicional, Some(Exibicao::Compacto))),
            ("view-list-tree", "Detalhes (Ctrl+3)", |j| j.modo(Modo::Tradicional, Some(Exibicao::Detalhes)))] {
            self.formas.append(&botao(ic, t, com(f)));
        }
        self.formas.set_valign(gtk::Align::Center);
        barra.append(&self.formas);
        let d = caixa(gtk::Orientation::Horizontal, 2, "");
        d.append(&botao("edit-find", "Procurar (Ctrl+F)", com(|j| j.abrir_busca(None))));
        d.append(&botao("view-split-left-right", "Dividir a tela (F3)", com(|j| j.dividir(None))));
        let j = Rc::downgrade(self);
        d.append(&botao("application-menu", "Menu", move |b| if let Some(j) = j.upgrade() { j.menu(b) }));
        barra.append(&d);
        let q = caixa(gtk::Orientation::Horizontal, 6, "");
        q.set_valign(gtk::Align::Center);
        for (ic, t, f) in [("window-minimize", "Minimizar", (|j| j.win.minimize()) as fn(&Rc<Janela>)),
            ("window-maximize", "Maximizar", |j| if j.win.is_maximized() { j.win.unmaximize() } else { j.win.maximize() }), ("window-close", "Fechar", |j| j.win.close())] {
            let b = botao(ic, t, com(f));
            b.add_css_class("jan");
            q.append(&b);
        }
        let v = caixa(gtk::Orientation::Vertical, 0, "");
        if aparencia::barra_do_sistema() {
            // O KWin desenha o título e os botões; a barra do programa fica dentro da janela.
            v.append(&barra);
        } else {
            barra.append(&q);
            self.win.set_titlebar(Some(&gtk::WindowHandle::builder().child(&barra).build()));
        }
        let ra = gtk::ScrolledWindow::builder().child(&self.faixa_abas).vscrollbar_policy(gtk::PolicyType::Never).hscrollbar_policy(gtk::PolicyType::External).build();
        v.append(&ra);
        self.busca.set_visible(false);
        self.busca.append(&simbolo("edit-find"));
        self.procurar.set_valign(gtk::Align::Center);
        self.busca.append(&self.procurar);
        self.busca.append(&self.fundo);
        self.busca.append(&botao("window-close", "Fechar a busca (Esc)", com(|j| j.fechar_busca())));
        let j = Rc::downgrade(self);
        let espera = Rc::new(Cell::new(0u32));
        let buscar = Rc::new(move || {
            let n = espera.get() + 1;
            espera.set(n);
            let (j, e) = (j.clone(), espera.clone());
            glib::timeout_add_local_once(std::time::Duration::from_millis(160), move || {
                let Some(j) = j.upgrade().filter(|j| e.get() == n && j.busca.is_visible()) else { return };
                let t = j.procurar.text();
                if j.fundo.is_active() { j.painel().buscar(&t) } else { j.painel().filtrar(&t) }
            });
        });
        let b = buscar.clone();
        self.procurar.connect_changed(move |_| b());
        let j = Rc::downgrade(self);
        self.fundo.connect_toggled(move |f| {
            if let Some(j) = j.upgrade() {
                if !f.is_active() {
                    j.painel().montar();
                }
            }
            buscar()
        });
        v.append(&self.busca);
        let h = caixa(gtk::Orientation::Horizontal, 0, "");
        h.set_vexpand(true);
        h.append(&self.lateral.raiz);
        self.pilha.set_hexpand(true);
        h.append(&self.pilha);
        h.append(&self.info.raiz);
        v.append(&h);
        let r = caixa(gtk::Orientation::Horizontal, 18, "rodape");
        self.pe.set_hexpand(true);
        self.pe.set_ellipsize(gtk::pango::EllipsizeMode::End);
        self.andamento.set_visible(false);
        self.andamento.connect_clicked(|_| operacoes::mostrar());
        self.zoom.set_width_request(130);
        self.zoom.set_draw_value(false);
        self.zoom.set_valign(gtk::Align::Center);
        self.zoom.set_value(cfg(|c| c.tamanho) as f64);
        self.zoom.set_tooltip_text(Some("Tamanho dos ícones"));
        self.zoom.connect_value_changed(|z| {
            let v = (z.value() / 8.0).round() as i32 * 8;
            if v != cfg(|c| c.tamanho) {
                mudar(|c| c.tamanho = v);
                remontar();
            }
        });
        r.append(&self.pe);
        r.append(&self.andamento);
        r.append(&self.zoom);
        r.append(&self.livre);
        v.append(&r);
        self.win.set_child(Some(&v));

        self.teclas();
        let j = Rc::downgrade(self);
        self.win.connect_close_request(move |w| {
            if !w.is_maximized() {
                mudar(|c| (c.largura, c.altura) = (w.width(), w.height()));
            }
            if operacoes::ocupado() {
                // A cópia continua, à vista, e o programa só sai quando ela terminar.
                operacoes::mostrar();
            }
            let j = j.clone();
            glib::idle_add_local_once(move || JANELAS.with_borrow_mut(|v| v.retain(|x| !j.upgrade().is_some_and(|j| Rc::ptr_eq(&j, x)))));
            glib::Propagation::Proceed
        });
    }

    fn aba(&self) -> Rc<Aba> {
        let a = self.abas.borrow();
        a[self.atual.get().min(a.len() - 1)].clone()
    }
    pub fn painel(&self) -> Rc<Painel> {
        let a = self.aba();
        let p = a.paineis.borrow();
        p[a.ativo.get().min(p.len() - 1)].clone()
    }
    pub fn ativar_painel(self: &Rc<Self>, p: &Rc<Painel>) {
        let Some(a) = self.abas.borrow().get(self.atual.get()).cloned() else { return };
        let k = a.paineis.borrow().iter().position(|x| Rc::ptr_eq(x, p));
        if let Some(k) = k.filter(|k| *k != a.ativo.get()) {
            a.ativo.set(k);
            self.atualizar();
        }
    }

    pub fn nova_aba(self: &Rc<Self>, f: &gio::File) {
        let raiz = gtk::Paned::new(gtk::Orientation::Horizontal);
        let p = Painel::novo(self, f);
        raiz.set_start_child(Some(&p.raiz));
        raiz.set_shrink_start_child(false);
        raiz.set_shrink_end_child(false);
        self.pilha.add_child(&raiz);
        self.abas.borrow_mut().push(Rc::new(Aba { raiz, paineis: RefCell::new(vec![p]), ativo: Cell::new(0) }));
        self.ver_aba(self.abas.borrow().len() - 1);
    }
    fn ver_aba(self: &Rc<Self>, k: usize) {
        let Some(a) = self.abas.borrow().get(k).cloned() else { return };
        self.busca.set_visible(false);
        self.atual.set(k);
        self.pilha.set_visible_child(&a.raiz);
        self.atualizar();
    }
    fn fechar_aba(self: &Rc<Self>, k: usize) {
        if self.abas.borrow().len() < 2 {
            return self.win.close();
        }
        let a = self.abas.borrow_mut().remove(k);
        self.pilha.remove(&a.raiz);
        let n = self.abas.borrow().len();
        let t = self.atual.get();
        self.ver_aba(if t > k || t >= n { t.saturating_sub(1) } else { t });
    }

    pub fn dividir(self: &Rc<Self>, f: Option<&gio::File>) {
        let a = self.aba();
        if a.paineis.borrow().len() > 1 {
            if let Some(f) = f {
                a.ativo.set(1 - a.ativo.get());
                return self.painel().ir(f);
            }
            // Fecha o lado que não está em uso.
            let fica = self.painel();
            a.raiz.set_start_child(gtk::Widget::NONE);
            a.raiz.set_end_child(gtk::Widget::NONE);
            a.raiz.set_start_child(Some(&fica.raiz));
            *a.paineis.borrow_mut() = vec![fica];
            a.ativo.set(0);
        } else {
            let p = Painel::novo(self, &f.cloned().unwrap_or_else(|| self.painel().local()));
            a.raiz.set_end_child(Some(&p.raiz));
            // Depois de o painel de informações sair, para os dois lados ficarem iguais.
            let (r, pi) = (a.raiz.clone(), self.pilha.clone());
            glib::timeout_add_local_once(std::time::Duration::from_millis(60), move || r.set_position(pi.width() / 2));
            a.paineis.borrow_mut().push(p);
            a.ativo.set(1);
        }
        self.atualizar();
    }

    fn modo(self: &Rc<Self>, m: Modo, e: Option<Exibicao>) {
        let p = self.painel();
        let (_, atual) = p.modo();
        p.mudar_modo(m, e.unwrap_or(atual));
        self.atualizar();
    }

    fn editar_caminho(&self) {
        self.endereco.set_text(&self.painel().local().parse_name());
        self.caminho.set_visible_child_name("e");
        self.endereco.grab_focus();
    }
    fn abrir_busca(&self, c: Option<char>) {
        self.busca.set_visible(true);
        self.procurar.grab_focus();
        if let Some(c) = c {
            self.procurar.set_text(&c.to_string());
            self.procurar.set_position(-1);
        }
    }
    fn fechar_busca(&self) {
        self.busca.set_visible(false);
        self.procurar.set_text("");
        if self.fundo.is_active() { self.painel().montar() } else { self.painel().filtrar("") }
        self.painel().raiz.child_focus(gtk::DirectionType::TabForward);
    }

    fn menu(self: &Rc<Self>, b: &gtk::Button) {
        let m = menu::Menu::novo();
        let j = self.clone();
        m.item("window-new", "Nova janela", "Ctrl+N", move || if let Some(a) = app() { Janela::nova(&a, &j.painel().local()); });
        let j = self.clone();
        m.item("tab-new", "Nova aba", "Ctrl+T", move || j.nova_aba(&j.painel().local()));
        m.risco();
        m.item("edit-undo", "Desfazer", "Ctrl+Z", operacoes::desfazer).set_sensitive(operacoes::pode_desfazer());
        m.item("view-refresh", "Operações em andamento", "", operacoes::mostrar);
        m.risco();
        let (o, p) = cfg(|c| (c.ocultos, c.painel));
        m.marca(o, "Mostrar ocultos", move || { mudar(|c| c.ocultos = !o); reordenar() });
        m.marca(p, "Painel de informações", move || { mudar(|c| c.painel = !p); atualizar_todas() });
        m.risco();
        let w = self.win.clone();
        m.item("configure", "Configurações", "Ctrl+,", move || preferencias::abrir(w.upcast_ref(), ""));
        let w = self.win.clone();
        m.item("color-picker", "Aparência da janela…", "", move || preferencias::abrir(w.upcast_ref(), "Aparência"));
        let w = self.win.clone();
        m.item("help-about", "Sobre", "", move || dialogos::sobre(w.upcast_ref()));
        m.abrir(b.upcast_ref(), b.width() as f64 / 2.0, b.height() as f64);
    }

    pub fn atualizar(self: &Rc<Self>) {
        if self.abas.borrow().is_empty() {
            return;
        }
        let p = self.painel();
        let (local, (modo, forma)) = (p.local(), p.modo());
        self.win.set_title(Some(&format!("{} — Gurim Files", nome_do_local(&local))));
        let (a, b, c) = p.pode();
        [a, b, c].into_iter().zip(&self.nav).for_each(|(x, w)| w.set_sensitive(x));
        let marcar = |b: &gtk::Box, k: usize| {
            let (mut i, mut w) = (0, b.first_child());
            while let Some(x) = w {
                if i == k { x.add_css_class("on") } else { x.remove_css_class("on") }
                w = x.next_sibling();
                i += 1;
            }
        };
        marcar(&self.modos, (modo == Modo::Colunas) as usize);
        marcar(&self.formas, match forma { Exibicao::Icones => 0, Exibicao::Compacto => 1, _ => 2 });
        self.formas.set_visible(modo == Modo::Tradicional);
        self.zoom.set_visible(modo == Modo::Tradicional && forma == Exibicao::Icones);
        self.migalhas(&local);
        self.desenhar_abas();
        self.lateral.marcar(&local);
        let aba = self.aba();
        let dois = aba.paineis.borrow().len() > 1;
        for (k, x) in aba.paineis.borrow().iter().enumerate() {
            if dois && k == aba.ativo.get() { x.raiz.add_css_class("painel-ativo") } else { x.raiz.remove_css_class("painel-ativo") }
        }
        let sel = p.selecao();
        // Em janela estreita, os arquivos têm preferência sobre o painel.
        let cabe = cfg(|c| c.painel) && !dois && (self.win.width() == 0 || self.win.width() >= 980);
        self.info.raiz.set_visible(cabe);
        if cabe {
            self.info.mostrar(&p, &sel, modo == Modo::Colunas);
        }
        if self.recado.get() == 0 {
            let mut t = plural(p.total() as usize, "item", "itens");
            if !sel.is_empty() {
                t += &format!(" · {}", plural(sel.len(), "selecionado", "selecionados"));
                let b: u64 = sel.iter().filter(|a| !a.pasta()).map(|a| a.tamanho()).sum();
                if b > 0 {
                    t += &format!(" · {}", tamanho(b));
                }
            }
            self.pe.set_label(&t);
        }
        self.livre.set_label(&lateral::livre(&local).map(|(l, _)| format!("{} livres", tamanho(l))).unwrap_or_default());
    }

    fn migalhas(self: &Rc<Self>, local: &gio::File) {
        let u = local.uri();
        if self.migalhas.widget_name() == u {
            return;
        }
        self.migalhas.set_widget_name(&u);
        self.caminho.set_visible_child_name("m");
        limpar(&self.migalhas);
        let casa = gio::File::for_path(glib::home_dir());
        let mut v = vec![local.clone()];
        while let Some(p) = v.last().filter(|f| !f.equal(&casa)).and_then(|f| f.parent()) {
            v.push(p);
        }
        v.reverse();
        let corta = v.len().saturating_sub(5);
        if corta > 0 {
            self.migalhas.append(&rotulo("…", "fraco"));
        }
        for (k, f) in v.iter().enumerate().skip(corta) {
            if k > 0 {
                self.migalhas.append(&rotulo("›", "fraco"));
            }
            let b = gtk::Button::new();
            let l = rotulo(&nome_do_local(f), "");
            l.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            l.set_width_chars(if k + 1 == v.len() { 8 } else { 3 }.min(nome_do_local(f).chars().count() as i32));
            l.set_max_width_chars(26);
            b.set_child(Some(&l));
            if k + 1 == v.len() {
                b.add_css_class("on");
            }
            let (j, f) = (Rc::downgrade(self), f.clone());
            b.connect_clicked(move |_| if let Some(j) = j.upgrade() { j.painel().ir(&f) });
            self.migalhas.append(&b);
        }
    }

    fn desenhar_abas(self: &Rc<Self>) {
        let chave = self.abas.borrow().iter().map(|a| a.paineis.borrow().iter().map(|p| p.local().uri().to_string()).collect::<Vec<_>>().join("|")).collect::<Vec<_>>().join("\n") + &self.atual.get().to_string();
        if self.faixa_abas.widget_name() == chave {
            return;
        }
        self.faixa_abas.set_widget_name(&chave);
        limpar(&self.faixa_abas);
        for (k, a) in self.abas.borrow().iter().enumerate() {
            let b = caixa(gtk::Orientation::Horizontal, 8, if k == self.atual.get() { "aba on" } else { "aba" });
            let i = gtk::Image::from_icon_name("folder");
            i.set_pixel_size(16);
            b.append(&i);
            let t = a.paineis.borrow().iter().map(|p| nome_do_local(&p.local())).collect::<Vec<_>>().join(" | ");
            let l = rotulo(&t, "");
            l.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            l.set_width_chars(t.chars().count().min(24) as i32);
            b.append(&l);
            let j = Rc::downgrade(self);
            b.append(&botao("window-close", "Fechar aba (Ctrl+W)", move |_| if let Some(j) = j.upgrade() { j.fechar_aba(k) }));
            let g = gtk::GestureClick::builder().button(0).build();
            let j = Rc::downgrade(self);
            g.connect_released(move |g, _, _, _| if let Some(j) = j.upgrade() { if g.current_button() == 2 { j.fechar_aba(k) } else { j.ver_aba(k) } });
            b.add_controller(g);
            self.faixa_abas.append(&b);
        }
        let j = Rc::downgrade(self);
        let mais = botao("list-add", "Nova aba (Ctrl+T)", move |_| if let Some(j) = j.upgrade() { j.nova_aba(&j.painel().local()) });
        mais.set_margin_start(8);
        self.faixa_abas.append(&mais);
    }

    fn teclas(self: &Rc<Self>) {
        let k = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        let j: Weak<Janela> = Rc::downgrade(self);
        k.connect_key_pressed(move |_, t, _, m| {
            let Some(j) = j.upgrade() else { return glib::Propagation::Proceed };
            if j.tecla(t, m) { glib::Propagation::Stop } else { glib::Propagation::Proceed }
        });
        self.win.add_controller(k);
    }

    fn tecla(self: &Rc<Self>, t: gdk::Key, m: gdk::ModifierType) -> bool {
        use gdk::Key as K;
        let (c, s, a) = (m.contains(gdk::ModifierType::CONTROL_MASK), m.contains(gdk::ModifierType::SHIFT_MASK), m.contains(gdk::ModifierType::ALT_MASK));
        let escrevendo = gtk::prelude::GtkWindowExt::focus(&self.win).is_some_and(|w| w.is::<gtk::Text>() || w.is::<gtk::TextView>());
        let p = self.painel();
        if t == K::Escape && self.busca.is_visible() {
            self.fechar_busca();
            return true;
        }
        if t == K::Escape && self.caminho.visible_child_name().as_deref() == Some("e") {
            self.caminho.set_visible_child_name("m");
            p.raiz.child_focus(gtk::DirectionType::TabForward);
            return true;
        }
        let w: gtk::Window = self.win.clone().upcast();
        match (t.to_lower(), c, s, a) {
            (K::t, true, false, false) => self.nova_aba(&p.local()),
            (K::w, true, false, false) => self.fechar_aba(self.atual.get()),
            (K::n, true, false, false) => if let Some(x) = app() { Janela::nova(&x, &p.local()); },
            (K::n, true, true, false) | (K::F10, false, false, false) => dialogos::criar(&p, &p.local(), true),
            (K::Tab | K::ISO_Left_Tab, true, _, false) => {
                let n = self.abas.borrow().len();
                self.ver_aba((self.atual.get() + if s { n - 1 } else { 1 }) % n);
            }
            (K::f, true, false, false) => self.abrir_busca(None),
            (K::l, true, false, false) => self.editar_caminho(),
            (K::h, true, false, false) => { mudar(|c| c.ocultos = !c.ocultos); reordenar() }
            (K::comma, true, _, false) => preferencias::abrir(&w, ""),
            (K::_1, true, _, false) => self.modo(Modo::Tradicional, Some(Exibicao::Icones)),
            (K::_2, true, _, false) => self.modo(Modo::Tradicional, Some(Exibicao::Compacto)),
            (K::_3, true, _, false) => self.modo(Modo::Tradicional, Some(Exibicao::Detalhes)),
            (K::_4, true, _, false) => self.modo(Modo::Colunas, None),
            (K::F3, false, _, false) => self.dividir(None),
            (K::F5, false, _, false) => p.montar(),
            (K::F11, false, _, false) => { mudar(|c| c.painel = !c.painel); atualizar_todas() }
            (K::F4, false, _, false) => if let Some(d) = p.local().path() { acoes::terminal(&d) },
            (K::Left, false, _, true) => p.voltar(),
            (K::Right, false, _, true) => p.avancar(),
            (K::Up, false, _, true) => p.subir(),
            _ if escrevendo => return false,
            (K::BackSpace, false, false, false) => p.voltar(),
            (K::c, true, false, false) => acoes::copiar(&p.selecao(), false),
            (K::x, true, false, false) => acoes::copiar(&p.selecao(), true),
            (K::v, true, false, false) => acoes::colar(&p.local()),
            (K::c, true, true, false) => acoes::copiar_texto(&p.selecao().iter().filter_map(|a| a.caminho()).map(|c| c.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n")),
            (K::z, true, false, false) => operacoes::desfazer(),
            (K::a, true, false, false) => p.selecionar_tudo(),
            (K::F2, false, _, false) => dialogos::renomear(&p, &p.selecao()),
            (K::Delete, false, false, false) => acoes::lixeira(&p.selecao(), &w),
            (K::Delete, false, true, false) => acoes::apagar(&p.selecao(), &w),
            (K::Return, false, false, true) => {
                let s = p.selecao();
                dialogos::propriedades(&if s.is_empty() { Arq::ler(&p.local()).into_iter().collect() } else { s }, &w)
            }
            (K::space, false, false, false) => match &p.selecao()[..] {
                [x] if !x.pasta() => visao::abrir(&p, x),
                _ => return false,
            },
            _ => {
                // Começar a escrever já procura na pasta.
                if let Some(x) = t.to_unicode().filter(|x| !c && !a && x.is_alphanumeric()) {
                    self.abrir_busca(Some(x));
                    return true;
                }
                return false;
            }
        }
        true
    }
}
