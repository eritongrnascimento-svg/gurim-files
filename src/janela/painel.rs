//! Um painel navega por uma pasta, no modo Tradicional ou no modo Colunas.
use super::comum::*;
use super::config::{cfg, mudar, ordem_de, ordenar, Exibicao, Modo, Ordem};
use super::lista::*;
use super::{acoes, lugares, menu, Janela};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

pub struct Painel {
    pub raiz: gtk::Box,
    corpo: gtk::Box,
    janela: Weak<Janela>,
    local: RefCell<gio::File>,
    tras: RefCell<Vec<gio::File>>,
    frente: RefCell<Vec<gio::File>>,
    listas: RefCell<Vec<Rc<Lista>>>,
    colunas: RefCell<Vec<gtk::Box>>,
    /// Coluna em que a pessoa escolheu algo. `None` logo depois de navegar: assim Delete nunca atinge a
    /// pasta que só está marcada por ser o caminho até aqui.
    foco: Cell<Option<usize>>,
    trava: Trava,
    escolher: RefCell<Option<gio::File>>,
    busca: Cell<u64>,
    eu: RefCell<Weak<Painel>>,
    /// Listas de onde um arrasto saiu. Se sumissem no meio dele, o arrasto seria cancelado.
    guardadas: RefCell<Vec<gtk::Widget>>,
    /// O item marcado, quando só um pode ser escolhido.
    unico: Cell<u32>,
}

struct Ouv(Weak<Painel>);
impl Ouvinte for Ouv {
    fn menu(&self, l: &Rc<Lista>, onde: &gtk::Widget, x: f64, y: f64) {
        if let Some(p) = self.0.upgrade() {
            p.ativar();
            menu::itens(&p, l.selecao(), onde, x, y);
        }
    }
    fn soltar(&self, d: &gio::File, f: Vec<gio::File>, onde: &gtk::Widget, x: f64, y: f64) {
        menu::soltar(d, f, onde, x, y);
    }
    fn entrar(&self, d: &gio::File) {
        if let Some(p) = self.0.upgrade() {
            p.entrar(d);
        }
    }
}

impl Painel {
    pub fn novo(janela: &Rc<Janela>, local: &gio::File) -> Rc<Self> {
        let raiz = caixa(gtk::Orientation::Vertical, 0, "");
        raiz.set_hexpand(true);
        raiz.append(&caixa(gtk::Orientation::Horizontal, 0, "faixa"));
        let corpo = caixa(gtk::Orientation::Horizontal, 0, "");
        corpo.set_vexpand(true);
        raiz.append(&corpo);
        let p = Rc::new(Painel {
            raiz, corpo, janela: Rc::downgrade(janela), local: RefCell::new(local.clone()), tras: Default::default(), frente: Default::default(),
            listas: Default::default(), colunas: Default::default(), foco: Cell::new(None), trava: Trava(Cell::new(false)), escolher: RefCell::new(None),
            busca: Cell::new(0), eu: RefCell::new(Weak::new()), guardadas: Default::default(), unico: Cell::new(u32::MAX),
        });
        *p.eu.borrow_mut() = Rc::downgrade(&p);
        let g = gtk::GestureClick::builder().button(0).propagation_phase(gtk::PropagationPhase::Capture).build();
        let q = Rc::downgrade(&p);
        g.connect_pressed(move |g, _, _, _| {
            if let Some(p) = q.upgrade() {
                match g.current_button() {
                    8 => p.voltar(),
                    9 => p.avancar(),
                    _ => p.ativar(),
                }
            }
        });
        p.raiz.add_controller(g);
        p.montar();
        p
    }
    fn rc(&self) -> Rc<Painel> {
        self.eu.borrow().upgrade().expect("painel vivo")
    }
    pub fn janela(&self) -> Option<Rc<Janela>> {
        self.janela.upgrade()
    }
    fn ativar(&self) {
        if let Some(j) = self.janela() {
            j.ativar_painel(&self.rc());
        }
    }
    fn avisar(&self) {
        // Depois que o GTK terminar o que está fazendo com a lista.
        let j = self.janela.clone();
        glib::idle_add_local_once(move || if let Some(j) = j.upgrade() { j.atualizar() });
    }
    pub fn local(&self) -> gio::File {
        self.local.borrow().clone()
    }
    pub fn modo(&self) -> (Modo, Exibicao) {
        if super::escolher::ativo() {
            return cfg(|c| c.esc_modo.unwrap_or((c.modo, c.exibicao)));
        }
        cfg(|c| if c.lembrar_por_pasta { c.por_pasta.get(self.local().uri().as_str()).copied() } else { None }.unwrap_or((c.modo, c.exibicao)))
    }
    pub fn mudar_modo(&self, m: Modo, e: Exibicao) {
        let u = self.local().uri().to_string();
        mudar(|c| if super::escolher::ativo() { c.esc_modo = Some((m, e)); } else if c.lembrar_por_pasta { c.por_pasta.insert(u, (m, e)); } else { c.modo = m; c.exibicao = e; });
        self.montar();
    }

