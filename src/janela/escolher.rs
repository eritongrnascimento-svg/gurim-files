//! A janela de abrir e salvar que os outros programas pedem: a mesma do gerenciador, sem o que mexe nos arquivos.
use super::comum::*;
use super::config::{cfg, mudar};
use super::{dialogos, Janela};
use crate::portal::{combina, nome_seguro, Pedido, Resposta, Tipo};
use gdk4_wayland::prelude::*;
use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;

thread_local! {
    static PEDIDO: RefCell<Option<Rc<Pedido>>> = const { RefCell::new(None) };
    static FILTRO: Cell<Option<usize>> = const { Cell::new(None) };
    static RESPONDIDO: Cell<bool> = const { Cell::new(false) };
}

/// Este processo é uma janela de abrir ou salvar?
pub fn ativo() -> bool {
    PEDIDO.with_borrow(|p| p.is_some())
}
/// A pessoa pode escolher um item só?
pub fn um_so() -> bool {
    PEDIDO.with_borrow(|p| p.as_ref().is_some_and(|p| !p.varios))
}
fn pasta_de_verdade(i: &gio::FileInfo) -> bool {
    match i.file_type() {
        gio::FileType::Directory | gio::FileType::Mountable | gio::FileType::Shortcut => true,
        gio::FileType::SymbolicLink => i.attribute_object("standard::file").and_downcast::<gio::File>().and_then(|f| f.path()).is_some_and(|p| p.is_dir()),
        _ => false,
    }
}
/// O arquivo aparece, com o filtro que o programa pediu?
pub fn passa(i: &gio::FileInfo) -> bool {
    PEDIDO.with_borrow(|p| {
        let Some(p) = p else { return true };
        if pasta_de_verdade(i) {
            return true;
        }
        if matches!(p.tipo, Tipo::Pasta | Tipo::SalvarVarios) {
            return false;
        }
        let Some((_, regras)) = FILTRO.get().and_then(|k| p.filtros.get(k)) else { return true };
        let nome = i.display_name();
        let tipo = i.content_type().or_else(|| i.attribute_string("standard::fast-content-type")).unwrap_or_default();
        // Sem extensão conhecida, só abrindo o arquivo para saber: melhor mostrar do que esconder o que a pessoa procura.
        regras.is_empty() || regras.iter().any(|(k, r)| if *k == 0 { combina(r, &nome) } else { tipo == "application/octet-stream" || tipo.is_empty() || gio::content_type_is_a(&tipo, r) })
    })
}

fn responder(r: &Resposta) {
    if RESPONDIDO.replace(true) {
        return;
    }
    let mut s = std::io::stdout().lock();
    let _ = writeln!(s, "{}", serde_json::to_string(r).unwrap_or_else(|_| "{}".into())).and_then(|_| s.flush());
}
/// A janela fechou sem escolha.
pub fn desistir() {
    responder(&Resposta::default());
}

/// Nome do programa que pediu, pelo cadastro do sistema.
fn quem(id: &str) -> Option<String> {
    if id.is_empty() {
        return None;
    }
    let alvo = format!("{id}.desktop");
    gio::AppInfo::all().into_iter().find(|a| a.id().is_some_and(|i| i == alvo)).map(|a| limpo(&a.name()))
}

/// Onde abrir: a pasta pedida, a da última vez ou a pessoal.
fn onde(p: &Pedido) -> gio::File {
    let ultima = cfg(|c| c.esc_pasta.clone());
    let ultima = (!ultima.is_empty()).then(|| gio::File::for_uri(&ultima)).and_then(|f| f.path());
    gio::File::for_path(p.pasta.clone().into_iter().chain(ultima).find(|d| d.is_dir()).unwrap_or_else(glib::home_dir))
}

pub struct Rodape {
    p: Rc<Pedido>,
    pub faixa: gtk::Box,
    pub pe: gtk::Box,
    nome: gtk::Entry,
    dito: gtk::Label,
    ok: gtk::Button,
    /// Cada opção extra do programa e como ler a escolha.
    opcoes: Vec<(String, Box<dyn Fn() -> String>)>,
    visto: RefCell<String>,
}

/// “8 arquivos: a, b, c…”: com muitos, a contagem vem antes, porque os nomes não cabem todos.
fn nomes(v: &[Arq]) -> String {
    let n = v.iter().take(6).map(|a| a.nome()).collect::<Vec<_>>().join(", ");
    if v.len() == 1 { n } else { format!("{} escolhidos: {n}{}", v.len(), if v.len() > 6 { "…" } else { "" }) }
}

