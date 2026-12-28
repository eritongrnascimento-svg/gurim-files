//! Páginas “Meu computador” e “Rede”.
use super::comum::*;
use super::config::{cfg, mudar};
use super::painel::Painel;
use super::{dialogos, lateral, Janela};
use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn grade() -> gtk::FlowBox {
    gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).homogeneous(true).column_spacing(10).row_spacing(10).min_children_per_line(1).max_children_per_line(6).valign(gtk::Align::Start).build()
}

fn cartao(ic: &str, colorido: bool, nome: &str, pe: &str, barra: Option<f64>) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("lugar");
    let h = caixa(gtk::Orientation::Horizontal, 12, "");
    let i = if colorido { gtk::Image::from_icon_name(ic) } else { simbolo(ic) };
    i.set_pixel_size(if colorido { 40 } else { 26 });
    h.append(&i);
    let v = caixa(gtk::Orientation::Vertical, 4, "");
    v.set_hexpand(true);
    v.set_valign(gtk::Align::Center);
    let t = rotulo(nome, "forte");
    t.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    t.set_max_width_chars(22);
    v.append(&t);
    if let Some(x) = barra {
        let l = gtk::LevelBar::for_interval(0.0, 1.0);
        for x in [gtk::LEVEL_BAR_OFFSET_LOW, gtk::LEVEL_BAR_OFFSET_HIGH, gtk::LEVEL_BAR_OFFSET_FULL] {
            l.remove_offset_value(Some(x));
        }
        l.set_value(x);
        v.append(&l);
    }
    if !pe.is_empty() {
        let p = rotulo(pe, "fraco");
        p.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        p.set_max_width_chars(26);
        v.append(&p);
    }
    h.append(&v);
    b.set_child(Some(&h));
    b
}

fn rolagem(c: &gtk::Box) -> gtk::Widget {
    c.set_hexpand(true);
    gtk::ScrolledWindow::builder().child(c).hexpand(true).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build().upcast()
}

pub fn pagina(p: &Rc<Painel>, j: &Rc<Janela>) -> gtk::Widget {
    if p.local().has_uri_scheme("rede") { rede(p, j) } else { computador(p, j) }
}

fn computador(p: &Rc<Painel>, j: &Rc<Janela>) -> gtk::Widget {
    let c = caixa(gtk::Orientation::Vertical, 8, "pagina");
    c.append(&rotulo("PASTAS", "mono"));
    let g = grade();
    c.append(&g);
    let casa = glib::home_dir();
    use glib::UserDirectory as U;
    let mut v = vec![casa.clone()];
    v.extend([U::Desktop, U::Documents, U::Downloads, U::Pictures, U::Music, U::Videos].into_iter().filter_map(glib::user_special_dir).filter(|p| *p != casa && p.is_dir()));
    for d in v {
        let f = gio::File::for_path(&d);
        let ic = icone_de("", &f, true);
        let b = cartao("folder", true, &if d == casa { "Início".into() } else { nome_do_local(&f) }, "", None);
        if let Some(i) = b.child().and_then(|h| h.first_child()).and_downcast::<gtk::Image>() {
            i.set_from_gicon(&ic);
            i.set_pixel_size(40);
        }
        let p1 = Rc::downgrade(p);
        b.connect_clicked(move |_| if let Some(p) = p1.upgrade() { p.ir(&f) });
        g.append(&b);
    }
    let t = rotulo("DISCOS E APARELHOS", "mono");
    t.set_margin_top(14);
    c.append(&t);
    let g = grade();
    c.append(&g);
    for l in lateral::discos() {
        let uso = l.file.as_ref().and_then(lateral::livre).filter(|x| x.1 > 0);
        let pe = match uso { Some((l, t)) => format!("{} livres de {}", tamanho(l), tamanho(t)), None if l.file.is_some() => "Conectado".into(), None => match &l.disco { Some(d) if d.cru() => "Sem formato conhecido".into(), Some(d) => format!("{} · clique para conectar", tamanho(d.tamanho)), None => "Clique para conectar".into() } };
        let b = cartao(l.icone, false, &l.nome, &pe, uso.map(|(l, t)| 1.0 - l as f64 / t as f64));
        lateral::ligar_disco(&b, &l, j);
        g.append(&b);
    }
    let b = cartao("network-server", false, "Dispositivos na rede", "Pastas compartilhadas e servidores", None);
    let p1 = Rc::downgrade(p);
    b.connect_clicked(move |_| if let Some(p) = p1.upgrade() { p.ir(&gio::File::for_uri(REDE)) });
    g.append(&b);
    rolagem(&c)
}

