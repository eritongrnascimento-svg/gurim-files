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
    let (w, corpo) = dialogos::base("Configurações do Gurim Files", Some(pai), 1000, 640);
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
    chave(&modos, "Mostrar arquivos ocultos", "Também com Ctrl+H.", c.ocultos, |c, v| c.ocultos = v, super::reordenar);
    chave(&modos, "Abrir com um clique", "Vale para o modo Tradicional.", c.um_clique, |c, v| c.um_clique = v, super::remontar);

    chave(&modos, "Dois cliques no vazio sobem uma pasta", "", c.duplo_sobe, |c, v| c.duplo_sobe = v, || {});
    let linhas = segmento(&[("1", 1), ("2", 2), ("3", 3)], c.linhas_nome, |v| { mudar(|c| c.linhas_nome = v); super::remontar() });
    linha(&modos, "Linhas do nome nos ícones", "", &linhas);
    chave(&modos, "Coluna de permissões nos Detalhes", "", c.col_permissoes, |c, v| c.col_permissoes = v, super::remontar);
    chave(&modos, "Coluna da criação nos Detalhes", "", c.col_criado, |c, v| c.col_criado = v, super::remontar);
    chave(&modos, "Coluna do dono nos Detalhes", "", c.col_dono, |c, v| c.col_dono = v, super::remontar);

    let od = caixa(gtk::Orientation::Vertical, 0, "cartao");
    let nomes: Vec<&str> = Ordem::TODAS.iter().map(|x| x.1).collect();
    let qual = gtk::DropDown::from_strings(&nomes);
    qual.set_selected(Ordem::TODAS.iter().position(|x| x.0 == c.ordem).unwrap_or(0) as u32);
    let sentido = caixa(gtk::Orientation::Horizontal, 0, "");
    let por_sentido = {
        let s = sentido.clone();
        move || {
            limpar(&s);
            let (o, i) = cfg(|c| (c.ordem, c.inverso));
            let [a, b] = o.sentidos();
            s.append(&segmento(&[(a, false), (b, true)], i, |v| { mudar(|c| c.inverso = v); super::nova_ordem() }));
        }
    };
    por_sentido();
    qual.connect_selected_notify(move |d| {
        mudar(|c| (c.ordem, c.inverso) = (Ordem::TODAS[d.selected() as usize % Ordem::TODAS.len()].0, false));
        por_sentido();
        super::nova_ordem();
    });
    linha(&od, "Ordem de todas as pastas", "Vale onde você não escolheu outra.", &qual);
    linha(&od, "Sentido", "", &sentido);
    chave(&od, "Lembrar a ordem de cada pasta", "Ligado, mudar a ordem numa pasta vale só para ela. Desligado, vale para todas.", c.ordem_por_pasta, |c, v| c.ordem_por_pasta = v, super::nova_ordem);
    let n = c.ordens.len();
    let esquecer = bt("Esquecer", "", |b| { mudar(|c| c.ordens.clear()); super::nova_ordem(); b.set_sensitive(false) });
    esquecer.set_sensitive(n > 0);
    linha(&od, "Pastas com ordem própria", &match n { 0 => "Nenhuma ainda.".to_string(), 1 => "1 pasta.".into(), n => format!("{n} pastas.") }, &esquecer);
    chave(&od, "Pastas primeiro", "", c.pastas_primeiro, |c, v| c.pastas_primeiro = v, super::nova_ordem);
    chave(&od, "Ocultos por último", "", c.ocultos_fim, |c, v| c.ocultos_fim = v, super::nova_ordem);

    let ini = caixa(gtk::Orientation::Vertical, 0, "cartao");
    let escolhida = bt(&if c.inicio_pasta.is_empty() { "Escolher…".into() } else { nome_do_local(&gio::File::for_uri(&c.inicio_pasta)) }, "", |_| {});
    escolhida.set_sensitive(c.inicio == Inicio::Pasta);
    let (e1, w1) = (escolhida.clone(), w.clone());
    escolhida.connect_clicked(move |_| {
        let e = e1.clone();
        gtk::FileDialog::builder().title("Pasta para abrir").modal(true).build().select_folder(Some(&w1), gio::Cancellable::NONE, move |r| if let Ok(f) = r {
            e.set_label(&nome_do_local(&f));
            mudar(|c| c.inicio_pasta = f.uri().into());
        });
    });
    let e1 = escolhida.clone();
    linha(&ini, "Abrir em", "Vale para novas janelas, inclusive Ctrl+N.", &segmento(&[("Pessoal", Inicio::Casa), ("Meu Computador", Inicio::Computador), ("Onde parei", Inicio::Ultima), ("Pasta personalizada", Inicio::Pasta)], c.inicio, move |v| { mudar(|c| c.inicio = v); e1.set_sensitive(v == Inicio::Pasta) }));
    linha(&ini, "Pasta escolhida", "Usada com “Pasta personalizada”.", &escolhida);
    chave(&ini, "Avisar ao fechar com várias abas", "", c.confirmar_fechar, |c, v| c.confirmar_fechar = v, || {});
    chave(&ini, "Mostrar o caminho completo", "Desde a raiz do disco, mesmo dentro da pasta pessoal.", c.caminho_completo, |c, v| c.caminho_completo = v, super::remontar);
    linha(&ini, "Ao soltar arquivos numa pasta", "Shift move, Ctrl copia e os dois juntos criam atalho.", &segmento(&[("Perguntar", Soltar::Perguntar), ("Decidir sozinho", Soltar::Automatico)], c.soltar, |v| mudar(|c| c.soltar = v)));
    chave(&ini, "Abrir a pasta ao parar em cima dela arrastando", "", c.abrir_ao_passar, |c, v| c.abrir_ao_passar = v, || {});
    chave(&ini, "Balão com as informações", "Aparece ao parar o ponteiro num arquivo.", c.balao, |c, v| c.balao = v, || {});

    let pv = caixa(gtk::Orientation::Vertical, 0, "cartao");
    chave(&pv, "Mostrar miniaturas", "Cada arquivo é aberto num processo isolado, sem rede e sem ver suas pastas.", c.miniaturas, |c, v| c.miniaturas = v, super::remontar);
    chave(&pv, "Fotos", "", c.prev_imagens, |c, v| c.prev_imagens = v, super::remontar);
    chave(&pv, "Vídeos", "", c.prev_videos, |c, v| c.prev_videos = v, super::remontar);
    chave(&pv, "PDF e documentos", "", c.prev_documentos, |c, v| c.prev_documentos = v, super::remontar);
    chave(&pv, "Ícone de programas", "AppImage e programas do Windows. O programa não é executado.", c.prev_programas, |c, v| c.prev_programas = v, super::remontar);
    chave(&pv, "Conteúdo das pastas", "Fotos e vídeos aparecem dentro do desenho da pasta.", c.prev_pastas, |c, v| c.prev_pastas = v, super::remontar);
    linha(&pv, "Só em arquivos de até", "", &segmento(&[("50 MB", 50), ("500 MB", 500), ("Sem limite", 0)], c.prev_limite, |v| { mudar(|c| c.prev_limite = v); super::remontar() }));
    chave(&pv, "Também em celulares e servidores", "Precisa baixar cada arquivo: pode ficar lento.", c.prev_externos, |c, v| c.prev_externos = v, super::remontar);
    linha(&pv, "Miniaturas guardadas", &format!("{} no disco. As de pendrives e discos com senha nunca são guardadas.", tamanho(super::isolado::espaco_das_miniaturas())), &bt("Apagar", "", |b| { super::isolado::limpar_antigas(true); b.set_sensitive(false); b.set_label("APAGADAS") }));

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
        chave(&modos, "Também na janela de abrir e salvar", "Ao anexar ou salvar em outros programas, se o Gurim Files for o padrão.", c.escolher, |c, v| c.escolher = v, || {});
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
    if !aparencia::no_gurim() {
        linha(&ap, "Barra de título", "Vale para todos os apps do Gurim. Muda ao reabrir.", &comum("decoracao", [("Barra do app", "gurim"), ("Do sistema (KWin)", "sistema")]));
    }
    chave(&ap, "Painel de informações", "Também com F11.", c.painel, |c, v| c.painel = v, super::atualizar_todas);

    let mn = caixa(gtk::Orientation::Vertical, 0, "cartao");
    let w1 = w.clone();
    let pai1 = pai.clone();
    linha(&mn, "Itens do menu", "Desmarque o que você não usa. Abrir e Propriedades ficam sempre.", &bt("Restaurar o padrão", "", move |_| {
        mudar(|c| {
            c.menu_sem.clear();
            c.menu_fora.clear();
            for x in [&mut c.menu_gurim, &mut c.menu_terminal, &mut c.menu_abrir_com, &mut c.menu_ia, &mut c.menu_enviar, &mut c.menu_marcar, &mut c.menu_verificar] {
                *x = true;
            }
        });
        w1.close();
        abrir(&pai1, "Menu de contexto");
    }));
    let grade = |t: &str| {
        mn.append(&{ let r = rotulo(t, "mono"); r.set_margin_top(10); r.set_margin_bottom(5); r });
        let g = gtk::Grid::builder().column_homogeneous(true).row_spacing(5).column_spacing(10).margin_bottom(6).build();
        mn.append(&g);
        g
    };
    let por = |g: &gtk::Grid, k: usize, n: &str, dica: &str, v: bool, f: Box<dyn Fn(&mut Config, bool)>| {
        let r = rotulo(n, "");
        r.set_ellipsize(gtk::pango::EllipsizeMode::End);
        r.set_margin_start(4);
        let b = gtk::CheckButton::builder().child(&r).active(v).tooltip_text(if dica.is_empty() { n } else { dica }).build();
        b.connect_toggled(move |b| mudar(|c| f(c, b.is_active())));
        g.attach(&b, (k % 4) as i32, (k / 4) as i32, 1, 1);
    };
    for (t, v) in [("NUM ARQUIVO OU PASTA", &super::menu::DE_ITENS[..]), ("NO ESPAÇO VAZIO", &super::menu::DO_VAZIO[..])] {
        let g = grade(t);
        for (k, (id, n)) in v.iter().enumerate() {
            let id = *id;
            por(&g, k, n, "", no_menu(id), Box::new(move |c, v| { c.menu_sem.retain(|x| x != id); if !v { c.menu_sem.push(id.into()) } }));
        }
    }
    let ias = super::ia::instaladas();
    let ias = if ias.is_empty() { "Nenhuma encontrada. Claude, Codex, Gemini, Aider, Ollama e outras aparecem quando instaladas.".to_string() } else { format!("Encontradas: {}.", super::ia::nomes(&ias)) };
    let g = grade("GRUPOS");
    por(&g, 0, "Ações do Gurim", "Converter, extrair, compactar, enviar para o celular.", c.menu_gurim, Box::new(|c, v| c.menu_gurim = v));
    por(&g, 1, "Abrir com", "", c.menu_abrir_com, Box::new(|c, v| c.menu_abrir_com = v));
    por(&g, 2, "Abrir terminal aqui", "", c.menu_terminal, Box::new(|c, v| c.menu_terminal = v));
    por(&g, 3, "Compartilhar", "Celular, e-mail, Bluetooth e pendrives.", c.menu_enviar, Box::new(|c, v| c.menu_enviar = v));
    por(&g, 4, "Cor e etiqueta", "", c.menu_marcar, Box::new(|c, v| c.menu_marcar = v));
    por(&g, 5, "Verificar", "Verificar vírus e defeitos.", c.menu_verificar, Box::new(|c, v| c.menu_verificar = v));
    por(&g, 6, "Inteligência artificial", &ias, c.menu_ia, Box::new(|c, v| c.menu_ia = v));
    let servs = super::servicos::todos();
    if !servs.is_empty() {
        let g = grade("AÇÕES INSTALADAS NO SISTEMA");
        for (k, (arq, nome)) in servs.into_iter().enumerate() {
            let dica = format!("{nome} ({})", arq.trim_end_matches(".desktop"));
            let ligado = !c.menu_fora.contains(&arq);
            por(&g, k, &nome, &dica, ligado, Box::new(move |c, v| { c.menu_fora.retain(|x| *x != arq); if !v { c.menu_fora.push(arq.clone()) } }));
        }
    }

    let cf = caixa(gtk::Orientation::Vertical, 0, "cartao");
    chave(&cf, "Perguntar antes de mandar para a lixeira", "Da lixeira sempre dá para restaurar.", c.confirmar_lixeira, |c, v| c.confirmar_lixeira = v, || {});
    chave(&cf, "Avisar antes de abrir programas", "Evita rodar um programa disfarçado de documento.", c.avisar_programa, |c, v| c.avisar_programa = v, || {});
    let sempre = |t: &str, s: &str| linha(&cf, t, s, &rotulo("SEMPRE LIGADO", "mono"));
    sempre("Perguntar antes de apagar para sempre", "Não dá para desfazer, por isso não pode ser desligado.");
    sempre("Conferir cada cópia no disco", "O original só sai depois que a cópia foi relida e comparada.");
    sempre("Continuar cópias interrompidas", "Se a energia cair, o programa oferece continuar ao abrir.");

    sempre("Prévias em processo isolado", "Sem rede, sem ver suas pastas e sem gravar nada.");
    sempre("Programas do sistema por caminho fixo", "Um programa falso na sua pasta não toma o lugar de um verdadeiro.");

    let mut primeiro = None;
    for (ic, t, p) in [("view-list-icons", "Modos e pastas", modos), ("view-sort-ascending", "Ordenação", od), ("user-home", "Abertura e arrastar", ini), ("view-preview", "Prévias", pv), ("color-picker", "Aparência", ap), ("application-menu", "Menu de contexto", mn), ("escudo", "Segurança", cf)] {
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