impl Rodape {
    pub fn novo() -> Option<Self> {
        let p = PEDIDO.with_borrow(|p| p.clone())?;
        let titulo = if !p.titulo.trim().is_empty() { limpo(&p.titulo) } else {
            match p.tipo { Tipo::Abrir if p.varios => "Abrir arquivos", Tipo::Abrir => "Abrir arquivo", Tipo::Pasta => "Escolher pasta", _ => "Salvar" }.into()
        };
        let faixa = caixa(gtk::Orientation::Horizontal, 10, "escolher-topo");
        let t = rotulo(&titulo, "forte");
        t.set_ellipsize(gtk::pango::EllipsizeMode::End);
        faixa.append(&t);
        if let Some(q) = quem(&p.app) {
            faixa.append(&rotulo(&format!("para {q}"), "suave"));
        }
        let pe = caixa(gtk::Orientation::Vertical, 0, "escolher-pe");
        let mut opcoes: Vec<(String, Box<dyn Fn() -> String>)> = vec![];
        if !p.opcoes.is_empty() {
            let l = caixa(gtk::Orientation::Horizontal, 18, "escolher-linha");
            for o in &p.opcoes {
                if o.valores.is_empty() {
                    let c = gtk::CheckButton::builder().label(limpo(&o.nome)).active(o.inicial == "true").build();
                    l.append(&c);
                    opcoes.push((o.id.clone(), Box::new(move || c.is_active().to_string())));
                } else {
                    let nomes: Vec<String> = o.valores.iter().map(|v| limpo(&v.1)).collect();
                    let d = gtk::DropDown::from_strings(&nomes.iter().map(|s| s.as_str()).collect::<Vec<_>>());
                    d.set_selected(o.valores.iter().position(|v| v.0 == o.inicial).unwrap_or(0) as u32);
                    let q = caixa(gtk::Orientation::Horizontal, 8, "");
                    q.append(&rotulo(&limpo(&o.nome), "suave"));
                    q.append(&d);
                    l.append(&q);
                    let v = o.valores.clone();
                    opcoes.push((o.id.clone(), Box::new(move || v.get(d.selected() as usize).map(|x| x.0.clone()).unwrap_or_default())));
                }
            }
            pe.append(&l);
        }
        let l = caixa(gtk::Orientation::Horizontal, 10, "escolher-linha");
        let nome = gtk::Entry::builder().hexpand(true).valign(gtk::Align::Center).placeholder_text("Nome do arquivo").build();
        let dito = rotulo("", "suave");
        dito.set_hexpand(true);
        dito.set_ellipsize(gtk::pango::EllipsizeMode::End);
        if p.tipo == Tipo::Salvar {
            nome.set_text(&p.nome);
            l.append(&rotulo("NOME", "mono"));
            l.append(&nome);
        } else {
            l.append(&dito);
        }
        if !p.filtros.is_empty() && matches!(p.tipo, Tipo::Abrir | Tipo::Salvar) {
            let nomes: Vec<String> = p.filtros.iter().map(|f| if f.0.trim().is_empty() { f.1.iter().map(|x| x.1.as_str()).take(4).collect::<Vec<_>>().join(", ") } else { limpo(&f.0) }).collect();
            let d = gtk::DropDown::from_strings(&nomes.iter().map(|s| s.as_str()).collect::<Vec<_>>());
            d.set_valign(gtk::Align::Center);
            d.set_tooltip_text(Some("Tipos de arquivo que aparecem"));
            d.set_selected(FILTRO.get().unwrap_or(0) as u32);
            d.connect_selected_notify(|d| {
                FILTRO.set(Some(d.selected() as usize));
                super::redesenhar();
                super::atualizar_todas();
            });
            l.append(&d);
        }
        let ok = bt(&limpo(&p.aceitar.replace('_', "")), "pri", |_| {});
        if p.aceitar.trim().is_empty() {
            ok.set_label(match p.tipo { Tipo::Abrir => "ABRIR", Tipo::Pasta => "ESCOLHER", _ => "SALVAR" });
        }
        l.append(&bt("Cancelar", "cancelar", |b| if let Some(w) = b.root().and_downcast::<gtk::Window>() { w.close() }));
        l.append(&ok);
        pe.append(&l);
        Some(Rodape { p, faixa, pe, nome, dito, ok, opcoes, visto: Default::default() })
    }

