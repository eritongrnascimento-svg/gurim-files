//! Fila única de operações: uma de cada vez, numa linha separada, com pausa, cancelamento e perguntas.
use super::comum::*;
use super::dialogos;
use crate::motor::{self, *};
use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::Instant;

pub enum Trabalho {
    Levar(Pedido),
    /// De ou para uma pasta de administrador, que não tem caminho no sistema.
    LevarAdmin(Tipo, Vec<gio::File>, gio::File),
    Retomar(Interrompida),
    Lixeira(Vec<gio::File>),
    Apagar(Vec<gio::File>),
    Restaurar(Vec<gio::File>),
}
// SAFETY: gio::File de arquivo local ou do GVfs pode ser usado em qualquer linha (documentado no GIO).
unsafe impl Send for Trabalho {}

/// Como voltar atrás. Fica só na memória, para a sessão atual.
#[derive(Clone)]
pub enum Volta {
    Copiou(Vec<PathBuf>),
    Moveu(Vec<(PathBuf, PathBuf)>),
    Renomeou(PathBuf, PathBuf),
    Lixeira(Vec<PathBuf>),
}

#[derive(Default)]
struct Fim {
    rel: Relatorio,
    volta: Option<Volta>,
}

struct Ligacao;
impl Tela for Ligacao {
    fn conflito(&mut self, c: &Conflito) -> Decisao {
        let (tx, rx) = channel();
        let c = c.clone();
        na_janela(move || dialogos::conflito(&c, tx));
        // Se a janela sumir sem resposta, a escolha é a que não altera nada.
        rx.recv().unwrap_or(Decisao { resposta: Resposta::Cancelar, para_todos: false })
    }
    fn andamento(&mut self, a: &Andamento) {
        let a = a.clone();
        na_janela(move || OPS.with(|o| o.andou(&a)));
    }
}

/// A operação atual, para mostrar fora da janela dela.
#[derive(Clone)]
pub struct Agora {
    pub titulo: String,
    pub parte: f64,
    pub detalhe: String,
    pub pausado: bool,
    pub fila: usize,
}

struct Item {
    id: u64,
    titulo: String,
    ctl: Arc<Controle>,
    trabalho: RefCell<Option<Trabalho>>,
    cartao: gtk::Box,
    linha: gtk::Label,
    pct: gtk::Label,
    barra: gtk::ProgressBar,
    detalhe: gtk::Label,
    pausa: gtk::Button,
    inicio: Cell<Option<Instant>>,
    destino: Option<PathBuf>,
}

#[derive(Default)]
pub struct Ops {
    fila: RefCell<Vec<Rc<Item>>>,
    n: Cell<u64>,
    lista: RefCell<Option<gtk::Box>>,
    janela: RefCell<Option<gtk::Window>>,
    voltas: RefCell<Vec<Volta>>,
    segura: RefCell<Option<gio::ApplicationHoldGuard>>,
    inibido: Cell<u32>,
    /// A pessoa fechou a janela: ela não volta sozinha até a fila acabar.
    escondida: Cell<bool>,
    /// Saiu um aviso do sistema porque não havia janela nenhuma aberta.
    avisado: Cell<bool>,
    #[allow(clippy::type_complexity)]
    ouvintes: RefCell<Vec<Box<dyn Fn(Option<&Agora>)>>>,
}

thread_local! {
    static OPS: Ops = Ops::default();
}

pub fn ocupado() -> bool {
    OPS.with(|o| !o.fila.borrow().is_empty())
}
/// A operação atual, para uma janela que acabou de abrir.
pub fn agora() -> Option<Agora> {
    OPS.with(|o| o.agora())
}
pub fn pausar_ou_seguir() {
    OPS.with(|o| {
        let f = o.fila.borrow();
        let para = !f.first().is_some_and(|i| i.ctl.pausado());
        f.iter().for_each(|i| i.pausar(para));
    });
    OPS.with(|o| o.contar());
}
/// A lateral das janelas acompanha a operação atual.
pub fn ouvir(f: impl Fn(Option<&Agora>) + 'static) {
    OPS.with(|o| o.ouvintes.borrow_mut().push(Box::new(f)));
}
pub fn pode_desfazer() -> bool {
    OPS.with(|o| !o.voltas.borrow().is_empty())
}
pub fn anotar_volta(v: Volta) {
    OPS.with(|o| {
        let mut l = o.voltas.borrow_mut();
        l.push(v);
        if l.len() > 30 {
            l.remove(0);
        }
    });
}

