//! A janela principal: barra, abas, lateral, painéis e rodapé.
mod acoes;
mod admin;
mod aparencia;
mod balao;
mod comum;
mod config;
mod desfoque;
mod dialogos;
mod discos;
mod enviar;
mod escolher;
mod estilo;
mod fundo;
mod ia;
mod isolado;
mod lateral;
mod lista;
mod lugares;
mod marcas;
mod menu;
mod operacoes;
mod painel;
mod papel;
mod pasta;
mod preferencias;
mod servicos;
mod tocador;
mod verificar;
mod visao;
#[cfg(feature = "falhas")]
pub mod vigia;

use comum::*;
use config::{cfg, mudar, virar_painel, Exibicao, Inicio, Modo};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use painel::Painel;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

pub const ID: &str = "io.github.gurim.Files";
pub use comum::enganoso;

/// Janela de abrir ou salvar, pedida pelo serviço do portal.
pub fn escolher() -> glib::ExitCode {
    escolher::rodar()
}
/// A pessoa quer a nossa janela de abrir e salvar? Lido na hora, para valer sem reiniciar nada.
pub fn janela_ligada() -> bool {
    config::do_disco().escolher
}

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
    copia: lateral::Copia,
    obras: fundo::Faixa,
    recado: Cell<u64>,
    zoom: gtk::Scale,
    esvaziar: gtk::Button,
    divisa: [gtk::Paned; 2],
    /// Largura da janela na última vez que a divisa da direita foi posta: serve para saber se quem mexeu foi a pessoa.
    base_info: Cell<i32>,
    olho: gtk::Button,
    tocador: Rc<tocador::Tocador>,
    fechando: Cell<bool>,
    a_guardar: Cell<bool>,
    /// Só na janela de abrir e salvar.
    escolha: Option<escolher::Rodape>,
}

thread_local! {
    static JANELAS: RefCell<Vec<Rc<Janela>>> = const { RefCell::new(vec![]) };
}