    pub fn ligar(&self, j: &Rc<Janela>) {
        let j1 = Rc::downgrade(j);
        self.ok.connect_clicked(move |_| if let Some(j) = j1.upgrade() { confirmar(&j) });
        let j1 = Rc::downgrade(j);
        self.nome.connect_activate(move |_| if let Some(j) = j1.upgrade() { confirmar(&j) });
        let j1 = Rc::downgrade(j);
        self.nome.connect_changed(move |_| if let Some(j) = j1.upgrade() { j.atualizar() });
        let pai = self.p.pai.clone();
        j.win.set_modal(!self.p.solta);
        // Presa à janela de quem pediu, para não se perder atrás dela.
        j.win.connect_realize(move |w| {
            if let (Some(h), Some(s)) = (pai.strip_prefix("wayland:"), w.surface().and_then(|s| s.downcast::<gdk4_wayland::WaylandToplevel>().ok())) {
                s.set_transient_for_exported(h);
            }
        });
        let (e, salvar) = (self.nome.clone(), self.p.tipo == Tipo::Salvar);
        j.win.connect_map(move |_| {
            let mut s = std::io::stdout().lock();
            let _ = writeln!(s, "pronto").and_then(|_| s.flush());
            if salvar {
                e.grab_focus();
                let t = e.text();
                e.select_region(0, t.rfind('.').filter(|k| *k > 0).map(|k| t[..k].chars().count() as i32).unwrap_or(-1));
            }
        });
    }

    /// Texto e botão conforme o que está marcado.
    pub fn atualizar(&self, local: &gio::File, sel: &[Arq]) {
        let dir = local.path().filter(|_| !e_pagina(local));
        let (ok, t) = match self.p.tipo {
            Tipo::Abrir => match sel {
                [] => (false, if self.p.varios { "Escolha um ou mais arquivos" } else { "Escolha um arquivo" }.to_string()),
                [a] => (true, a.nome()),
                v => (v.iter().all(|a| !e_pasta(a)), if v.iter().any(e_pasta) { "Escolha só arquivos, sem pastas".into() } else { nomes(v) }),
            },
            Tipo::Pasta if sel.len() > 1 => (true, nomes(sel)),
            Tipo::Pasta | Tipo::SalvarVarios => (dir.is_some(), match (sel, &dir) { ([a], _) => format!("Pasta: {}", a.nome()), (_, Some(_)) => format!("Pasta: {}", nome_do_local(local)), _ => "Escolha uma pasta".into() }),
            Tipo::Salvar => {
                // Marcar um arquivo aproveita o nome dele.
                if let [a] = sel {
                    let u = a.file.uri().to_string();
                    if !e_pasta(a) && *self.visto.borrow() != u {
                        *self.visto.borrow_mut() = u;
                        let n = a.file.basename().map(|b| b.to_string_lossy().into_owned()).unwrap_or_default();
                        let e = self.nome.clone();
                        glib::idle_add_local_once(move || e.set_text(&n));
                    }
                } else {
                    self.visto.borrow_mut().clear();
                }
                (dir.is_some() && !self.nome.text().trim().is_empty(), String::new())
            }
        };
        self.ok.set_sensitive(ok);
        self.dito.set_label(&t);
        self.dito.set_tooltip_text(Some(&t).filter(|t| !t.is_empty()).map(|t| t.as_str()));
    }

    fn resposta(&self, v: Vec<PathBuf>) -> Resposta {
        Resposta {
            ok: true, uris: v.iter().filter_map(|p| glib::filename_to_uri(p, None).ok()).map(String::from).collect(),
            filtro: FILTRO.get().filter(|k| *k < self.p.filtros.len()), opcoes: self.opcoes.iter().map(|(k, f)| (k.clone(), f())).collect(),
        }
    }
}

fn e_pasta(a: &Arq) -> bool {
    a.pasta() || a.caminho().is_some_and(|p| p.is_dir())
}

/// Nome livre: "foto.png" vira "foto (2).png".
fn livre(d: &Path, n: &str, usados: &[PathBuf]) -> PathBuf {
    let (a, e) = match n.rfind('.').filter(|k| *k > 0) { Some(k) => n.split_at(k), None => (n, "") };
    let mut p = d.join(n);
    let mut k = 2;
    while p.symlink_metadata().is_ok() || usados.contains(&p) {
        p = d.join(format!("{a} ({k}){e}"));
        k += 1;
    }
    p
}

fn pode_gravar(d: &Path) -> bool {
    rustix::fs::access(d, rustix::fs::Access::WRITE_OK | rustix::fs::Access::EXEC_OK).is_ok()
}

