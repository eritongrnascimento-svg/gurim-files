//! Lateral: locais, favoritos, discos e rede.
use super::comum::*;
use super::config::cfg;
use super::{dialogos, discos, marcas, menu, operacoes, Janela};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

pub struct Lateral {
    pub raiz: gtk::ScrolledWindow,
    corpo: gtk::Box,
    botoes: RefCell<Vec<(gio::File, gtk::Button)>>,
    monitor: gio::VolumeMonitor,
    ligado: Cell<bool>,
}

/// A cópia em andamento, no pé da lateral: continua à vista com a janela dela fechada.
pub struct Copia {
    pub raiz: gtk::Box,
    titulo: gtk::Label,
    pct: gtk::Label,
    barra: gtk::ProgressBar,
    detalhe: gtk::Label,
    pausa: gtk::Button,
}
impl Copia {
    pub fn nova() -> Copia {
        let raiz = caixa(gtk::Orientation::Vertical, 5, "copia");
        raiz.set_visible(false);
        let topo = caixa(gtk::Orientation::Horizontal, 6, "");
        let (titulo, pct, detalhe) = (rotulo("", "forte"), rotulo("", "suave"), rotulo("", "suave"));
        titulo.set_hexpand(true);
        titulo.set_ellipsize(gtk::pango::EllipsizeMode::End);
        detalhe.set_hexpand(true);
        detalhe.set_ellipsize(gtk::pango::EllipsizeMode::End);
        topo.append(&titulo);
        topo.append(&pct);
        let barra = gtk::ProgressBar::new();
        let pe = caixa(gtk::Orientation::Horizontal, 2, "");
        let pausa = botao("media-playback-pause", "Pausar", |_| operacoes::pausar_ou_seguir());
        pe.append(&detalhe);
        pe.append(&pausa);
        pe.append(&botao("view-list-details", "Ver detalhes e cancelar", |_| operacoes::mostrar()));
        for w in [topo.upcast_ref::<gtk::Widget>(), barra.upcast_ref(), pe.upcast_ref()] {
            raiz.append(w);
        }
        let g = gtk::GestureClick::new();
        g.connect_released(|_, _, _, _| operacoes::mostrar());
        raiz.add_controller(g);
        Copia { raiz, titulo, pct, barra, detalhe, pausa }
    }
    pub fn mostrar(&self, a: Option<&operacoes::Agora>) {
        self.raiz.set_visible(a.is_some());
        let Some(a) = a else { return };
        self.titulo.set_label(&a.titulo);
        self.pct.set_label(&format!("{:.0}%", a.parte * 100.0));
        self.barra.set_fraction(a.parte);
        // Na lateral estreita cabe o que mais importa: quanto falta.
        let falta = a.detalhe.rsplit(" · ").next().unwrap_or_default();
        self.detalhe.set_label(&match (a.pausado, a.fila) { (true, _) => "Em pausa".to_string(), (_, 0) => falta.to_string(), (_, n) => format!("{falta} · mais {n} na fila") });
        self.raiz.set_tooltip_text(Some(&format!("{}\n{}", a.titulo, a.detalhe)));
        let ic = if a.pausado { "media-playback-start" } else { "media-playback-pause" };
        if self.pausa.widget_name() != ic {
            self.pausa.set_widget_name(ic);
            self.pausa.set_child(Some(&simbolo(ic)));
            self.pausa.set_tooltip_text(Some(if a.pausado { "Continuar" } else { "Pausar" }));
        }
    }
}

/// (livre, total) do disco onde a pasta está.
pub fn livre(f: &gio::File) -> Option<(u64, u64)> {
    // Um servidor desligado prenderia a janela.
    let p = f.path()?;
    if !f.is_native() || discos::de_rede().iter().any(|r| p.starts_with(r)) {
        return None;
    }
    let s = rustix::fs::statvfs(&p).ok()?;
    Some((s.f_bavail * s.f_frsize, s.f_blocks * s.f_frsize))
}