// ------------------------------------------------------------------ Rede

/// (nome na tela, esquema, exemplo, explicação, protegido)
const TIPOS: [(&str, &str, &str, &str, bool); 5] = [
    ("Computador Windows ou NAS", "smb", "192.168.0.10 ou nome-do-pc", "Pastas compartilhadas do Windows, de um NAS ou de outro Linux (Samba).", true),
    ("Servidor (SFTP)", "sftp", "servidor.exemplo.com", "O jeito mais seguro para servidores. Tudo vai criptografado, por SSH.", true),
    ("Nuvem (WebDAV)", "davs", "nuvem.exemplo.com/remote.php/dav", "Nextcloud, ownCloud e parecidos. Conexão criptografada.", true),
    ("FTP protegido", "ftps", "ftp.exemplo.com", "FTP com criptografia.", true),
    ("FTP comum", "ftp", "ftp.exemplo.com", "Sem proteção: a senha e os arquivos passam abertos pela rede.", false),
];

/// Monta o endereço. Recusa senha dentro dele e qualquer coisa que não seja um dos tipos conhecidos.
fn endereco(esquema: &str, texto: &str, usuario: &str) -> Result<String, &'static str> {
    let t = texto.trim();
    let (esquema, t) = match t.split_once("://") {
        Some((e, r)) => {
            let e = e.to_lowercase();
            let Some(x) = TIPOS.iter().map(|x| x.1).chain(["dav"]).find(|x| *x == e || *x == "davs" && e == "https" || *x == "sftp" && e == "ssh") else { return Err("Este tipo de endereço não é aceito.") };
            (x, r)
        }
        None => (esquema, t.trim_start_matches(['\\', '/'])),
    };
    let t = t.replace('\\', "/");
    let (host, resto) = t.split_once('/').map_or((t.as_str(), ""), |(h, r)| (h, r));
    let (u, host) = host.rsplit_once('@').map_or((usuario.trim(), host), |(u, h)| (u, h));
    if u.contains(':') {
        return Err("Não escreva a senha no endereço. Ela é pedida depois, numa janela própria.");
    }
    if host.is_empty() || host.contains(|c: char| c.is_whitespace() || c.is_control() || enganoso(c) || "\"'<>`$;|&(){}?#%".contains(c)) {
        return Err("Escreva o nome ou o número (IP) do servidor.");
    }
    let q = |s: &str, fica: &str| glib::Uri::escape_string(s, Some(fica), false).to_string();
    let u = if u.is_empty() { String::new() } else { q(u, ";") + "@" };
    Ok(format!("{esquema}://{u}{host}/{}", q(resto, "/")))
}

pub fn protegido(u: &str) -> bool {
    !(u.starts_with("ftp://") || u.starts_with("dav://") || u.starts_with("http://"))
}

