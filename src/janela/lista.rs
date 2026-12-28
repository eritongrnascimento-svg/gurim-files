//! Uma pasta aberta: leitura, filtro, ordem, seleção e o desenho dos itens.
use super::comum::*;
use super::config::{cfg, ordem_de, Ordem};
use super::{balao, isolado, marcas};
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
    regra: Rc<Cell<Regra>>,
    pub texto: Rc<RefCell<String>>,
}

/// Ordem, inversa, pastas primeiro, ocultos no fim.
type Regra = (Ordem, bool, bool, bool);
fn regra(f: &gio::File) -> Regra {
    let (o, i) = ordem_de(&f.uri());
    cfg(|c| (o, i, c.pastas_primeiro, c.ocultos_fim))
}

fn extensao(i: &gio::FileInfo) -> String {
    let n = i.display_name();
    if i.file_type() == gio::FileType::Directory { String::new() } else { std::path::Path::new(n.as_str()).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default() }
}

pub fn comparar(a: &gio::FileInfo, b: &gio::FileInfo, o: Ordem) -> Ordering {
    let nome = |a: &gio::FileInfo, b: &gio::FileInfo| {
        let k = |i: &gio::FileInfo| i.attribute_object("gurim::chave").and_downcast::<glib::BoxedAnyObject>();
        match (k(a), k(b)) {
            (Some(x), Some(y)) => x.borrow::<glib::FilenameCollationKey>().cmp(&y.borrow::<glib::FilenameCollationKey>()),
            _ => glib::FilenameCollationKey::from(a.display_name()).cmp(&glib::FilenameCollationKey::from(b.display_name())),
        }
    };
    let r = match o {
        Ordem::Nome => Ordering::Equal,
        Ordem::Data => b.attribute_uint64("time::modified").cmp(&a.attribute_uint64("time::modified")),
        Ordem::Criacao => b.attribute_uint64("time::created").cmp(&a.attribute_uint64("time::created")),
        Ordem::Acesso => b.attribute_uint64("time::access").cmp(&a.attribute_uint64("time::access")),
        Ordem::Excluido => b.attribute_string("trash::deletion-date").cmp(&a.attribute_string("trash::deletion-date")),
        // O tamanho de uma pasta no disco não diz nada sobre o que há nela.
        Ordem::Tamanho => {
            let t = |i: &gio::FileInfo| if i.file_type() == gio::FileType::Directory { -1 } else { i.size() };
            t(b).cmp(&t(a))
        }
        Ordem::Extensao => extensao(a).cmp(&extensao(b)),
        Ordem::Etiqueta => {
            let t = |i: &gio::FileInfo| i.attribute_string("xattr::xdg.tags").filter(|s| !s.is_empty());
            let (x, y) = (t(a), t(b));
            x.is_none().cmp(&y.is_none()).then_with(|| x.cmp(&y))
        }
        Ordem::Dono => a.attribute_uint32("unix::uid").cmp(&b.attribute_uint32("unix::uid")),
        Ordem::Permissoes => (a.attribute_uint32("unix::mode") & 0o7777).cmp(&(b.attribute_uint32("unix::mode") & 0o7777)),
        Ordem::Tipo => a.content_type().cmp(&b.content_type()),
    };
    r.then_with(|| nome(a, b))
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
            if !super::escolher::passa(i) {
                return false;
            }
            let t = t.borrow();
            t.is_empty() || sem_acento(&i.display_name()).contains(t.as_str())
        });
        let regra = Rc::new(Cell::new(regra(local)));
        let r1 = regra.clone();
        let ordem = gtk::CustomSorter::new(move |a, b| {
            let (Some(a), Some(b)) = (a.downcast_ref::<gio::FileInfo>(), b.downcast_ref::<gio::FileInfo>()) else { return gtk::Ordering::Equal };
            let (o, inv, pp, of) = r1.get();
            let p = |i: &gio::FileInfo| i.file_type() == gio::FileType::Directory;
            if pp && p(a) != p(b) {
                return if p(a) { gtk::Ordering::Smaller } else { gtk::Ordering::Larger };
            }
            let h = |i: &gio::FileInfo| i.boolean("standard::is-hidden");
            if of && h(a) != h(b) {
                return if h(b) { gtk::Ordering::Smaller } else { gtk::Ordering::Larger };
            }
            let r = comparar(a, b, o);
            if inv { r.reverse() } else { r }.into()
        });
        let f = gtk::FilterListModel::new(Some(base), Some(filtro.clone()));
        let s = gtk::SortListModel::new(Some(f), Some(ordem.clone()));
        Rc::new(Lista { dir, sel: gtk::MultiSelection::new(Some(s)), local: local.clone(), filtro, ordem, regra, texto })
    }
    /// Preferências mudaram: ordem, ocultos.
    pub fn refazer(&self) {
        self.regra.set(regra(&self.local));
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
    /// Ficou parado em cima de uma pasta enquanto arrastava.
    fn entrar(&self, destino: &gio::File);
}