/// Um disco, celular ou servidor, conectado ou não.
pub struct Aparelho {
    pub nome: String,
    pub icone: &'static str,
    pub file: Option<gio::File>,
    mount: Option<gio::Mount>,
    volume: Option<gio::Volume>,
    /// O que o serviço de discos sabe dele.
    pub disco: Option<discos::Disco>,
}
impl Aparelho {
    fn dev(&self) -> Option<String> {
        self.volume.clone().or_else(|| self.mount.as_ref().and_then(|m| m.volume())).and_then(|v| v.identifier("unix-device")).map(|s| s.to_string()).or_else(|| self.disco.as_ref().map(|d| d.dev.clone()))
    }
    fn solta(&self) -> Option<gio::Mount> {
        self.mount.clone().filter(|m| m.can_unmount() || m.can_eject())
    }
}

pub fn discos() -> Vec<Aparelho> {
    let mon = gio::VolumeMonitor::get();
    let mut v = vec![Aparelho { nome: "Sistema".into(), icone: "drive-harddisk", file: Some(gio::File::for_path("/")), mount: None, volume: None, disco: None }];
    for m in mon.mounts().into_iter().filter(|m| !m.is_shadowed()) {
        let f = m.default_location();
        if f.path().is_some_and(|p| p.as_os_str() == "/" || p.starts_with("/boot")) {
            continue;
        }
        let e = f.uri_scheme().unwrap_or_default();
        let icone = if ["smb", "sftp", "ftp", "ftps", "dav", "davs", "network", "nfs"].contains(&e.as_str()) { "network-server" } else if !f.is_native() { "smartphone" }
            else if m.drive().is_some_and(|d| d.is_removable() || d.is_media_removable()) { "drive-removable-media-usb" } else { "drive-harddisk" };
        v.push(Aparelho { nome: limpo(&m.name()), icone, file: Some(f), mount: Some(m), volume: None, disco: None });
    }
    for x in mon.volumes().into_iter().filter(|v| v.get_mount().is_none() && v.can_mount()) {
        let tira = x.drive().is_some_and(|d| d.is_removable() || d.is_media_removable());
        v.push(Aparelho { nome: limpo(&x.name()), icone: if tira { "drive-removable-media-usb" } else { "drive-harddisk" }, file: None, mount: None, volume: Some(x), disco: None });
    }
    // Aquele serviço esconde discos do /etc/fstab, discos sem formato e, se parar, todos. Aqui entra o que faltou, direto
    // do serviço de discos do sistema.
    let conhecidos = discos::conhecidos();
    for a in &mut v {
        let (dev, onde) = (a.dev(), a.file.as_ref().and_then(|f| f.path()));
        a.disco = conhecidos.iter().find(|d| onde.as_ref().map_or(dev.as_ref() == Some(&d.dev), |p| d.onde.contains(p))).cloned();
    }
    let vistos: Vec<String> = v.iter().filter_map(|a| a.dev()).collect();
    for d in conhecidos.into_iter().filter(|d| d.mostra && !vistos.contains(&d.dev) && (d.base.is_empty() || !vistos.contains(&d.base))) {
        if v.iter().any(|a| a.disco.as_ref().is_some_and(|x| x.obj == d.obj)) {
            continue;
        }
        v.push(Aparelho { nome: discos::nome_de(&d), icone: if d.tira { "drive-removable-media-usb" } else { "drive-harddisk" }, file: d.lugar().map(gio::File::for_path), mount: None, volume: None, disco: Some(d) });
    }
    for (p, rede) in discos::outros() {
        let f = gio::File::for_path(&p);
        if !v.iter().any(|a| a.file.as_ref().is_some_and(|x| x.equal(&f))) {
            let nome = p.file_name().map(|n| limpo(&n.to_string_lossy())).unwrap_or_default();
            v.push(Aparelho { nome, icone: if rede { "network-server" } else { "drive-harddisk" }, file: Some(f), mount: None, volume: None, disco: None });
        }
    }
    v
}

