//! Lateral: locais, fixados e dispositivos.
use super::comum::*;
use super::config::{cfg, mudar};
use super::{dialogos, menu, Janela};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::RefCell;
use std::rc::Rc;

pub struct Lateral {
    pub raiz: gtk::ScrolledWindow,
    corpo: gtk::Box,
    botoes: RefCell<Vec<(gio::File, gtk::Button)>>,
    monitor: gio::VolumeMonitor,
    ligado: std::cell::Cell<bool>,
}

/// (livre, total) do disco onde a pasta está.
pub fn livre(f: &gio::File) -> Option<(u64, u64)> {
    if !f.is_native() {
        return None;
    }
    let s = rustix::fs::statvfs(&f.path()?).ok()?;
    Some((s.f_bavail * s.f_frsize, s.f_blocks * s.f_frsize))
}

impl Lateral {
    pub fn nova() -> Self {
        let corpo = caixa(gtk::Orientation::Vertical, 0, "");
        let raiz = gtk::ScrolledWindow::builder().child(&corpo).hscrollbar_policy(gtk::PolicyType::Never).hexpand(false).width_request(216).build();
        raiz.add_css_class("lateral");
        Lateral { raiz, corpo, botoes: Default::default(), monitor: gio::VolumeMonitor::get(), ligado: Default::default() }
    }