    pub fn ir(&self, f: &gio::File) {
        if f.equal(&*self.local.borrow()) {
            return self.montar();
        }
        self.tras.borrow_mut().push(self.local());
        self.frente.borrow_mut().clear();
        *self.local.borrow_mut() = f.clone();
        self.montar();
    }
    /// Abre uma pasta no meio de um arrasto.
    pub fn entrar(&self, f: &gio::File) {
        if f.equal(&*self.local.borrow()) || e_pagina(f) {
            return;
        }
        let mut w = self.corpo.first_child();
        while let Some(x) = w {
            w = x.next_sibling();
            self.guardadas.borrow_mut().push(x);
        }
        self.ir(f);
        let p = self.eu.borrow().clone();
        glib::timeout_add_seconds_local_once(90, move || if let Some(p) = p.upgrade() { drop(p.guardadas.take()) });
    }
    /// Tecla Menu ou Shift+F10.
    pub fn menu_do_teclado(&self) {
        let (p, s) = (self.rc(), self.selecao());
        let w = self.janela().and_then(|j| gtk::prelude::GtkWindowExt::focus(&j.win)).filter(|w| w.is_ancestor(&self.raiz)).unwrap_or(self.corpo.clone().upcast());
        let (x, y) = (w.width() as f64 / 2.0, (w.height() as f64 / 2.0).min(60.0));
        if s.is_empty() { if !e_pagina(&self.local()) { menu::fundo(&p, &self.local(), &w, x, y) } } else { menu::itens(&p, s, &w, x, y) }
    }
    pub fn voltar(&self) {
        let Some(f) = self.tras.borrow_mut().pop() else { return };
        let de = self.local.replace(f);
        *self.escolher.borrow_mut() = Some(de.clone());
        self.frente.borrow_mut().push(de);
        self.montar();
    }
    pub fn avancar(&self) {
        let Some(f) = self.frente.borrow_mut().pop() else { return };
        self.tras.borrow_mut().push(self.local.replace(f));
        self.montar();
    }
    pub fn pode(&self) -> (bool, bool, bool) {
        (!self.tras.borrow().is_empty(), !self.frente.borrow().is_empty(), self.local().parent().is_some())
    }
    pub fn subir(&self) {
        let f = self.local();
        if let Some(p) = f.parent() {
            *self.escolher.borrow_mut() = Some(f);
            self.ir(&p);
        }
    }
    /// Marca este arquivo assim que ele aparecer na lista (pasta criada, arquivo renomeado).
    pub fn destacar(&self, f: &gio::File) {
        *self.escolher.borrow_mut() = Some(f.clone());
        let l = self.listas.borrow().last().cloned();
        if let Some(l) = l {
            self.tentar_escolher(&l);
        }
    }
    fn tentar_escolher(&self, l: &Rc<Lista>) {
        let Some(f) = self.escolher.borrow().clone() else { return };
        if !f.parent().is_some_and(|p| p.equal(&l.local)) {
            return;
        }
        if let Some(k) = l.posicao(&f) {
            self.escolher.borrow_mut().take();
            l.sel.select_item(k, true);
        }
    }

