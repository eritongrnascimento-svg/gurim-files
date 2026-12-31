//! Caixas de diálogo. Em todas, o botão em destaque é a opção que não perde nada.
use super::acoes;
use super::admin;
use super::comum::*;
use super::isolado;
use super::operacoes::{self, Resp, Trabalho, Volta};
use super::painel::Painel;
use crate::motor::{self, Conflito, Decisao, Interrompida, Relatorio, Resposta, Tipo};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// Janela de diálogo com a barra do Gurim. Devolve a janela e o corpo.
pub fn base(titulo: &str, pai: Option<&gtk::Window>, l: i32, a: i32) -> (gtk::Window, gtk::Box) {
    let w = gtk::Window::builder().title(titulo).default_width(l).default_height(a).modal(pai.is_some()).build();
    let pai = pai.cloned().or_else(|| super::app().and_then(|a| a.active_window()).filter(|w| w.is_visible())).or_else(|| super::JANELAS.with_borrow(|v| v.first().map(|j| j.win.clone().upcast())));
    w.set_transient_for(pai.as_ref());
    if let Some(app) = super::app() {
        w.set_application(Some(&app));
    }
    w.add_css_class("gf");
    w.add_css_class("dlg");
    super::desfoque::acompanhar(&w);
    let b = caixa(gtk::Orientation::Horizontal, 8, "titulo");
    let t = rotulo(titulo, "");
    t.set_hexpand(true);
    t.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    b.append(&t);
    let w1 = w.downgrade();
    let x = controle_janela("window-close", "Fechar", move |_| if let Some(w) = w1.upgrade() { w.close() });
    let controles = caixa(gtk::Orientation::Horizontal, 0, "");
    controles.append(&x);
    controles_na_barra(&b, &controles);
    // Sem barra própria, o GTK pede a decoração ao KWin, que já mostra o título.
    if !super::aparencia::barra_do_sistema() {
        w.set_titlebar(Some(&gtk::WindowHandle::builder().child(&b).build()));
    }
    let corpo = caixa(gtk::Orientation::Vertical, 12, "corpo");
    w.set_child(Some(&corpo));
    let k = gtk::EventControllerKey::new();
    let w1 = w.downgrade();
    k.connect_key_pressed(move |_, k, _, _| {
        if k == gdk::Key::Escape {
            if let Some(w) = w1.upgrade() {
                w.close();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    w.add_controller(k);
    (w, corpo)
}

fn texto(t: &str, classe: &str) -> gtk::Label {
    let l = rotulo(t, classe);
    l.set_wrap(true);
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    l.set_max_width_chars(58);
    l
}

fn pes(corpo: &gtk::Box) -> gtk::Box {
    let v = caixa(gtk::Orientation::Vertical, 0, "");
    v.set_vexpand(true);
    corpo.append(&v);
    let b = caixa(gtk::Orientation::Horizontal, 8, "");
    b.set_halign(gtk::Align::End);
    corpo.append(&b);
    b
}

fn fecha(w: &gtk::Window) -> impl Fn(&gtk::Button) + 'static {
    let w = w.downgrade();
    move |_| if let Some(w) = w.upgrade() { w.close() }
}

pub fn aviso(titulo: &str, t: &str) {
    let (w, c) = base(titulo, None, 460, 180);
    c.append(&texto(t, "suave"));
    let p = pes(&c);
    let b = bt("Entendi", "pri", fecha(&w));
    p.append(&b);
    w.present();
    b.grab_focus();
}

/// Pede usuário e senha e confirma a identidade de um servidor. A senha passa daqui direto para o serviço que conecta:
/// não vai para arquivo, registro nem linha de comando. Sem resposta, a conexão é cancelada.
pub fn acesso(pai: &gtk::Window, nome: &str, aberto: bool) -> (gio::MountOperation, Rc<std::cell::Cell<bool>>) {
    let desistiu = Rc::new(std::cell::Cell::new(false));
    let (d1, d2) = (desistiu.clone(), desistiu.clone());
    let op = gio::MountOperation::new();
    let vezes = std::cell::Cell::new(0);
    let (pai1, nome1) = (pai.clone(), limpo(nome));
    op.connect_ask_password(move |op, _, usuario, dominio, pede| {
        // Sem parar o sinal aqui, o GIO responde "não tratado" sozinho antes da pessoa.
        op.stop_signal_emission_by_name("ask-password");
        let (w, c) = base("Entrar", Some(&pai1), 480, 200);
        c.append(&texto(&format!("“{nome1}” pede uma senha."), ""));
        if vezes.replace(vezes.get() + 1) > 0 {
            c.append(&texto("Usuário ou senha não aceitos. Tente de novo.", "erro"));
        }
        if aberto {
            c.append(&texto("Esta conexão não é protegida: a senha passa aberta pela rede.", "erro"));
        }
        let campo = |t: &str, v: &str| {
            c.append(&rotulo(t, "mono"));
            let e = gtk::Entry::builder().text(v).max_length(512).build();
            c.append(&e);
            e
        };
        let usu = pede.contains(gio::AskPasswordFlags::NEED_USERNAME).then(|| campo("USUÁRIO", usuario));
        // O domínio só importa em redes de empresa; "WORKGROUP" e "SAMBA" são o normal de uma casa.
        let dom = (pede.contains(gio::AskPasswordFlags::NEED_DOMAIN) && !["", "WORKGROUP", "SAMBA"].contains(&dominio.to_uppercase().as_str())).then(|| campo("DOMÍNIO", dominio));
        let dominio = dominio.to_string();
        let sen = pede.contains(gio::AskPasswordFlags::NEED_PASSWORD).then(|| {
            c.append(&rotulo("SENHA", "mono"));
            let e = gtk::PasswordEntry::builder().show_peek_icon(true).build();
            c.append(&e);
            e
        });
        let guarda = gtk::CheckButton::with_label("Guardar no cofre de senhas do sistema");
        if pede.contains(gio::AskPasswordFlags::SAVING_SUPPORTED) { c.append(&guarda) }
        let p = pes(&c);
        let feito = Rc::new(std::cell::Cell::new(false));
        p.append(&bt("Cancelar", "", fecha(&w)));
        if pede.contains(gio::AskPasswordFlags::ANONYMOUS_SUPPORTED) {
            let (op, w, f) = (op.clone(), w.clone(), feito.clone());
            p.append(&bt("Entrar sem senha", "", move |_| {
                op.set_anonymous(true);
                f.set(true);
                op.reply(gio::MountOperationResult::Handled);
                w.close();
            }));
        }
        let entrar = {
            let (op, w, f, usu, dom, sen) = (op.clone(), w.clone(), feito.clone(), usu.clone(), dom, sen.clone());
            Rc::new(move || {
                op.set_anonymous(false);
                if let Some(u) = &usu { op.set_username(Some(&u.text())) }
                op.set_domain(Some(&dom.as_ref().map_or(dominio.clone(), |d| d.text().to_string())));
                if let Some(s) = &sen {
                    op.set_password(Some(&s.text()));
                    s.set_text("");
                }
                op.set_password_save(if guarda.is_active() { gio::PasswordSave::Permanently } else { gio::PasswordSave::Never });
                f.set(true);
                op.reply(gio::MountOperationResult::Handled);
                w.close();
            })
        };
        let e1 = entrar.clone();
        p.append(&bt("Entrar", "pri", move |_| e1()));
        if let Some(s) = &sen { s.connect_activate(move |_| entrar()); }
        let (op, d) = (op.clone(), d1.clone());
        w.connect_close_request(move |_| {
            if !feito.replace(true) {
                d.set(true);
                op.reply(gio::MountOperationResult::Aborted);
            }
            glib::Propagation::Proceed
        });
        w.present();
        match (&usu, &sen) {
            (Some(u), _) if u.text().is_empty() => { u.grab_focus(); }
            (_, Some(s)) => { s.grab_focus(); }
            _ => {}
        }
    });
    let pai = pai.clone();
    // O binding do GIO ainda não traz este sinal pronto.
    op.connect_local("ask-question", false, move |v| {
        let op = v[0].get::<gio::MountOperation>().ok()?;
        let (recado, opcoes) = (v[1].get::<String>().unwrap_or_default(), v[2].get::<Vec<String>>().unwrap_or_default());
        op.stop_signal_emission_by_name("ask-question");
        let (w, c) = base("Confira antes de continuar", Some(&pai), 540, 260);
        c.append(&texto("Na primeira vez num servidor isto é normal. Se você já usou este servidor neste computador, pare: alguém pode estar no meio do caminho.", ""));
        // Alguns servidores mandam uma chave que o serviço não sabe descrever, e ele escreve "???".
        for l in recado.lines().map(str::trim).filter(|l| !l.is_empty() && !l.contains("???")).take(8) {
            c.append(&texto(&limpo(l).chars().take(400).collect::<String>(), "suave"));
        }
        let p = pes(&c);
        let feito = Rc::new(std::cell::Cell::new(false));
        let seguro = bt("Cancelar", "pri", fecha(&w));
        p.append(&seguro);
        for (i, t) in opcoes.iter().enumerate().take(3) {
            // A última opção do sistema é sempre desistir, e "Cancelar" já faz isso.
            if i + 1 == opcoes.len() && i > 0 { continue }
            let (op, w, f) = (op.clone(), w.clone(), feito.clone());
            p.append(&bt(&limpo(t), "perigo", move |_| {
                op.set_choice(i as i32);
                f.set(true);
                op.reply(gio::MountOperationResult::Handled);
                w.close();
            }));
        }
        let (op, d) = (op.clone(), d2.clone());
        w.connect_close_request(move |_| {
            if !feito.replace(true) {
                d.set(true);
                op.reply(gio::MountOperationResult::Aborted);
            }
            glib::Propagation::Proceed
        });
        w.present();
        seguro.grab_focus();
        None
    });
    (op, desistiu)
}

pub fn perguntar(pai: &gtk::Window, titulo: &str, t: &str, sim: &str, classe: &str, f: impl Fn() + 'static) {
    let (w, c) = base(titulo, Some(pai), 480, 190);
    c.append(&texto(t, "suave"));
    let p = pes(&c);
    let nao = bt("Cancelar", if classe == "perigo" { "pri" } else { "" }, fecha(&w));
    p.append(&nao);
    let w1 = w.clone();
    let b = bt(sim, classe, move |_| {
        w1.close();
        f();
    });
    p.append(&b);
    w.present();
    if classe == "perigo" { nao.grab_focus() } else { b.grab_focus() };
}

pub fn erros(titulo: &str, r: &Relatorio) {
    let (w, c) = base("Nem tudo deu certo", None, 620, 380);
    c.append(&texto(titulo, "forte"));
    c.append(&texto(&format!("{} · {}. O que falhou continua no lugar de origem.", plural(r.feitos as usize, "item pronto", "itens prontos"), plural(r.erros.len(), "falha", "falhas")), "suave"));
    let l = caixa(gtk::Orientation::Vertical, 0, "cartao perigo");
    for (p, e) in r.erros.iter().take(200) {
        let b = caixa(gtk::Orientation::Vertical, 2, "par");
        if !p.as_os_str().is_empty() {
            let n = rotulo(&p.to_string_lossy(), "");
            n.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            n.set_tooltip_text(Some(&p.to_string_lossy()));
            b.append(&n);
        }
        b.append(&texto(e, "erro"));
        l.append(&b);
    }
    c.append(&gtk::ScrolledWindow::builder().child(&l).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build());
    let p = caixa(gtk::Orientation::Horizontal, 8, "");
    p.set_halign(gtk::Align::End);
    if r.guardado {
        c.append(&texto("Depois de arrumar ou reconectar o disco, dá para continuar daqui.", "suave"));
        let f = fecha(&w);
        p.append(&bt("Continuar", "", move |b| { f(b); super::operacoes::conferir_interrompidas() }));
    }
    p.append(&bt("Fechar", "pri", fecha(&w)));
    c.append(&p);
    w.present();
}

fn lado(t: &str, x: &motor::Lado, destaque: bool) -> gtk::Box {
    let b = caixa(gtk::Orientation::Vertical, 6, if destaque { "cartao destaque" } else { "cartao" });
    b.set_hexpand(true);
    b.append(&rotulo(t, "mono"));
    let pilha = gtk::Stack::new();
    let ic = gtk::Image::builder().pixel_size(84).height_request(170).build();
    let f = gio::File::for_path(&x.caminho);
    let info = f.query_info("standard::icon,standard::content-type", gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS, gio::Cancellable::NONE).ok();
    if let Some(i) = info.as_ref().and_then(|i| i.icon()) {
        ic.set_from_gicon(&i);
    }
    pilha.add_named(&ic, Some("i"));
    let foto = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).height_request(170).build();
    pilha.add_named(&foto, Some("f"));
    b.append(&pilha);
    if let Some(m) = info.and_then(|i| i.content_type()).filter(|_| !x.pasta) {
        isolado::miniatura(&x.caminho, &f.uri(), &m, x.modificado, x.tamanho as i64, 256, move |t| {
            foto.set_paintable(Some(&t));
            pilha.set_visible_child_name("f");
        });
    }
    b.append(&rotulo(&if x.pasta { "Pasta".into() } else { tamanho(x.tamanho) }, "forte"));
    b.append(&rotulo(&data(x.modificado), "suave"));
    b
}

thread_local! {
    static PERGUNTA: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
pub fn perguntando() -> bool {
    PERGUNTA.get()
}

pub fn conflito(k: &Conflito, resp: Resp) {
    PERGUNTA.set(true);
    let (w, c) = base("Este item já existe no destino", None, 720, 440);
    let nome = k.atual.caminho.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let onde = k.atual.caminho.parent().map(|p| nome_do_local(&gio::File::for_path(p))).unwrap_or_default();
    c.append(&texto(&format!("Já existe “{nome}” em {onde}. O que você quer fazer?"), "suave"));
    let l = caixa(gtk::Orientation::Horizontal, 12, "");
    l.set_homogeneous(true);
    let rec = k.novo.modificado >= k.atual.modificado;
    l.append(&lado(if rec { "NOVO · MAIS RECENTE" } else { "NOVO · MAIS ANTIGO" }, &k.novo, true));
    l.append(&lado("O QUE JÁ ESTÁ LÁ", &k.atual, false));
    c.append(&l);
    let todos = gtk::CheckButton::with_label("Fazer o mesmo com os outros");
    todos.set_hexpand(true);
    let p = caixa(gtk::Orientation::Horizontal, 8, "");
    p.append(&todos);
    let resp = Rc::new(RefCell::new(Some(resp)));
    let responder = |r: Resposta| {
        let (x, w, t) = (resp.clone(), w.downgrade(), todos.clone());
        move |_: &gtk::Button| {
            if let Some(tx) = x.borrow_mut().take() {
                let _ = tx.send(Decisao { resposta: r, para_todos: t.is_active() });
            }
            if let Some(w) = w.upgrade() {
                w.close();
            }
        }
    };
    p.append(&bt("Cancelar tudo", "", responder(Resposta::Cancelar)));
    p.append(&bt("Pular", "", responder(Resposta::Pular)));
    let s = bt("Substituir", "", responder(Resposta::Substituir));
    s.set_sensitive(k.pode_substituir);
    p.append(&s);
    let d = bt("Manter os dois", "pri", responder(Resposta::ManterDois));
    p.append(&d);
    c.append(&p);
    // Fechar a janela pula só este item: não mexe em nada e a cópia dos outros continua.
    w.connect_close_request(move |_| {
        if let Some(tx) = resp.borrow_mut().take() {
            let _ = tx.send(Decisao { resposta: Resposta::Pular, para_todos: false });
        }
        PERGUNTA.set(false);
        glib::Propagation::Proceed
    });
    w.present();
    d.grab_focus();
}

pub fn interrompida(i: Interrompida) {
    let (w, c) = base("A cópia parou no meio", None, 540, 300);
    let p = &i.pedido;
    let n = p.itens.len();
    c.append(&texto("O computador desligou, o programa fechou ou o disco falhou antes de terminar.", "suave"));
    let k = caixa(gtk::Orientation::Vertical, 0, "cartao");
    let oque = if n == 1 { p.itens[0].origem.file_name().unwrap_or_default().to_string_lossy().into_owned() } else { format!("{n} itens") };
    super::visao::par(&k, if p.tipo == Tipo::Copiar { "Copiando" } else { "Movendo" }, &oque);
    super::visao::par(&k, "Para", &p.destino.to_string_lossy());
    c.append(&k);
    c.append(&texto("Nada ficou pela metade com o nome final. Continuar confere o que já chegou e leva só o que falta.", "suave"));
    let i = Rc::new(RefCell::new(Some(i)));
    let b = pes(&c);
    b.append(&bt("Decidir depois", "", fecha(&w)));
    let (i1, w1) = (i.clone(), w.clone());
    b.append(&bt("Não continuar", "", move |_| {
        if let Some(i) = i1.borrow_mut().take() {
            gio::spawn_blocking(move || motor::descartar(i));
        }
        w1.close();
    }));
    let w1 = w.clone();
    let go = bt("Continuar", "pri", move |_| {
        if let Some(i) = i.borrow_mut().take() {
            let d = i.pedido.destino.clone();
            operacoes::por(if i.pedido.tipo == Tipo::Copiar { "Continuando a cópia" } else { "Continuando a mudança de lugar" }.into(), Trabalho::Retomar(i), Some(d));
        }
        w1.close();
    });
    b.append(&go);
    w.present();
    go.grab_focus();
}

pub fn apagar(a: &[Arq], pai: &gtk::Window) {
    let (w, c) = base("Apagar para sempre?", Some(pai), 520, 260);
    let adm = a.iter().any(|a| super::admin::e(&a.file));
    let lixo = adm || a.iter().any(|a| na_lixeira(&a.file));
    let quem = if a.len() == 1 { format!("“{}”", a[0].nome()) } else { format!("{} itens", a.len()) };
    c.append(&texto(&format!("Você vai apagar {quem}{}.", if adm { " como administrador" } else if lixo { "" } else { " sem passar pela lixeira" }), "suave"));
    let k = caixa(gtk::Orientation::Vertical, 3, "cartao perigo");
    k.append(&rotulo("Não dá para desfazer.", "erro"));
    if !lixo {
        k.append(&rotulo("Para poder recuperar, use “Mover para a lixeira”.", "suave"));
    }
    c.append(&k);
    let f: Vec<_> = a.iter().map(|a| a.file.clone()).collect();
    let p = pes(&c);
    let nao = bt("Cancelar", if lixo { "pri" } else { "" }, fecha(&w));
    p.append(&nao);
    if !lixo {
        let (f, w1) = (f.clone(), w.clone());
        let b = bt("Mover para a lixeira", "pri", move |_| {
            operacoes::por("Mandando para a lixeira".into(), Trabalho::Lixeira(f.clone()), None);
            w1.close();
        });
        p.append(&b);
    }
    let w1 = w.clone();
    p.append(&bt("Apagar", "perigo", move |_| {
        operacoes::por(format!("Apagando {}", plural(f.len(), "item", "itens")), Trabalho::Apagar(f.clone()), None);
        w1.close();
    }));
    w.present();
    nao.grab_focus();
}

pub fn esvaziar(pai: &gtk::Window) {
    let raiz = gio::File::for_uri("trash:///");
    let f: Vec<_> = raiz.enumerate_children("standard::name", gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS, gio::Cancellable::NONE).into_iter().flatten().flatten().map(|i| raiz.child(i.name())).collect();
    if f.is_empty() {
        return aviso("Lixeira", "A lixeira já está vazia.");
    }
    perguntar(pai, "Esvaziar a lixeira?", &format!("{} da lixeira para sempre. Não dá para desfazer.", if f.len() == 1 { "1 item sai".into() } else { format!("{} itens saem", f.len()) }), "Esvaziar", "perigo", move || {
        operacoes::por("Esvaziando a lixeira".into(), Trabalho::Apagar(f.clone()), None)
    });
}

/// Pede um nome. `f` devolve o erro a mostrar, ou nada se deu certo.
fn nome(titulo: &str, pai: &gtk::Window, inicial: &str, antes_da_extensao: bool, pe: &str, botao: &str, faz: impl Fn(&str) -> Result<PathBuf, String> + Send + Sync + 'static, pronto: impl Fn(PathBuf) + 'static) {
    let (w, c) = base(titulo, Some(pai), 480, 220);
    c.append(&rotulo("NOME", "mono"));
    let e = gtk::Entry::builder().text(inicial).activates_default(true).build();
    c.append(&e);
    let er = texto(pe, "suave");
    c.append(&er);
    let p = pes(&c);
    p.append(&bt("Cancelar", "", fecha(&w)));
    let (w1, e1) = (w.clone(), e.clone());
    let (faz, pronto) = (std::sync::Arc::new(faz), Rc::new(pronto));
    let b = bt(botao, "pri", move |b| {
        // O disco pode demorar para confirmar: a espera fica fora da janela.
        let (w, er, b, faz, pronto, n) = (w1.clone(), er.clone(), b.clone(), faz.clone(), pronto.clone(), e1.text().to_string());
        b.set_sensitive(false);
        glib::spawn_future_local(async move {
            match gio::spawn_blocking(move || faz(&n)).await.unwrap_or_else(|_| Err("Não deu certo. Tente de novo.".into())) {
                Ok(p) => { w.close(); pronto(p) }
                Err(t) => {
                    er.set_label(&t);
                    er.remove_css_class("suave");
                    er.add_css_class("erro");
                    b.set_sensitive(true);
                }
            }
        });
    });
    p.append(&b);
    w.set_default_widget(Some(&b));
    w.present();
    e.grab_focus();
    // Marca só o nome, sem a extensão.
    let fim = if antes_da_extensao { inicial.rfind('.').filter(|k| *k > 0).map(|k| inicial[..k].chars().count() as i32) } else { None };
    e.select_region(0, fim.unwrap_or(-1));
}

pub fn criar(p: &Rc<Painel>, local: &gio::File, pasta: bool) {
    let Some(j) = p.janela() else { return };
    let (p, pe) = (p.clone(), format!("Em {}", nome_do_local(local)));
    if admin::e(local) {
        let u = local.uri().to_string();
        return nome(if pasta { "Criar pasta" } else { "Criar arquivo de texto" }, j.win.upcast_ref(), if pasta { "Nova pasta" } else { "Novo texto.txt" }, !pasta, &pe, "Criar", move |n| admin::criar(&u, n, pasta), move |r| ver_admin(&p, &r));
    }
    let Some(d) = local.path() else { return };
    nome(if pasta { "Criar pasta" } else { "Criar arquivo de texto" }, j.win.upcast_ref(), if pasta { "Nova pasta" } else { "Novo texto.txt" }, !pasta, &pe, "Criar", move |n| {
        if pasta { motor::criar_pasta(&d, n.as_ref()) } else { motor::criar_arquivo(&d, n.as_ref()) }
    }, move |r| p.destacar(&gio::File::for_path(r)));
}

/// Relê a pasta de administrador e marca o item: ela não é vigiada, para não pedir a senha sozinha.
fn ver_admin(p: &Rc<Painel>, r: &std::path::Path) {
    p.montar();
    if let Some(f) = admin::de(&gio::File::for_path(r)) { p.destacar(&f) }
}

pub fn renomear(p: &Rc<Painel>, a: &[Arq]) {
    let Some(j) = p.janela() else { return };
    if let Some(x) = a.first().filter(|x| admin::e(&x.file)) {
        if a.len() > 1 { return aviso("Um de cada vez", "Como administrador, troque o nome de um item por vez.") }
        let (p, u) = (p.clone(), x.file.uri().to_string());
        return nome("Renomear", j.win.upcast_ref(), &admin::caminho(&x.file).file_name().unwrap_or_default().to_string_lossy(), !x.pasta(), "Se já existir um item com o nome novo, nada é trocado.", "Renomear", move |n| admin::renomear(&u, n), move |r| ver_admin(&p, &r));
    }
    if a.len() > 1 {
        return renomear_varios(a, j.win.upcast_ref());
    }
    let Some((a, c)) = a.first().and_then(|a| Some((a.clone(), a.caminho()?))) else { return };
    let atual = c.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let (p, c1) = (p.clone(), c.clone());
    nome("Renomear", j.win.upcast_ref(), &atual, !a.pasta(), "Se já existir um item com o nome novo, nada é trocado.", "Renomear", move |n| {
        motor::renomear(&c1, n.as_ref())
    }, move |r| if r != c {
        operacoes::anotar_volta(Volta::Renomeou(c.clone(), r.clone()));
        p.destacar(&gio::File::for_path(r));
    });
}

fn renomear_varios(a: &[Arq], pai: &gtk::Window) {
    let v: Vec<PathBuf> = a.iter().filter_map(|a| a.caminho()).collect();
    let (w, c) = base("Renomear vários", Some(pai), 620, 460);
    c.append(&rotulo("NOME NOVO (O # VIRA O NÚMERO)", "mono"));
    let e = gtk::Entry::builder().text("arquivo-#").build();
    c.append(&e);
    let l = caixa(gtk::Orientation::Vertical, 0, "cartao");
    c.append(&gtk::ScrolledWindow::builder().child(&l).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build());
    let er = texto("", "erro");
    c.append(&er);
    let v = Rc::new(v);
    let v1 = v.clone();
    let novos = move |t: &str| -> Vec<String> {
        let casas = v1.len().to_string().len().max(2);
        let t = if t.contains('#') { t.to_string() } else { format!("{t}-#") };
        v1.iter().enumerate().map(|(k, p)| {
            let ext = p.extension().filter(|_| !p.is_dir()).map(|x| format!(".{}", x.to_string_lossy())).unwrap_or_default();
            format!("{}{ext}", t.replace('#', &format!("{:0casas$}", k + 1)))
        }).collect()
    };
    let novos = Rc::new(novos);
    let (n1, v1, l1) = (novos.clone(), v.clone(), l.clone());
    let ver = move |e: &gtk::Entry| {
        limpar(&l1);
        for (p, n) in v1.iter().zip(n1(&e.text())).take(100) {
            let b = caixa(gtk::Orientation::Horizontal, 10, "par");
            let o = rotulo(&p.file_name().unwrap_or_default().to_string_lossy(), "suave");
            o.set_hexpand(true);
            o.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            b.append(&o);
            b.append(&rotulo(&format!("→  {n}"), "forte"));
            l1.append(&b);
        }
    };
    ver(&e);
    e.connect_changed(ver);
    let p = caixa(gtk::Orientation::Horizontal, 8, "");
    p.set_halign(gtk::Align::End);
    p.append(&bt("Cancelar", "", fecha(&w)));
    let w1 = w.clone();
    let b = bt("Renomear", "pri", move |b| {
        let n = novos(&e.text());
        // Confere tudo antes de trocar o primeiro nome.
        for (p, x) in v.iter().zip(&n) {
            let r = motor::nome_valido(x.as_ref()).and_then(|_| {
                let d = p.with_file_name(x);
                if d != *p && std::fs::symlink_metadata(&d).is_ok() { Err(format!("Já existe “{x}”. Nada foi renomeado.")) } else { Ok(()) }
            });
            if let Err(t) = r {
                return er.set_label(&t);
            }
        }
        let (v, w, er, b) = (v.to_vec(), w1.clone(), er.clone(), b.clone());
        b.set_sensitive(false);
        glib::spawn_future_local(async move {
            let (feitos, erro) = gio::spawn_blocking(move || {
                let mut f = vec![];
                for (p, x) in v.iter().zip(&n) {
                    match motor::renomear(p, x.as_ref()) { Ok(r) => f.push((p.clone(), r)), Err(t) => return (f, Some(t)) }
                }
                (f, None)
            }).await.unwrap_or_else(|_| (vec![], Some("Não deu certo. Confira a pasta e tente de novo.".into())));
            for (de, para) in feitos.into_iter().filter(|(a, b)| a != b) {
                operacoes::anotar_volta(Volta::Renomeou(de, para));
            }
            b.set_sensitive(true);
            match erro { Some(t) => er.set_label(&t), None => w.close() }
        });
    });
    p.append(&b);
    c.append(&p);
    w.present();
}

pub fn abrir_com(a: &[Arq], pai: &gtk::Window) {
    let Some(m) = a.first().map(|a| a.mime()) else { return };
    let (w, c) = base("Abrir com", Some(pai), 520, 520);
    c.append(&texto(&format!("Escolha o aplicativo para {}.", if a.len() == 1 { format!("“{}”", a[0].nome()) } else { format!("{} arquivos", a.len()) }), "suave"));
    let busca = gtk::Entry::builder().placeholder_text("Procurar aplicativo").build();
    c.append(&busca);
    let l = caixa(gtk::Orientation::Vertical, 0, "");
    let rol = gtk::ScrolledWindow::builder().child(&l).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    rol.add_css_class("cartao");
    c.append(&rol);
    let sempre = gtk::CheckButton::with_label(&format!("Usar sempre para {}", tipo(&m, false)));
    c.append(&sempre);
    let rec = gio::AppInfo::recommended_for_type(&m);
    let mut todos: Vec<_> = gio::AppInfo::all().into_iter().filter(|x| x.should_show() && !rec.iter().any(|r| r.equal(x))).collect();
    todos.sort_by_key(|x| x.name().to_lowercase());
    let mut botoes = vec![];
    for app in rec.into_iter().chain(todos) {
        let b = gtk::Button::new();
        b.add_css_class("loc");
        let h = caixa(gtk::Orientation::Horizontal, 10, "");
        let i = gtk::Image::builder().pixel_size(24).build();
        if let Some(g) = app.icon() {
            i.set_from_gicon(&g);
        }
        h.append(&i);
        h.append(&rotulo(&app.name(), ""));
        b.set_child(Some(&h));
        l.append(&b);
        botoes.push((super::lista::sem_acento(&app.name()), b.clone()));
        let (a, w, s, m, pai1) = (a.to_vec(), w.downgrade(), sempre.clone(), m.clone(), pai.clone());
        b.connect_clicked(move |_| {
            if s.is_active() {
                if let Err(e) = app.set_as_default_for_type(&m) {
                    aviso("Não consegui guardar a escolha", e.message());
                }
            }
            if let Some(w) = w.upgrade() {
                w.close();
            }
            acoes::abrir_escolhido(&app, &a, &pai1);
        });
    }
    busca.connect_changed(move |e| {
        let t = super::lista::sem_acento(&e.text());
        botoes.iter().for_each(|(n, b)| b.set_visible(n.contains(&t)));
    });
    w.present();
    busca.grab_focus();
}

/// Soma sem recursão: uma pasta com milhares de níveis não derruba o programa.
fn somar(p: &std::path::Path, n: &mut u64, b: &mut u64, para: &std::sync::atomic::AtomicBool) {
    let mut fila = vec![p.to_owned()];
    while let Some(p) = fila.pop() {
        if para.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
        *n += 1;
        if m.is_dir() {
            fila.extend(std::fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()));
        } else {
            *b += m.len();
        }
    }
}

/// Nome do dono de um arquivo.
pub fn dono(uid: u32) -> String {
    if uid == rustix::process::getuid().as_raw() {
        return glib::user_name().to_string_lossy().into_owned();
    }
    std::fs::read_to_string("/etc/passwd").ok().and_then(|t| t.lines().find_map(|l| { let p: Vec<_> = l.split(':').collect(); (p.get(2)? == &uid.to_string()).then(|| p[0].to_string()) })).unwrap_or(uid.to_string())
}

pub fn propriedades(a: &[Arq], pai: &gtk::Window) {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let Some(um) = a.first() else { return };
    let so = a.len() == 1;
    let (w, c) = base("Propriedades", Some(pai), 760, 470);
    let h = caixa(gtk::Orientation::Horizontal, 22, "");
    h.set_vexpand(true);
    let e = caixa(gtk::Orientation::Vertical, 10, "");
    e.set_width_request(210);
    let i = gtk::Image::builder().pixel_size(120).height_request(150).build();
    match um.info.icon().filter(|_| so) {
        Some(g) => i.set_from_gicon(&g),
        None => i.set_icon_name(Some("folder-documents")),
    }
    e.append(&i);
    let t = texto(&if so { um.nome() } else { format!("{} itens", a.len()) }, "h2");
    t.set_max_width_chars(20);
    t.set_justify(gtk::Justification::Center);
    t.set_halign(gtk::Align::Center);
    e.append(&t);
    h.append(&e);
    let d = caixa(gtk::Orientation::Vertical, 0, "cartao");
    d.set_hexpand(true);
    use super::visao::par;
    if so {
        par(&d, "Tipo", &tipo(&um.mime(), um.pasta()));
    }
    if let Some(p) = um.file.parent().and_then(|p| admin::comum(&p).path()) {
        par(&d, "Lugar", &p.to_string_lossy());
    }
    let tam = caixa(gtk::Orientation::Vertical, 0, "");
    par(&tam, "Tamanho", "Somando…");
    d.append(&tam);
    let cam: Vec<PathBuf> = a.iter().filter_map(|a| if admin::e(&a.file) { Some(admin::caminho(&a.file)) } else { a.caminho() }).collect();
    let parar = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (p1, c1) = (parar.clone(), cam.clone());
    let tam1 = tam.downgrade();
    let arq = so && !um.pasta();
    glib::spawn_future_local(async move {
        let (n, b) = gio::spawn_blocking(move || { let (mut n, mut b) = (0, 0); c1.iter().for_each(|p| somar(p, &mut n, &mut b, &p1)); (n, b) }).await.unwrap_or_default();
        if let Some(t) = tam1.upgrade() {
            limpar(&t);
            par(&t, "Tamanho", &if arq { format!("{} ({b} bytes)", tamanho(b)) } else { format!("{} em {}", tamanho(b), plural(n as usize, "item", "itens")) });
        }
    });
    w.connect_close_request(move |_| { parar.store(true, std::sync::atomic::Ordering::Relaxed); glib::Propagation::Proceed });
    if let (true, Some(p)) = (so, cam.first().cloned()) {
        par(&d, "Modificado", &data(um.modificado()));
        if let Some(s) = acoes::veio_de(&p) {
            par(&d, "Baixado de", &s);
        }
        if let Ok(m) = std::fs::symlink_metadata(&p) {
            if m.is_symlink() {
                par(&d, "Aponta para", &std::fs::read_link(&p).map(|x| x.to_string_lossy().into_owned()).unwrap_or_default());
            }
            let meu = m.uid() == rustix::process::getuid().as_raw();
            let q = |b: u32| match (m.mode() >> b) & 6 { 6 => "ler e gravar", 4 => "só ler", 2 => "só gravar", _ => "nada" };
            par(&d, "Dono", &dono(m.uid()));
            par(&d, "Permissões", &format!("Você: {}\nGrupo: {}\nOutros: {}", if meu { q(6).to_string() } else { "arquivo de outro usuário".into() }, q(3), q(0)));
            if meu && m.is_file() {
                let l = caixa(gtk::Orientation::Horizontal, 10, "par");
                let r = rotulo("Pode rodar como programa", "fraco");
                r.set_hexpand(true);
                l.append(&r);
                let s = gtk::Switch::builder().active(m.mode() & 0o100 != 0).valign(gtk::Align::Center).build();
                let p1 = p.clone();
                s.connect_state_set(move |_, sim| {
                    let r = std::fs::metadata(&p1).and_then(|m| {
                        let x = m.permissions().mode() & 0o777;
                        std::fs::set_permissions(&p1, std::fs::Permissions::from_mode(if sim { x | ((x & 0o444) >> 2) } else { x & !0o111 }))
                    });
                    match r {
                        Ok(()) => glib::Propagation::Proceed,
                        Err(e) => { aviso("Não consegui mudar", &e.to_string()); glib::Propagation::Stop }
                    }
                });
                l.append(&s);
                d.append(&l);
                let l = caixa(gtk::Orientation::Horizontal, 10, "par");
                let r = rotulo("Impressão SHA-256", "fraco");
                r.set_hexpand(true);
                r.set_selectable(true);
                r.set_can_focus(false);
                r.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
                l.append(&r);
                l.append(&bt("Calcular", "", move |b| {
                    let (p, r, b) = (p.clone(), r.clone(), b.clone());
                    b.set_sensitive(false);
                    glib::spawn_future_local(async move {
                        let s = gio::spawn_blocking(move || -> std::io::Result<String> {
                            let mut f = isolado::abrir_leitura(&p).ok_or(std::io::ErrorKind::Unsupported)?;
                            let mut k = glib::Checksum::new(glib::ChecksumType::Sha256).ok_or(std::io::ErrorKind::Other)?;
                            let mut b = vec![0; 1 << 20];
                            loop {
                                let n = std::io::Read::read(&mut f, &mut b)?;
                                if n == 0 { return Ok(k.string().unwrap_or_default()) }
                                k.update(&b[..n]);
                            }
                        }).await;
                        match s {
                            Ok(Ok(s)) => {
                                r.set_label(&s);
                                r.set_tooltip_text(Some(&s));
                                acoes::copiar_texto(&s);
                                b.set_label("COPIADA");
                            }
                            _ => r.set_label("Não consegui ler o arquivo"),
                        }
                    });
                }));
                d.append(&l);
            }
        }
    }
    h.append(&gtk::ScrolledWindow::builder().child(&d).hexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build());
    c.append(&h);
    let p = caixa(gtk::Orientation::Horizontal, 8, "");
    p.set_halign(gtk::Align::End);
    p.append(&bt("Fechar", "pri", fecha(&w)));
    c.append(&p);
    w.present();
}

pub fn sobre(pai: &gtk::Window) {
    let (w, c) = base("Sobre", Some(pai), 680, 470);
    let h = caixa(gtk::Orientation::Horizontal, 22, "");
    let i = gtk::Image::from_icon_name("gurim-files");
    i.set_pixel_size(112);
    i.set_valign(gtk::Align::Start);
    h.append(&i);
    let v = caixa(gtk::Orientation::Vertical, 8, "");
    v.set_hexpand(true);
    v.append(&rotulo("Gurim Files", "h2"));
    v.append(&rotulo(&format!("Versão {}", super::versao()), "suave"));
    v.append(&texto("Gerenciador de arquivos do Gurim OS, feito em Rust com GTK4.", ""));
    let k = caixa(gtk::Orientation::Vertical, 5, "cartao destaque");
    k.append(&rotulo("PROJETO DE ORIGEM", "mono"));
    k.append(&texto("Fork do Colunas, de Fabricio Polito.", "forte"));
    k.append(&texto("O Colunas é o gerenciador de arquivos em colunas para Linux, em Rust, que deu origem a este projeto. Copyright © 2026 Fabricio Polito, licença MIT.", "suave"));
    let l = bt("github.com/fabriciopolito/colunas", "", |_| abrir_site("https://github.com/fabriciopolito/colunas"));
    l.set_halign(gtk::Align::Start);
    k.append(&l);
    v.append(&k);
    v.append(&texto("Esta é uma versão de testes. Mantenha uma cópia de segurança do que é importante.", "suave"));
    v.append(&texto("Gurim Files: Ériton Nascimento e equipe do Gurim OS, licença GPL-3.0 ou posterior. Símbolos do tema Breeze, do KDE (LGPL-3.0).", "suave"));
    h.append(&v);
    c.append(&h);
    let p = pes(&c);
    p.append(&bt("Código-fonte", "", |_| abrir_site("https://github.com/eritongrnascimento-svg/gurim-files")));
    p.append(&bt("Fechar", "pri", fecha(&w)));
    w.present();
}

fn abrir_site(u: &str) {
    let _ = gio::AppInfo::launch_default_for_uri(u, gio::AppLaunchContext::NONE);
}