fn cada(f: impl Fn(&Rc<Janela>)) {
    let v = JANELAS.with_borrow(|j| j.clone());
    v.iter().for_each(f);
}
/// Nenhuma janela de pastas aberta.
pub fn sem_janelas() -> bool {
    JANELAS.with_borrow(|v| v.iter().all(|j| !j.win.is_visible()))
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
/// A ordem mudou, numa pasta ou em todas.
pub fn nova_ordem() {
    cada_painel(|p| p.nova_ordem());
}
pub fn remontar() {
    cada_painel(|p| p.montar());
}
/// Refaz só as páginas “Meu computador” e “Rede”, quando um disco entra ou sai.
pub fn paginas() {
    cada_painel(|p| if p.local().has_uri_scheme("computador") { p.montar() });
}
/// Abre a pasta do arquivo, com ele marcado.
pub fn mostrar_na_pasta(f: &gio::File) {
    let (Some(j), Some(p)) = (JANELAS.with_borrow(|v| v.iter().find(|j| j.win.is_active()).or(v.first()).cloned()), f.parent()) else { return };
    j.nova_aba(&p);
    j.painel().destacar(f);
    j.win.present();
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

fn preparar() {
    if let Some(t) = gdk::Display::default() {
        gtk::IconTheme::for_display(&t).add_search_path(icones());
    }
    // Sem ícone de janela, de propósito: no Wayland, o GTK 4.22 solta duas vezes a memória dele quando uma janela já fechada
    // é liberada, e o programa inteiro caía no clique seguinte. A barra e a Dock usam o ícone do arquivo .desktop.
    estilo::iniciar();
}

/// Abre a pasta de cada item com ele marcado, numa aba da janela em uso ou numa janela nova.
fn mostrar(app: &gtk::Application, fs: &[gio::File], ver: bool) {
    let mut pastas: Vec<(gio::File, &gio::File)> = vec![];
    for f in fs {
        if let Some(p) = f.parent().filter(|p| !pastas.iter().any(|(x, _)| x.equal(p))) { pastas.push((p, f)) }
    }
    for (p, f) in pastas.into_iter().take(12) {
        let j = match JANELAS.with_borrow(|j| j.iter().find(|j| j.win.is_active()).or(j.last()).cloned()) {
            Some(j) => { j.nova_aba(&p); j.win.present(); j }
            None => Janela::nova(app, &p),
        };
        j.painel().destacar(f);
        if let (true, Some(a)) = (ver, Arq::ler(f)) { dialogos::propriedades(&[a], j.win.upcast_ref()) }
    }
}

/// `pedido`: o que mostrar e como (`mostrar`, `propriedades` ou vazio), quando outro programa pediu.
pub fn rodar(pedido: Option<(Vec<gio::File>, &'static str)>) -> glib::ExitCode {
    glib::set_application_name("Gurim Files");
    glib::set_prgname(Some(ID));
    let app = gtk::Application::builder().application_id(ID).flags(gio::ApplicationFlags::HANDLES_OPEN).build();
    app.connect_startup(|_| {
        preparar();
        #[cfg(feature = "falhas")]
        { vigia::iniciar(); vigia::ordens(); }
        isolado::limpar_antigas(false);
        operacoes::ouvir(|x| {
            cada(|j| j.copia.mostrar(x));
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
    let guardado = Rc::new(RefCell::new(pedido));
    let g = guardado.clone();
    app.connect_activate(move |app| {
        if let Some((f, como)) = g.borrow_mut().take() {
            return app.open(&f, como);
        }
        let v = inicio();
        a(app, &v[0]);
        if let Some(j) = JANELAS.with_borrow(|j| j.last().cloned()).filter(|_| v.len() > 1) {
            v[1..].iter().for_each(|f| j.nova_aba(f));
            j.ver_aba(0);
        }
    });
    app.connect_open(move |app, fs, como| {
        if matches!(como, "mostrar" | "propriedades") {
            return mostrar(app, fs, como == "propriedades");
        }
        for f in fs {
            // Só a própria pessoa, pelo menu, abre algo como administrador.
            let f = &admin::comum(f);
            if e_pagina(f) {
                abrir(app, f);
                continue;
            }
            if !f.is_native() && !na_lixeira(f) && f.find_enclosing_mount(gio::Cancellable::NONE).is_err() {
                abrir(app, &gio::File::for_uri(REDE));
                if let Some(j) = JANELAS.with_borrow(|j| j.last().cloned()) { lugares::de_fora(f, &j) }
                continue;
            }
            let pasta = f.query_file_type(gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE) == gio::FileType::Directory;
            if pasta {
                abrir(app, f);
            } else if let Some(p) = f.parent() {
                abrir(app, &p);
                cada(|j| if j.painel().local().equal(&p) { j.painel().destacar(f) });
            }
        }
    });
    let r = if guardado.borrow().is_some() {
        if let Err(e) = app.register(gio::Cancellable::NONE) {
            eprintln!("gurim-files: {}", e.message());
            return glib::ExitCode::FAILURE;
        }
        if app.is_remote() {
            if let Some((f, como)) = guardado.borrow_mut().take() { app.open(&f, como) }
            if let Some(c) = app.dbus_connection() { let _ = c.flush_sync(gio::Cancellable::NONE); }
            return glib::ExitCode::SUCCESS;
        }
        app.run_with_args::<&str>(&[])
    } else {
        app.run()
    };
    config::terminar();
    r
}

/// Onde a janela abre, conforme as Configurações. O que não existe mais vira a pasta pessoal.
fn inicio() -> Vec<gio::File> {
    let casa = || gio::File::for_path(glib::home_dir());
    let vale = |f: &gio::File| f.path().map_or(e_pagina(f), |p| p.is_dir());
    let v: Vec<gio::File> = cfg(|c| match c.inicio {
        Inicio::Casa => vec![],
        Inicio::Computador => vec![gio::File::for_uri(COMPUTADOR)],
        Inicio::Ultima => c.ultimas.iter().take(12).map(|u| gio::File::for_uri(u)).filter(vale).collect(),
        Inicio::Pasta => vec![gio::File::for_uri(&c.inicio_pasta)].into_iter().filter(vale).collect(),
    });
    if v.is_empty() { vec![casa()] } else { v }
}

impl Janela {
    pub fn nova(app: &gtk::Application, local: &gio::File) -> Rc<Self> {
        let (l, a) = cfg(|c| if escolher::ativo() { (c.esc_largura.clamp(760, 3000), c.esc_altura.clamp(480, 2000)) } else { (c.largura.clamp(760, 3000), c.altura.clamp(480, 2000)) });
        let win = gtk::ApplicationWindow::builder().application(app).title("Gurim Files").default_width(l).default_height(a).build();
        // O Gurim Desktop ignora quem pede para abrir maximizado, mas o GTK passa a achar que está: o botão só restauraria.
        if cfg(|c| c.maximizada) && !escolher::ativo() && !aparencia::no_gurim() {
            win.maximize();
        }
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
            pe: rotulo("", ""), livre: rotulo("", ""), copia: lateral::Copia::nova(), obras: fundo::Faixa::nova(), recado: Cell::new(0),
            esvaziar: bt("Esvaziar a lixeira", "", |b| if let Some(w) = b.root().and_downcast::<gtk::Window>() { dialogos::esvaziar(&w) }),
            zoom: gtk::Scale::with_range(gtk::Orientation::Horizontal, 48.0, 176.0, 8.0),
            divisa: [gtk::Paned::new(gtk::Orientation::Horizontal), gtk::Paned::new(gtk::Orientation::Horizontal)], base_info: Cell::new(0),
            olho: botao("painel-direito", "Mostrar ou ocultar o painel de informações (F11)", |_| { virar_painel(); atualizar_todas() }),
            tocador: tocador::Tocador::novo(), fechando: Cell::new(false), a_guardar: Cell::new(false), escolha: escolher::Rodape::novo(),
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
        let barra = caixa(gtk::Orientation::Horizontal, 6, "barra");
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
            let baixo = t.to_lowercase();
            if ["smb://", "sftp://", "ssh://", "ftp://", "ftps://", "dav://", "davs://"].iter().any(|x| baixo.starts_with(x)) {
                j.caminho.set_visible_child_name("m");
                return lugares::de_fora(&gio::File::for_uri(&t), &j);
            }
            let t = if t == "~" || t.starts_with("~/") { glib::home_dir().to_string_lossy().into_owned() + &t[1..] } else { t };
            let f = if t.starts_with('/') || ["trash:", "computador:", "rede:"].iter().any(|x| t.starts_with(x)) { gio::File::for_parse_name(&t) } else { j.painel().local().resolve_relative_path(&t) };
            if e_pagina(&f) || f.query_file_type(gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE) == gio::FileType::Directory {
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
            let nome = rotulo(t, "");
            nome.set_ellipsize(gtk::pango::EllipsizeMode::End);
            nome.set_width_chars(3);
            l.append(&nome);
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
        if self.escolha.is_none() {
            d.append(&botao("view-split-left-right", "Dividir a tela (F3)", com(|j| j.dividir(None))));
        }
        d.append(&self.olho);
        let j = Rc::downgrade(self);
        d.append(&botao("application-menu", "Menu", move |b| if let Some(j) = j.upgrade() { j.menu(b) }));
        barra.append(&d);
        let q = caixa(gtk::Orientation::Horizontal, 6, "");
        q.set_valign(gtk::Align::Center);
        for (ic, t, f) in [("window-minimize", "Minimizar", (|j| j.win.minimize()) as fn(&Rc<Janela>)),
            ("window-maximize", "Maximizar", |j| if j.win.is_maximized() { j.win.unmaximize() } else { j.win.maximize() }), ("window-close", "Fechar", |j| j.win.close())] {
            if self.escolha.is_some() && ic != "window-close" {
                continue;
            }
            let b = controle_janela(ic, t, com(f));
            q.append(&b);
        }
        let v = caixa(gtk::Orientation::Vertical, 0, "");
        if aparencia::barra_do_sistema() {
            // O KWin desenha o título e os botões; a barra do programa fica dentro da janela.
            v.append(&barra);
        } else {
            controles_na_barra(&barra, &q);
            self.win.set_titlebar(Some(&gtk::WindowHandle::builder().child(&barra).build()));
        }
        match &self.escolha {
            Some(e) => v.append(&e.faixa),
            None => v.append(&gtk::ScrolledWindow::builder().child(&self.faixa_abas).vscrollbar_policy(gtk::PolicyType::Never).hscrollbar_policy(gtk::PolicyType::External).build()),
        }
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
        self.pilha.set_hexpand(true);
        let area = gtk::Overlay::builder().child(&self.pilha).build();
        area.add_overlay(&self.tocador.raiz);
        let [fora, dentro] = &self.divisa;
        for p in &self.divisa {
            p.add_css_class("divisa");
            p.set_shrink_start_child(false);
            p.set_shrink_end_child(false);
        }
        fora.set_vexpand(true);
        let lado = caixa(gtk::Orientation::Vertical, 0, "");
        self.lateral.raiz.set_vexpand(true);
        lado.append(&self.lateral.raiz);
        lado.append(&self.obras.raiz);
        self.obras.mostrar();
        lado.append(&self.copia.raiz);
        self.copia.mostrar(operacoes::agora().as_ref());
        fora.set_start_child(Some(&lado));
        fora.set_resize_start_child(false);
        fora.set_end_child(Some(dentro));
        dentro.set_start_child(Some(&area));
        dentro.set_end_child(Some(&self.info.raiz));
        dentro.set_resize_end_child(false);
        fora.set_position(cfg(|c| c.larg_lateral.clamp(150, 480)));
        fora.connect_position_notify(|p| if p.width() > 0 { mudar(|c| c.larg_lateral = p.position()) });
        let j = Rc::downgrade(self);
        dentro.connect_max_position_notify(move |p| if let Some(j) = j.upgrade().filter(|j| j.base_info.get() == 0 && j.info.raiz.is_visible() && p.width() > 0) {
            glib::idle_add_local_once(move || j.por_info());
        });
        let j = Rc::downgrade(self);
        dentro.connect_position_notify(move |p| if let Some(j) = j.upgrade() {
            if j.base_info.get() == p.width() && p.width() > 0 && j.info.raiz.is_visible() {
                mudar(|c| c.larg_info = p.width() - p.position());
            } else if j.base_info.get() > 0 {
                j.base_info.set(p.width());
            }
        });
        v.append(fora);
        let r = caixa(gtk::Orientation::Horizontal, 18, "rodape");
        self.pe.set_hexpand(true);
        self.pe.set_ellipsize(gtk::pango::EllipsizeMode::End);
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
        self.esvaziar.set_valign(gtk::Align::Center);
        self.esvaziar.set_visible(false);
        self.esvaziar.add_css_class("baixo");
        r.append(&self.esvaziar);
        r.append(&self.zoom);
        r.append(&self.livre);
        v.append(&r);
        if let Some(e) = &self.escolha {
            v.append(&e.pe);
            e.ligar(self);
        }
        self.win.set_child(Some(&v));
        // Clicar num lugar vazio, dentro ou fora da lista, desfaz a seleção.
        let g = gtk::GestureClick::new();
        let j = Rc::downgrade(self);
        g.connect_released(move |g, _, x, y| {
            let (Some(j), Some(w)) = (j.upgrade(), g.widget()) else { return };
            let m = g.current_event_state();
            if menu::aberto() || m.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SHIFT_MASK) {
                return;
            }
            let mut p = w.pick(x, y, gtk::PickFlags::DEFAULT);
            while let Some(x) = p.filter(|x| *x != w) {
                // Num item, num botão ou no painel de informações, a seleção continua.
                if x.is::<gtk::Button>() || x.is::<gtk::Editable>() || x.is::<gtk::Range>() || x.is::<gtk::Scrollbar>() || x.has_css_class("celula") || x.has_css_class("linha") || x.has_css_class("prev") || x.has_css_class("tocador")
                    || x.has_css_class("escolher-pe") || x.css_name() == "row" || x.css_name() == "child" && x.first_child().is_some_and(|c| c.has_css_class("celula") || c.has_css_class("linha")) {
                    return;
                }
                p = x.parent();
            }
            j.painel().desmarcar();
        });
        v.add_controller(g);

        self.teclas();
        let j = Rc::downgrade(self);
        self.win.connect_close_request(move |w| {
            let Some(eu) = j.upgrade() else { return glib::Propagation::Proceed };
            if eu.escolha.is_some() {
                eu.tocador.fechar();
                eu.guardar();
                escolher::desistir();
                JANELAS.with_borrow_mut(|v| v.clear());
                return glib::Propagation::Proceed;
            }
            let n = eu.abas.borrow().len();
            if n > 1 && cfg(|c| c.confirmar_fechar && c.inicio != Inicio::Ultima) && !eu.fechando.get() {
                let (e1, w1) = (Rc::downgrade(&eu), w.clone());
                dialogos::perguntar(w.upcast_ref(), "Fechar a janela?", &format!("Há {n} abas abertas."), "Fechar tudo", "pri", move || if let Some(j) = e1.upgrade() { j.fechando.set(true); w1.close() });
                return glib::Propagation::Stop;
            }
            eu.tocador.fechar();
            eu.guardar();
            if operacoes::ocupado() {
                // A cópia continua, à vista, e o programa só sai quando ela terminar.
                operacoes::mostrar();
            }
            let j = j.clone();
            glib::idle_add_local_once(move || {
                JANELAS.with_borrow_mut(|v| v.retain(|x| !j.upgrade().is_some_and(|j| Rc::ptr_eq(&j, x))));
                fundo::sem_ninguem_vendo();
            });
            glib::Propagation::Proceed
        });
    }

    /// Dá ao painel da direita a largura que a pessoa escolheu.
    fn por_info(&self) {
        let p = &self.divisa[1];
        if p.width() > 0 && self.info.raiz.is_visible() {
            self.base_info.set(-1);
            p.set_position((p.width() - cfg(|c| c.larg_info.clamp(220, 700))).max(300));
            self.base_info.set(p.width());
        }
    }
    pub fn tocar(self: &Rc<Self>, p: &Rc<Painel>, a: &Arq) {
        self.tocador.abrir(p, a);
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
        if self.escolha.is_some() && !self.abas.borrow().is_empty() {
            return self.painel().ir(f);
        }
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
        if self.escolha.is_some() {
            return;
        }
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
        if self.escolha.is_some() {
            let p = self.painel();
            if !e_pagina(&p.local()) {
                menu::fundo(&p, &p.local(), b.upcast_ref(), b.width() as f64 / 2.0, b.height() as f64);
            }
            return;
        }
        let m = menu::Menu::novo();
        m.item("window-new", "Nova janela", "Ctrl+N", move || if let Some(a) = app() { a.activate(); });
        let j = self.clone();
        m.item("tab-new", "Nova aba", "Ctrl+T", move || j.nova_aba(&j.painel().local()));
        m.risco();
        m.item("edit-undo", "Desfazer", "Ctrl+Z", operacoes::desfazer).set_sensitive(operacoes::pode_desfazer());
        m.item("view-refresh", "Operações em andamento", "", operacoes::mostrar);
        m.risco();
        let (o, p) = cfg(|c| (c.ocultos, c.painel));
        let local = self.painel().local();
        if !e_pagina(&local) {
            m.sub(Some(simbolo("view-sort-ascending")), "Ordenar por", |s| menu::ordem(s, &local));
        }
        m.marca(o, "Mostrar ocultos", move || { mudar(|c| c.ocultos = !o); reordenar() });
        m.marca(p, "Painel de informações", move || { mudar(|c| c.painel = !p); atualizar_todas() });
        m.risco();
        let w = self.win.clone();
        m.item("configure", "Configurações", "Ctrl+,", move || preferencias::abrir(w.upcast_ref(), ""));
        let w = self.win.clone();
        m.item("application-menu", "Menu de contexto…", "", move || preferencias::abrir(w.upcast_ref(), "Menu de contexto"));
        let w = self.win.clone();
        m.item("color-picker", "Aparência da janela…", "", move || preferencias::abrir(w.upcast_ref(), "Aparência"));
        let w = self.win.clone();
        m.item("help-about", "Sobre", "", move || dialogos::sobre(w.upcast_ref()));
        m.abrir(b.upcast_ref(), b.width() as f64 / 2.0, b.height() as f64);
    }

    /// Pastas abertas e tamanho da janela, para a próxima vez.
    fn guardar(&self) {
        if self.escolha.is_some() {
            let (l, a) = (self.win.width(), self.win.height());
            if l > 0 && !self.win.is_maximized() && cfg(|c| (c.esc_largura, c.esc_altura) != (l, a)) {
                mudar(|c| (c.esc_largura, c.esc_altura) = (l, a));
            }
            return;
        }
        let ult: Vec<String> = self.abas.borrow().iter().filter_map(|a| a.paineis.borrow().first().map(|p| p.local().uri().to_string())).filter(|u| u.starts_with("file:") || u.starts_with("computador:")).collect();
        let max = self.win.is_maximized();
        let (l, a) = if max || self.win.width() == 0 { cfg(|c| (c.largura, c.altura)) } else { (self.win.width(), self.win.height()) };
        if cfg(|c| c.ultimas != ult || c.maximizada != max || (c.largura, c.altura) != (l, a)) {
            mudar(|c| { c.ultimas = ult; c.maximizada = max; (c.largura, c.altura) = (l, a) });
        }
    }

    pub fn atualizar(self: &Rc<Self>) {
        if self.abas.borrow().is_empty() {
            return;
        }
        // Ao desligar o computador a janela não é avisada: guarda pouco depois de cada mudança.
        if !self.a_guardar.replace(true) {
            let j = Rc::downgrade(self);
            glib::timeout_add_seconds_local_once(2, move || if let Some(j) = j.upgrade() {
                j.a_guardar.set(false);
                j.guardar();
            });
        }
        let p = self.painel();
        let (local, (modo, forma)) = (p.local(), p.modo());
        if self.escolha.is_none() {
            self.win.set_title(Some(&format!("{} — Gurim Files", nome_do_local(&local))));
        }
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
        self.esvaziar.set_visible(self.escolha.is_none() && na_lixeira(&local) && p.total() > 0);
        self.migalhas(&local);
        if self.escolha.is_none() {
            self.desenhar_abas();
        }
        self.lateral.marcar(&local);
        let aba = self.aba();
        let dois = aba.paineis.borrow().len() > 1;
        for (k, x) in aba.paineis.borrow().iter().enumerate() {
            if dois && k == aba.ativo.get() { x.raiz.add_css_class("painel-ativo") } else { x.raiz.remove_css_class("painel-ativo") }
        }
        let sel = p.selecao();
        // Em janela estreita, os arquivos têm preferência sobre o painel.
        let cabe = config::painel() && !dois && (self.win.width() == 0 || self.win.width() >= 980);
        if self.info.raiz.is_visible() != cabe {
            self.info.raiz.set_visible(cabe);
            if cabe {
                self.base_info.set(0);
                let j = Rc::downgrade(self);
                glib::idle_add_local_once(move || if let Some(j) = j.upgrade() { j.por_info() });
            }
        }
        if config::painel() { self.olho.add_css_class("on") } else { self.olho.remove_css_class("on") }
        self.olho.set_sensitive(!dois);
        if cabe {
            self.info.mostrar(&p, &sel, modo == Modo::Colunas);
        }
        if let Some(e) = &self.escolha {
            e.atualizar(&local, &sel);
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
            self.pe.set_label(&if e_pagina(&local) { String::new() } else { t });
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
        let inteiro = cfg(|c| c.caminho_completo);
        let mut v = vec![local.clone()];
        while let Some(p) = v.last().filter(|f| inteiro || !f.equal(&casa)).and_then(|f| f.parent()) {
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
            if !e_pagina(f) && !na_lixeira(f) {
                lateral::alvo(&b, self, f, None);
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
            let i = match a.paineis.borrow().first().map(|p| p.local()) { Some(f) if admin::e(&f) => simbolo("escudo"), Some(f) if e_pagina(&f) => simbolo(if f.has_uri_scheme("rede") { "network-server" } else { "computador" }), _ => gtk::Image::from_icon_name("folder") };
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
            // Arrastar por cima de uma aba abre a aba; soltar nela leva para a pasta dela.
            let j = Rc::downgrade(self);
            let ver: Rc<dyn Fn()> = Rc::new(move || if let Some(j) = j.upgrade() { j.ver_aba(k) });
            if let Some(f) = a.paineis.borrow().first().map(|p| p.local()).filter(|f| !e_pagina(f)) {
                lateral::alvo(&b, self, &f, Some(ver));
            }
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
        if self.escolha.is_some() {
            match (t.to_lower(), c, s, a) {
                (K::Escape, ..) | (K::w, true, false, false) => { self.win.close(); return true }
                (K::t | K::n, true, false, false) | (K::Tab | K::ISO_Left_Tab | K::comma, true, _, false) | (K::F3 | K::F4, false, _, false) | (K::Return, false, false, true) => return true,
                (K::c | K::x | K::v | K::z, true, _, false) | (K::F2 | K::Delete, false, _, false) => return !escrevendo,
                (K::a, true, false, false) if !escrevendo && escolher::um_so() => return true,
                _ => {}
            }
        }
        let w: gtk::Window = self.win.clone().upcast();
        let na_pagina = e_pagina(&p.local());
        match (t.to_lower(), c, s, a) {
            (K::t, true, false, false) => self.nova_aba(&p.local()),
            (K::w, true, false, false) => self.fechar_aba(self.atual.get()),
            (K::n, true, false, false) => if let Some(x) = app() { x.activate(); },
            (K::Menu, false, _, false) | (K::F10, false, true, false) => p.menu_do_teclado(),
            (K::n, true, true, false) | (K::F10, false, false, false) if na_pagina => {}
            (K::v, true, false, false) if na_pagina => return false,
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
            (K::F11, false, _, false) => { virar_painel(); atualizar_todas() }
            (K::F4, false, _, false) => if let Some(d) = p.local().path().filter(|_| !admin::e(&p.local())) { acoes::terminal(&d) },
            (K::Left, false, _, true) => p.voltar(),
            (K::Right, false, _, true) => p.avancar(),
            (K::Up, false, _, true) => p.subir(),
            _ if escrevendo => return false,
            (K::BackSpace, false, false, false) => p.voltar(),
            (K::c, true, false, false) => acoes::copiar(&p.selecao(), false),
            (K::x, true, false, false) => acoes::copiar(&p.selecao(), true),
            (K::v, true, false, false) => acoes::colar(&p.local()),
            (K::c, true, true, false) => acoes::copiar_texto(&p.selecao().iter().filter_map(|a| if admin::e(&a.file) { Some(admin::caminho(&a.file)) } else { a.caminho() }).map(|c| c.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n")),
            (K::z, true, false, false) => operacoes::desfazer(),
            (K::a, true, false, false) => p.selecionar_tudo(),
            (K::F2, false, _, false) => dialogos::renomear(&p, &p.selecao()),
            (K::Delete, false, false, false) => acoes::lixeira(&p.selecao(), &w),
            (K::Delete, false, true, false) => acoes::apagar(&p.selecao(), &w),
            (K::Return, false, false, true) => {
                let s = p.selecao();
                if na_pagina || s.is_empty() && admin::e(&p.local()) { return true }
                dialogos::propriedades(&if s.is_empty() { Arq::ler(&p.local()).into_iter().collect() } else { s }, &w)
            }
            (K::space, false, false, false) => match &p.selecao()[..] {
                [x] if !x.pasta() => visao::abrir(&p, x),
                [] if self.tocador.aberto() => self.tocador.alternar(),
                _ => return false,
            },
            _ => {
                // Começar a escrever já procura na pasta.
                if let Some(x) = t.to_unicode().filter(|x| !c && !a && !na_pagina && x.is_alphanumeric()) {
                    self.abrir_busca(Some(x));
                    return true;
                }
                return false;
            }
        }
        true
    }
}