pub fn levar(tipo: Tipo, itens: Vec<PathBuf>, destino: PathBuf) {
    if itens.is_empty() {
        return;
    }
    let onde = nome_do_local(&gio::File::for_path(&destino));
    let oque = if itens.len() == 1 { format!("“{}”", itens[0].file_name().unwrap_or_default().to_string_lossy()) } else { format!("{} itens", itens.len()) };
    let t = format!("{} {oque} para {onde}", if tipo == Tipo::Copiar { "Copiando" } else { "Movendo" });
    let d = destino.clone();
    por(t, Trabalho::Levar(Pedido { tipo, itens: itens.into_iter().map(Into::into).collect(), destino }), Some(d));
}

/// Leva arquivos de qualquer lugar, com o motor certo para cada um.
pub fn levar_arquivos(tipo: Tipo, f: Vec<gio::File>, destino: &gio::File) {
    if super::admin::e(destino) || f.iter().any(super::admin::e) {
        let t = format!("{} {} como administrador", if tipo == Tipo::Copiar { "Copiando" } else { "Movendo" }, plural(f.len(), "item", "itens"));
        if !f.is_empty() { por(t, Trabalho::LevarAdmin(tipo, f, destino.clone()), None) }
    } else if let (Some(d), Some(c)) = (destino.path(), super::acoes::caminhos(&f)) {
        levar(tipo, c, d);
    }
}

pub fn por(titulo: String, t: Trabalho, destino: Option<PathBuf>) {
    OPS.with(|o| o.por(titulo, t, destino));
}

pub fn desfazer() {
    let Some(v) = OPS.with(|o| o.voltas.borrow_mut().pop()) else { return };
    match v {
        // Desfazer uma cópia manda a cópia para a lixeira: nada some de vez.
        Volta::Copiou(l) => por("Desfazendo a cópia".into(), Trabalho::Lixeira(l.iter().map(gio::File::for_path).collect()), None),
        Volta::Moveu(l) => {
            let mut por_pasta: Vec<(PathBuf, Vec<motor::Item>)> = vec![];
            for (de, para) in l {
                let (Some(p), Some(n)) = (de.parent(), de.file_name()) else { continue };
                let it = motor::Item { origem: para, nome: Some(n.to_owned()) };
                match por_pasta.iter_mut().find(|(x, _)| x == p) {
                    Some((_, v)) => v.push(it),
                    None => por_pasta.push((p.to_owned(), vec![it])),
                }
            }
            for (destino, itens) in por_pasta {
                por("Desfazendo a mudança de lugar".into(), Trabalho::Levar(Pedido { tipo: Tipo::Mover, itens, destino: destino.clone() }), Some(destino));
            }
        }
        Volta::Renomeou(de, para) => {
            glib::spawn_future_local(async move {
                if let Ok(Err(e)) = gio::spawn_blocking(move || motor::renomear(&para, de.file_name().unwrap_or_default())).await {
                    dialogos::aviso("Não deu para desfazer", &e);
                }
            });
        }
        Volta::Lixeira(l) => {
            let f = achar_na_lixeira(&l);
            if f.is_empty() { dialogos::aviso("Não deu para desfazer", "Os itens não estão mais na lixeira.") } else { por("Restaurando da lixeira".into(), Trabalho::Restaurar(f), None) }
        }
    }
}