/// Conecta e abre. A senha pode ir para o cofre de senhas do sistema, só se a pessoa marcar.
pub fn conectar(u: &str, j: &Rc<Janela>, painel: Rc<Painel>, parar: &gio::Cancellable, pronto: impl Fn(Result<(), String>) + 'static) {
    let f = gio::File::for_uri(u);
    let host = u.split_once("://").map_or(u, |x| x.1).split('/').next().unwrap_or("");
    let (op, desistiu) = dialogos::acesso(j.win.upcast_ref(), &glib::Uri::unescape_string(host, None::<&str>).map(|s| s.to_string()).unwrap_or_default(), !protegido(u));
    let (f1, u, esquema) = (f.clone(), u.to_string(), u.split(':').next().unwrap_or("").to_string());
    f.mount_enclosing_volume(gio::MountMountFlags::NONE, Some(&op), Some(parar), move |r| match r {
        Err(e) if !e.matches(gio::IOErrorEnum::AlreadyMounted) => pronto(Err(match e.kind::<gio::IOErrorEnum>() {
            _ if desistiu.get() => String::new(),
            Some(gio::IOErrorEnum::FailedHandled | gio::IOErrorEnum::Cancelled) => String::new(),
            Some(gio::IOErrorEnum::PermissionDenied) => "Usuário ou senha não aceitos.".into(),
            Some(gio::IOErrorEnum::HostNotFound | gio::IOErrorEnum::HostUnreachable | gio::IOErrorEnum::TimedOut | gio::IOErrorEnum::ConnectionRefused) => "O servidor não respondeu. Confira o endereço e se ele está ligado.".into(),
            Some(gio::IOErrorEnum::NotSupported) => "Falta o suporte a este tipo de servidor (pacote gvfs-backends).".into(),
            // O SSH recusa sozinho quando a chave guardada não bate; o texto do sistema não diz o que isso significa.
            _ if esquema == "sftp" && (e.message().contains("chave de máquina") || e.message().to_lowercase().contains("host key")) => "Conexão recusada: a identidade deste servidor mudou desde a última vez. Ele pode ter sido reinstalado, ou alguém pode estar se passando por ele. Confirme com quem cuida do servidor antes de tentar de novo.".into(),
            _ => limpo(e.message()),
        })),
        _ => {
            mudar(|c| {
                c.servidores.retain(|x| *x != u);
                c.servidores.insert(0, u.clone());
                c.servidores.truncate(12);
            });
            pronto(Ok(()));
            // Servidor sem pasta escolhida abre na pasta da pessoa, não na raiz da máquina.
            let raiz = f1.parent().is_none();
            let f = f1.find_enclosing_mount(gio::Cancellable::NONE).ok().filter(|_| raiz).map(|m| m.default_location()).unwrap_or_else(|| f1.clone());
            painel.ir(&f);
        }
    });
}

