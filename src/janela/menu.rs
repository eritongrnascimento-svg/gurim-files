//! Menus do botão direito, no desenho da skill: ícone, texto e atalho, com submenus ao lado.
use super::acoes::{self, ETIQUETAS};
use super::comum::*;
use super::config::{cfg, mudar, no_menu, ordem_de, ordenar, Ordem, Soltar};
use super::operacoes::{self, Trabalho};
use super::painel::Painel;
use super::{admin, dialogos, enviar, ia, marcas, papel, servicos, verificar, visao};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::Cell;
use std::rc::Rc;

pub struct Menu {
    pub pop: gtk::Popover,
    caixa: gtk::Box,
    rolo: gtk::ScrolledWindow,
}

/// Área útil na escala lógica do monitor. O painel flutuante da Ilha pode
/// ocupar a borda sem reservar uma zona exclusiva no compositor.
fn area_gurim(raiz: &gtk::Window) -> Option<(gdk::Rectangle, i32, i32)> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    if !std::env::var("XDG_CURRENT_DESKTOP").ok()?.split(':').any(|n| n == "Gurim") {
        return None;
    }
    let socket = std::env::var_os("UMBRIEL_SOCKET")?;
    let consulta = |cmd: &str| -> Option<serde_json::Value> {
        let mut s = UnixStream::connect(&socket).ok()?;
        let prazo = Some(Duration::from_millis(25));
        s.set_read_timeout(prazo).ok()?;
        s.set_write_timeout(prazo).ok()?;
        writeln!(s, r#"{{"cmd":"{cmd}"}}"#).ok()?;
        let mut resposta = String::new();
        BufReader::new(std::io::Read::take(s, 1024 * 1024)).read_line(&mut resposta).ok()?;
        serde_json::from_str::<serde_json::Value>(&resposta).ok()?.get("ok").cloned()
    };
    let inteiro = |v: &serde_json::Value| i32::try_from(v.as_i64()?).ok();
    let janelas = consulta("windows")?;
    let janela = janelas.as_array()?.iter()
        .filter(|j| j["pid"].as_u64() == Some(std::process::id() as u64))
        .max_by_key(|j| (j["focused"].as_bool().unwrap_or(false), j["active"].as_bool().unwrap_or(false)))?;
    let telas = consulta("outputs")?;
    let tela = telas.as_array()?.iter().find(|t| t["name"] == janela["output"])?;
    let util = &tela["usable_area"];
    let x = inteiro(&util["x"])?;
    let mut topo = inteiro(&util["y"])?;
    let largura = inteiro(&util["width"])?;
    let mut base = topo.checked_add(inteiro(&util["height"])?)?;
    let centro = inteiro(&tela["position"]["y"])?.checked_add(inteiro(&tela["logical_size"]["height"])? / 2)?;
    if let Some(camadas) = consulta("layers") {
        for c in camadas.as_array()? {
            if c["output"] != tela["name"] || c["namespace"] != "dock" || c["mapped"] != true {
                continue;
            }
            let y = inteiro(&c["y"])?;
            let fim = y.checked_add(inteiro(&c["h"])?)?;
            if fim <= centro {
                topo = topo.max(fim);
            } else if y >= centro {
                base = base.min(y);
            }
        }
    }
    if base <= topo || largura <= 0 {
        return None;
    }
    let superficie = raiz.surface()?;
    let dx = (superficie.width() - inteiro(&janela["w"])?) / 2;
    let dy = (superficie.height() - inteiro(&janela["h"])?) / 2;
    Some((gdk::Rectangle::new(x, topo, largura, base - topo),
          inteiro(&janela["x"])? - dx, inteiro(&janela["y"])? - dy))
}

// O popover ainda está oculto antes de popup(). Medir o filho visível
// e reservar a borda e o espaçamento do estilo do menu.
const MOLDURA: i32 = 14;

fn posicionar(pop: &gtk::Popover, rolo: &gtk::ScrolledWindow, pai: &gtk::Widget, pt: (f64, f64)) {
    let Some(raiz) = pai.root().and_downcast::<gtk::Window>() else { return };
    let Some(ponto) = pai.compute_point(&raiz, &gtk::graphene::Point::new(pt.0 as f32, pt.1 as f32)) else { return };
    let (x, y) = (ponto.x() as i32, ponto.y() as i32);
    let (area, ox, oy) = area_gurim(&raiz).unwrap_or_else(|| {
        // Fora do Gurim, a posição global não é exposta pelo Wayland.
        // A janela fornece a referência local e o compositor ajusta o popup.
        (gdk::Rectangle::new(0, 0, raiz.width(), raiz.height()), 0, 0)
    });
    let topo = area.y();
    let base = topo + area.height();
    let ancora = (y + oy).clamp(topo, base - 1);
    let acima = ancora - topo;
    let abaixo = base - ancora - 1;
    let altura = rolo.measure(gtk::Orientation::Vertical, -1).1 + MOLDURA;
    let sobe = abaixo < altura && acima > abaixo;
    let livre = if sobe { acima } else { abaixo };
    if livre < altura {
        // A moldura e a sombra ficam fora da área rolável.

        rolo.set_max_content_height((livre - MOLDURA).max(48));
    }
    let largura = rolo.measure(gtk::Orientation::Horizontal, -1).1 + MOLDURA;
    let esquerda = (x + ox).clamp(area.x(), area.x() + (area.width() - largura).max(0));
    pop.set_halign(gtk::Align::Start);
    pop.set_valign(gtk::Align::Fill);
    pop.set_position(if sobe { gtk::PositionType::Top } else { gtk::PositionType::Bottom });
    pop.set_offset(esquerda - x - ox, ancora - y - oy);
}