    fn lista_atual(&self) -> Option<Rc<Lista>> {
        let l = self.listas.borrow();
        if l.len() > 1 { self.foco.get().and_then(|k| l.get(k)).or(l.last()).cloned() } else { l.first().cloned() }
    }
    pub fn selecao(&self) -> Vec<Arq> {
        self.lista_atual().map(|l| l.selecao()).unwrap_or_default()
    }
    pub fn total(&self) -> u32 {
        self.listas.borrow().last().map(|l| l.total()).unwrap_or(0)
    }
    pub fn vizinhos(&self) -> Vec<Arq> {
        let Some(l) = self.lista_atual() else { return vec![] };
        (0..l.total()).filter_map(|k| l.sel.item(k)).filter_map(|o| Arq::de(&o)).filter(|a| !a.pasta()).collect()
    }
    pub fn selecionar_tudo(&self) {
        if let Some(l) = self.lista_atual() {
            l.sel.select_all();
        }
    }
    pub fn desmarcar(&self) {
        if let Some(l) = self.lista_atual().filter(|l| l.sel.selection().size() > 0) {
            // Nas Colunas, a pasta marcada à esquerda é o caminho até aqui: só a escolha da pessoa sai.
            self.trava.com(|| { l.sel.unselect_all(); });
            self.avisar();
        }
    }
    pub fn nova_ordem(&self) {
        // Nos Detalhes, o título da coluna também mostra a ordem.
        if self.modo() == (Modo::Tradicional, Exibicao::Detalhes) { self.montar() } else { self.refazer() }
    }
    pub fn refazer(&self) {
        let v = self.listas.borrow().clone();
        v.iter().for_each(|l| l.refazer());
    }
    pub fn filtrar(&self, t: &str) {
        self.busca.set(self.busca.get() + 1);
        let l = self.listas.borrow().last().cloned();
        if let Some(l) = l {
            l.filtrar(t);
        }
        self.avisar();
    }

    pub fn abrir(&self, a: &[Arq]) {
        let Some(j) = self.janela() else { return };
        match a {
            [um] if um.pasta() => self.ir(&um.file),
            [um] if um.mime() == "inode/directory" => self.ir(&um.file),
            _ if super::escolher::ativo() => super::escolher::confirmar(&j),
            v if v.len() > 12 => super::dialogos::aviso("Muitos itens de uma vez", "Escolha até 12 itens para abrir juntos."),
            v => {
                for x in v {
                    if x.pasta() { j.nova_aba(&x.file) } else { acoes::abrir_arquivo(x, j.win.upcast_ref()) }
                }
            }
        }
    }