fn rede(p: &Rc<Painel>, j: &Rc<Janela>) -> gtk::Widget {
    let h = caixa(gtk::Orientation::Horizontal, 18, "pagina");
    // Conectar a um servidor
    let c = caixa(gtk::Orientation::Vertical, 9, "cartao");
    c.set_size_request(400, -1);
    c.set_valign(gtk::Align::Start);
    c.append(&rotulo("Conectar a um servidor", "h2"));
    c.append(&rotulo("ONDE ESTÃO OS ARQUIVOS", "mono"));
    let tipo = gtk::DropDown::from_strings(&TIPOS.map(|t| t.0));
    c.append(&tipo);
    let explica = rotulo(TIPOS[0].3, "suave");
    explica.set_wrap(true);
    explica.set_max_width_chars(48);
    c.append(&explica);
    c.append(&rotulo("ENDEREÇO", "mono"));
    let end = gtk::Entry::builder().placeholder_text(TIPOS[0].2).build();
    c.append(&end);
    c.append(&rotulo("USUÁRIO (SE TIVER)", "mono"));
    let usu = gtk::Entry::new();
    c.append(&usu);
    let aviso = rotulo("A senha é pedida depois e pode ficar no cofre do sistema. Ela nunca é guardada pelo Gurim Files.", "suave");
    aviso.set_wrap(true);
    aviso.set_max_width_chars(48);
    c.append(&aviso);
    let recado = move |a: &gtk::Label, t: &str, erro: bool| {
        a.set_label(t);
        if erro { a.add_css_class("erro"); a.remove_css_class("suave") } else { a.remove_css_class("erro"); a.add_css_class("suave") }
    };
    let (e1, x1) = (end.clone(), explica.clone());
    tipo.connect_selected_notify(move |t| {
        let k = TIPOS[(t.selected() as usize).min(TIPOS.len() - 1)];
        e1.set_placeholder_text(Some(k.2));
        recado(&x1, k.3, !k.4);
    });
    let ocupado = Rc::new(Cell::new(false));
    let parar: Rc<RefCell<gio::Cancellable>> = Default::default();
    let cancela = bt("Cancelar", "", { let p = parar.clone(); move |_| p.borrow().cancel() });
    cancela.set_visible(false);
    let (p1, j1, av) = (Rc::downgrade(p), Rc::downgrade(j), aviso.clone());
    let (ca, pa) = (cancela.clone(), parar.clone());
    let abrir = Rc::new(move |u: String| {
        let (Some(p), Some(j)) = (p1.upgrade(), j1.upgrade()) else { return };
        if ocupado.replace(true) { return }
        recado(&av, "Conectando…", false);
        let k = gio::Cancellable::new();
        pa.replace(k.clone());
        ca.set_visible(true);
        let (av, oc, ca) = (av.clone(), ocupado.clone(), ca.clone());
        conectar(&u, &j, p.clone(), &k, move |r| {
            oc.set(false);
            ca.set_visible(false);
            if let Err(t) = r { recado(&av, if t.is_empty() { "Conexão cancelada." } else { &t }, !t.is_empty()) }
        });
    });
    let (e2, us, t2, a2, av2, j2) = (end.clone(), usu.clone(), tipo.clone(), abrir.clone(), aviso.clone(), Rc::downgrade(j));
    let go = Rc::new(move || match endereco(TIPOS[(t2.selected() as usize).min(TIPOS.len() - 1)].1, &e2.text(), &us.text()) {
        Err(t) => recado(&av2, t, true),
        Ok(u) if protegido(&u) => a2(u),
        Ok(u) => if let Some(j) = j2.upgrade() {
            let a2 = a2.clone();
            dialogos::perguntar(j.win.upcast_ref(), "Conexão sem proteção", "Neste tipo de servidor, a senha e os arquivos passam abertos: quem estiver na mesma rede pode ler tudo. Prefira SFTP ou FTP protegido.", "Conectar assim mesmo", "perigo", move || a2(u.clone()));
        }
    });
    let g1 = go.clone();
    end.connect_activate(move |_| g1());
    let g1 = go.clone();
    usu.connect_activate(move |_| g1());
    let b = bt("Conectar", "pri", move |_| go());
    let pe = caixa(gtk::Orientation::Horizontal, 8, "");
    pe.set_halign(gtk::Align::End);
    pe.append(&cancela);
    pe.append(&b);
    c.append(&pe);
    h.append(&c);

    let d = caixa(gtk::Orientation::Vertical, 8, "");
    d.set_hexpand(true);
    let salvos = cfg(|c| c.servidores.clone());
    if !salvos.is_empty() {
        d.append(&rotulo("SERVIDORES USADOS", "mono"));
        let g = grade();
        for u in salvos {
            let l = caixa(gtk::Orientation::Horizontal, 4, "");
            let nome = limpo(&glib::Uri::unescape_string(u.split_once("://").map_or(u.as_str(), |x| x.1).trim_end_matches('/'), None::<&str>).map(|s| s.to_string()).unwrap_or(u.clone()));
            let tipo = TIPOS.iter().find(|t| u.starts_with(&format!("{}:", t.1))).map_or("Servidor", |t| t.0);
            let b = cartao("network-server", false, &nome, tipo, None);
            b.set_hexpand(true);
            let (a, u1) = (abrir.clone(), u.clone());
            b.connect_clicked(move |_| a(u1.clone()));
            l.append(&b);
            let l1 = l.downgrade();
            let x = botao("window-close", "Esquecer este servidor", move |_| {
                mudar(|c| c.servidores.retain(|x| *x != u));
                if let Some(f) = l1.upgrade().and_then(|l| l.parent()) { f.set_visible(false) }
            });
            x.set_valign(gtk::Align::Center);
            l.append(&x);
            g.append(&l);
        }
        d.append(&g);
    }
    let t = rotulo("ENCONTRADOS NESTA REDE", "mono");
    t.set_margin_top(6);
    d.append(&t);
    let g = grade();
    d.append(&g);
    let esp = rotulo("Procurando…", "suave");
    esp.set_wrap(true);
    esp.set_max_width_chars(60);
    d.append(&esp);
    let (g1, p1, a1) = (g.downgrade(), Rc::downgrade(p), abrir);
    glib::spawn_future_local(async move {
        let vistos = Rc::new(RefCell::new(Vec::<String>::new()));
        // A busca na rede do GVfs responde aos poucos: olha algumas vezes.
        for volta in 0..4 {
            if volta > 0 { glib::timeout_future_seconds(2).await }
            for raiz in ["network:///", "smb://"] {
                let f = gio::File::for_uri(raiz);
                if raiz == "smb://" { let _ = f.mount_enclosing_volume_future(gio::MountMountFlags::NONE, gio::MountOperation::NONE).await; }
                let Ok(e) = f.enumerate_children_future("standard::name,standard::display-name,standard::target-uri", gio::FileQueryInfoFlags::NONE, glib::Priority::LOW).await else { continue };
                for i in e.next_files_future(100, glib::Priority::LOW).await.unwrap_or_default() {
                    let u = i.attribute_string("standard::target-uri").map(|s| s.to_string()).unwrap_or_else(|| f.child(i.name()).uri().into());
                    let (Some(g), Some(p)) = (g1.upgrade(), p1.upgrade()) else { return };
                    let nome = limpo(&i.display_name());
                    // Só os tipos conhecidos: um aparelho da rede não escolhe o que o computador abre.
                    if u == "smb:///" || !["smb://", "sftp://", "davs://", "dav://", "ftp://", "ftps://", "network://", "afp://", "nfs://"].iter().any(|x| u.starts_with(x)) || vistos.borrow().contains(&nome) { continue }
                    vistos.borrow_mut().push(nome.clone());
                    let b = cartao("network-server", false, &nome, "Pastas compartilhadas", None);
                    let (a, p) = (a1.clone(), Rc::downgrade(&p));
                    b.connect_clicked(move |_| {
                        if u.starts_with("network://") { if let Some(p) = p.upgrade() { p.ir(&gio::File::for_uri(&u)) } } else { a(u.clone()) }
                    });
                    g.append(&b);
                }
            }
            if !vistos.borrow().is_empty() { esp.set_visible(false) }
        }
        esp.set_label("Nenhum aparelho com pastas compartilhadas apareceu. Alguns não se anunciam: conecte pelo endereço, ao lado.");
    });
    h.append(&d);
    rolagem(&h)
}