/// Faz o menu caber inteiro no monitor em que ele abre: aperta as linhas se faltar altura e, só se nem assim couber, rola.
fn posicionar_submenu(pop: &gtk::Popover, rolo: &gtk::ScrolledWindow) {
    let Some(botao) = pop.parent() else { return };
    let Some(raiz) = botao.root().and_downcast::<gtk::Window>() else { return };
    let Some((area, ox, oy)) = area_gurim(&raiz) else { return };
    let Some(ponto) = botao.compute_point(&raiz, &gtk::graphene::Point::new(0., 0.)) else { return };
    let x = ox + ponto.x() as i32;
    let y = oy + ponto.y() as i32;
    let largura = rolo.measure(gtk::Orientation::Horizontal, -1).1 + MOLDURA;
    let direita = area.x() + area.width() - x - botao.width();
    let esquerda = x - area.x();
    pop.set_position(if direita < largura && esquerda > direita {
        gtk::PositionType::Left
    } else {
        gtk::PositionType::Right
    });
    let altura = rolo.measure(gtk::Orientation::Vertical, -1).1 + MOLDURA;
    if altura > area.height() {

        rolo.set_max_content_height((area.height() - MOLDURA).max(48));
    }
    let altura = rolo.measure(gtk::Orientation::Vertical, -1).1 + MOLDURA;
    let topo = y.clamp(area.y(), area.y() + (area.height() - altura).max(0));
    pop.set_offset(0, topo - y);
}

fn caber(pop: &gtk::Popover, caixa: &gtk::Box, rolo: &gtk::ScrolledWindow, onde: &gtk::Widget) {
    let Some(d) = gdk::Display::default() else { return };
    let m = onde.root().and_then(|r| r.surface()).and_then(|s| d.monitor_at_surface(&s)).or_else(|| d.monitors().item(0).and_downcast());
    let alto = m.map_or(700, |m| m.geometry().height());
    APERTOS.iter().for_each(|c| pop.remove_css_class(c));
    // O Wayland não conta quanto as barras da tela ocupam: deixa uma folga para elas.
    let (pede, mut linhas, mut w) = (caixa.measure(gtk::Orientation::Vertical, -1).1, 0, caixa.first_child());
    while let Some(x) = w {
        linhas += x.is::<gtk::Button>() as i32;
        w = x.next_sibling();
    }
    // Cada aperto tira pelo menos 6 e 10 pontos de cada linha, como está no estilo.
    for (c, tira) in APERTOS.iter().zip([0, 6]) {
        if pede - tira * linhas > alto - 100 {
            pop.add_css_class(c);
        }
    }
    rolo.set_max_content_height(alto.max(200));
}
/// De vez em quando o GTK recebe o apertar e o soltar numa opção e não conta como clique: o menu ficava aberto, como se
/// estivesse travado. Aqui, se os dois caíram na mesma opção e o menu continua aberto, ela é acionada. Nunca duas vezes,
/// porque a opção que funcionou já fechou o menu.
fn garantir_clique(pop: &gtk::Popover) {
    let e = gtk::EventControllerLegacy::new();
    e.set_propagation_phase(gtk::PropagationPhase::Capture);
    let onde: Rc<std::cell::RefCell<Option<glib::WeakRef<gtk::Button>>>> = Rc::default();
    e.connect_event(move |e, ev| {
        let Some(p) = e.widget().and_downcast::<gtk::Popover>() else { return glib::Propagation::Proceed };
        let t = ev.event_type();
        if !matches!(t, gdk::EventType::ButtonPress | gdk::EventType::ButtonRelease) || ev.downcast_ref::<gdk::ButtonEvent>().is_none_or(|b| b.button() != 1) {
            return glib::Propagation::Proceed;
        }
        // Um clique num submenu passa por aqui também, com a posição dele: não é deste menu.
        if ev.surface() != p.surface() {
            onde.borrow_mut().take();
            return glib::Propagation::Proceed;
        }
        let (dx, dy) = p.surface_transform();
        let b = ev.position().and_then(|(x, y)| p.pick(x - dx, y - dy, gtk::PickFlags::DEFAULT))
            .and_then(|w| if w.is::<gtk::Button>() { w.downcast().ok() } else { w.ancestor(gtk::Button::static_type()).and_downcast::<gtk::Button>() })
            .filter(|b| b.has_css_class("mi") && b.is_sensitive());
        if t == gdk::EventType::ButtonPress {
            *onde.borrow_mut() = b.map(|b| b.downgrade());
        } else if let Some(b) = b.filter(|b| onde.borrow_mut().take().and_then(|o| o.upgrade()).as_ref() == Some(b)) {
            let p = p.downgrade();
            glib::timeout_add_local_once(std::time::Duration::from_millis(40), move || {
                let sub_aberto = b.last_child().and_downcast::<gtk::Popover>().is_some_and(|s| s.is_visible());
                if p.upgrade().is_some_and(|p| p.is_visible()) && b.is_mapped() && !sub_aberto {
                    #[cfg(feature = "falhas")]
                    eprintln!("GARANTIDO");
                    b.emit_clicked();
                }
            });
        }
        glib::Propagation::Proceed
    });
    pop.add_controller(e);
}
/// A caixa com as linhas de um menu (popover → rolagem → moldura → caixa).
fn linhas(p: &gtk::Popover) -> Option<gtk::Box> {
    p.child().and_downcast::<gtk::ScrolledWindow>()?.child().and_downcast::<gtk::Viewport>()?.child().and_downcast()
}
/// Fecha os submenus abertos deste menu, menos um.
fn fechar_subs(c: &gtk::Box, menos: Option<&gtk::Popover>) {
    let mut f = c.first_child();
    while let Some(x) = f {
        let mut g = x.first_child();
        while let Some(y) = g {
            if let Some(o) = y.downcast_ref::<gtk::Popover>().filter(|o| Some(*o) != menos && o.is_visible()) {
                // Primeiro os de dentro: um submenu não pode ficar aberto sem o menu de onde saiu.
                if let Some(c) = linhas(o) { fechar_subs(&c, None) }
                o.popdown();
            }
            g = y.next_sibling();
        }
        f = x.next_sibling();
    }
}
/// Chama `f` quando o ponteiro para neste item. Só cruzar o item, a caminho de outro, não conta.
fn ao_parar(b: &gtk::Button, f: impl Fn() + 'static) {
    let (e, f, vez) = (gtk::EventControllerMotion::new(), Rc::new(f), Rc::new(Cell::new(0u32)));
    let v = vez.clone();
    e.connect_enter(move |_, _, _| {
        let n = v.get() + 1;
        v.set(n);
        let (v, f) = (v.clone(), f.clone());
        glib::timeout_add_local_once(std::time::Duration::from_millis(180), move || if v.get() == n { f() });
    });
    e.connect_leave(move |_| vez.set(vez.get() + 1));
    b.add_controller(e);
}
const APERTOS: [&str; 2] = ["justo", "justissimo"];