    fn botao(&self, j: &Rc<Janela>, ic: &str, nome: &str, f: &gio::File) -> (gtk::Button, gtk::Box) {
        let b = gtk::Button::new();
        b.add_css_class("loc");
        let l = caixa(gtk::Orientation::Horizontal, 10, "");
        l.append(&simbolo(ic));
        let t = rotulo(nome, "");
        t.set_hexpand(true);
        t.set_ellipsize(gtk::pango::EllipsizeMode::End);
        t.set_max_width_chars(17);
        l.append(&t);
        b.set_child(Some(&l));
        b.set_tooltip_text(Some(&f.parse_name()));
        let (j1, f1) = (Rc::downgrade(j), f.clone());
        b.connect_clicked(move |_| if let Some(j) = j1.upgrade() { j.painel().ir(&f1) });
        let g = gtk::GestureClick::builder().button(2).build();
        let (j1, f1) = (Rc::downgrade(j), f.clone());
        g.connect_released(move |_, _, _, _| if let Some(j) = j1.upgrade() { j.nova_aba(&f1) });
        b.add_controller(g);
        if !na_lixeira(f) {
            let t = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY | gdk::DragAction::MOVE);
            let (f1, b1) = (f.clone(), b.downgrade());
            t.connect_drop(move |_, v, x, y| {
                let (Some(b), Ok(l)) = (b1.upgrade(), v.get::<gdk::FileList>()) else { return false };
                menu::soltar(&f1, l.files(), b.upcast_ref(), x, y);
                true
            });
            b.add_controller(t);
        }
        self.corpo.append(&b);
        self.botoes.borrow_mut().push((f.clone(), b.clone()));
        (b, l)
    }

    pub fn refazer(&self, j: &Rc<Janela>) {
        if !self.ligado.replace(true) {
            let avisa = || glib::idle_add_local_once(super::refazer_laterais);
            self.monitor.connect_mount_added(move |_, _| { avisa(); });
            self.monitor.connect_mount_removed(move |_, _| { avisa(); });
            self.monitor.connect_volume_added(move |_, _| { avisa(); });
            self.monitor.connect_volume_removed(move |_, _| { avisa(); });
        }
        limpar(&self.corpo);
        self.botoes.borrow_mut().clear();
        self.corpo.append(&rotulo("LOCAIS", "rot"));
        let casa = glib::home_dir();
        self.botao(j, "user-home", "Início", &gio::File::for_path(&casa));
        use glib::UserDirectory as U;
        for (d, ic) in [(U::Desktop, "user-desktop"), (U::Documents, "folder-documents"), (U::Downloads, "folder-download"), (U::Pictures, "folder-pictures"), (U::Music, "folder-music"), (U::Videos, "folder-videos")] {
            if let Some(p) = glib::user_special_dir(d).filter(|p| *p != casa && p.is_dir()) {
                let f = gio::File::for_path(p);
                self.botao(j, ic, &nome_do_local(&f), &f);
            }
        }
        self.botao(j, "user-trash", "Lixeira", &gio::File::for_uri("trash:///"));
        let fix = cfg(|c| c.fixados.clone());
        if !fix.is_empty() {
            self.corpo.append(&rotulo("FIXADOS", "rot"));
        }
        for u in fix {
            let f = gio::File::for_uri(&u);
            let (b, _) = self.botao(j, "folder", &nome_do_local(&f), &f);
            let g = gtk::GestureClick::builder().button(3).build();
            let b1 = b.downgrade();
            g.connect_pressed(move |_, _, x, y| {
                let Some(b) = b1.upgrade() else { return };
                let m = menu::Menu::novo();
                let u = u.clone();
                m.item("pin", "Tirar da lateral", "", move || { mudar(|c| c.fixados.retain(|x| *x != u)); super::refazer_laterais() });
                m.abrir(b.upcast_ref(), x, y);
            });
            b.add_controller(g);
        }
        self.corpo.append(&rotulo("DISPOSITIVOS", "rot"));
        self.disco(j, "drive-harddisk", "Sistema", &gio::File::for_path("/"), None);
        for m in self.monitor.mounts().into_iter().filter(|m| !m.is_shadowed()) {
            let f = m.default_location();
            if f.path().is_some_and(|p| p.as_os_str() == "/" || p.starts_with("/boot")) {
                continue;
            }
            let ic = if !f.is_native() { "smartphone" } else if m.drive().is_some_and(|d| d.is_removable() || d.is_media_removable()) { "drive-removable-media-usb" } else { "drive-harddisk" };
            self.disco(j, ic, &m.name(), &f, Some(m.clone()));
        }
        for v in self.monitor.volumes().into_iter().filter(|v| v.get_mount().is_none() && v.can_mount()) {
            let b = gtk::Button::new();
            b.add_css_class("loc");
            let l = caixa(gtk::Orientation::Horizontal, 10, "");
            l.append(&simbolo("drive-harddisk"));
            let t = rotulo(&v.name(), "fraco");
            t.set_hexpand(true);
            t.set_ellipsize(gtk::pango::EllipsizeMode::End);
            t.set_max_width_chars(17);
            l.append(&t);
            b.set_child(Some(&l));
            b.set_tooltip_text(Some("Clique para conectar"));
            let j1 = Rc::downgrade(j);
            b.connect_clicked(move |b| {
                let Some(j) = j1.upgrade() else { return };
                b.set_sensitive(false);
                let op = gtk::MountOperation::new(Some(&j.win));
                let (v1, b, j1) = (v.clone(), b.clone(), j1.clone());
                v.mount(gio::MountMountFlags::NONE, Some(&op), gio::Cancellable::NONE, move |r| {
                    b.set_sensitive(true);
                    match r {
                        Ok(()) => if let (Some(j), Some(m)) = (j1.upgrade(), v1.get_mount()) { j.painel().ir(&m.default_location()) },
                        Err(e) => dialogos::aviso("Não consegui conectar o disco", e.message()),
                    }
                });
            });
            self.corpo.append(&b);
        }
        self.marcar(&j.painel().local());
    }

    fn disco(&self, j: &Rc<Janela>, ic: &str, nome: &str, f: &gio::File, m: Option<gio::Mount>) {
        let (b, l) = self.botao(j, ic, nome, f);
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
            b.set_tooltip_text(Some(&format!("{}\n{} livres de {}", f.parse_name(), tamanho(livre), tamanho(total))));
        }
        l.append(&v);
        let Some(m) = m.filter(|m| m.can_unmount() || m.can_eject()) else { return };
        let j1 = Rc::downgrade(j);
        let nome = nome.to_string();
        let x = botao("media-eject", "Desconectar com segurança", move |_| {
            let Some(j) = j1.upgrade() else { return };
            if super::operacoes::ocupado() {
                return dialogos::aviso("Espere a operação terminar", "Há arquivos sendo gravados. Desconecte o disco quando a fila acabar.");
            }
            let raiz = m.root();
            super::cada_painel(|p| if p.local().has_prefix(&raiz) || p.local().equal(&raiz) { p.ir(&gio::File::for_path(glib::home_dir())) });
            let op = gtk::MountOperation::new(Some(&j.win));
            let n = nome.clone();
            let fim = move |r: Result<(), glib::Error>| match r {
                Ok(()) => super::recado(&format!("Pode tirar “{n}” com segurança.")),
                Err(e) if e.matches(gio::IOErrorEnum::FailedHandled) => {}
                Err(e) => dialogos::aviso("O disco ainda está em uso", e.message()),
            };
            if m.can_eject() { m.eject_with_operation(gio::MountUnmountFlags::NONE, Some(&op), gio::Cancellable::NONE, fim) } else { m.unmount_with_operation(gio::MountUnmountFlags::NONE, Some(&op), gio::Cancellable::NONE, fim) }
        });
        l.append(&x);
    }

    pub fn marcar(&self, local: &gio::File) {
        // O local exato; se não houver, o fixado ou disco mais próximo não é marcado, para não enganar.
        self.botoes.borrow().iter().for_each(|(f, b)| if f.equal(local) { b.add_css_class("on") } else { b.remove_css_class("on") });
    }
}