fn achar_na_lixeira(orig: &[PathBuf]) -> Vec<gio::File> {
    let raiz = gio::File::for_uri("trash:///");
    let Ok(e) = raiz.enumerate_children("standard::name,trash::orig-path,trash::deletion-date", gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE) else { return vec![] };
    let todos: Vec<_> = e.flatten().collect();
    orig.iter()
        .filter_map(|p| {
            todos.iter().filter(|i| i.attribute_byte_string("trash::orig-path").is_some_and(|x| std::path::Path::new(x.as_str()) == p))
                .max_by_key(|i| i.attribute_string("trash::deletion-date").map(|d| d.to_string()))
                .map(|i| raiz.child(i.name()))
        })
        .collect()
}

pub fn mostrar() {
    OPS.with(|o| o.mostrar());
}

impl Ops {
    fn agora(&self) -> Option<Agora> {
        let f = self.fila.borrow();
        f.first().map(|i| Agora { titulo: i.titulo.clone(), parte: i.barra.fraction(), detalhe: i.detalhe.label().into(), pausado: i.ctl.pausado(), fila: f.len() - 1 })
    }
    fn contar(&self) {
        let a = self.agora();
        self.ouvintes.borrow().iter().for_each(|f| f(a.as_ref()));
    }

    fn mostrar(&self) {
        if let Some(j) = &*self.janela.borrow() {
            return j.present();
        }
        let (j, corpo) = dialogos::base("Operações em andamento", None, 640, 420);
        let lista = caixa(gtk::Orientation::Vertical, 10, "");
        for i in &*self.fila.borrow() {
            if let Some(p) = i.cartao.parent().and_downcast::<gtk::Box>() {
                p.remove(&i.cartao);
            }
            lista.append(&i.cartao);
        }
        if self.fila.borrow().is_empty() {
            lista.append(&rotulo("Nenhuma operação agora.", "suave"));
        }
        let r = gtk::ScrolledWindow::builder().child(&lista).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
        corpo.append(&r);
        let pes = caixa(gtk::Orientation::Horizontal, 8, "");
        let nota = rotulo("Pode fechar esta janela: nada é cancelado, e o andamento fica na lateral.", "suave");
        nota.set_hexpand(true);
        nota.set_wrap(true);
        pes.append(&nota);
        pes.append(&bt("Pausar tudo", "", |b| {
            OPS.with(|o| {
                let f = o.fila.borrow();
                let para = !f.first().is_some_and(|i| i.ctl.pausado());
                f.iter().for_each(|i| i.pausar(para));
                b.set_label(if para { "CONTINUAR TUDO" } else { "PAUSAR TUDO" });
            });
            OPS.with(|o| o.contar());
        }));
        corpo.append(&pes);
        *self.lista.borrow_mut() = Some(lista);
        j.connect_close_request(|_| {
            OPS.with(|o| {
                o.lista.borrow_mut().take();
                o.janela.borrow_mut().take();
                if !o.fila.borrow().is_empty() {
                    o.escondida.set(true);
                    // Sem nenhuma janela do programa, a cópia ainda precisa aparecer em algum lugar.
                    if let (Some(app), true) = (super::app(), super::sem_janelas()) {
                        let n = gio::Notification::new("A cópia continua");
                        n.set_body(Some("Abra o Gurim Files para acompanhar, pausar ou cancelar."));
                        n.set_icon(&gio::ThemedIcon::new("gurim-files"));
                        app.send_notification(Some("copia"), &n);
                        o.avisado.set(true);
                    }
                }
            });
            glib::Propagation::Proceed
        });
        *self.janela.borrow_mut() = Some(j.clone());
        j.present();
    }