#[derive(Clone, Copy, PartialEq)]
pub enum Forma {
    Icone,
    Linha,
    Coluna,
}

/// Este tipo de prévia está ligado nas Configurações?
fn quer(m: &str, tam: u64) -> bool {
    cfg(|c| {
        c.miniaturas && (c.prev_limite <= 0 || tam <= (c.prev_limite as u64) << 20) && if m.starts_with("image/") { c.prev_imagens } else if m.starts_with("video/") { c.prev_videos }
            else if isolado::EXE.contains(&m) || isolado::APPIMAGE.contains(&m) { c.prev_programas } else { c.prev_documentos }
    })
}

/// Ícone do tipo, trocado pela miniatura quando houver.
fn pintar(im: &gtk::Image, foto: &gtk::Picture, pilha: &gtk::Stack, a: &Arq, lado: i32) {
    pilha.set_visible_child_name("i");
    im.set_from_gicon(&a.info.icon().unwrap_or_else(|| icone_de(&a.mime(), &a.file, a.pasta())));
    im.set_pixel_size(lado);
    let chave = a.file.uri().to_string();
    foto.set_widget_name(&chave);
    let (f, p) = (foto.downgrade(), pilha.downgrade());
    let k = chave.clone();
    let por = move |t: &gdk::Paintable| {
        let (Some(f), Some(p)) = (f.upgrade(), p.upgrade()) else { return };
        if f.widget_name() == k {
            f.set_paintable(Some(t));
            p.set_visible_child_name("f");
        }
    };
    if a.pasta() {
        return marcas::pasta(a, foto, lado, true, por);
    }
    if a.info.file_type() != gio::FileType::Regular {
        return;
    }
    // Em rede ou celular, baixar cada arquivo só para a miniatura deixaria a pasta lenta.
    if !a.file.is_native() && !cfg(|c| c.prev_externos) {
        return;
    }
    let mime = a.mime();
    if mime == "application/octet-stream" || mime.is_empty() || mime == "application/x-desktop" {
        // O nome não diz o que é: confere pelo conteúdo, sem segurar a tela.
        let (a, im, foto, pilha) = (a.clone(), im.downgrade(), foto.downgrade(), pilha.downgrade());
        glib::spawn_future_local(async move {
            let Ok(i) = a.file.query_info_future("standard::content-type", gio::FileQueryInfoFlags::NONE, glib::Priority::LOW).await else { return };
            let (Some(im), Some(foto), Some(_)) = (im.upgrade(), foto.upgrade(), pilha.upgrade()) else { return };
            let m = i.content_type().unwrap_or_default();
            let mut ic = icone_de(&m, &a.file, false);
            if m == "application/x-desktop" {
                ic = a.caminho().and_then(|p| icone_do_atalho(&p)).unwrap_or(ic);
            }
            a.info.set_content_type(&m);
            a.info.set_icon(&ic);
            if foto.widget_name() == chave {
                im.set_from_gicon(&ic);
                im.set_pixel_size(lado);
                figura(&a, &m, lado, &foto, por);
            }
        });
        return;
    }
    figura(a, &mime, lado, foto, por);
}

