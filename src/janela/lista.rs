//! Uma pasta aberta: leitura, filtro, ordem, seleção e o desenho dos itens.
use super::comum::*;
use super::config::{cfg, Ordem};
use super::isolado;
use super::pasta::Pasta;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::rc::Rc;

pub struct Lista {
    pub dir: Option<Rc<Pasta>>,
    pub sel: gtk::MultiSelection,
    pub local: gio::File,
    filtro: gtk::CustomFilter,
    ordem: gtk::CustomSorter,
    pub texto: Rc<RefCell<String>>,
}

pub fn comparar(a: &gio::FileInfo, b: &gio::FileInfo, o: Ordem) -> Ordering {
    let nome = |i: &gio::FileInfo| glib::FilenameCollationKey::from(i.display_name());
    let r = match o {
        Ordem::Nome => Ordering::Equal,
        Ordem::Data => b.attribute_uint64("time::modified").cmp(&a.attribute_uint64("time::modified")),
        Ordem::Tamanho => b.size().cmp(&a.size()),
        Ordem::Tipo => a.content_type().cmp(&b.content_type()),
    };
    r.then_with(|| nome(a).cmp(&nome(b)))
}

pub fn sem_acento(s: &str) -> String {
    glib::normalize(s, glib::NormalizeMode::Default).chars().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).flat_map(char::to_lowercase).collect()
}

impl Lista {
    pub fn nova(local: &gio::File) -> Rc<Self> {
        let d = Pasta::nova(local);
        let base = d.itens.clone().upcast();
        Self::com(local, Some(d), base)
    }
    /// Resultado de busca: a lista é preenchida por quem procura.
    pub fn de_busca(local: &gio::File, m: &gio::ListStore) -> Rc<Self> {
        Self::com(local, None, m.clone().upcast())
    }
    fn com(local: &gio::File, dir: Option<Rc<Pasta>>, base: gio::ListModel) -> Rc<Self> {
        let texto = Rc::new(RefCell::new(String::new()));
        let t = texto.clone();
        let lixo = na_lixeira(local);
        let filtro = gtk::CustomFilter::new(move |o| {
            let Some(i) = o.downcast_ref::<gio::FileInfo>() else { return false };
            let nome = i.name();
            if nome.as_os_str().as_encoded_bytes().starts_with(crate::motor::PREFIXO.as_bytes()) {
                return false; // cópia em andamento: só aparece quando estiver inteira
            }
            if !lixo && !cfg(|c| c.ocultos) && (i.boolean("standard::is-hidden") || i.boolean("standard::is-backup")) {
                return false;
            }
            let t = t.borrow();
            t.is_empty() || sem_acento(&i.display_name()).contains(t.as_str())
        });
        let ordem = gtk::CustomSorter::new(|a, b| {
            let (Some(a), Some(b)) = (a.downcast_ref::<gio::FileInfo>(), b.downcast_ref::<gio::FileInfo>()) else { return gtk::Ordering::Equal };
            let (o, inv, pp) = cfg(|c| (c.ordem, c.inverso, c.pastas_primeiro));
            let p = |i: &gio::FileInfo| i.file_type() == gio::FileType::Directory;
            if pp && p(a) != p(b) {
                return if p(a) { gtk::Ordering::Smaller } else { gtk::Ordering::Larger };
            }
            let r = comparar(a, b, o);
            if inv { r.reverse() } else { r }.into()
        });
        let f = gtk::FilterListModel::new(Some(base), Some(filtro.clone()));
        let s = gtk::SortListModel::new(Some(f), Some(ordem.clone()));
        Rc::new(Lista { dir, sel: gtk::MultiSelection::new(Some(s)), local: local.clone(), filtro, ordem, texto })
    }
    /// Preferências mudaram: ordem, ocultos.
    pub fn refazer(&self) {
        self.filtro.changed(gtk::FilterChange::Different);
        self.ordem.changed(gtk::SorterChange::Different);
    }
    pub fn filtrar(&self, t: &str) {
        *self.texto.borrow_mut() = sem_acento(t);
        self.filtro.changed(gtk::FilterChange::Different);
    }
    pub fn selecao(&self) -> Vec<Arq> {
        let b = self.sel.selection();
        (0..b.size()).filter_map(|k| self.sel.item(b.nth(k as u32))).filter_map(|o| Arq::de(&o)).collect()
    }
    pub fn total(&self) -> u32 {
        self.sel.n_items()
    }
    pub fn posicao(&self, f: &gio::File) -> Option<u32> {
        (0..self.sel.n_items()).find(|k| self.sel.item(*k).and_then(|o| Arq::de(&o)).is_some_and(|a| a.file.equal(f)))
    }
}