    fn por(&self, titulo: String, t: Trabalho, destino: Option<PathBuf>) {
        let id = self.n.get() + 1;
        self.n.set(id);
        let ctl = Arc::new(Controle::default());
        let cartao = caixa(gtk::Orientation::Vertical, 6, "cartao");
        let topo = caixa(gtk::Orientation::Horizontal, 8, "");
        let tl = rotulo(&titulo, "forte");
        tl.set_hexpand(true);
        tl.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        let pct = rotulo("", "suave");
        topo.append(&tl);
        topo.append(&pct);
        let linha = rotulo("Na fila", "suave");
        linha.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        let barra = gtk::ProgressBar::new();
        let pe = caixa(gtk::Orientation::Horizontal, 6, "");
        let detalhe = rotulo("Começa quando a anterior terminar", "fraco");
        detalhe.set_hexpand(true);
        let c = ctl.clone();
        // Com o nome escrito: um X aqui parecia o de fechar a janela.
        let cancelar = bt("Cancelar", "", move |b| {
            c.cancelar();
            b.set_sensitive(false);
        });
        let pausa = botao("media-playback-pause", "Pausar", move |_| {
            OPS.with(|o| if let Some(i) = o.fila.borrow().iter().find(|i| i.id == id) { i.pausar(!i.ctl.pausado()) });
            OPS.with(|o| o.contar());
        });
        pe.append(&detalhe);
        pe.append(&pausa);
        pe.append(&cancelar);
        for w in [topo.upcast_ref::<gtk::Widget>(), linha.upcast_ref(), barra.upcast_ref(), pe.upcast_ref()] {
            cartao.append(w);
        }
        let it = Rc::new(Item { id, titulo, ctl, trabalho: RefCell::new(Some(t)), cartao, linha, pct, barra, detalhe, pausa, inicio: Cell::new(None), destino });
        if let Some(l) = &*self.lista.borrow() {
            if self.fila.borrow().is_empty() {
                limpar(l);
            }
            l.append(&it.cartao);
        }
        self.fila.borrow_mut().push(it);
        if self.fila.borrow().len() == 1 {
            self.comecar();
        } else {
            self.contar();
        }
    }