/// O ícone que um atalho de programa pede. Só nomes do tema ou figuras do sistema: nada de caminho qualquer.
fn icone_do_atalho(p: &std::path::Path) -> Option<gio::Icon> {
    let mut t = String::new();
    std::io::Read::read_to_string(&mut std::io::Read::take(isolado::abrir_leitura(p)?, 64 << 10), &mut t).ok()?;
    let n = t.lines().find_map(|l| l.strip_prefix("Icon="))?.trim().to_string();
    if n.starts_with("/usr/share/") && !n.contains("..") {
        return Some(gio::FileIcon::new(&gio::File::for_path(n)).upcast());
    }
    (!n.is_empty() && !n.contains('/')).then(|| gio::ThemedIcon::from_names(&[&n, "application-x-executable"]).upcast())
}

fn figura(a: &Arq, mime: &str, lado: i32, foto: &gtk::Picture, por: impl Fn(&gdk::Paintable) + 'static) {
    if !quer(mime, a.tamanho()) {
        return;
    }
    let Some(c) = a.caminho() else { return };
    let k = isolado::miniatura(&c, &a.file.uri(), mime, a.modificado(), a.tamanho() as i64, if lado * foto.scale_factor() > 170 { 512 } else { 256 }, move |t| por(t.upcast_ref()));
    // Guardado na própria figura, para desistir se ela sair da tela antes.
    let algum = k.is_some();
    PEDIDOS.with_borrow_mut(|m| match k { Some(k) => { m.insert(foto.as_ptr() as usize, (foto.downgrade(), k)); } None => { m.remove(&(foto.as_ptr() as usize)); } });
    if algum && !OLHANDO.replace(true) {
        priorizar();
        glib::timeout_add_local(std::time::Duration::from_millis(100), || { let v = priorizar(); OLHANDO.set(v); if v { glib::ControlFlow::Continue } else { glib::ControlFlow::Break } });
    }
}

thread_local! {
    /// Miniaturas pedidas e ainda não recebidas, pela figura que espera por elas.
    static PEDIDOS: RefCell<std::collections::HashMap<usize, (glib::WeakRef<gtk::Picture>, String)>> = RefCell::default();
    static OLHANDO: Cell<bool> = const { Cell::new(false) };
}

/// As miniaturas que aparecem na tela passam na frente das que estão só preparadas para a rolagem.
fn priorizar() -> bool {
    PEDIDOS.with_borrow_mut(|m| {
        m.retain(|_, (f, k)| f.upgrade().is_some() && isolado::esperando(k));
        let v = m.values().filter(|(f, _)| f.upgrade().and_then(|f| f.parent()).is_some_and(|p| {
            let Some(r) = p.ancestor(gtk::ScrolledWindow::static_type()).filter(|_| p.is_mapped()) else { return false };
            p.compute_bounds(&r).is_some_and(|b| b.y() + b.height() > 0.0 && b.y() < r.height() as f32 && b.x() + b.width() > 0.0 && b.x() < r.width() as f32)
        })).map(|x| x.1.clone()).collect();
        isolado::na_frente(&v);
        !m.is_empty()
    })
}

/// Botão direito: seleciona o item, se preciso, e abre o menu. Vale para todas as células de uma linha.
fn menu_direito(l: &Rc<Lista>, it: &gtk::ListItem, o: &Rc<dyn Ouvinte>, w: &gtk::Widget) {
    let g = gtk::GestureClick::builder().button(3).build();
    let (l, i2, o, r) = (l.clone(), it.downgrade(), o.clone(), w.downgrade());
    g.connect_pressed(move |g, _, x, y| {
        g.set_state(gtk::EventSequenceState::Claimed);
        let (Some(it), Some(r)) = (i2.upgrade(), r.upgrade()) else { return };
        let p = it.position();
        if p != gtk::INVALID_LIST_POSITION && !l.sel.is_selected(p) {
            l.sel.select_item(p, true);
        }
        o.menu(&l, &r, x, y);
    });
    w.add_controller(g);
}

