//! Verificações demoradas: fechar a janela só a esconde. O trabalho segue, à vista no pé da lateral, e o programa não
//! sai enquanto ele não terminar.
use super::comum::*;
use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;

pub struct Obra {
    id: u64,
    titulo: String,
    /// O disco em que mexe ou que lê, para ninguém começar outra coisa nele ao mesmo tempo.
    disco: Option<String>,
    janela: gtk::Window,
    detalhe: RefCell<String>,
    /// Negativa: não há porcentagem.
    parte: Cell<f64>,
    fim: Cell<bool>,
    parar: Option<Arc<AtomicBool>>,
    segura: RefCell<Option<gio::ApplicationHoldGuard>>,
}

thread_local! {
    static OBRAS: RefCell<Vec<Rc<Obra>>> = const { RefCell::new(vec![]) };
    static N: Cell<u64> = const { Cell::new(0) };
}

fn todas() -> Vec<Rc<Obra>> {
    OBRAS.with_borrow(|v| v.clone())
}
fn redesenhar() {
    super::cada(|j| j.obras.mostrar());
}
fn avisar(titulo: &str, t: &str) {
    if let Some(app) = super::app() {
        let n = gio::Notification::new(titulo);
        n.set_body(Some(t));
        n.set_icon(&gio::ThemedIcon::new("gurim-files"));
        app.send_notification(Some("verificacao"), &n);
    }
}

/// O que já está sendo feito neste disco.
pub fn no_disco(obj: &str) -> Option<String> {
    todas().iter().find(|o| !o.fim.get() && o.disco.as_deref() == Some(obj)).map(|o| o.titulo.clone())
}
/// A última janela do programa fechou: conta que o trabalho continua.
pub fn sem_ninguem_vendo() {
    if super::sem_janelas() && todas().iter().any(|o| !o.fim.get() && !o.janela.is_visible()) {
        avisar("A verificação continua", "Abra o Gurim Files para acompanhar. Você recebe um aviso quando terminar.");
    }
}

/// Solta a janela das outras: todas ficam clicáveis, e fechar esta não para o trabalho.
pub fn nova(titulo: &str, disco: Option<String>, w: &gtk::Window, parar: Option<Arc<AtomicBool>>) -> Rc<Obra> {
    w.set_modal(false);
    w.set_transient_for(gtk::Window::NONE);
    let id = N.get() + 1;
    N.set(id);
    let o = Rc::new(Obra {
        id, titulo: titulo.into(), disco, janela: w.clone(), detalhe: RefCell::new("Começando…".into()), parte: Cell::new(-1.0), fim: Cell::new(false), parar,
        segura: RefCell::new(super::app().map(|a| a.hold())),
    });
    let o1 = Rc::downgrade(&o);
    w.connect_close_request(move |w| {
        let Some(o) = o1.upgrade() else { return glib::Propagation::Proceed };
        if o.fim.get() {
            o.sair();
            return glib::Propagation::Proceed;
        }
        w.set_visible(false);
        super::recado("O trabalho continua. O andamento está no pé da lateral.");
        sem_ninguem_vendo();
        glib::Propagation::Stop
    });
    OBRAS.with_borrow_mut(|v| v.push(o.clone()));
    redesenhar();
    o
}

impl Obra {
    pub fn andou(&self, parte: f64, t: &str) {
        self.parte.set(parte);
        *self.detalhe.borrow_mut() = t.into();
        redesenhar();
    }
    /// Terminou e o resultado está na própria janela.
    pub fn concluir(&self, t: &str) {
        self.andou(1.0, t);
        self.fim.set(true);
        redesenhar();
        if !self.janela.is_visible() {
            avisar(&self.titulo, t);
            // Sem nenhuma janela aberta, o resultado se perderia.
            if super::sem_janelas() { self.janela.present() }
        }
        self.segura.borrow_mut().take();
    }
    /// Terminou e quem chamou mostra o resultado.
    pub fn fechar(&self) {
        self.fim.set(true);
        self.janela.close();
    }
    pub fn terminou(&self) -> bool {
        self.fim.get()
    }
    fn sair(&self) {
        OBRAS.with_borrow_mut(|v| v.retain(|x| x.id != self.id));
        redesenhar();
        // Depois do que ainda falta mostrar: soltar já aqui poderia encerrar o programa antes do aviso.
        let s = self.segura.borrow_mut().take();
        glib::idle_add_local_once(move || drop(s));
    }
}

struct Linha {
    id: u64,
    raiz: gtk::Box,
    pct: gtk::Label,
    barra: gtk::ProgressBar,
    detalhe: gtk::Label,
    parar: gtk::Button,
}
/// O pé da lateral, com uma linha para cada trabalho.
pub struct Faixa {
    pub raiz: gtk::Box,
    linhas: RefCell<Vec<Linha>>,
}
impl Faixa {
    pub fn nova() -> Faixa {
        Faixa { raiz: caixa(gtk::Orientation::Vertical, 0, ""), linhas: RefCell::default() }
    }
    fn linha(o: &Rc<Obra>) -> Linha {
        let raiz = caixa(gtk::Orientation::Vertical, 5, "copia");
        let topo = caixa(gtk::Orientation::Horizontal, 6, "");
        let (titulo, pct, detalhe) = (rotulo(&o.titulo, "forte"), rotulo("", "suave"), rotulo("", "suave"));
        for l in [&titulo, &detalhe] {
            l.set_hexpand(true);
            l.set_ellipsize(gtk::pango::EllipsizeMode::End);
        }
        topo.append(&titulo);
        topo.append(&pct);
        let barra = gtk::ProgressBar::new();
        let pe = caixa(gtk::Orientation::Horizontal, 2, "");
        let (w1, w2) = (o.janela.clone(), o.janela.clone());
        let p1 = o.parar.clone();
        let parar = botao("process-stop", "Parar", move |b| if let Some(p) = &p1 { p.store(true, Relaxed); b.set_sensitive(false) });
        parar.set_visible(o.parar.is_some());
        pe.append(&detalhe);
        pe.append(&parar);
        pe.append(&botao("view-list-details", "Abrir a janela", move |_| w1.present()));
        for w in [topo.upcast_ref::<gtk::Widget>(), barra.upcast_ref(), pe.upcast_ref()] {
            raiz.append(w);
        }
        let g = gtk::GestureClick::new();
        g.connect_released(move |_, _, _, _| w2.present());
        raiz.add_controller(g);
        Linha { id: o.id, raiz, pct, barra, detalhe, parar }
    }
    pub fn mostrar(&self) {
        let obras = todas();
        let mut l = self.linhas.borrow_mut();
        l.retain(|x| obras.iter().any(|o| o.id == x.id) || { self.raiz.remove(&x.raiz); false });
        for o in &obras {
            if !l.iter().any(|x| x.id == o.id) {
                let n = Self::linha(o);
                self.raiz.append(&n.raiz);
                l.push(n);
            }
            let Some(x) = l.iter().find(|x| x.id == o.id) else { continue };
            let p = o.parte.get();
            if p < 0.0 { x.barra.pulse() } else { x.barra.set_fraction(p.min(1.0)) }
            x.pct.set_label(&if p < 0.0 { String::new() } else { format!("{:.0}%", p.min(1.0) * 100.0) });
            x.detalhe.set_label(&o.detalhe.borrow());
            x.raiz.set_tooltip_text(Some(&format!("{}\n{}", o.titulo, o.detalhe.borrow())));
            if o.fim.get() { x.parar.set_visible(false) }
        }
    }
}