    fn comecar(&self) {
        let Some(it) = self.fila.borrow().first().cloned() else {
            // Fila vazia: solta o programa e permite desligar o computador.
            self.segura.borrow_mut().take();
            if let (Some(app), n @ 1..) = (super::app(), self.inibido.replace(0)) {
                app.uninhibit(n);
            }
            self.contar();
            self.escondida.set(false);
            if let (Some(app), true) = (super::app(), self.avisado.replace(false)) {
                let n = gio::Notification::new("A operação terminou");
                n.set_icon(&gio::ThemedIcon::new("gurim-files"));
                app.send_notification(Some("copia"), &n);
            }
            if let Some(j) = self.janela.borrow().clone() {
                glib::idle_add_local_once(move || j.close());
            }
            return;
        };
        if let Some(app) = super::app() {
            if self.segura.borrow().is_none() {
                *self.segura.borrow_mut() = Some(app.hold());
                let f = gtk::ApplicationInhibitFlags::LOGOUT | gtk::ApplicationInhibitFlags::SUSPEND;
                self.inibido.set(app.inhibit(app.active_window().as_ref(), f, Some("O Gurim Files está copiando arquivos")));
            }
        }
        it.cartao.add_css_class("destaque");
        it.inicio.set(Some(Instant::now()));
        it.linha.set_label("Preparando…");
        it.detalhe.set_label("");
        self.contar();
        // Operações rápidas não abrem janela nenhuma.
        let id = it.id;
        glib::timeout_add_local(std::time::Duration::from_millis(1500), move || {
            OPS.with(|o| match o.fila.borrow().first().is_some_and(|i| i.id == id) {
                // Com uma pergunta aberta, o andamento espera a resposta para não ficar na frente dela.
                true if dialogos::perguntando() => glib::ControlFlow::Continue,
                v => {
                    if v && !o.escondida.get() {
                        glib::idle_add_local_once(mostrar);
                    }
                    glib::ControlFlow::Break
                }
            })
        });
        let (t, ctl) = (it.trabalho.borrow_mut().take(), it.ctl.clone());
        let Some(t) = t else { return };
        let r = std::thread::Builder::new().name("operacao".into()).stack_size(256 << 20).spawn(move || {
            let fim = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fazer(t, &ctl))).unwrap_or_else(|_| Fim {
                rel: Relatorio { erros: vec![(PathBuf::new(), "A operação parou por um erro do programa. Os originais não foram apagados sem cópia conferida.".into())], ..Default::default() },
                volta: None,
            });
            na_janela(move || OPS.with(|o| o.terminou(fim)));
        });
        if let Err(e) = r {
            self.terminou(Fim { rel: Relatorio { erros: vec![(PathBuf::new(), e.to_string())], ..Default::default() }, volta: None });
        }
    }

    fn andou(&self, a: &Andamento) {
        let Some(i) = self.fila.borrow().first().cloned() else { return };
        let f = if a.total_bytes > 0 { a.bytes as f64 / a.total_bytes as f64 } else if a.total_itens > 0 { a.itens as f64 / a.total_itens as f64 } else { 0.0 }.clamp(0.0, 1.0);
        i.barra.set_fraction(f);
        i.pct.set_label(&format!("{:.0}%", f * 100.0));
        i.linha.set_label(&if a.conferindo { "Conferindo a cópia no disco…".to_string() } else { a.atual.rsplit('/').next().unwrap_or("").to_string() });
        let s = i.inicio.get().map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.0);
        let mut d = format!("{} de {}", tamanho(a.bytes), tamanho(a.total_bytes));
        if s > 2.0 && a.bytes > 0 && f < 1.0 {
            let v = a.bytes as f64 / s;
            let r = ((a.total_bytes.saturating_sub(a.bytes)) as f64 / v).ceil() as u64;
            d += &format!(" · {}/s · {}", tamanho(v as u64), if r < 60 { plural(r as usize, "segundo restante", "segundos restantes") } else { plural((r / 60) as usize, "minuto restante", "minutos restantes") });
        }
        if !i.ctl.pausado() {
            i.detalhe.set_label(&d);
        }
        self.contar();
    }

    fn terminou(&self, fim: Fim) {
        // Servidores e celulares não avisam das mudanças: relê o que está aberto neles.
        super::cada_painel(|p| if !p.local().is_native() && !e_pagina(&p.local()) && !na_lixeira(&p.local()) { p.montar() });
        if self.fila.borrow().is_empty() {
            return;
        }
        let it = self.fila.borrow_mut().remove(0);
        if let Some(p) = it.cartao.parent().and_downcast::<gtk::Box>() {
            p.remove(&it.cartao);
        }
        #[cfg(feature = "falhas")]
        eprintln!("FIM feitos={} cancelado={} erros={:?}", fim.rel.feitos, fim.rel.cancelado, fim.rel.erros);
        if let Some(v) = fim.volta {
            anotar_volta(v);
        }
        if !fim.rel.erros.is_empty() {
            dialogos::erros(&it.titulo, &fim.rel);
        } else if let Some(d) = it.destino.as_ref().filter(|_| !fim.rel.cancelado) {
            if d.starts_with("/media") || d.starts_with("/run/media") {
                super::recado("Tudo gravado e conferido no disco. Antes de tirar, use o botão ⏏ ao lado dele.");
            }
        }
        self.comecar();
    }
}

impl Item {
    fn pausar(&self, sim: bool) {
        self.ctl.pausar(sim);
        self.pausa.set_child(Some(&simbolo(if sim { "media-playback-start" } else { "media-playback-pause" })));
        self.pausa.set_tooltip_text(Some(if sim { "Continuar" } else { "Pausar" }));
        if sim {
            self.detalhe.set_label("Em pausa");
        }
    }
}

pub(super) fn erro_gio(e: glib::Error) -> String {
    use gio::IOErrorEnum as E;
    match e.kind::<E>() {
        Some(E::NotSupported) => "Este disco não tem lixeira.".into(),
        Some(E::PermissionDenied) => "Você não tem permissão.".into(),
        Some(E::NotFound) => "O item não existe mais.".into(),
        Some(E::NoSpace) => "Falta espaço no disco.".into(),
        _ => e.message().to_string(),
    }
}

fn nome_de(f: &gio::File) -> PathBuf {
    f.path().or_else(|| f.basename()).unwrap_or_default()
}