/// Clique abre (conectando antes, se preciso) e botão direito mostra as opções do disco.
pub fn ligar_disco(b: &gtk::Button, a: &Aparelho, j: &Rc<Janela>) {
    let j1 = Rc::downgrade(j);
    // Disco comum: o serviço do sistema conecta. Os com senha continuam pelo cofre, quando ele os conhece.
    let direto = a.disco.clone().filter(|d| a.volume.is_none() || !d.cripto && !d.cru());
    match (&a.file, a.volume.clone()) {
        (None, _) if direto.is_some() => {
            let d = direto.unwrap();
            b.connect_clicked(move |_| if let Some(j) = j1.upgrade() { discos::abrir(d.clone(), &j) });
        }
        (Some(f), _) => {
            let f = f.clone();
            b.connect_clicked(move |_| if let Some(j) = j1.upgrade() { j.painel().ir(&f) });
        }
        (None, Some(v)) => {
            b.connect_clicked(move |b| {
                let Some(j) = j1.upgrade() else { return };
                b.set_sensitive(false);
                let (op, _) = dialogos::acesso(j.win.upcast_ref(), &v.name(), false);
                let (v1, b, j1) = (v.clone(), b.clone(), j1.clone());
                v.mount(gio::MountMountFlags::NONE, Some(&op), gio::Cancellable::NONE, move |r| {
                    b.set_sensitive(true);
                    match r {
                        Ok(()) => if let (Some(j), Some(m)) = (j1.upgrade(), v1.get_mount()) { j.painel().ir(&m.default_location()) },
                        Err(e) if e.matches(gio::IOErrorEnum::FailedHandled) => {}
                        Err(e) => dialogos::aviso("Não consegui conectar o disco", &discos::explicar(&e)),
                    }
                });
            });
        }
        _ => {}
    }
    let g = gtk::GestureClick::builder().button(3).build();
    let (j1, dev, m, local) = (Rc::downgrade(j), a.dev(), a.solta(), a.file.as_ref().filter(|f| f.is_native()).and_then(|f| f.path()));
    g.connect_pressed(move |g, _, x, y| {
        g.set_state(gtk::EventSequenceState::Claimed);
        if let (Some(j), Some(w)) = (j1.upgrade(), g.widget()) {
            discos::menu(&j, local.clone(), dev.clone(), m.clone(), w, x, y);
        }
    });
    b.add_controller(g);
}

impl Lateral {
    pub fn nova() -> Self {
        let corpo = caixa(gtk::Orientation::Vertical, 0, "");
        let raiz = gtk::ScrolledWindow::builder().child(&corpo).hscrollbar_policy(gtk::PolicyType::Never).hexpand(false).width_request(150).build();
        raiz.add_css_class("lateral");
        Lateral { raiz, corpo, botoes: Default::default(), monitor: gio::VolumeMonitor::get(), ligado: Default::default() }
    }

    fn linha(&self, ic: &gtk::Image, nome: &str, dica: &str) -> (gtk::Button, gtk::Box) {
        let b = gtk::Button::new();
        b.add_css_class("loc");
        let l = caixa(gtk::Orientation::Horizontal, 10, "");
        l.append(ic);
        let t = rotulo(nome, "");
        t.set_hexpand(true);
        t.set_ellipsize(gtk::pango::EllipsizeMode::End);
        t.set_width_chars(6);
        l.append(&t);
        b.set_child(Some(&l));
        b.set_tooltip_text(Some(dica));
        self.corpo.append(&b);
        (b, l)
    }

    fn botao(&self, j: &Rc<Janela>, ic: &gtk::Image, nome: &str, f: &gio::File) -> (gtk::Button, gtk::Box) {
        let (b, l) = self.linha(ic, nome, &limpo(&f.parse_name()));
        self.receber(j, &b, f);
        self.botoes.borrow_mut().push((f.clone(), b.clone()));
        (b, l)
    }

