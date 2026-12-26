//! Configurações. Tudo vale na hora; só aparece aqui o que já funciona.
use super::comum::*;
use super::config::*;
use super::{aparencia, dialogos, estilo};
use gtk::{gio, prelude::*};

fn linha(c: &gtk::Box, t: &str, s: &str, w: &impl IsA<gtk::Widget>) {
    let l = caixa(gtk::Orientation::Horizontal, 14, "par");
    let v = caixa(gtk::Orientation::Vertical, 2, "");
    v.set_hexpand(true);
    v.append(&rotulo(t, "forte"));
    if !s.is_empty() {
        let r = rotulo(s, "suave");
        r.set_wrap(true);
        r.set_max_width_chars(52);
        v.append(&r);
    }
    l.append(&v);
    w.set_valign(gtk::Align::Center);
    l.append(w);
    c.append(&l);
}

fn chave(c: &gtk::Box, t: &str, s: &str, v: bool, f: impl Fn(&mut Config, bool) + 'static, depois: fn()) {
    let k = gtk::Switch::builder().active(v).build();
    k.connect_active_notify(move |k| {
        mudar(|c| f(c, k.is_active()));
        depois();
    });
    linha(c, t, s, &k);
}

pub fn segmento<T: Copy + PartialEq + 'static>(ops: &[(&str, T)], atual: T, f: impl Fn(T) + Clone + 'static) -> gtk::Box {
    let b = caixa(gtk::Orientation::Horizontal, 0, "seg");
    for (t, v) in ops {
        let k = gtk::Button::with_label(t);
        if *v == atual {
            k.add_css_class("on");
        }
        let (f, v, b1) = (f.clone(), *v, b.downgrade());
        k.connect_clicked(move |k| {
            let mut x = b1.upgrade().and_then(|b| b.first_child());
            while let Some(w) = x {
                w.remove_css_class("on");
                x = w.next_sibling();
            }
            k.add_css_class("on");
            f(v);
        });
        b.append(&k);
    }
    b
}