fn fazer(t: Trabalho, ctl: &Controle) -> Fim {
    match t {
        Trabalho::Levar(p) => {
            let rel = executar(&p, ctl, &mut Ligacao);
            let volta = (!rel.criados.is_empty()).then(|| match p.tipo {
                Tipo::Copiar => Volta::Copiou(rel.criados.iter().map(|c| c.1.clone()).collect()),
                Tipo::Mover => Volta::Moveu(rel.criados.clone()),
            });
            Fim { rel, volta }
        }
        Trabalho::LevarAdmin(t, l, d) => Fim { rel: super::admin::levar(t, &l, &d, ctl, &mut Ligacao), volta: None },
        Trabalho::Retomar(i) => Fim { rel: retomar(i, ctl, &mut Ligacao), volta: None },
        Trabalho::Lixeira(l) => {
            let (mut rel, mut foi) = (Relatorio::default(), vec![]);
            for (k, f) in l.iter().enumerate() {
                if ctl.cancelado() {
                    rel.cancelado = true;
                    break;
                }
                Ligacao.andamento(&Andamento { atual: nome_de(f).to_string_lossy().into(), itens: k as u64, total_itens: l.len() as u64, ..Default::default() });
                match f.trash(gio::Cancellable::NONE) {
                    Ok(()) => { rel.feitos += 1; foi.extend(f.path()) }
                    Err(e) => rel.erros.push((nome_de(f), erro_gio(e))),
                }
            }
            Fim { rel, volta: (!foi.is_empty()).then_some(Volta::Lixeira(foi)) }
        }
        Trabalho::Apagar(l) => {
            let mut rel = Relatorio::default();
            let (locais, outros): (Vec<_>, Vec<_>) = l.into_iter().partition(|f| f.is_native());
            let (n, e) = apagar(&locais.iter().filter_map(|f| f.path()).collect::<Vec<_>>(), ctl, |n| {
                if n % 50 == 1 { Ligacao.andamento(&Andamento { atual: plural(n as usize, "item apagado", "itens apagados"), itens: 0, total_itens: 1, ..Default::default() }) }
            });
            rel.feitos = n;
            rel.erros = e;
            for f in outros {
                if ctl.cancelado() { break }
                match super::admin::apagar(&f, ctl) {
                    Ok(()) => rel.feitos += 1,
                    Err(e) => rel.erros.push((super::admin::caminho(&f), e)),
                }
            }
            rel.cancelado = ctl.cancelado();
            Fim { rel, volta: None }
        }
        Trabalho::Restaurar(l) => {
            let mut rel = Relatorio::default();
            for f in l {
                if ctl.cancelado() { rel.cancelado = true; break }
                if let Err(e) = restaurar(&f, ctl, &mut rel) {
                    rel.erros.push((nome_de(&f), e));
                }
            }
            Fim { rel, volta: None }
        }
    }
}

/// Para onde um item da lixeira pode voltar. A ficha dele é um texto que qualquer um pode escrever num pendrive: ela
/// não pode mandar um arquivo para fora do disco de onde veio, nem para as pastas que abrem programas sozinhas.
fn volta_permitida(orig: &std::path::Path, real: &std::path::Path, casa: &std::path::Path) -> Result<(), String> {
    use std::path::Component as C;
    if !orig.is_absolute() || orig.components().any(|c| !matches!(c, C::RootDir | C::Normal(_))) || orig.file_name().is_none() {
        return Err("O endereço de origem deste item é inválido.".into());
    }
    // DISCO/.Trash-1000/files/NOME ou DISCO/.Trash/1000/files/NOME
    let lixo = real.ancestors().find(|p| p.file_name().is_some_and(|n| n == ".Trash" || n.to_string_lossy().starts_with(".Trash-")));
    if let Some(disco) = lixo.and_then(|p| p.parent()) {
        // Confere o lugar de verdade, sem os atalhos do caminho: um atalho no pendrive poderia apontar para fora.
        let perto = orig.ancestors().skip(1).find_map(|p| p.canonicalize().ok()).unwrap_or_default();
        let disco = disco.canonicalize().map_err(|e| e.to_string())?;
        if !orig.starts_with(&disco) || !perto.starts_with(&disco) {
            return Err("Este item veio de outro disco e pede para ser gravado fora dele. Por segurança, ele não foi restaurado: arraste-o para onde quiser.".into());
        }
        let c = |x: &str| casa.join(x);
        if [".config/autostart", ".config/systemd", ".local/share/applications", ".local/share/kio", ".local/share/dbus-1", ".ssh", ".bashrc", ".profile", ".bash_profile"].iter().any(|x| orig.starts_with(c(x))) {
            return Err("Este item pede para voltar a uma pasta que abre programas sozinha. Por segurança, ele não foi restaurado.".into());
        }
    }
    Ok(())
}