/// O que aparece junto do ponteiro enquanto arrasta: o ícone e quantos itens vão.
fn na_mao(s: &gdk::Drag, ic: Option<gio::Icon>, foto: Option<gdk::Paintable>, n: usize) {
    let o = gtk::Overlay::new();
    let i = gtk::Image::builder().pixel_size(56).build();
    match (foto, ic) {
        (Some(f), _) => i.set_paintable(Some(&f)),
        (_, Some(g)) => i.set_from_gicon(&g),
        _ => {}
    }
    i.set_pixel_size(56);
    o.set_child(Some(&i));
    if n > 1 {
        let c = rotulo(&n.to_string(), "conta");
        c.set_halign(gtk::Align::End);
        c.set_valign(gtk::Align::Start);
        o.add_overlay(&c);
    }
    o.add_css_class("gf-mao");
    gtk::DragIcon::for_drag(s).set_child(Some(&o));
    s.set_hotspot(-12, -8);
}

pub fn celula(l: &Rc<Lista>, forma: Forma, ouvinte: Rc<dyn Ouvinte>) -> gtk::SignalListItemFactory {
    let fab = gtk::SignalListItemFactory::new();
    let (l1, ouv) = (l.clone(), ouvinte);
    let (linhas, tam) = cfg(|c| (c.linhas_nome.clamp(1, 4), c.tamanho));
    fab.connect_setup(move |_, it| {
        let it = it.downcast_ref::<gtk::ListItem>().unwrap().clone();
        let lado = if forma == Forma::Icone { tam } else { 22 };
        let im = gtk::Image::new();
        let foto = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).can_shrink(true).build();
        let pilha = gtk::Stack::builder().hhomogeneous(false).build();
        pilha.add_named(&im, Some("i"));
        pilha.add_named(&foto, Some("f"));
        let raiz;
        let nome = gtk::Label::new(None);
        nome.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        let mold;
        if forma == Forma::Icone {
            raiz = caixa(gtk::Orientation::Vertical, 7, "celula");
            let larg = lado * 3 / 2 + 24;
            raiz.set_size_request(larg + 8, -1);
            // Só o ícone e o nome são o item: em volta é espaço vazio, onde dá para clicar fora ou puxar a caixa de seleção.
            raiz.set_halign(gtk::Align::Center);
            nome.set_wrap(true);
            nome.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            nome.set_lines(linhas);
            nome.set_justify(gtk::Justification::Center);
            nome.set_max_width_chars(14);
            nome.set_height_request(18 * linhas);
            nome.set_yalign(0.0);
            mold = moldura(&pilha, larg - 16, lado);
        } else {
            raiz = caixa(gtk::Orientation::Horizontal, 9, "linha");
            mold = moldura(&pilha, 26, 22);
            mold.set_valign(gtk::Align::Center);
            nome.set_xalign(0.0);
            nome.set_hexpand(true);
        }
        raiz.append(&mold);
        raiz.append(&nome);
        // Estrela, cor, etiqueta e atalho.
        let sinais = caixa(gtk::Orientation::Horizontal, 3, "sinais");
        sinais.set_can_target(false);
        if forma == Forma::Icone {
            sinais.set_halign(gtk::Align::Center);
            sinais.set_valign(gtk::Align::End);
            mold.add_overlay(&sinais);
        } else {
            raiz.append(&sinais);
        }
        if forma == Forma::Coluna {
            raiz.append(&rotulo("›", "fraco"));
        }
        menu_direito(&l1, &it, &ouv, raiz.upcast_ref());
        // Balão com as informações do arquivo.
        raiz.set_has_tooltip(true);
        let i2 = it.downgrade();
        raiz.connect_query_tooltip(move |w, _, _, _, t| {
            // Nada de balão por cima de um menu ou de uma pergunta.
            if !cfg(|c| c.balao) || super::menu::aberto() || w.root().and_downcast::<gtk::Window>().is_some_and(|w| !w.is_active()) {
                return false;
            }
            let Some(a) = i2.upgrade().and_then(|i| i.item()).and_then(|o| Arq::de(&o)) else { return false };
            t.set_custom(Some(&balao::de(&a)));
            true
        });
        // Arrastar
        let d = gtk::DragSource::builder().actions(gdk::DragAction::COPY | gdk::DragAction::MOVE | gdk::DragAction::LINK).build();
        let (l, i2) = (l1.clone(), it.downgrade());
        let quantos = Rc::new(Cell::new(1));
        let q = quantos.clone();
        d.connect_prepare(move |_, _, _| {
            let a = i2.upgrade()?.item().and_then(|o| Arq::de(&o))?;
            let mut v: Vec<gio::File> = l.selecao().into_iter().map(|a| a.file).collect();
            if !v.iter().any(|f| f.equal(&a.file)) {
                v = vec![a.file];
            }
            q.set(v.len());
            Some(gdk::ContentProvider::for_value(&gdk::FileList::from_array(&v).to_value()))
        });
        let (i2, f2, p2) = (it.downgrade(), foto.downgrade(), pilha.downgrade());
        d.connect_drag_begin(move |_, s| {
            let foto = f2.upgrade().filter(|_| p2.upgrade().is_some_and(|p| p.visible_child_name().as_deref() == Some("f"))).and_then(|f| f.paintable());
            na_mao(s, i2.upgrade().and_then(|i| i.item()).and_then(|o| Arq::de(&o)).and_then(|a| a.info.icon()), foto, quantos.get());
        });
        // O GTK espera um instante antes de aceitar o arrasto de um arquivo. Quem puxa rápido começaria a caixa de seleção
        // em vez de levar o arquivo: aqui o item fica com o gesto assim que o ponteiro anda.
        let g = gtk::GestureDrag::new();
        g.connect_drag_update(|g, x, y| if x.hypot(y) > 5.0 { g.set_state(gtk::EventSequenceState::Claimed); });
        raiz.add_controller(d.clone());
        raiz.add_controller(g.clone());
        g.group_with(&d);
        // Soltar em cima de uma pasta
        let t = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY | gdk::DragAction::MOVE | gdk::DragAction::LINK);
        t.set_preload(true);
        let i2 = it.downgrade();
        let alvo = move || i2.upgrade().and_then(|i| i.item()).and_then(|o| Arq::de(&o)).filter(|a| a.pasta() && !na_lixeira(&a.file)).map(|a| a.file);
        let alvo = Rc::new(alvo);
        let a1 = alvo.clone();
        t.connect_accept(move |_, d| a1().is_some() && d.formats().contains_type(gdk::FileList::static_type()));
        let dentro = Rc::new(Cell::new(0u32));
        let (r, n, a1, o) = (raiz.downgrade(), dentro.clone(), alvo.clone(), ouv.clone());
        t.connect_enter(move |t, _, _| {
            // Uma pasta não recebe a si mesma: o lugar nem acende.
            if let (Some(d), Some(l)) = (a1(), t.value().and_then(|v| v.get::<gdk::FileList>().ok())) {
                if l.files().iter().any(|f| f.equal(&d)) {
                    return gdk::DragAction::empty();
                }
            }
            if let Some(r) = r.upgrade() {
                r.add_css_class("solta");
            }
            let k = n.get() + 1;
            n.set(k);
            if cfg(|c| c.abrir_ao_passar) {
                let (n, a1, o, t) = (n.clone(), a1.clone(), o.clone(), t.downgrade());
                glib::timeout_add_local_once(std::time::Duration::from_millis(1100), move || if n.get() == k && t.upgrade().is_some_and(|t| t.current_drop().is_some()) { if let Some(d) = a1() { o.entrar(&d) } });
            }
            super::menu::gesto(t)
        });
        t.connect_motion(|t, _, _| super::menu::gesto(t));
        let (r, n) = (raiz.downgrade(), dentro.clone());
        t.connect_leave(move |_| {
            n.set(n.get() + 1);
            if let Some(r) = r.upgrade() { r.remove_css_class("solta") }
        });
        let (o, r) = (ouv.clone(), raiz.downgrade());
        t.connect_drop(move |_, v, x, y| {
            dentro.set(dentro.get() + 1);
            let (Some(r), Some(a), Ok(f)) = (r.upgrade(), alvo(), v.get::<gdk::FileList>()) else { return false };
            r.remove_css_class("solta");
            o.soltar(&a, f.files(), r.upcast_ref(), x, y);
            true
        });
        raiz.add_controller(t);
        it.set_child(Some(&raiz));
    });
    fab.connect_bind(move |_, it| {
        let it = it.downcast_ref::<gtk::ListItem>().unwrap();
        let (Some(a), Some(raiz)) = (it.item().and_then(|o| Arq::de(&o)), it.child().and_downcast::<gtk::Box>()) else { return };
        let mold = raiz.first_child().unwrap();
        let (mut pilha, mut sinais) = (None, None);
        let mut w = mold.first_child();
        while let Some(x) = w {
            if let Some(s) = x.downcast_ref::<gtk::Stack>() { pilha = Some(s.clone()) } else if x.has_css_class("sinais") { sinais = x.downcast_ref::<gtk::Box>().cloned() }
            w = x.next_sibling();
        }
        let pilha = pilha.unwrap();
        let im = pilha.child_by_name("i").and_downcast::<gtk::Image>().unwrap();
        let foto = pilha.child_by_name("f").and_downcast::<gtk::Picture>().unwrap();
        let nome = mold.next_sibling().and_downcast::<gtk::Label>().unwrap();
        nome.set_label(&a.nome());
        it.set_accessible_label(&a.nome());
        let sinais = sinais.or_else(|| nome.next_sibling().and_downcast::<gtk::Box>()).unwrap();
        if let Some(seta) = sinais.next_sibling().filter(|_| forma == Forma::Coluna) {
            seta.set_visible(a.pasta());
        }
        limpar(&sinais);
        if marcas::favorito(&a.file) {
            sinais.append(&simbolo("estrela"));
        }
        if let Some(c) = marcas::cor_de(&a).filter(|_| !a.pasta() || forma != Forma::Icone) {
            sinais.append(&marcas::bolinha(c, 12));
        }
        for e in super::acoes::etiquetas(&a).iter().take(3) {
            sinais.append(&marcas::bolinha(super::acoes::cor_da_etiqueta(e), 12));
        }
        if a.info.boolean("standard::is-symlink") {
            sinais.append(&simbolo("link"));
        }
        sinais.set_visible(sinais.first_child().is_some());
        if super::acoes::esta_cortado(&a.file) { raiz.add_css_class("cortado") } else { raiz.remove_css_class("cortado") }
        pintar(&im, &foto, &pilha, &a, if forma == Forma::Icone { tam } else { 22 });
    });
    fab.connect_unbind(|_, it| {
        let mut w = it.downcast_ref::<gtk::ListItem>().and_then(|i| i.child()).and_then(|r| r.first_child()).and_then(|m| m.first_child());
        while let Some(x) = w {
            if let Some(f) = x.downcast_ref::<gtk::Stack>().and_then(|p| p.child_by_name("f")).and_downcast::<gtk::Picture>() {
                if let Some((_, k)) = PEDIDOS.with_borrow_mut(|m| m.remove(&(f.as_ptr() as usize))) {
                    isolado::desistir(&k);
                }
                f.set_widget_name("");
                f.set_paintable(gdk::Paintable::NONE);
            }
            w = x.next_sibling();
        }
    });
    fab
}

/// Coluna de texto do modo Detalhes.
pub fn celula_texto(lista: &Rc<Lista>, o: Rc<dyn Ouvinte>, f: impl Fn(&Arq) -> String + 'static) -> gtk::SignalListItemFactory {
    let fab = gtk::SignalListItemFactory::new();
    let lista = lista.clone();
    fab.connect_setup(move |_, it| {
        let l = rotulo("", "suave linha");
        l.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let it = it.downcast_ref::<gtk::ListItem>().unwrap();
        menu_direito(&lista, it, &o, l.upcast_ref());
        it.set_child(Some(&l));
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