    /// Botão do meio abre em aba; soltar arquivos leva para a pasta.
    fn receber(&self, j: &Rc<Janela>, b: &gtk::Button, f: &gio::File) {
        let g = gtk::GestureClick::builder().button(2).build();
        let (j1, f1) = (Rc::downgrade(j), f.clone());
        g.connect_released(move |_, _, _, _| if let Some(j) = j1.upgrade() { j.nova_aba(&f1) });
        b.add_controller(g);
        if !e_pagina(f) {
            alvo(b, j, f, None);
        }
    }

    fn abre(&self, j: &Rc<Janela>, b: &gtk::Button, f: &gio::File) {
        let (j1, f1) = (Rc::downgrade(j), f.clone());
        b.connect_clicked(move |_| if let Some(j) = j1.upgrade() { j.painel().ir(&f1) });
    }

    pub fn refazer(&self, j: &Rc<Janela>) {
        if !self.ligado.replace(true) {
            let avisa = || {
                externos();
                glib::idle_add_local_once(|| { super::refazer_laterais(); super::paginas() });
            };
            externos();
            thread_local!(static UMA: Cell<bool> = const { Cell::new(false) });
            if !UMA.replace(true) { discos::acompanhar() }
            self.monitor.connect_mount_added(move |_, _| avisa());
            self.monitor.connect_mount_removed(move |_, _| avisa());
            self.monitor.connect_volume_added(move |_, _| avisa());
            self.monitor.connect_volume_removed(move |_, _| avisa());
            self.fixar(j);
        }
        limpar(&self.corpo);
        self.botoes.borrow_mut().clear();
        self.corpo.append(&rotulo("LOCAIS", "rot"));
        let casa = glib::home_dir();
        let mut v = vec![("user-home", "Início".to_string(), gio::File::for_path(&casa)), ("computador", "Meu computador".into(), gio::File::for_uri(COMPUTADOR))];
        use glib::UserDirectory as U;
        for (d, ic) in [(U::Desktop, "user-desktop"), (U::Documents, "folder-documents"), (U::Downloads, "folder-download"), (U::Pictures, "folder-pictures"), (U::Music, "folder-music"), (U::Videos, "folder-videos")] {
            if let Some(p) = glib::user_special_dir(d).filter(|p| *p != casa && p.is_dir()) {
                let f = gio::File::for_path(p);
                v.push((ic, nome_do_local(&f), f));
            }
        }
        if !super::escolher::ativo() {
            v.push(("user-trash", "Lixeira".into(), gio::File::for_uri("trash:///")));
        }
        for (ic, n, f) in v {
            let (b, _) = self.botao(j, &simbolo(ic), &n, &f);
            self.abre(j, &b, &f);
        }
        let fix = cfg(|c| c.fixados.clone());
        let t = rotulo("FAVORITOS", "rot favs");
        self.corpo.append(&t);
        if fix.is_empty() {
            let l = rotulo("Arraste pastas para cá", "fraco favs dica");
            self.corpo.append(&l);
        }
        for (k, u) in fix.iter().enumerate() {
            self.favorito(j, k, &gio::File::for_uri(u));
        }
        self.corpo.append(&rotulo("DISPOSITIVOS", "rot"));
        for a in discos() {
            self.disco(j, &a);
        }
        let f = gio::File::for_uri(REDE);
        let (b, _) = self.botao(j, &simbolo("network-server"), "Dispositivos na rede", &f);
        b.set_tooltip_text(Some("Pastas compartilhadas e servidores remotos"));
        self.abre(j, &b, &f);
        self.marcar(&j.painel().local());
    }