/// Endereço que chegou de fora (linha de comando, outro programa): só abre com a pessoa sabendo para onde vai.
/// Abrir sozinho uma pasta de Windows entrega a senha embaralhada da pessoa a quem mandou o endereço.
pub fn de_fora(f: &gio::File, j: &Rc<Janela>) {
    let (u, j1) = (f.uri().to_string(), j.clone());
    let host = u.split_once("://").and_then(|x| x.1.split('/').next()).unwrap_or("").to_string();
    dialogos::perguntar(j.win.upcast_ref(), "Abrir um servidor?", &format!("Outro programa pediu para abrir “{}”. Só continue se você conhece este servidor.", limpo(&host)), "Conectar", "perigo", move || {
        conectar(&u, &j1, j1.painel(), &gio::Cancellable::new(), |r| if let Err(t) = r { if !t.is_empty() { dialogos::aviso("Não conectou", &t) } });
    });
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn enderecos() {
        assert_eq!(endereco("smb", "192.168.0.10", "").unwrap(), "smb://192.168.0.10/");
        assert_eq!(endereco("smb", r"\\pc\Minhas Fotos", "ana").unwrap(), "smb://ana@pc/Minhas%20Fotos");
        assert_eq!(endereco("smb", "ssh://bia@srv:2222/home", "").unwrap(), "sftp://bia@srv:2222/home");
        for x in ["", "/", "ana:senha@srv", "sftp://ana:senha@srv", "file:///etc/passwd", "javascript://x", "srv;reboot", "srv\nx", "a b", "$(id)", "trash:///", "admin:///etc", "smb://ho\u{202e}st"] {
            assert!(endereco("sftp", x, "").is_err(), "aceitou {x:?}");
        }
        assert!(!protegido("ftp://a/") && protegido("ftps://a/") && protegido("sftp://a/"));
    }
}
