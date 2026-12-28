//! Só nos testes: conta por quanto tempo a tela ficou sem responder e depois de qual ação. Nunca entra no pacote.
use gtk::glib;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static BATIDA: AtomicU64 = AtomicU64::new(0);
static ACAO: Mutex<String> = Mutex::new(String::new());

pub fn acao(t: &str) {
    *ACAO.lock().unwrap() = t.into();
    eprintln!("ACAO {t}");
}
pub fn iniciar() {
    let t0 = Instant::now();
    let agora = move || t0.elapsed().as_millis() as u64;
    glib::timeout_add_local_full(Duration::from_millis(10), glib::Priority::HIGH, move || { BATIDA.store(agora(), Relaxed); glib::ControlFlow::Continue });
    std::thread::spawn(move || {
        let mut antes = 0;
        loop {
            std::thread::sleep(Duration::from_millis(5));
            let b = BATIDA.load(Relaxed);
            if b > antes + 100 && antes > 0 {
                eprintln!("TRAVA {} ms, depois de: {}", b - antes, ACAO.lock().unwrap());
            }
            antes = b;
        }
    });
}

/// Escreve onde cada opção do menu está na janela, para o robô clicar nela com o ponteiro.
pub fn mapa(pop: &gtk::Popover) {
    use gtk::prelude::*;
    let t = Instant::now();
    // Todo evento de botão que chega ao menu e à janela, com o que está embaixo do ponteiro.
    let olhar = |w: &gtk::Widget, onde: &'static str| {
        let e = gtk::EventControllerLegacy::new();
        e.set_propagation_phase(gtk::PropagationPhase::Capture);
        e.connect_event(move |c, ev| {
            use gtk::gdk::EventType as T;
            if matches!(ev.event_type(), T::ButtonPress | T::ButtonRelease | T::GrabBroken | T::TouchBegin) {
                let w = c.widget().unwrap();
                let n = ev.position().and_then(|(x, y)| w.pick(x, y, gtk::PickFlags::DEFAULT)).map(|w| format!("{} {:?}", w.css_name(), w.css_classes()));
                eprintln!("EV {onde} {:?} {:?} {n:?}", ev.event_type(), ev.position());
            }
            glib::Propagation::Proceed
        });
        w.add_controller(e);
    };
    olhar(pop.upcast_ref(), "menu");
    if let Some(r) = pop.root() { olhar(r.upcast_ref(), "janela"); }
    pop.connect_unmap(move |_| eprintln!("FORA {} ms", t.elapsed().as_millis()));
    let p = pop.clone();
    glib::timeout_add_local_once(Duration::from_millis(250), move || {
        let Some(s) = p.surface().and_then(|s| s.downcast::<gtk::gdk::Popup>().ok()) else { return };
        let (mut ox, mut oy) = (s.position_x(), s.position_y());
        // Num submenu, a posição é em relação ao menu de onde ele saiu.
        let mut pai = s.parent();
        while let Some(m) = pai.and_then(|m| m.downcast::<gtk::gdk::Popup>().ok()) {
            (ox, oy) = (ox + m.position_x(), oy + m.position_y());
            pai = m.parent();
        }
        let mut fila = vec![p.clone().upcast::<gtk::Widget>()];
        while let Some(w) = fila.pop() {
            if let Some(b) = w.downcast_ref::<gtk::Button>().filter(|b| b.is_mapped()) {
                let mut t = String::new();
                let mut f = b.child().and_then(|c| c.first_child());
                while let Some(x) = f { if let Some(l) = x.downcast_ref::<gtk::Label>() { t += &l.label(); t += "|"; } f = x.next_sibling(); }
                if let Some(q) = b.compute_point(&p, &gtk::graphene::Point::new(b.width() as f32 / 2.0, b.height() as f32 / 2.0)) {
                    let (dx, dy) = p.surface_transform();
                    eprintln!("ITEM\t{}\t{}\t{}\t{}", t, ox + (q.x() as f64 + dx) as i32, oy + (q.y() as f64 + dy) as i32, b.is_sensitive());
                }
                continue;
            }
            let mut f = w.first_child();
            while let Some(x) = f { f = x.next_sibling(); if !x.is::<gtk::Popover>() || x == w { fila.push(x) } }
        }
        eprintln!("MAPA");
    });
}