impl Menu {
    pub fn novo() -> Self {
        let pop = gtk::Popover::builder().has_arrow(false).autohide(true).build();
        pop.add_css_class("gf");
        let caixa = caixa(gtk::Orientation::Vertical, 0, "");
        caixa.set_width_request(230);
        let rolo = gtk::ScrolledWindow::builder().child(&caixa).hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).propagate_natural_width(true).build();
        pop.set_child(Some(&rolo));
        // Se as barras ocuparem mais que a folga, a tela dá menos altura do que o pedido: aperta mais um pouco.
        let p1 = pop.downgrade();
        rolo.vadjustment().connect_changed(move |a| if a.page_size() > 0.0 && a.upper() > a.page_size() + 1.0 {
            let p1 = p1.clone();
            glib::idle_add_local_once(move || if let Some(p) = p1.upgrade() {
                if let Some(c) = APERTOS.iter().find(|c| !p.has_css_class(c)) {
                    p.add_css_class(c);
                }
            });
        });
        // Ao lado do ponteiro, o menu desliza para cima até caber. Embaixo dele, o GTK o encolheria.
        pop.set_position(gtk::PositionType::Right);
        pop.set_valign(gtk::Align::Start);
        garantir_clique(&pop);
        Menu { pop, caixa, rolo }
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
        let f = Rc::new(f);
        #[cfg(feature = "falhas")]
        let nome = t.to_string();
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
            #[cfg(feature = "falhas")]
            super::vigia::acao(&nome);
            // A ação só começa com o menu já fora da tela: mesmo uma ação demorada nunca o deixa preso.
            let f = f.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(25), move || f());
        });
        let c = self.caixa.downgrade();
        ao_parar(&b, move || if let Some(c) = c.upgrade() { fechar_subs(&c, None) });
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
        m.sem_risco_no_fim();
        // Tudo o que iria nele foi desligado nas Configurações.
        if m.caixa.first_child().is_none() {
            return self.caixa.remove(&b);
        }
        m.pop.set_parent(&b);
        // Um submenu que segurasse o ponteiro engoliria o próximo clique no menu de fora. Quem cuida do clique fora é o
        // menu principal, e os submenus fecham junto com ele.
        m.pop.set_autohide(false);
        // Os outros submenus deste menu fecham quando este abre.
        let (p, irmaos, cx, rolo) = (m.pop.downgrade(), self.caixa.downgrade(), m.caixa.downgrade(), m.rolo.downgrade());
        let abrir = Rc::new(move || {
            let (Some(p), Some(c)) = (p.upgrade(), irmaos.upgrade()) else { return };
            fechar_subs(&c, Some(&p));
            if let (Some(cx), Some(rolo), false) = (cx.upgrade(), rolo.upgrade(), p.is_visible()) {
                caber(&p, &cx, &rolo, c.upcast_ref());
                posicionar_submenu(&p, &rolo);
            }
            p.popup();
        #[cfg(feature = "falhas")]
            super::vigia::mapa(&p);
        });
        let (a, p) = (abrir.clone(), m.pop.downgrade());
        b.connect_clicked(move |_| {
            a();
            if let Some(p) = p.upgrade() { p.child_focus(gtk::DirectionType::TabForward); }
        });
        ao_parar(&b, move || abrir());
        let p = m.pop.clone();
        b.connect_destroy(move |_| if p.parent().is_some() { p.unparent() });
    }
    fn sem_risco_no_fim(&self) {
        if let Some(s) = self.caixa.last_child().filter(|c| c.is::<gtk::Separator>()) {
            self.caixa.remove(&s);
        }
    }
    pub fn abrir(self, onde: &gtk::Widget, x: f64, y: f64) {
        self.sem_risco_no_fim();
        // Preso à janela, e não ao item: a lista pode se refazer com o menu aberto.
        let (mut pai, mut pt) = (onde.clone(), (x, y));
        if let Some(c) = onde.root().and_downcast::<gtk::Window>().and_then(|w| w.child()) {
            if let Some(p) = onde.compute_point(&c, &gtk::graphene::Point::new(x as f32, y as f32)) {
                (pai, pt) = (c, (p.x() as f64, p.y() as f64));
            }
        }
        self.pop.set_parent(&pai);
        self.pop.set_pointing_to(Some(&gdk::Rectangle::new(pt.0 as i32, pt.1 as i32, 1, 1)));
        ABERTOS.set(ABERTOS.get() + 1);
        // Tira o balão da frente do menu.
        onde.trigger_tooltip_query();
        let dono = onde.downgrade();
        self.pop.connect_closed(move |p| {
            ABERTOS.set(ABERTOS.get().saturating_sub(1));
            // Depois do clique ser entregue.
            let (p, dono) = (p.clone(), dono.clone());
            glib::idle_add_local_once(move || {
                let w = p.root();
                if p.parent().is_some() {
                    p.unparent();
                }
                if let Some(w) = w {
                    passar_clique(&w, dono.upgrade().as_ref());
                }
            });
        });
        caber(&self.pop, &self.caixa, &self.rolo, onde);
        posicionar(&self.pop, &self.rolo, &pai, pt);
        self.pop.popup();
        #[cfg(feature = "falhas")]
        super::vigia::mapa(&self.pop);
    }
}