/// `pagina` vazia abre a primeira.
pub fn abrir(pai: &gtk::Window, pagina: &str) {
    let (w, corpo) = dialogos::base("Configurações do Gurim Files", Some(pai), 940, 570);
    let h = caixa(gtk::Orientation::Horizontal, 20, "");
    h.set_vexpand(true);
    let nav = caixa(gtk::Orientation::Vertical, 2, "");
    nav.set_width_request(190);
    let pilha = gtk::Stack::new();
    pilha.set_hexpand(true);
    let c = cfg(|c| c.clone());

    let modos = caixa(gtk::Orientation::Vertical, 0, "cartao");
    linha(&modos, "Modo ao abrir", "Tradicional mostra uma pasta. Colunas mostra o caminho inteiro lado a lado.", &segmento(&[("Tradicional", Modo::Tradicional), ("Colunas", Modo::Colunas)], c.modo, |v| { mudar(|c| c.modo = v); super::remontar() }));
    linha(&modos, "Exibição no Tradicional", "", &segmento(&[("Ícones", Exibicao::Icones), ("Compacto", Exibicao::Compacto), ("Detalhes", Exibicao::Detalhes)], c.exibicao, |v| { mudar(|c| c.exibicao = v); super::remontar() }));
    chave(&modos, "Lembrar o modo de cada pasta", "Cada pasta volta do jeito que você deixou.", c.lembrar_por_pasta, |c, v| c.lembrar_por_pasta = v, super::remontar);
    chave(&modos, "Pastas primeiro", "", c.pastas_primeiro, |c, v| c.pastas_primeiro = v, super::reordenar);
    chave(&modos, "Mostrar arquivos ocultos", "Também com Ctrl+H.", c.ocultos, |c, v| c.ocultos = v, super::reordenar);
    chave(&modos, "Abrir com um clique", "Vale para o modo Tradicional.", c.um_clique, |c, v| c.um_clique = v, super::remontar);

    let meu = gio::DesktopAppInfo::new(&format!("{}.desktop", super::ID));
    if let Some(eu) = meu {
        let agora = gio::AppInfo::default_for_type("inode/directory", false).is_some_and(|a| a.id() == eu.id());
        let k = gtk::Switch::builder().active(agora).build();
        k.connect_state_set(move |_, sim| {
            // Desligar devolve ao gerenciador do sistema, que continua instalado.
            let app = if sim { Some(eu.clone().upcast::<gio::AppInfo>()) } else {
                gio::AppInfo::all_for_type("inode/directory").into_iter().filter(|a| a.id() != eu.id())
                    .min_by_key(|a| a.id().map_or(1, |i| (i != "org.kde.dolphin.desktop") as u8))
            };
            match app.map(|a| a.set_as_default_for_type("inode/directory")) {
                Some(Ok(())) => gtk::glib::Propagation::Proceed,
                Some(Err(e)) => { dialogos::aviso("Não consegui guardar a escolha", e.message()); gtk::glib::Propagation::Stop }
                None => { dialogos::aviso("Não consegui trocar", "Não achei outro gerenciador de arquivos instalado."); gtk::glib::Propagation::Stop }
            }
        });
        linha(&modos, "Abrir pastas com o Gurim Files", "Desligado, as pastas abrem no gerenciador do sistema.", &k);
    }

    let ap = caixa(gtk::Orientation::Vertical, 0, "cartao");
    // As mesmas escolhas dos outros apps do Gurim, com os mesmos nomes.
    let comum = |chave: &'static str, ops: [(&str, &'static str); 2]| {
        let atual = if aparencia::ler(chave) == ops[1].1 { ops[1].1 } else { ops[0].1 };
        segmento(&ops, atual, move |v| { aparencia::gravar(chave, v); estilo::aplicar() })
    };
    let cor = segmento(&[("Sistema", Tema::Sistema), ("Claro", Tema::Claro), ("Escuro", Tema::Escuro)], c.tema, |v| { mudar(|c| c.tema = v); estilo::aplicar() });
    cor.set_sensitive(aparencia::ler("cores") != "plasma");
    let cor1 = cor.clone();
    linha(&ap, "Aparência", "O do sistema segue o Plasma. Vale para todos os apps do Gurim.",
        &segmento(&[("Original do Gurim", "gurim"), ("Usar tema do sistema", "plasma")], if aparencia::ler("cores") == "plasma" { "plasma" } else { "gurim" },
            move |v| { aparencia::gravar("cores", v); cor1.set_sensitive(v != "plasma"); estilo::aplicar() }));
    linha(&ap, "Claro ou escuro", "Só no Gurim Files, com a aparência original.", &cor);
    linha(&ap, "Fundo", if super::desfoque::disponivel() { "Só no Gurim Files. O vidro desfoca o que está atrás." } else { "Só no Gurim Files. Aqui não há desfoque: o vidro fica translúcido." },
        &segmento(&[("Sólido", Acabamento::Opaco), ("Translúcido", Acabamento::Translucido), ("Vidro da Ilha", Acabamento::Vidro)], c.acabamento, |v| { mudar(|c| c.acabamento = v); estilo::aplicar() }));
    linha(&ap, "Cor de destaque", "A do sistema vem do Plasma. Vale para todos os apps do Gurim.", &comum("destaque", [("Do Gurim", "gurim"), ("Do sistema", "sistema")]));
    linha(&ap, "Barra de título", "Vale para todos os apps do Gurim. Muda ao reabrir.", &comum("decoracao", [("Barra do app", "gurim"), ("Do sistema (KWin)", "sistema")]));
    chave(&ap, "Miniaturas", "Fotos, vídeos e PDF são abertos num processo isolado, sem rede.", c.miniaturas, |c, v| c.miniaturas = v, super::remontar);
    chave(&ap, "Painel de informações", "Também com F11.", c.painel, |c, v| c.painel = v, super::atualizar_todas);

    let mn = caixa(gtk::Orientation::Vertical, 0, "cartao");
    chave(&mn, "Ações do Gurim", "Converter, extrair, compactar, enviar para o celular.", c.menu_gurim, |c, v| c.menu_gurim = v, || {});
    chave(&mn, "Abrir com", "", c.menu_abrir_com, |c, v| c.menu_abrir_com = v, || {});
    chave(&mn, "Abrir terminal aqui", "", c.menu_terminal, |c, v| c.menu_terminal = v, || {});

    let cf = caixa(gtk::Orientation::Vertical, 0, "cartao");
    chave(&cf, "Perguntar antes de mandar para a lixeira", "Da lixeira sempre dá para restaurar.", c.confirmar_lixeira, |c, v| c.confirmar_lixeira = v, || {});
    chave(&cf, "Avisar antes de abrir programas", "Evita rodar um programa disfarçado de documento.", c.avisar_programa, |c, v| c.avisar_programa = v, || {});
    let sempre = |t: &str, s: &str| linha(&cf, t, s, &rotulo("SEMPRE LIGADO", "mono"));
    sempre("Perguntar antes de apagar para sempre", "Não dá para desfazer, por isso não pode ser desligado.");
    sempre("Conferir cada cópia no disco", "O original só sai depois que a cópia foi relida e comparada.");
    sempre("Continuar cópias interrompidas", "Se a energia cair, o programa oferece continuar ao abrir.");

    let mut primeiro = None;
    for (ic, t, p) in [("view-list-icons", "Modos e pastas", modos), ("color-picker", "Aparência", ap), ("application-menu", "Menu de contexto", mn), ("dialog-ok-apply", "Segurança", cf)] {
        p.set_valign(gtk::Align::Start);
        pilha.add_named(&p, Some(t));
        let b = gtk::Button::new();
        b.add_css_class("loc");
        let l = caixa(gtk::Orientation::Horizontal, 10, "");
        l.append(&simbolo(ic));
        l.append(&rotulo(t, ""));
        b.set_child(Some(&l));
        let (s, n) = (pilha.clone(), nav.downgrade());
        let nome = t.to_string();
        b.connect_clicked(move |b| {
            let mut x = n.upgrade().and_then(|n| n.first_child());
            while let Some(w) = x {
                w.remove_css_class("on");
                x = w.next_sibling();
            }
            b.add_css_class("on");
            s.set_visible_child_name(&nome);
        });
        nav.append(&b);
        if t == pagina || primeiro.is_none() {
            primeiro = Some(b);
        }
    }
    if let Some(b) = primeiro {
        b.emit_clicked();
    }
    h.append(&nav);
    h.append(&gtk::ScrolledWindow::builder().child(&pilha).hexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build());
    corpo.append(&h);
    w.present();
}