/// O que as células avisam para o painel.
pub trait Ouvinte {
    fn menu(&self, l: &Rc<Lista>, onde: &gtk::Widget, x: f64, y: f64);
    fn soltar(&self, destino: &gio::File, arquivos: Vec<gio::File>, onde: &gtk::Widget, x: f64, y: f64);
}

#[derive(Clone, Copy, PartialEq)]
pub enum Forma {
    Icone,
    Linha,
    Coluna,
}

/// Ícone do tipo, trocado pela miniatura quando houver.
fn pintar(im: &gtk::Image, foto: &gtk::Picture, pilha: &gtk::Stack, a: &Arq, lado: i32) {
    pilha.set_visible_child_name("i");
    match a.info.icon() {
        Some(i) => im.set_from_gicon(&i),
        None => im.set_icon_name(Some(if a.pasta() { "folder" } else { "text-x-generic" })),
    }
    im.set_pixel_size(lado);
    let chave = a.file.uri().to_string();
    foto.set_widget_name(&chave);
    if a.pasta() || !cfg(|c| c.miniaturas) || a.info.file_type() != gio::FileType::Regular {
        return;
    }
    let Some(c) = a.caminho() else { return };
    // Em rede ou celular, baixar cada arquivo só para a miniatura deixaria a pasta lenta.
    if !a.file.is_native() {
        return;
    }
    let (f, p) = (foto.downgrade(), pilha.downgrade());
    isolado::miniatura(&c, &a.mime(), a.modificado(), a.tamanho() as i64, if lado > 40 { 320 } else { 96 }, move |t| {
        let (Some(f), Some(p)) = (f.upgrade(), p.upgrade()) else { return };
        if f.widget_name() == chave {
            f.set_paintable(Some(&t));
            p.set_visible_child_name("f");
        }
    });
}