    fn favorito(&self, j: &Rc<Janela>, k: usize, f: &gio::File) {
        // O tipo vem do nome: conferir um servidor desligado travaria a janela.
        let arq = f.is_native().then(|| Arq::ler(f)).flatten();
        let pasta = arq.as_ref().is_none_or(|a| a.pasta());
        let ic = match arq.as_ref().and_then(marcas::cor_de) {
            Some(_) => { let i = simbolo("folder"); i.add_css_class("colorida"); i }
            None => simbolo(if pasta { "folder" } else { "document-new" }),
        };
        let (b, l) = self.botao(j, &ic, &nome_do_local(f), f);
        b.add_css_class("favs");
        if let Some(c) = arq.as_ref().and_then(marcas::cor_de) {
            l.append(&marcas::bolinha(c, 11));
        }
        if f.is_native() && arq.is_none() {
            b.add_css_class("cortado");
        }
        let (j1, f1) = (Rc::downgrade(j), f.clone());
        b.connect_clicked(move |_| {
            let Some(j) = j1.upgrade() else { return };
            match (pasta, Arq::ler(&f1).filter(|_| f1.is_native())) { (false, Some(a)) => j.painel().abrir(&[a]), _ => j.painel().ir(&f1) }
        });
        let g = gtk::GestureClick::builder().button(3).build();
        let (j1, f1) = (Rc::downgrade(j), f.clone());
        g.connect_pressed(move |g, _, x, y| {
            g.set_state(gtk::EventSequenceState::Claimed);
            let (Some(b), Some(j)) = (g.widget(), j1.upgrade()) else { return };
            let m = menu::Menu::novo();
            let f = f1.clone();
            if pasta { m.item("tab-new", "Abrir em nova aba", "", move || j.nova_aba(&f)); }
            let f = f1.clone();
            m.item("go-up", "Subir", "", move || marcas::favoritar(std::slice::from_ref(&f), Some(k.saturating_sub(1)))).set_sensitive(k > 0);
            let f = f1.clone();
            m.item("go-down", "Descer", "", move || marcas::favoritar(std::slice::from_ref(&f), Some(k + 2))).set_sensitive(k + 1 < cfg(|c| c.fixados.len()));
            m.risco();
            let f = f1.clone();
            m.item("estrela", "Tirar dos favoritos", "", move || marcas::desfavoritar(std::slice::from_ref(&f)));
            m.abrir(&b, x, y);
        });
        b.add_controller(g);
        // Arrastar muda a ordem. O botão engole o arrasto se o gesto não vier antes dele.
        let d = gtk::DragSource::builder().actions(gdk::DragAction::COPY | gdk::DragAction::MOVE | gdk::DragAction::LINK).propagation_phase(gtk::PropagationPhase::Capture).build();
        let f1 = f.clone();
        d.connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&gdk::FileList::from_array(std::slice::from_ref(&f1)).to_value())));
        let nome = nome_do_local(f);
        d.connect_drag_begin(move |_, s| {
            let l = caixa(gtk::Orientation::Horizontal, 8, "gf-mao cartao-mao");
            l.append(&simbolo("folder"));
            l.append(&rotulo(&nome, ""));
            gtk::DragIcon::for_drag(s).set_child(Some(&l));
        });
        b.add_controller(d);
    }

    /// Área dos favoritos: mostra uma linha onde a pasta vai entrar e fixa ali ao soltar.
    fn fixar(&self, j: &Rc<Janela>) {
        let t = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY | gdk::DragAction::MOVE | gdk::DragAction::LINK);
        t.set_preload(true);
        t.set_propagation_phase(gtk::PropagationPhase::Capture);
        let c = self.corpo.downgrade();
        // Entre dois favoritos entra na lista; no meio de um, os arquivos vão para dentro dele.
        let lugar = Rc::new(move |y: f64, pastas: bool| -> Option<(usize, gtk::Widget, bool)> {
            let c = c.upgrade()?;
            let (mut k, mut w, mut ultimo) = (0, c.first_child(), None);
            while let Some(x) = w {
                w = x.next_sibling();
                if !x.has_css_class("favs") { continue }
                let r = x.compute_bounds(&c)?;
                let (topo, alto) = (r.y() as f64, r.height() as f64);
                let botao = x.is::<gtk::Button>();
                if y >= topo && y < topo + alto {
                    if !botao { return pastas.then_some((0, x, true)) }
                    let borda = alto * 0.3;
                    return if !pastas { None } else if y < topo + borda { Some((k, x, false)) } else if y > topo + alto - borda { Some((k + 1, x, true)) } else { None };
                }
                if botao { k += 1 }
                ultimo = Some((x, topo + alto));
            }
            // Uma folga abaixo do último também vale.
            ultimo.filter(|(_, fim)| pastas && y >= *fim && y < fim + 12.0).map(|(x, _)| (k, x, true))
        });
        let c = self.corpo.downgrade();
        let apagar = Rc::new(move || {
            let mut w = c.upgrade().and_then(|c| c.first_child());
            while let Some(x) = w {
                x.remove_css_class("antes-de");
                x.remove_css_class("depois-de");
                w = x.next_sibling();
            }
        });
        let pastas = |t: &gtk::DropTarget| t.value().and_then(|v| v.get::<gdk::FileList>().ok()).is_none_or(|l| l.files().iter().any(|f| f.path().is_none_or(|p| p.is_dir()) || marcas::favorito(f)));
        let (l1, a1) = (lugar.clone(), apagar.clone());
        t.connect_motion(move |t, _, y| {
            a1();
            match l1(y, pastas(t)) {
                Some((_, w, depois)) => { w.add_css_class(if depois { "depois-de" } else { "antes-de" }); menu::gesto(t) }
                None => gdk::DragAction::empty(),
            }
        });
        let a1 = apagar.clone();
        t.connect_leave(move |_| a1());
        let j1 = Rc::downgrade(j);
        t.connect_drop(move |t, v, _, y| {
            apagar();
            let Some((k, _, _)) = lugar(y, pastas(t)) else { return false };
            let Ok(l) = v.get::<gdk::FileList>() else { return false };
            let v: Vec<_> = l.files().into_iter().filter(|f| f.path().is_none_or(|p| p.is_dir()) || marcas::favorito(f)).collect();
            if v.is_empty() || j1.upgrade().is_none() { return false }
            // Depois do arrasto terminar: refazer a lista agora mataria o botão de onde ele saiu.
            glib::timeout_add_local_once(std::time::Duration::from_millis(80), move || marcas::favoritar(&v, Some(k)));
            true
        });
        self.corpo.add_controller(t);
    }

    fn disco(&self, j: &Rc<Janela>, a: &Aparelho) {
        let dica = a.file.as_ref().map(|f| limpo(&f.parse_name())).unwrap_or(if a.disco.as_ref().is_some_and(|d| d.cru()) { "Sem formato conhecido. Clique para saber mais" } else { "Clique para conectar" }.into());
        let (b, l) = self.linha(&simbolo(a.icone), &a.nome, &dica);
        ligar_disco(&b, a, j);
        let Some(f) = &a.file else {
            if let Some(t) = l.last_child() { t.add_css_class("fraco") }
            return;
        };
        self.receber(j, &b, f);
        self.botoes.borrow_mut().push((f.clone(), b.clone()));
        b.add_css_class("dev");
        let t = l.last_child().unwrap();
        l.remove(&t);
        let v = caixa(gtk::Orientation::Vertical, 5, "");
        v.set_hexpand(true);
        v.set_valign(gtk::Align::Center);
        v.append(&t);
        if let Some((livre, total)) = livre(f).filter(|x| x.1 > 0) {
            let e = gtk::LevelBar::for_interval(0.0, 1.0);
            e.set_value(1.0 - livre as f64 / total as f64);
            for x in [gtk::LEVEL_BAR_OFFSET_LOW, gtk::LEVEL_BAR_OFFSET_HIGH, gtk::LEVEL_BAR_OFFSET_FULL] {
                e.remove_offset_value(Some(x));
            }
            v.append(&e);
            b.set_tooltip_text(Some(&format!("{dica}\n{} livres de {}", tamanho(livre), tamanho(total))));
        }
        l.append(&v);
        if let Some(m) = a.solta() {
            let j1 = Rc::downgrade(j);
            l.append(&botao("media-eject", "Desconectar com segurança", move |_| if let Some(j) = j1.upgrade() { discos::soltar(&j, &m) }));
        } else if let Some(d) = a.disco.clone().filter(|d| a.mount.is_none() && d.tira && d.lugar().is_some()) {
            l.append(&botao("media-eject", "Desconectar com segurança", move |_| discos::soltar_direto(&d)));
        }
    }

    pub fn marcar(&self, local: &gio::File) {
        // O local exato; se não houver, o favorito ou disco mais próximo não é marcado, para não enganar.
        self.botoes.borrow().iter().for_each(|(f, b)| if f.equal(local) { b.add_css_class("on") } else { b.remove_css_class("on") });
    }
}