    pub fn montar(&self) {
        self.busca.set(self.busca.get() + 1);
        self.foco.set(None);
        limpar(&self.corpo);
        // Tirar da lista e soltar são passos separados: ao mudar a seleção, o GTK chama este painel de volta.
        drop(self.listas.take());
        drop(self.colunas.take());
        let local = self.local();
        if let Some(x) = self.corpo.prev_sibling().filter(|x| x.has_css_class("admin")) {
            self.raiz.remove(&x);
        }
        if super::admin::e(&local) {
            let p = self.eu.borrow().clone();
            let f = super::admin::faixa(move || if let Some(p) = p.upgrade() { p.ir(&super::admin::comum(&p.local())) });
            self.raiz.insert_child_after(&f, self.corpo.prev_sibling().as_ref());
        }
        if e_pagina(&local) {
            if let Some(j) = self.janela() {
                self.corpo.append(&lugares::pagina(&self.rc(), &j));
            }
            return self.avisar();
        }
        match self.modo().0 {
            Modo::Colunas => self.montar_colunas(&local),
            Modo::Tradicional => {
                let l = Lista::nova(&local);
                let w = self.vista(&l, self.modo().1, false);
                self.corpo.append(&w);
                self.listas.borrow_mut().push(l);
            }
        }
        self.avisar();
        // O teclado começa nos arquivos, e não na lateral. A espera é para a pasta já ter sido lida.
        let (p, vez) = (self.eu.borrow().clone(), self.busca.get());
        let voltas = Cell::new(0);
        glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
            voltas.set(voltas.get() + 1);
            match p.upgrade().filter(|p| p.busca.get() == vez && voltas.get() < 25) {
                Some(p) if !p.focar() => glib::ControlFlow::Continue,
                _ => glib::ControlFlow::Break,
            }
        });
    }

    /// Leva o teclado para os arquivos, sem tirar a pessoa de um campo de texto nem do outro lado da tela dividida.
    /// Falso enquanto a pasta ainda não apareceu.
    fn focar(&self) -> bool {
        let Some(j) = self.janela() else { return true };
        if !j.win.is_active() || self.total() == 0 {
            return false;
        }
        let agora = gtk::prelude::GtkWindowExt::focus(&j.win);
        if agora.is_some_and(|w| w.is::<gtk::Text>() || !w.is_ancestor(&self.raiz) && w.is_ancestor(&j.pilha)) {
            return true;
        }
        let ultima = self.colunas.borrow().last().cloned();
        match ultima {
            Some(c) => c.child_focus(gtk::DirectionType::TabForward),
            None => self.corpo.child_focus(gtk::DirectionType::TabForward),
        }
    }

    /// Liga a lista ao painel e a envolve com rolagem, avisos, menu de fundo e área de soltar.
    fn cercar(&self, l: &Rc<Lista>, v: &impl IsA<gtk::Widget>, coluna: Option<usize>) -> gtk::Overlay {
        let r = gtk::ScrolledWindow::builder().child(v).vexpand(true).hexpand(true).build();
        if coluna.is_some() {
            r.set_hscrollbar_policy(gtk::PolicyType::Never);
        }
        let o = gtk::Overlay::builder().child(&r).build();
        let aviso = rotulo("", "suave");
        aviso.set_halign(gtk::Align::Center);
        aviso.set_valign(gtk::Align::Center);
        aviso.set_wrap(true);
        aviso.set_max_width_chars(34);
        aviso.set_justify(gtk::Justification::Center);
        aviso.set_can_target(false);
        o.add_overlay(&aviso);
        let (l1, av, p) = (Rc::downgrade(l), aviso.downgrade(), self.eu.borrow().clone());
        let ver = Rc::new(move || {
            let (Some(l), Some(a)) = (l1.upgrade(), av.upgrade()) else { return };
            let t = match &l.dir {
                Some(d) => match d.erro() {
                    Some(e) if e.matches(gio::IOErrorEnum::PermissionDenied) => if super::admin::e(&l.local) { "A senha de administrador não foi confirmada. Use Atualizar (F5) para tentar de novo." } else { "Você não tem permissão para ver esta pasta. Clique com o botão direito e escolha “Abrir como administrador”." }.to_string(),
                    Some(e) if e.matches(gio::IOErrorEnum::NotFound) => "Esta pasta não existe mais.".into(),
                    Some(e) => e.message().to_string(),
                    None if l.total() > 0 || d.lendo() => String::new(),
                    None if na_lixeira(&l.local) => "A lixeira está vazia.".into(),
                    None if !l.texto.borrow().is_empty() => "Nada encontrado nesta pasta.".into(),
                    None => "Pasta vazia".into(),
                },
                None => String::new(),
            };
            a.set_label(&t);
            if let Some(p) = p.upgrade() {
                p.tentar_escolher(&l);
                p.avisar();
            }
        });
        let f = ver.clone();
        l.sel.connect_items_changed(move |_, _, _, _| { let f = f.clone(); glib::idle_add_local_once(move || f()); });
        if let Some(d) = &l.dir {
            d.ao_ler(move || ver());
        }
        let p = self.eu.borrow().clone();
        l.sel.connect_selection_changed(move |s, _, _| {
            let Some(p) = p.upgrade() else { return };
            if p.trava.0.get() {
                return;
            }
            let b = s.selection();
            if super::escolher::um_so() && b.size() > 1 {
                // Fica o que a pessoa marcou por último.
                if let Some(k) = (0..b.size()).map(|k| b.nth(k as u32)).find(|k| *k != p.unico.get()) {
                    p.unico.set(k);
                    p.trava.com(|| { s.select_item(k, true); });
                }
            } else if b.size() == 1 {
                p.unico.set(b.nth(0));
            }
            if let Some(k) = coluna {
                if s.selection().size() > 0 {
                    p.escolheu_na_coluna(k);
                }
            }
            p.avisar();
        });
        let g = gtk::GestureClick::builder().button(3).build();
        let (p, l1, w) = (self.eu.borrow().clone(), Rc::downgrade(l), o.downgrade());
        g.connect_pressed(move |_, _, x, y| {
            if let (Some(p), Some(l), Some(w)) = (p.upgrade(), l1.upgrade(), w.upgrade()) {
                p.trava.com(|| { l.sel.unselect_all(); });
                p.avisar();
                menu::fundo(&p, &l.local, w.upcast_ref(), x, y);
            }
        });
        o.add_controller(g);
        // Em volta do ícone também é vazio, mas para o GTK ainda é o item: aqui o clique não chega nele.
        let g = gtk::GestureClick::builder().button(1).propagation_phase(gtk::PropagationPhase::Capture).build();
        let (p, w) = (self.eu.borrow().clone(), o.downgrade());
        g.connect_released(move |g, n, x, y| {
            let (Some(p), Some(w)) = (p.upgrade(), w.upgrade()) else { return };
            if !w.pick(x, y, gtk::PickFlags::DEFAULT).is_some_and(|x| x.css_name() == "child") {
                return;
            }
            g.set_state(gtk::EventSequenceState::Claimed);
            if n == 2 && cfg(|c| c.duplo_sobe) {
                p.subir();
            } else if !g.current_event_state().intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SHIFT_MASK) {
                p.desmarcar();
            }
        });
        o.add_controller(g);
        // Dois cliques no vazio sobem uma pasta, se a pessoa quiser.
        let g = gtk::GestureClick::new();
        let p = self.eu.borrow().clone();
        g.connect_released(move |_, n, _, _| if n == 2 && cfg(|c| c.duplo_sobe) { if let Some(p) = p.upgrade() { p.subir() } });
        o.add_controller(g);
        let t = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY | gdk::DragAction::MOVE | gdk::DragAction::LINK);
        // Perto da borda, a lista rola sozinha durante o arrasto.
        let (r1, andar) = (r.downgrade(), Rc::new(Cell::new(0.0f64)));
        let a1 = andar.clone();
        t.connect_motion(move |t, _, y| {
            let Some(r) = r1.upgrade() else { return gdk::DragAction::empty() };
            let alto = r.height() as f64;
            let v = if y < 44.0 { y - 44.0 } else if y > alto - 44.0 { y - alto + 44.0 } else { 0.0 };
            if a1.replace(v) == 0.0 && v != 0.0 {
                let (a, r) = (a1.clone(), r.downgrade());
                glib::timeout_add_local(std::time::Duration::from_millis(16), move || {
                    let Some(r) = r.upgrade().filter(|_| a.get() != 0.0) else { return glib::ControlFlow::Break };
                    let v = r.vadjustment();
                    v.set_value(v.value() + a.get() * 0.45);
                    glib::ControlFlow::Continue
                });
            }
            menu::gesto(t)
        });
        let a1 = andar.clone();
        t.connect_leave(move |_| a1.set(0.0));
        let (l1, w) = (Rc::downgrade(l), o.downgrade());
        t.connect_drop(move |_, v, x, y| {
            andar.set(0.0);
            let (Some(l), Some(w), Ok(f)) = (l1.upgrade(), w.upgrade(), v.get::<gdk::FileList>()) else { return false };
            if na_lixeira(&l.local) {
                return false;
            }
            menu::soltar(&l.local, f.files(), w.upcast_ref(), x, y);
            true
        });
        o.add_controller(t);
        o
    }

    fn ouvinte(&self) -> Rc<dyn Ouvinte> {
        Rc::new(Ouv(self.eu.borrow().clone()))
    }

    fn vista(&self, l: &Rc<Lista>, e: Exibicao, busca: bool) -> gtk::Overlay {
        let (p, l1) = (self.eu.borrow().clone(), Rc::downgrade(l));
        let ativar = move |k: u32| {
            if let (Some(p), Some(a)) = (p.upgrade(), l1.upgrade().and_then(|l| l.sel.item(k)).and_then(|o| Arq::de(&o))) {
                p.abrir(&[a]);
            }
        };
        let um = cfg(|c| c.um_clique);
        if e == Exibicao::Detalhes || busca {
            let v = gtk::ColumnView::builder().model(&l.sel).enable_rubberband(true).single_click_activate(um).build();
            let mut cols = vec![("Nome", Some(Ordem::Nome), None)];
            if busca {
                let base = l.local.clone();
                cols.push(("Pasta", None, Some(Box::new(move |a: &Arq| a.file.parent().map(|p| base.relative_path(&p).map(|r| r.to_string_lossy().into_owned()).unwrap_or("aqui".into())).unwrap_or_default()) as Box<dyn Fn(&Arq) -> String>)));
            }
            cols.push(("Tamanho", Some(Ordem::Tamanho), Some(Box::new(|a: &Arq| if a.pasta() { "—".into() } else { tamanho(a.tamanho()) }))));
            cols.push(("Tipo", Some(Ordem::Tipo), Some(Box::new(|a: &Arq| tipo(&a.mime(), a.pasta())))));
            cols.push(("Modificado", Some(Ordem::Data), Some(Box::new(|a: &Arq| data(a.modificado())))));
            if cfg(|c| c.col_criado) {
                cols.push(("Criado", Some(Ordem::Criacao), Some(Box::new(|a: &Arq| match a.info.attribute_uint64("time::created") { 0 => "—".into(), t => data(t as i64) }))));
            }
            if cfg(|c| c.col_permissoes) {
                cols.push(("Permissões", Some(Ordem::Permissoes), Some(Box::new(|a: &Arq| permissoes(a.info.attribute_uint32("unix::mode"))))));
            }
            if cfg(|c| c.col_dono) {
                cols.push(("Dono", Some(Ordem::Dono), Some(Box::new(|a: &Arq| a.caminho().filter(|_| a.file.is_native()).and_then(|p| std::fs::symlink_metadata(p).ok()).map(|m| super::dialogos::dono(std::os::unix::fs::MetadataExt::uid(&m))).unwrap_or_default()))));
            }
            let uri = l.local.uri();
            let atual = ordem_de(&uri);
            let mut marcada = None;
            let guia: Rc<RefCell<Vec<(gtk::ColumnViewColumn, Ordem)>>> = Default::default();
            for (t, o, f) in cols {
                let fab = match f { None => celula(l, Forma::Linha, self.ouvinte()), Some(f) => celula_texto(l, self.ouvinte(), f) };
                let c = gtk::ColumnViewColumn::new(Some(&t.to_uppercase()), Some(fab));
                c.set_resizable(true);
                match t { "Nome" => c.set_expand(true), "Pasta" => c.set_fixed_width(220), "Tipo" => c.set_fixed_width(190), "Modificado" | "Criado" => c.set_fixed_width(160), _ => c.set_fixed_width(110) }
                if let Some(o) = o {
                    c.set_sorter(Some(&gtk::CustomSorter::new(|_, _| gtk::Ordering::Equal)));
                    if o == atual.0 {
                        marcada = Some(c.clone());
                    }
                    guia.borrow_mut().push((c.clone(), o));
                }
                v.append_column(&c);
            }
            if let Some(c) = marcada {
                v.sort_by_column(Some(&c), if atual.1 { gtk::SortType::Descending } else { gtk::SortType::Ascending });
            }
            if let Some(s) = v.sorter().and_downcast::<gtk::ColumnViewSorter>() {
                s.connect_changed(move |s, _| {
                    let Some(o) = s.primary_sort_column().and_then(|c| guia.borrow().iter().find(|g| g.0 == c).map(|g| g.1)) else { return };
                    let inv = s.primary_sort_order() == gtk::SortType::Descending;
                    if ordem_de(&uri) != (o, inv) {
                        ordenar(&uri, o, inv);
                        super::reordenar();
                    }
                });
            }
            v.connect_activate(move |_, k| ativar(k));
            return self.cercar(l, &v, None);
        }
        let forma = if e == Exibicao::Icones { Forma::Icone } else { Forma::Linha };
        let v = gtk::GridView::builder().model(&l.sel).factory(&celula(l, forma, self.ouvinte())).enable_rubberband(true)
            .single_click_activate(um).min_columns(1).max_columns(if forma == Forma::Icone { 24 } else { 5 }).build();
        v.set_vscroll_policy(gtk::ScrollablePolicy::Natural);
        if forma == Forma::Icone {
            v.add_css_class("icones");
        }
        v.connect_activate(move |_, k| ativar(k));
        self.cercar(l, &v, None)
    }

    // ------------------------------------------------------------ Colunas

    fn montar_colunas(&self, local: &gio::File) {
        let faixa = caixa(gtk::Orientation::Horizontal, 0, "");
        let rol = gtk::ScrolledWindow::builder().child(&faixa).hexpand(true).vscrollbar_policy(gtk::PolicyType::Never).build();
        // Mostra sempre a coluna mais nova.
        let h = rol.hadjustment();
        h.connect_changed(|h| h.set_value(h.upper() - h.page_size()));
        self.corpo.append(&rol);
        let casa = gio::File::for_path(glib::home_dir());
        let mut cadeia = vec![local.clone()];
        while let Some(p) = cadeia.last().filter(|f| !f.equal(&casa)).and_then(|f| f.parent()) {
            cadeia.push(p);
        }
        cadeia.reverse();
        for (k, f) in cadeia.iter().enumerate() {
            self.por_coluna(&faixa, f, cadeia.get(k + 1));
        }
    }

    fn por_coluna(&self, faixa: &gtk::Box, f: &gio::File, filho: Option<&gio::File>) {
        let k = self.listas.borrow().len();
        let l = Lista::nova(f);
        let v = gtk::ListView::builder().model(&l.sel).factory(&celula(&l, Forma::Coluna, self.ouvinte())).enable_rubberband(true).build();
        let c = caixa(gtk::Orientation::Vertical, 0, "col");
        c.set_width_request(200);
        c.set_hexpand(true);
        let cab = caixa(gtk::Orientation::Horizontal, 6, "cab");
        let t = rotulo(&nome_do_local(f).to_uppercase(), "mono");
        t.set_hexpand(true);
        t.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let n = rotulo("", "mono");
        cab.append(&t);
        cab.append(&n);
        c.append(&cab);
        let n1 = n.downgrade();
        l.sel.connect_items_changed(move |s, _, _, _| if let Some(n) = n1.upgrade() { n.set_label(&s.n_items().to_string()) });
        let (p, l1) = (self.eu.borrow().clone(), Rc::downgrade(&l));
        v.connect_activate(move |_, k| {
            if let (Some(p), Some(a)) = (p.upgrade(), l1.upgrade().and_then(|l| l.sel.item(k)).and_then(|o| Arq::de(&o))) {
                if !a.pasta() {
                    p.abrir(&[a]);
                }
            }
        });
        if let Some(x) = filho.cloned() {
            // A pasta do caminho fica marcada, sem contar como escolha da pessoa.
            let (p, l1, v1) = (self.eu.borrow().clone(), Rc::downgrade(&l), v.downgrade());
            let feito = Cell::new(false);
            l.sel.connect_items_changed(move |_, _, _, _| {
                if feito.get() {
                    return;
                }
                if let (Some(p), Some(l), Some(v)) = (p.upgrade(), l1.upgrade(), v1.upgrade()) {
                    if let Some(k) = l.posicao(&x) {
                        feito.set(true);
                        glib::idle_add_local_once(move || {
                            p.trava.com(|| { l.sel.select_item(k, true); });
                            v.scroll_to(k, gtk::ListScrollFlags::NONE, None);
                        });
                    }
                }
            });
        }
        c.append(&self.cercar(&l, &v, Some(k)));
        faixa.append(&c);
        self.listas.borrow_mut().push(l);
        self.colunas.borrow_mut().push(c);
        self.marcar_colunas();
    }

    fn marcar_colunas(&self) {
        let c = self.colunas.borrow();
        let atual = self.foco.get().unwrap_or(c.len().saturating_sub(1));
        for (k, w) in c.iter().enumerate() {
            let mut f = w.last_child();
            // O ListView fica dentro da rolagem.
            while let Some(x) = f {
                if x.is::<gtk::ListView>() {
                    if k == atual { x.remove_css_class("antes") } else { x.add_css_class("antes") }
                    break;
                }
                f = x.first_child();
            }
        }
    }

    fn escolheu_na_coluna(&self, k: usize) {
        let sel = self.listas.borrow().get(k).map(|l| l.selecao()).unwrap_or_default();
        self.foco.set(Some(k));
        // Fecha as colunas seguintes e abre a da pasta escolhida.
        let velhas: Vec<_> = self.colunas.borrow_mut().split_off(k + 1);
        let fora = self.listas.borrow_mut().split_off(k + 1);
        drop(fora);
        let Some(faixa) = self.colunas.borrow().first().and_then(|c| c.parent()).and_downcast::<gtk::Box>() else { return };
        velhas.iter().for_each(|c| faixa.remove(c));
        let novo = match &sel[..] {
            [a] if a.pasta() => {
                let f = a.file.clone();
                self.por_coluna(&faixa, &f, None);
                f
            }
            _ => match self.listas.borrow().get(k) { Some(l) => l.local.clone(), None => return },
        };
        self.marcar_colunas();
        if !novo.equal(&*self.local.borrow()) {
            self.tras.borrow_mut().push(self.local.replace(novo));
            self.frente.borrow_mut().clear();
        }
    }

    // ------------------------------------------------------------ Busca nas subpastas

    pub fn buscar(&self, texto: &str) {
        let Some(raiz) = self.local().path().filter(|_| !super::admin::e(&self.local())) else { return };
        let alvo = sem_acento(texto);
        if alvo.is_empty() {
            return self.montar();
        }
        let vez = self.busca.get() + 1;
        self.busca.set(vez);
        let m = gio::ListStore::new::<gio::FileInfo>();
        let l = Lista::de_busca(&self.local(), &m);
        limpar(&self.corpo);
        drop(self.colunas.take());
        self.foco.set(None);
        self.corpo.append(&self.vista(&l, Exibicao::Detalhes, true));
        drop(self.listas.replace(vec![l]));
        let ocultos = cfg(|c| c.ocultos);
        let (tx, rx) = std::sync::mpsc::sync_channel::<std::path::PathBuf>(256);
        std::thread::spawn(move || {
            let mut fila = std::collections::VecDeque::from([raiz]);
            let mut n = 0;
            while let Some(d) = fila.pop_front() {
                for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                    let nome = e.file_name().to_string_lossy().into_owned();
                    if (nome.starts_with('.') && !ocultos) || nome.starts_with(crate::motor::PREFIXO) {
                        continue;
                    }
                    if sem_acento(&nome).contains(&alvo) {
                        n += 1;
                        if tx.send(e.path()).is_err() || n >= 5000 {
                            return;
                        }
                    }
                    // file_type não segue atalhos: a busca não entra em voltas.
                    if e.file_type().is_ok_and(|t| t.is_dir()) {
                        fila.push_back(e.path());
                    }
                }
            }
        });
        let p = self.eu.borrow().clone();
        glib::timeout_add_local(std::time::Duration::from_millis(60), move || {
            if p.upgrade().is_none_or(|p| p.busca.get() != vez) {
                return glib::ControlFlow::Break;
            }
            for _ in 0..200 {
                match rx.try_recv() {
                    Ok(c) => {
                        let f = gio::File::for_path(c);
                        if let Ok(i) = f.query_info(ATRIBUTOS, gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS, gio::Cancellable::NONE) {
                            i.set_icon(&icone_de(&i.content_type().unwrap_or_default(), &f, i.file_type() == gio::FileType::Directory));
                            i.set_attribute_object("standard::file", &f);
                            m.append(&i);
                        }
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                    Err(_) => return glib::ControlFlow::Break,
                }
            }
            glib::ControlFlow::Continue
        });
        self.avisar();
    }
}

/// rwxr-xr-x
fn permissoes(m: u32) -> String {
    (0..9).map(|k| if m & (0o400 >> k) != 0 { ['r', 'w', 'x'][k % 3] } else { '-' }).collect()
}