/// O botão principal, Enter ou dois cliques num arquivo.
pub fn confirmar(j: &Rc<Janela>) {
    let Some(r) = &j.escolha else { return };
    let (p, local) = (j.painel(), j.painel().local());
    let sel = p.selecao();
    let fim = |v: Vec<PathBuf>| {
        let x = r.resposta(v);
        if x.uris.is_empty() {
            return dialogos::aviso("Não consegui usar este item", "Ele não tem um caminho que outro programa consiga abrir. Copie para o computador e tente de novo.");
        }
        guardar_pasta(&local);
        responder(&x);
        j.win.close();
    };
    match r.p.tipo {
        Tipo::Abrir => match &sel[..] {
            [] => {}
            [a] if e_pasta(a) => p.ir(&a.file),
            v if v.iter().any(e_pasta) => {}
            v => {
                let c: Vec<PathBuf> = v.iter().filter_map(|a| a.file.path()).collect();
                if c.len() != v.len() {
                    return fim(vec![]);
                }
                if let Some(n) = c.iter().find(|c| rustix::fs::access(c.as_path(), rustix::fs::Access::READ_OK).is_err()) {
                    return dialogos::aviso("Não dá para ler este arquivo", &format!("Sua conta não tem permissão para ler “{}”.", limpo(&n.file_name().unwrap_or_default().to_string_lossy())));
                }
                fim(c)
            }
        },
        Tipo::Pasta => {
            let c: Vec<PathBuf> = sel.iter().filter(|a| e_pasta(a)).filter_map(|a| a.file.path()).collect();
            fim(if c.is_empty() { local.path().into_iter().collect() } else { c })
        }
        Tipo::SalvarVarios => {
            let Some(d) = sel.first().filter(|a| e_pasta(a)).and_then(|a| a.file.path()).or(local.path()) else { return fim(vec![]) };
            if !pode_gravar(&d) {
                return dialogos::aviso("Não dá para salvar aqui", "Sua conta não tem permissão para gravar nesta pasta. Escolha outra.");
            }
            let mut v = vec![];
            for n in &r.p.arquivos {
                v.push(livre(&d, n, &v));
            }
            fim(v)
        }
        Tipo::Salvar => {
            let (Some(d), n) = (local.path(), r.nome.text().trim().to_string()) else { return };
            if n.is_empty() {
                return;
            }
            if nome_seguro(&n) != n {
                return dialogos::aviso("Escolha outro nome", "O nome não pode ter barra (/), letras invisíveis nem passar de 255 letras. Para mudar de pasta, use a lista.");
            }
            let c = d.join(&n);
            if c.is_dir() {
                return p.ir(&gio::File::for_path(c));
            }
            let existe = c.symlink_metadata().is_ok();
            if if existe { rustix::fs::access(&c, rustix::fs::Access::WRITE_OK).is_err() && c.exists() } else { !pode_gravar(&d) } {
                return dialogos::aviso("Não dá para salvar aqui", "Sua conta não tem permissão para gravar neste lugar. Escolha outra pasta ou outro nome.");
            }
            if existe {
                let (j1, c1) = (Rc::downgrade(j), c.clone());
                return dialogos::perguntar(j.win.upcast_ref(), "Substituir o arquivo?", &format!("“{}” já existe em {}. O conteúdo atual será perdido.", limpo(&n), nome_do_local(&local)), "Substituir", "perigo", move || {
                    let Some(j) = j1.upgrade() else { return };
                    let Some(r) = &j.escolha else { return };
                    guardar_pasta(&j.painel().local());
                    responder(&r.resposta(vec![c1.clone()]));
                    j.win.close();
                });
            }
            fim(vec![c])
        }
    }
}

fn guardar_pasta(f: &gio::File) {
    if f.is_native() && cfg(|c| c.esc_pasta != f.uri().as_str()) {
        mudar(|c| c.esc_pasta = f.uri().into());
    }
}

/// Lê o pedido da entrada e abre a janela. A resposta sai em uma linha.
pub fn rodar() -> glib::ExitCode {
    let mut t = String::new();
    let lido = std::io::stdin().lock().take(4 << 20).read_line(&mut t).ok().and_then(|_| serde_json::from_str::<Pedido>(&t).ok());
    let Some(p) = lido else {
        eprintln!("gurim-files: pedido inválido");
        return glib::ExitCode::FAILURE;
    };
    let p = Rc::new(p);
    FILTRO.set((!p.filtros.is_empty() && matches!(p.tipo, Tipo::Abrir | Tipo::Salvar)).then(|| p.filtro.unwrap_or(0)));
    PEDIDO.set(Some(p.clone()));
    glib::set_application_name("Gurim Files");
    glib::set_prgname(Some(super::ID));
    let app = gtk::Application::builder().application_id(super::ID).flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| super::preparar());
    app.connect_activate(move |app| { Janela::nova(app, &onde(&p)); });
    let r = app.run_with_args::<&str>(&[]);
    super::config::terminar();
    r
}