/// O clique fora do menu só fecha o menu: o GTK não o entrega à janela. Se ele caiu num botão (Fechar, Minimizar…), o botão
/// funciona já nesse clique. O botão que abriu o menu fica de fora: nele, o clique é para fechar.
fn passar_clique(w: &gtk::Root, dono: Option<&gtk::Widget>) {
    let Some((s, m)) = w.surface().zip(gdk::Display::default().and_then(|d| d.default_seat()).and_then(|s| s.pointer())) else { return };
    let Some((x, y, t)) = s.device_position(&m) else { return };
    if !t.contains(gdk::ModifierType::BUTTON1_MASK) {
        return;
    }
    let (dx, dy) = w.surface_transform();
    let b = w.pick(x - dx, y - dy, gtk::PickFlags::DEFAULT).and_then(|x| if x.is::<gtk::Button>() { x.downcast().ok() } else { x.ancestor(gtk::Button::static_type()).and_downcast::<gtk::Button>() });
    if let Some(b) = b.filter(|b| b.is_sensitive() && Some(b.upcast_ref::<gtk::Widget>()) != dono) {
        b.emit_clicked();
    }
}

/// Itens que podem sair do menu, com o nome mostrado nas Configurações. Abrir e Propriedades ficam sempre.
pub const DE_ITENS: [(&str, &str); 19] = [("admin", "Abrir como administrador"), ("aba", "Abrir em nova aba"), ("janela", "Abrir em nova janela"), ("lado", "Abrir ao lado"), ("visao", "Visão rápida"), ("tocar", "Tocar no mini player"),
    ("recortar", "Recortar"), ("copiar", "Copiar"), ("dentro", "Colar dentro"), ("levar", "Copiar ou mover para"), ("renomear", "Renomear"), ("cor", "Cor"), ("etiqueta", "Etiqueta"),
    ("favorito", "Pôr nos favoritos"), ("papel", "Papel de parede"), ("atalho", "Criar atalho aqui"), ("caminho", "Copiar caminho"), ("lixeira", "Mover para a lixeira"), ("apagar", "Apagar para sempre")];
pub const DO_VAZIO: [(&str, &str); 10] = [("v-admin", "Abrir como administrador"), ("v-pasta", "Criar pasta"), ("v-texto", "Criar arquivo de texto"), ("v-colar", "Colar"), ("v-desfazer", "Desfazer"), ("v-tudo", "Selecionar tudo"),
    ("v-ordem", "Ordenar por"), ("v-ocultos", "Mostrar ocultos"), ("v-favorito", "Pôr nos favoritos"), ("v-atualizar", "Atualizar")];

fn personalizar(m: &Menu, w: &gtk::Window) {
    let w = w.clone();
    m.item("configure", "Personalizar este menu…", "", move || super::preferencias::abrir(&w, "Menu de contexto"));
}

/// Critérios de ordem desta pasta, ou de todas quando a memória por pasta está desligada.
pub fn ordem(s: &Menu, local: &gio::File) {
    let u = local.uri().to_string();
    let (o, inv) = ordem_de(&u);
    let nova = |t: &str, sim: bool, v: Ordem, i: bool| {
        let u = u.clone();
        s.marca(sim, t, move || { ordenar(&u, v, i); super::nova_ordem() });
    };
    if na_lixeira(local) {
        nova("Data de exclusão", o == Ordem::Excluido, Ordem::Excluido, false);
    }
    for (v, n) in Ordem::TODAS {
        nova(n, o == v, v, false);
    }
    s.risco();
    for (n, i) in o.sentidos().into_iter().zip([false, true]) {
        nova(n, inv == i, o, i);
    }
    s.risco();
    let (pp, of, cada) = cfg(|c| (c.pastas_primeiro, c.ocultos_fim, c.ordem_por_pasta));
    s.marca(pp, "Pastas primeiro", move || { mudar(|c| c.pastas_primeiro = !pp); super::nova_ordem() });
    s.marca(of, "Ocultos por último", move || { mudar(|c| c.ocultos_fim = !of); super::nova_ordem() });
    s.risco();
    s.marca(cada, "Lembrar a ordem de cada pasta", move || { mudar(|c| c.ordem_por_pasta = !cada); super::nova_ordem() });
    if cada && o != Ordem::Excluido {
        s.item("folder-open", "Usar esta ordem em todas as pastas", "", move || { mudar(|c| { (c.ordem, c.inverso) = (o, inv); c.ordens.clear() }); super::nova_ordem() });
    }
}