/// Guarda quais lugares não podem deixar miniaturas no disco do sistema.
pub fn externos() {
    let mut v: Vec<PathBuf> = gio::VolumeMonitor::get().mounts().into_iter().filter_map(|m| {
        let fora = m.drive().is_none_or(|d| d.is_removable() || d.is_media_removable()) || m.volume().and_then(|v| v.identifier("unix-device")).is_some_and(|d| d.starts_with("/dev/dm-") || d.starts_with("/dev/mapper"));
        m.default_location().path().filter(|_| fora)
    }).filter(|p| p.as_os_str() != "/" && !p.starts_with("/home") && !glib::home_dir().starts_with(p)).collect();
    v.extend(discos::conhecidos().into_iter().filter(|d| d.tira || !d.base.is_empty()).flat_map(|d| d.onde).filter(|p| discos::lugar_comum(p) && !glib::home_dir().starts_with(p)));
    v.extend(discos::de_rede());
    super::isolado::sem_rastro(v);
}

/// Faz de um botão um lugar onde se solta arquivos. Parado em cima, `entrar` abre o lugar.
pub fn alvo(b: &impl IsA<gtk::Widget>, j: &Rc<Janela>, f: &gio::File, entrar: Option<Rc<dyn Fn()>>) {
    let t = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY | gdk::DragAction::MOVE | gdk::DragAction::LINK);
    t.set_preload(true);
    let vez = Rc::new(Cell::new(0u32));
    let (v1, j1, f1) = (vez.clone(), Rc::downgrade(j), f.clone());
    t.connect_enter(move |t, _, _| {
        if let Some(w) = t.widget() { w.add_css_class("solta") }
        let n = v1.get() + 1;
        v1.set(n);
        if cfg(|c| c.abrir_ao_passar) {
            let (v, j, f, e, t) = (v1.clone(), j1.clone(), f1.clone(), entrar.clone(), t.downgrade());
            glib::timeout_add_local_once(std::time::Duration::from_millis(1100), move || if v.get() == n && t.upgrade().is_some_and(|t| t.current_drop().is_some() && t.widget().is_some_and(|w| !w.has_css_class("antes-de") && !w.has_css_class("depois-de"))) {
                match (e, j.upgrade()) { (Some(e), _) => e(), (None, Some(j)) => j.painel().entrar(&f), _ => {} }
            });
        }
        menu::gesto(t)
    });
    t.connect_motion(|t, _, _| menu::gesto(t));
    let v1 = vez.clone();
    t.connect_leave(move |t| { v1.set(v1.get() + 1); if let Some(w) = t.widget() { w.remove_css_class("solta") } });
    let f = f.clone();
    t.connect_drop(move |t, v, x, y| {
        vez.set(vez.get() + 1);
        let (Some(w), Ok(l)) = (t.widget(), v.get::<gdk::FileList>()) else { return false };
        w.remove_css_class("solta");
        if na_lixeira(&f) {
            super::operacoes::por("Mandando para a lixeira".into(), super::operacoes::Trabalho::Lixeira(l.files()), None);
        } else {
            menu::soltar(&f, l.files(), &w, x, y);
        }
        true
    });
    b.add_controller(t);
}