pub fn celula(l: &Rc<Lista>, forma: Forma, ouvinte: Rc<dyn Ouvinte>) -> gtk::SignalListItemFactory {
    let fab = gtk::SignalListItemFactory::new();
    let (l1, ouv) = (l.clone(), ouvinte);
    fab.connect_setup(move |_, it| {
        let it = it.downcast_ref::<gtk::ListItem>().unwrap().clone();
        let lado = if forma == Forma::Icone { cfg(|c| c.tamanho) } else { 22 };
        let im = gtk::Image::new();
        let foto = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).can_shrink(true).build();
        let pilha = gtk::Stack::builder().hhomogeneous(false).build();
        pilha.add_named(&im, Some("i"));
        pilha.add_named(&foto, Some("f"));
        let raiz;
        let nome = gtk::Label::new(None);
        nome.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        if forma == Forma::Icone {
            raiz = caixa(gtk::Orientation::Vertical, 7, "celula");
            let larg = lado * 3 / 2 + 24;
            raiz.set_size_request(larg + 8, -1);
            nome.set_wrap(true);
            nome.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            nome.set_lines(2);
            nome.set_justify(gtk::Justification::Center);
            nome.set_max_width_chars(14);
            nome.set_height_request(36);
            nome.set_yalign(0.0);
            raiz.append(&moldura(&pilha, larg - 16, lado));
            raiz.append(&nome);
        } else {
            raiz = caixa(gtk::Orientation::Horizontal, 9, "linha");
            let m = moldura(&pilha, 26, 22);
            m.set_valign(gtk::Align::Center);
            nome.set_xalign(0.0);
            nome.set_hexpand(true);
            raiz.append(&m);
            raiz.append(&nome);
            if forma == Forma::Coluna {
                raiz.append(&rotulo("›", "fraco"));
            }
        }
        // Botão direito: seleciona o item, se preciso, e abre o menu.
        let g = gtk::GestureClick::builder().button(3).build();
        let (l, i2, o, r) = (l1.clone(), it.clone(), ouv.clone(), raiz.downgrade());
        g.connect_pressed(move |g, _, x, y| {
            g.set_state(gtk::EventSequenceState::Claimed);
            let p = i2.position();
            if p != gtk::INVALID_LIST_POSITION && !l.sel.is_selected(p) {
                l.sel.select_item(p, true);
            }
            if let Some(r) = r.upgrade() {
                o.menu(&l, r.upcast_ref(), x, y);
            }
        });
        raiz.add_controller(g);
        // Arrastar
        let d = gtk::DragSource::builder().actions(gdk::DragAction::COPY | gdk::DragAction::MOVE).build();
        let (l, i2) = (l1.clone(), it.clone());
        d.connect_prepare(move |_, _, _| {
            let a = i2.item().and_then(|o| Arq::de(&o))?;
            let mut v: Vec<gio::File> = l.selecao().into_iter().map(|a| a.file).collect();
            if !v.iter().any(|f| f.equal(&a.file)) {
                v = vec![a.file];
            }
            Some(gdk::ContentProvider::for_value(&gdk::FileList::from_array(&v).to_value()))
        });
        let i2 = it.clone();
        d.connect_drag_begin(move |s, _| {
            if let Some(ic) = i2.item().and_then(|o| Arq::de(&o)).and_then(|a| a.info.icon()) {
                let tema = gtk::IconTheme::for_display(&gdk::Display::default().unwrap());
                let p = tema.lookup_by_gicon(&ic, 48, 1, gtk::TextDirection::Ltr, gtk::IconLookupFlags::empty());
                s.set_icon(Some(&p), 24, 24);
            }
        });
        raiz.add_controller(d);
        // Soltar em cima de uma pasta
        let t = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY | gdk::DragAction::MOVE);
        let i2 = it.clone();
        t.connect_accept(move |_, _| i2.item().and_then(|o| Arq::de(&o)).is_some_and(|a| a.pasta() && !na_lixeira(&a.file)));
        let r = raiz.downgrade();
        t.connect_enter(move |_, _, _| { if let Some(r) = r.upgrade() { r.add_css_class("solta") } gdk::DragAction::COPY });
        let r = raiz.downgrade();
        t.connect_leave(move |_| if let Some(r) = r.upgrade() { r.remove_css_class("solta") });
        let (i2, o, r) = (it.clone(), ouv.clone(), raiz.downgrade());
        t.connect_drop(move |_, v, x, y| {
            let (Some(r), Some(a), Ok(f)) = (r.upgrade(), i2.item().and_then(|o| Arq::de(&o)), v.get::<gdk::FileList>()) else { return false };
            r.remove_css_class("solta");
            o.soltar(&a.file, f.files(), r.upcast_ref(), x, y);
            true
        });
        raiz.add_controller(t);
        it.set_child(Some(&raiz));
    });
    fab.connect_bind(move |_, it| {
        let it = it.downcast_ref::<gtk::ListItem>().unwrap();
        let (Some(a), Some(raiz)) = (it.item().and_then(|o| Arq::de(&o)), it.child().and_downcast::<gtk::Box>()) else { return };
        let mold = raiz.first_child().unwrap();
        let pilha = mold.last_child().and_downcast::<gtk::Stack>().unwrap();
        let im = pilha.child_by_name("i").and_downcast::<gtk::Image>().unwrap();
        let foto = pilha.child_by_name("f").and_downcast::<gtk::Picture>().unwrap();
        let nome = mold.next_sibling().and_downcast::<gtk::Label>().unwrap();
        nome.set_label(&a.nome());
        raiz.set_tooltip_text(if a.nome().chars().count() > 26 { Some(a.nome()) } else { None }.as_deref());
        it.set_accessible_label(&a.nome());
        if let Some(seta) = nome.next_sibling() {
            seta.set_visible(a.pasta());
        }
        if super::acoes::esta_cortado(&a.file) { raiz.add_css_class("cortado") } else { raiz.remove_css_class("cortado") }
        pintar(&im, &foto, &pilha, &a, if forma == Forma::Icone { cfg(|c| c.tamanho) } else { 22 });
    });
    fab.connect_unbind(|_, it| {
        let foto = it.downcast_ref::<gtk::ListItem>().and_then(|i| i.child()).and_then(|r| r.first_child()).and_then(|m| m.last_child()).and_downcast::<gtk::Stack>()
            .and_then(|p| p.child_by_name("f")).and_downcast::<gtk::Picture>();
        if let Some(f) = foto {
            f.set_widget_name("");
            f.set_paintable(gdk::Paintable::NONE);
        }
    });
    fab
}

/// Coluna de texto do modo Detalhes.
pub fn celula_texto(f: impl Fn(&Arq) -> String + 'static) -> gtk::SignalListItemFactory {
    let fab = gtk::SignalListItemFactory::new();
    fab.connect_setup(|_, it| {
        let l = rotulo("", "suave linha");
        l.set_ellipsize(gtk::pango::EllipsizeMode::End);
        it.downcast_ref::<gtk::ListItem>().unwrap().set_child(Some(&l));
    });
    fab.connect_bind(move |_, it| {
        let it = it.downcast_ref::<gtk::ListItem>().unwrap();
        if let (Some(a), Some(l)) = (it.item().and_then(|o| Arq::de(&o)), it.child().and_downcast::<gtk::Label>()) {
            l.set_label(&f(&a));
        }
    });
    fab
}

pub struct Trava(pub Cell<bool>);
impl Trava {
    pub fn com(&self, f: impl FnOnce()) {
        let v = self.0.replace(true);
        f();
        self.0.set(v);
    }
}