thread_local! {
    static ABERTOS: Cell<u32> = const { Cell::new(0) };
}
pub fn aberto() -> bool {
    ABERTOS.get() > 0
}

fn icone_do_tema(n: &str) -> Option<gtk::Image> {
    let i = gtk::Image::from_icon_name(n);
    i.set_pixel_size(17);
    Some(i)
}

/// Clique em um ou mais itens. O tipo é conferido fora da linha da tela: um disco dormindo ou um servidor lento não a
/// seguram. Se demorar, o menu abre com o tipo que o nome diz.
pub fn itens(p: &Rc<Painel>, a: Vec<Arq>, onde: &gtk::Widget, x: f64, y: f64) {
    if a.len() > 40 || a.iter().all(|a| a.pasta() || !a.file.is_native()) {
        return com_itens(p, a, onde, x, y);
    }
    let (p, onde) = (p.clone(), onde.clone());
    glib::spawn_future_local(async move {
        let v: Vec<_> = a.iter().map(|a| { let a = a.clone(); glib::spawn_future_local(async move { a.certo_depois().await }) }).collect();
        let mut certos = a;
        let limite = glib::timeout_future(std::time::Duration::from_millis(200));
        let limite = std::cell::RefCell::new(Some(Box::pin(limite)));
        for (k, h) in v.into_iter().enumerate() {
            let Some(l) = limite.borrow_mut().take() else { break };
            match primeiro(h, l).await {
                Ok((r, l)) => { if let Ok(r) = r { certos[k] = r } *limite.borrow_mut() = Some(l) }
                Err(()) => break,
            }
        }
        if onde.root().is_some() {
            com_itens(&p, certos, &onde, x, y);
        }
    });
}

/// O que terminar antes: o trabalho ou o limite de tempo. O limite continua valendo para o próximo.
async fn primeiro<T: std::future::Future + Unpin, L: std::future::Future + Unpin>(mut t: T, mut l: L) -> Result<(T::Output, L), ()> {
    let r = std::future::poll_fn(|c| {
        if let std::task::Poll::Ready(v) = std::pin::Pin::new(&mut t).poll(c) {
            return std::task::Poll::Ready(Some(v));
        }
        std::pin::Pin::new(&mut l).poll(c).map(|_| None)
    }).await;
    r.map(|v| (v, l)).ok_or(())
}