/// Tira da lixeira usando o mesmo motor: o item volta inteiro, e só depois a ficha dele sai.
fn restaurar(f: &gio::File, ctl: &Controle, rel: &mut Relatorio) -> Result<(), String> {
    let i = f.query_info("trash::orig-path,standard::target-uri", gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS, gio::Cancellable::NONE).map_err(erro_gio)?;
    let orig = i.attribute_byte_string("trash::orig-path").map(|s| PathBuf::from(s.as_str())).ok_or("Não sei de onde este item veio.")?;
    let real = i.attribute_string("standard::target-uri").and_then(|u| gio::File::for_uri(&u).path()).ok_or("Não achei o item na lixeira.")?;
    let (pai, nome) = (orig.parent().ok_or("Lugar de origem inválido.")?, orig.file_name().ok_or("Lugar de origem inválido.")?);
    volta_permitida(&orig, &real, &glib::home_dir())?;
    std::fs::create_dir_all(pai).map_err(|e| e.to_string())?;
    let p = Pedido { tipo: Tipo::Mover, itens: vec![motor::Item { origem: real.clone(), nome: Some(nome.to_owned()) }], destino: pai.to_owned() };
    let r = executar(&p, ctl, &mut Ligacao);
    rel.feitos += r.feitos.min(1);
    rel.erros.extend(r.erros);
    if std::fs::symlink_metadata(&real).is_err() {
        // .../Trash/files/NOME -> .../Trash/info/NOME.trashinfo
        if let (Some(t), Some(n)) = (real.parent().and_then(|p| p.parent()), real.file_name()) {
            let mut n = n.to_owned();
            n.push(".trashinfo");
            let _ = std::fs::remove_file(t.join("info").join(n));
        }
    }
    Ok(())
}

/// Ao abrir: há cópias que pararam no meio?
pub fn conferir_interrompidas() {
    for i in interrompidas() {
        dialogos::interrompida(i);
    }
}

pub type Resp = Sender<Decisao>;

#[cfg(test)]
mod testes {
    use super::*;
    use std::path::Path;
    #[test]
    fn ficha_falsa_da_lixeira() {
        let d = std::env::temp_dir().canonicalize().unwrap().join(format!("gurim-files-lixo-{}", std::process::id()));
        let (casa, pen) = (d.join("casa"), d.join("pen"));
        std::fs::create_dir_all(pen.join(".Trash-1000/files")).unwrap();
        std::fs::create_dir_all(pen.join("Fotos")).unwrap();
        std::fs::create_dir_all(casa.join(".config/autostart")).unwrap();
        std::os::unix::fs::symlink(&casa, pen.join("atalho")).unwrap();
        let real = pen.join(".Trash-1000/files/x");
        let v = |o: &Path| volta_permitida(o, &real, &casa).is_ok();
        assert!(v(&pen.join("Fotos/x")) && v(&pen.join("Nova/sub/x")));
        for o in [casa.join(".config/autostart/x.desktop"), pen.join("../casa/x"), "relativo/x".into(), "/etc/x".into(), pen.join("atalho/x"), pen.join("atalho/.config/autostart/x")] {
            assert!(!v(&o), "aceitou {}", o.display());
        }
        // A lixeira da pasta pessoal é escrita só pelo sistema: volta para qualquer lugar.
        assert!(volta_permitida(Path::new("/mnt/x/y"), &casa.join(".local/share/Trash/files/y"), &casa).is_ok());
        std::fs::remove_dir_all(d).unwrap();
    }
}