/// Ordens de teste, uma por linha, em /tmp/m/cmd. Só existem com o vigia ligado.
pub fn ordens() {
    use gtk::prelude::*;
    fn textos(w: &gtk::Widget, v: &mut Vec<String>) {
        if let Some(l) = w.downcast_ref::<gtk::Label>() { v.push(l.text().into()) }
        let mut f = w.first_child();
        while let Some(x) = f { textos(&x, v); f = x.next_sibling() }
    }
    fn botoes(w: &gtk::Widget, v: &mut Vec<gtk::Button>) {
        if let Some(b) = w.downcast_ref::<gtk::Button>().filter(|b| b.is_mapped()) { v.push(b.clone()) }
        let mut f = w.first_child();
        while let Some(x) = f { botoes(&x, v); f = x.next_sibling() }
    }
    glib::timeout_add_local(Duration::from_millis(40), || {
        let Ok(t) = std::fs::read_to_string("/tmp/m/cmd") else { return glib::ControlFlow::Continue };
        let _ = std::fs::remove_file("/tmp/m/cmd");
        for l in t.lines() {
            let (o, a) = l.split_once(' ').unwrap_or((l, ""));
            let janelas: Vec<gtk::Widget> = gtk::Window::list_toplevels();
            let mut bs = vec![];
            janelas.iter().for_each(|w| botoes(w, &mut bs));
            let do_disco = |b: &&gtk::Button| { let mut t = vec![]; textos(b.upcast_ref(), &mut t); b.has_css_class("loc") && t.first().is_some_and(|x| x == a) };
            match o {
                "disco" => match bs.iter().find(do_disco) { Some(b) => b.emit_clicked(), None => eprintln!("SEM {a}") },
                "soltar" => match bs.iter().find(do_disco).and_then(|b| { let mut v = vec![]; botoes(b.upcast_ref(), &mut v); v.get(1).cloned() }) { Some(b) => b.emit_clicked(), None => eprintln!("SEM {a}") },
                "botao" => match bs.iter().find(|b| b.label().is_some_and(|x| x.to_uppercase() == a.to_uppercase()) && b.is_sensitive()) { Some(b) => b.emit_clicked(), None => eprintln!("SEM {a}") },
                "senha" => { fn s(w: &gtk::Widget, a: &str) { if let Some(e) = w.downcast_ref::<gtk::PasswordEntry>() { e.set_text(a) } let mut f = w.first_child(); while let Some(x) = f { s(&x, a); f = x.next_sibling() } } janelas.iter().for_each(|w| s(w, a)) }
                "copiar" => { let (x, y) = a.split_once('|').unwrap(); super::operacoes::levar(crate::motor::Tipo::Copiar, vec![x.into()], y.into()) }
                "janelas" => for w in &janelas { let w = w.downcast_ref::<gtk::Window>().unwrap(); if w.is_visible() && !super::JANELAS.with_borrow(|v| v.iter().any(|j| j.win.upcast_ref::<gtk::Window>() == w)) { let mut t = vec![]; textos(w.upcast_ref(), &mut t); eprintln!("JANELA {}", t.join(" / ").replace('\n', " ")) } },
                "fechar" => for w in &janelas { let w = w.downcast_ref::<gtk::Window>().unwrap(); if w.transient_for().is_some() { w.close() } },
                "lista" => { for d in super::lateral::discos() { eprintln!("DISCO\t{}\t{}\t{}", d.nome, d.file.map(|f| f.parse_name().to_string()).unwrap_or_default(), d.disco.map(|d| d.dev).unwrap_or_default()) } eprintln!("LISTA") }
                "onde" => if let Some(j) = super::JANELAS.with_borrow(|v| v.first().cloned()) { eprintln!("ONDE {}", j.painel().local().parse_name()) },
                "mover" => { let (x, y) = a.split_once('|').unwrap(); super::operacoes::levar(crate::motor::Tipo::Mover, vec![x.into()], y.into()) }
                "reparar" => { let a = a.to_string(); glib::spawn_future_local(async move { if let (Some(d), Some(j)) = (super::discos::achar(None, Some(a)).await, super::JANELAS.with_borrow(|v| v.first().cloned())) { super::discos::conferir(d, true, j.win.clone().upcast()) } }); }
                "rolar" => { fn r(w: &gtk::Widget) { if let Some(e) = w.downcast_ref::<gtk::ScrolledWindow>() { let v = e.vadjustment(); v.set_value(v.upper()) } let mut f = w.first_child(); while let Some(x) = f { r(&x); f = x.next_sibling() } } janelas.iter().for_each(r) }
                "ocupado" => { eprintln!("OCUPADO {}", super::operacoes::ocupado()); super::cada(|j| eprintln!("PE {}", j.pe.label())) },
                _ => eprintln!("ORDEM? {l}"),
            }
        }
        glib::ControlFlow::Continue
    });
}