fn com_itens(p: &Rc<Painel>, a: Vec<Arq>, onde: &gtk::Widget, x: f64, y: f64) {
    let Some(j) = p.janela() else { return };
    // O tipo vem do conteúdo, e não só do nome: as opções têm de valer para o arquivo de verdade.
    let Some(um) = a.first().cloned() else { return };
    let m = Menu::novo();
    let w = j.win.clone();
    if super::escolher::ativo() {
        let (p1, a1) = (p.clone(), a.clone());
        m.item("document-open", if um.pasta() { "Entrar na pasta" } else { "Escolher" }, "Enter", move || p1.abrir(&a1));
        let (p1, a1) = (p.clone(), um.clone());
        m.item("view-preview", "Visão rápida", "Espaço", move || visao::abrir(&p1, &a1)).set_sensitive(!um.pasta());
        return m.abrir(onde, x, y);
    }
    if na_lixeira(&um.file) {
        let f: Vec<_> = a.iter().map(|a| a.file.clone()).collect();
        m.item("edit-undo", "Restaurar", "", move || operacoes::por("Restaurando da lixeira".into(), Trabalho::Restaurar(f.clone()), None));
        m.risco();
        let (a2, w2) = (a.clone(), w.clone());
        m.item("edit-delete", "Apagar para sempre…", "", move || acoes::apagar(&a2, w2.upcast_ref()));
        m.risco();
        m.item("document-properties", "Propriedades", "Alt+Enter", move || dialogos::propriedades(&a, w.upcast_ref()));
        return m.abrir(onde, x, y);
    }
    if admin::e(&um.file) {
        return de_admin(p, &j, a, onde, x, y);
    }
    let so = a.len() == 1;
    let gravado = a.iter().all(|a| a.caminho().is_some());
    let (p1, a1) = (p.clone(), a.clone());
    m.item("document-open", "Abrir", "Enter", move || p1.abrir(&a1));
    if so && um.pasta() {
        let (j1, f) = (j.clone(), um.file.clone());
        if no_menu("aba") { m.item("tab-new", "Abrir em nova aba", "", move || j1.nova_aba(&f)); }
        let f = um.file.clone();
        if no_menu("janela") { m.item("window-new", "Abrir em nova janela", "", move || if let Some(a) = super::app() { super::Janela::nova(&a, &f); }); }
        let (j1, f) = (j.clone(), um.file.clone());
        if no_menu("lado") { m.item("view-split-left-right", "Abrir ao lado", "", move || j1.dividir(Some(&f))); }
        let (j1, f) = (j.clone(), um.file.clone());
        if no_menu("admin") && f.is_native() { m.item("escudo", "Abrir como administrador…", "", move || admin::abrir(&j1, &f)); }
    }
    if cfg(|c| c.menu_abrir_com) {
        let (a1, w1) = (a.clone(), w.clone());
        m.sub(Some(simbolo("document-open")), "Abrir com", move |s| {
            for app in gio::AppInfo::recommended_for_type(&a1[0].mime()).into_iter().filter(|x| x.id().is_none_or(|i| i != format!("{}.desktop", super::ID))).take(10) {
                let im = app.icon().map(|i| { let g = gtk::Image::from_gicon(&i); g.set_pixel_size(17); g });
                let (a, w) = (a1.clone(), w1.clone());
                s.com_imagem(im, app.name().as_ref(), "", move || acoes::abrir_escolhido(&app, &a, w.upcast_ref()));
            }
            s.risco();
            s.item("list-add", "Outro aplicativo…", "", move || dialogos::abrir_com(&a1, w1.upcast_ref()));
        });
    }
    if so && !um.pasta() {
        let (p1, a1) = (p.clone(), um.clone());
        if no_menu("visao") { m.item("view-preview", "Visão rápida", "Espaço", move || visao::abrir(&p1, &a1)); }
        if no_menu("tocar") && um.toca() && um.file.is_native() {
            let (j1, p1, a1) = (j.clone(), p.clone(), um.clone());
            m.item("media-playback-start", "Tocar no mini player", "", move || j1.tocar(&p1, &a1));
        }
        if acoes::e_programa(&um) && um.mime().contains("appimage") || um.nome().to_lowercase().ends_with(".appimage") {
            let (a1, w1) = (um.clone(), w.clone());
            m.item("system-run", "Executar o AppImage…", "", move || acoes::rodar_appimage(&a1, w1.upcast_ref()));
        }
    }
    m.risco();
    let a1 = a.clone();
    if no_menu("recortar") { m.item("edit-cut", "Recortar", "Ctrl+X", move || acoes::copiar(&a1, true)); }
    let a1 = a.clone();
    if no_menu("copiar") { m.item("edit-copy", "Copiar", "Ctrl+C", move || acoes::copiar(&a1, false)); }
    if so && um.pasta() && no_menu("dentro") {
        let f = um.file.clone();
        m.item("edit-paste", "Colar dentro", "", move || acoes::colar(&f)).set_sensitive(acoes::pode_colar());
    }
    if gravado && no_menu("levar") {
        let a1 = a.clone();
        m.sub(Some(simbolo("edit-copy")), "Copiar ou mover para", move |s| acoes::menu_levar(s, &a1));
    }
    let (p1, a1) = (p.clone(), a.clone());
    if no_menu("renomear") { m.item("edit-rename", if so { "Renomear…" } else { "Renomear vários…" }, "F2", move || dialogos::renomear(&p1, &a1)); }
    m.risco();
    if gravado && cfg(|c| c.menu_enviar) {
        let a1 = a.clone();
        m.sub(Some(simbolo("compartilhar")), "Compartilhar", move |s| enviar::menu(s, &a1));
    }
    if so && no_menu("papel") && papel::serve(&um) {
        let a1 = um.clone();
        m.sub(Some(simbolo("folder-pictures")), "Papel de parede", move |s| papel::menu(s, &a1));
    }
    let servs = if cfg(|c| c.menu_gurim) { servicos::por_no_menu(&m, &a) } else { Default::default() };
    let (a0, um0) = (a.clone(), um.clone());
    m.sub(Some(simbolo("tools-wizard")), "Ações", move |m| {
        let (a, um) = (a0, um0);
        servicos::nas_acoes(m, servs);
        m.risco();
        if cfg(|c| c.menu_marcar) && gravado {
            let a1 = a.clone();
            if no_menu("cor") { m.sub(Some(simbolo("pincel")), "Cor", move |s| {
                let agora = marcas::cor_de(&a1[0]);
                for (n, t, c) in marcas::CORES {
                    let a = a1.clone();
                    let b = s.com_imagem(None, t, if agora == Some(c) { "✓" } else { "" }, move || marcas::colorir(&a, n));
                    if let Some(l) = b.child().and_downcast::<gtk::Box>() {
                        if let Some(f) = l.first_child() { l.remove(&f) }
                        let q = caixa(gtk::Orientation::Horizontal, 0, "");
                        q.set_size_request(17, -1);
                        q.append(&marcas::bolinha(c, 14));
                        l.prepend(&q);
                    }
                }
                s.risco();
                s.item("window-close", "Sem cor", "", move || marcas::colorir(&a1, "")).set_sensitive(agora.is_some());
            }); }
            let a1 = a.clone();
            if no_menu("etiqueta") { m.sub(Some(simbolo("bookmark-new")), "Etiqueta", move |s| {
                for (n, _) in ETIQUETAS {
                    let a = a1.clone();
                    s.marca(a.iter().all(|a| acoes::etiquetas(a).iter().any(|t| t == n)), n, move || acoes::etiquetar(&a, n));
                }
            }); }
        }
        let f: Vec<_> = a.iter().map(|a| a.file.clone()).collect();
        let ja = f.iter().all(marcas::favorito);
        if no_menu("favorito") { m.item("estrela", if ja { "Tirar dos favoritos" } else { "Pôr nos favoritos" }, "", move || if ja { marcas::desfavoritar(&f) } else { marcas::favoritar(&f, None) }); }
        if so && um.pasta() {
            if let (true, Some(c)) = (cfg(|c| c.menu_terminal), um.caminho()) {
                m.item("utilities-terminal", "Abrir terminal aqui", "F4", move || acoes::terminal(&c));
            }
        }
        if gravado && no_menu("atalho") {
            let a1 = a.clone();
            m.item("link", "Criar atalho aqui", "", move || acoes::atalhos(&a1.iter().map(|a| a.file.clone()).collect::<Vec<_>>(), None));
        }
        let t = a.iter().map(|a| a.caminho().map(|c| c.to_string_lossy().into_owned()).unwrap_or_else(|| a.file.uri().into())).collect::<Vec<_>>().join("\n");
        if no_menu("caminho") { m.item("edit-copy", "Copiar caminho", "Ctrl+Shift+C", move || acoes::copiar_texto(&t)); }
    });
    if gravado && cfg(|c| c.menu_ia) {
        let (a1, w1) = (a.clone(), w.clone());
        let l = ia::instaladas();
        if !l.is_empty() {
            m.sub(Some(simbolo("ia")), "Inteligência artificial", move |s| ia::menu(s, l, &a1, w1.upcast_ref()));
        }
    }
    if gravado && cfg(|c| c.menu_verificar) {
        let (a1, w1) = (a.clone(), w.clone());
        m.item("escudo", "Verificar vírus e defeitos…", "", move || verificar::abrir(&a1, w1.upcast_ref()));
    }
    m.risco();
    let (a1, w1) = (a.clone(), w.clone());
    if no_menu("lixeira") { m.item("user-trash", "Mover para a lixeira", "Del", move || acoes::lixeira(&a1, w1.upcast_ref())); }
    let (a1, w1) = (a.clone(), w.clone());
    if no_menu("apagar") { m.item("edit-delete", "Apagar para sempre…", "Shift+Del", move || acoes::apagar(&a1, w1.upcast_ref())); }
    m.risco();
    let w1 = w.clone();
    personalizar(&m, w.upcast_ref());
    // Sempre a última opção, em qualquer menu.
    m.item("document-properties", "Propriedades", "Alt+Enter", move || dialogos::propriedades(&a, w1.upcast_ref()));
    m.abrir(onde, x, y);
}

/// Itens de uma pasta aberta como administrador: só o que funciona ali, sem aplicativos nem serviços.
fn de_admin(p: &Rc<Painel>, j: &Rc<super::Janela>, a: Vec<Arq>, onde: &gtk::Widget, x: f64, y: f64) {
    let (m, w, um, so) = (Menu::novo(), j.win.clone(), a[0].clone(), a.len() == 1);
    let (p1, a1) = (p.clone(), a.clone());
    m.item("document-open", if um.pasta() { "Abrir" } else { "Abrir sem ser administrador" }, "Enter", move || p1.abrir(&a1));
    if so && um.pasta() {
        let (j1, f) = (j.clone(), um.file.clone());
        m.item("tab-new", "Abrir em nova aba", "", move || j1.nova_aba(&f));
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
    if so {
        let (p1, a1) = (p.clone(), a.clone());
        m.item("edit-rename", "Renomear…", "F2", move || dialogos::renomear(&p1, &a1));
    }
    let t = a.iter().map(|a| admin::caminho(&a.file).to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n");
    m.item("edit-copy", "Copiar caminho", "Ctrl+Shift+C", move || acoes::copiar_texto(&t));
    m.risco();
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
    if super::escolher::ativo() {
        let (p1, f) = (p.clone(), local.clone());
        m.item("folder-new", "Criar pasta…", "F10", move || dialogos::criar(&p1, &f, true));
        m.risco();
        m.sub(Some(simbolo("view-sort-ascending")), "Ordenar por", |s| ordem(s, local));
        let oc = cfg(|c| c.ocultos);
        m.marca(oc, "Mostrar ocultos", move || { mudar(|c| c.ocultos = !oc); super::reordenar() });
        let p1 = p.clone();
        m.item("view-refresh", "Atualizar", "F5", move || p1.montar());
        return m.abrir(onde, x, y);
    }
    if na_lixeira(local) {
        m.item("edit-delete", "Esvaziar a lixeira…", "", move || dialogos::esvaziar(w.upcast_ref()));
        m.risco();
        m.sub(Some(simbolo("view-sort-ascending")), "Ordenar por", |s| ordem(s, local));
        return m.abrir(onde, x, y);
    }
    let adm = admin::e(local);
    let (p1, f) = (p.clone(), local.clone());
    if no_menu("v-pasta") { m.item("folder-new", "Criar pasta…", "F10", move || dialogos::criar(&p1, &f, true)); }
    let (p1, f) = (p.clone(), local.clone());
    if no_menu("v-texto") { m.item("document-new", "Criar arquivo de texto…", "", move || dialogos::criar(&p1, &f, false)); }
    m.risco();
    let f = local.clone();
    if no_menu("v-colar") { m.item("edit-paste", "Colar", "Ctrl+V", move || acoes::colar(&f)).set_sensitive(acoes::pode_colar()); }
    if no_menu("v-desfazer") { m.item("edit-undo", "Desfazer", "Ctrl+Z", operacoes::desfazer).set_sensitive(operacoes::pode_desfazer()); }
    let p1 = p.clone();
    if no_menu("v-tudo") { m.item("edit-select-all", "Selecionar tudo", "Ctrl+A", move || p1.selecionar_tudo()); }
    m.risco();
    if no_menu("v-ordem") { m.sub(Some(simbolo("view-sort-ascending")), "Ordenar por", |s| ordem(s, local)); }
    let oc = cfg(|c| c.ocultos);
    if no_menu("v-ocultos") { m.marca(oc, "Mostrar ocultos", move || { mudar(|c| c.ocultos = !oc); super::reordenar() }); }
    if let (true, Some(c)) = (cfg(|c| c.menu_terminal) && !adm, local.path()) {
        m.item("utilities-terminal", "Abrir terminal aqui", "F4", move || acoes::terminal(&c));
    }
    let f = local.clone();
    let ja = marcas::favorito(&f);
    if !adm && no_menu("v-favorito") { m.item("estrela", if ja { "Tirar dos favoritos" } else { "Pôr nos favoritos" }, "", move || if ja { marcas::desfavoritar(std::slice::from_ref(&f)) } else { marcas::favoritar(std::slice::from_ref(&f), None) }); }
    if let Some(a) = Some(local).filter(|_| !adm).and_then(Arq::ler).filter(|a| a.caminho().is_some()) {
        if cfg(|c| c.menu_ia) {
            let l = ia::instaladas();
            let (a1, w1) = (a.clone(), w.clone());
            if !l.is_empty() {
                m.sub(Some(simbolo("ia")), "Inteligência artificial", move |s| ia::menu(s, l, &[a1], w1.upcast_ref()));
            }
        }
        if cfg(|c| c.menu_verificar) {
            let w1 = w.clone();
            m.item("escudo", "Verificar vírus e defeitos…", "", move || verificar::abrir(std::slice::from_ref(&a), w1.upcast_ref()));
        }
    }
    let (j1, p1, f) = (j.clone(), p.clone(), local.clone());
    if adm {
        m.item("escudo", "Sair do modo administrador", "", move || p1.ir(&admin::comum(&f)));
    } else if no_menu("v-admin") && f.is_native() {
        m.item("escudo", "Abrir como administrador…", "", move || admin::abrir(&j1, &f));
    }
    let p1 = p.clone();
    if no_menu("v-atualizar") { m.item("view-refresh", "Atualizar", "F5", move || p1.montar()); }
    m.risco();
    let f = local.clone();
    let w1 = w.clone();
    personalizar(&m, w.upcast_ref());
    // Sempre a última opção, em qualquer menu.
    m.item("document-properties", "Propriedades da pasta", "", move || if let Some(a) = Arq::ler(&f) { dialogos::propriedades(&[a], w1.upcast_ref()) });
    m.abrir(onde, x, y);
}

/// O que o ponteiro mostra enquanto arrasta por cima deste lugar.
pub fn gesto(t: &gtk::DropTarget) -> gdk::DragAction {
    let pode = t.current_drop().map(|d| d.actions()).unwrap_or(gdk::DragAction::COPY);
    for a in [gdk::DragAction::MOVE, gdk::DragAction::COPY, gdk::DragAction::LINK] {
        if pode.contains(a) {
            return a;
        }
    }
    gdk::DragAction::COPY
}

fn mesmo_disco(d: &std::path::Path, f: &[gio::File]) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(n) = d.metadata().map(|m| m.dev()) else { return false };
    f.iter().all(|f| f.path().and_then(|p| p.symlink_metadata().ok()).is_some_and(|m| m.dev() == n))
}

/// Arquivos soltos em uma pasta. Shift move, Ctrl copia, os dois juntos criam atalho; sem tecla, vale a escolha das
/// Configurações (de fábrica, perguntar: nada muda de lugar sem querer).
pub fn soltar(destino: &gio::File, f: Vec<gio::File>, onde: &gtk::Widget, x: f64, y: f64) {
    let adm = admin::e(destino) || f.iter().any(admin::e);
    if super::escolher::ativo() || !adm && destino.path().is_none() {
        return;
    }
    if f.is_empty() || f.iter().any(|a| a.equal(destino)) {
        return;
    }
    let daqui = f.iter().all(|a| a.parent().is_some_and(|p| p.equal(destino)));
    let tecla = gdk::Display::default().and_then(|t| t.default_seat()).and_then(|s| s.keyboard()).map(|k| k.modifier_state()).unwrap_or(gdk::ModifierType::empty());
    let (c, s) = (tecla.contains(gdk::ModifierType::CONTROL_MASK), tecla.contains(gdk::ModifierType::SHIFT_MASK));
    let (f1, dest) = (f.clone(), destino.clone());
    let fazer = Rc::new(move |t: Option<crate::motor::Tipo>| match t {
        Some(t) => operacoes::levar_arquivos(t, f1.clone(), &dest),
        None if adm => {}
        None => acoes::atalhos(&f1, Some(&dest)),
    });
    use crate::motor::Tipo::{Copiar, Mover};
    match (c, s) {
        (true, true) => return fazer(None),
        (true, false) => return fazer(Some(Copiar)),
        (false, true) if !daqui => return fazer(Some(Mover)),
        // Soltar no mesmo lugar, sem tecla, é desistir.
        _ if daqui => return,
        _ if cfg(|c| c.soltar == Soltar::Automatico) => return fazer(Some(if !adm && destino.path().is_some_and(|d| mesmo_disco(&d, &f)) { Mover } else { Copiar })),
        _ => {}
    }
    let m = Menu::novo();
    m.rotulo(&nome_do_local(destino));
    let g = fazer.clone();
    m.item("go-next", "Mover para cá", "Shift", move || g(Some(Mover)));
    let g = fazer.clone();
    m.item("edit-copy", "Copiar para cá", "Ctrl", move || g(Some(Copiar)));
    if !adm { m.item("link", "Criar atalho aqui", "Ctrl+Shift", move || fazer(None)); }
    m.risco();
    m.item("window-close", "Cancelar", "Esc", || {});
    // O arrasto precisa terminar antes: um menu aberto no meio dele se fecha sozinho.
    let onde = onde.clone();
    glib::timeout_add_local_once(std::time::Duration::from_millis(60), move || m.abrir(&onde, x, y));
}

pub fn icone(n: &str) -> Option<gtk::Image> {
    icone_do_tema(n)
}
