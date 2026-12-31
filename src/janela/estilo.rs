//! Visual do Gurim: as cores e medidas da skill de design, sempre por token.
use super::aparencia;
use super::config::{cfg, Acabamento, Tema};
use gtk::prelude::*;
use std::cell::RefCell;

const ESCURO: &str = "--op:#0A1430;--tx:#e8ecf6;--sv:rgba(232,236,246,.80);--fr:rgba(232,236,246,.64);--c1:rgba(255,255,255,.045);--c2:rgba(255,255,255,.10);--l1:rgba(255,255,255,.09);--l2:rgba(255,255,255,.18);--ac:#F6B800;--a2:rgba(246,184,0,.17);--al:rgba(246,184,0,.6);--sa:#0c1a42;--mn:#121d3d;--er:#ff9a94;--ok:#7fe7b8;--ev:#ffd0cc;--ov:#b9f5da;--fd:rgba(10,20,48,.76);--dl:#0c1736;";
const CLARO: &str = "--op:#f3f4f8;--tx:#0c1a42;--sv:rgba(12,26,66,.82);--fr:rgba(12,26,66,.70);--c1:rgba(255,255,255,.70);--c2:rgba(31,63,143,.12);--l1:rgba(12,26,66,.11);--l2:rgba(12,26,66,.24);--ac:#1F3F8F;--a2:rgba(31,63,143,.15);--al:rgba(31,63,143,.55);--sa:#ffffff;--mn:#ffffff;--er:#8c1a14;--ok:#125536;--ev:#6d120d;--ov:#0b3a24;--fd:rgba(243,244,248,.76);--dl:#f3f4f8;";

const CSS: &str = r#"
window.gf, window.gf * { outline-offset: -2px; }
window.gf { font-family: Inter, sans-serif; font-size: 13.5px; color: var(--tx); background: var(--op); border-radius: 14px; border: none; }
/* No vidro o papel de parede entra na conta: as letras mais fracas ficam mais fortes. */
window.gf.vidro { background: var(--fd); --sv: color-mix(in srgb, var(--tx) 92%, transparent); --fr: color-mix(in srgb, var(--tx) 86%, transparent); --er: var(--ev); --ok: var(--ov); }
window.gf.transl { background: color-mix(in srgb, var(--op) 96%, transparent); }
window.gf.maximized, window.gf.fullscreen, window.gf.tiled, window.gf.ssd { border-radius: 0; }
window.gf label { color: inherit; }
window.gf label.fraco, popover.gf label.fraco { color: var(--fr); }
window.gf label.suave, popover.gf label.suave { color: var(--sv); }
window.gf label.erro { color: var(--er); font-weight: 700; }
window.gf label.bom { color: var(--ok); font-weight: 700; }
window.gf label.forte { font-weight: 600; }
window.gf label.h2 { font-size: 17px; font-weight: 700; }
window.gf label.mono, window.gf .rot, popover.gf .rot { font-family: "JetBrains Mono", monospace; font-size: 10.5px; font-weight: 600; letter-spacing: .1em; color: var(--fr); }
window.gf .rot { padding: 12px 8px 5px 8px; }
popover.gf .rot { padding: 5px 9px 4px 9px; color: var(--ac); }

window.gf .barra { min-height: 48px; padding: 0 12px; }
/* A janela pinta o fundo uma única vez, inclusive sob a barra de título. */
window.gf > windowhandle.titlebar, window.gf > windowhandle.titlebar > box,
window.gf > windowhandle.titlebar > box > box {
    background: none; border: none; box-shadow: none;
}
window.gf button, popover.gf button { background: none; border: 1px solid transparent; box-shadow: none; text-shadow: none; border-radius: 4px; color: var(--sv); min-height: 0; min-width: 0; padding: 5px; -gtk-icon-shadow: none; }
window.gf button:hover { background: var(--c2); color: var(--tx); }
window.gf button:disabled { opacity: .35; }
window.gf button:focus-visible, window.gf row:focus-visible, window.gf entry:focus-within { outline: 2px solid var(--ac); }
window.gf button.jan { border-radius: 999px; border-color: var(--l1); min-width: 14px; min-height: 14px; padding: 4px; }
window.gf button.jan.gurim-controle {
    background-color: transparent; border: none; padding: 2px;
    min-width: 20px; min-height: 20px; background-position: center;
    background-repeat: no-repeat; background-size: 16px 16px;
}
window.gf button.jan.gurim-controle image { opacity: 0; }
window.gf button.jan.gurim-controle.window-close { background-image: url("file:///usr/share/gurim/gtk/botoes/close.svg"); }
window.gf button.jan.gurim-controle.window-close:hover { background-image: url("file:///usr/share/gurim/gtk/botoes/close-hover.svg"); }
window.gf button.jan.gurim-controle.window-minimize { background-image: url("file:///usr/share/gurim/gtk/botoes/minimize.svg"); }
window.gf button.jan.gurim-controle.window-minimize:hover { background-image: url("file:///usr/share/gurim/gtk/botoes/minimize-hover.svg"); }
window.gf button.jan.gurim-controle.window-maximize { background-image: url("file:///usr/share/gurim/gtk/botoes/maximize.svg"); }
window.gf button.jan.gurim-controle.window-maximize:hover { background-image: url("file:///usr/share/gurim/gtk/botoes/maximize-hover.svg"); }
window.gf.maximized button.jan.gurim-controle.window-maximize:hover { background-image: url("file:///usr/share/gurim/gtk/botoes/restore-hover.svg"); }
window.gf button.jan.gurim-controle:backdrop:not(:hover) { background-image: url("file:///usr/share/gurim/gtk/botoes/inativo.svg"); }
window.gf button.bt { font-family: "JetBrains Mono", monospace; font-size: 11.5px; font-weight: 600; letter-spacing: .05em; border-color: var(--l2); color: var(--tx); min-height: 22px; padding: 5px 14px; }
window.gf button.bt.pri { background: var(--ac); color: var(--sa); border-color: var(--ac); }
window.gf button.bt.pri:hover { background: color-mix(in srgb, var(--ac) 88%, white); color: var(--sa); }
window.gf button.bt.perigo { border-color: var(--er); color: var(--er); }
window.gf button.bt.baixo { min-height: 16px; padding: 2px 10px; font-size: 10.5px; }

window.gf .cam { min-height: 32px; border: 1px solid var(--l2); border-radius: 4px; background: var(--c1); padding: 0 6px; }
window.gf .cam button { padding: 3px 5px; color: var(--sv); }
window.gf .cam button.on { color: var(--tx); font-weight: 600; }
window.gf entry, window.gf spinbutton { min-height: 30px; border: 1px solid var(--l2); border-radius: 4px; background: var(--c1); color: var(--tx); box-shadow: none; padding: 0 8px; caret-color: var(--ac); }
window.gf entry.nu { border: none; background: none; outline: none; min-height: 28px; }
window.gf entry selection { background: var(--ac); color: var(--sa); }
window.gf .seg { border: 1px solid var(--l2); border-radius: 4px; }
window.gf .seg button { border-radius: 0; padding: 5px 11px; min-height: 18px; font-size: 12.5px; border: none; border-bottom: 2px solid transparent; }
window.gf .seg button.on { color: var(--tx); font-weight: 600; background: var(--c2); border-bottom-color: var(--ac); }
window.gf .seg button.on image { color: var(--ac); }

window.gf .abas { min-height: 35px; border-top: 1px solid var(--l1); border-bottom: 1px solid var(--l1); padding-left: 6px; }
window.gf .abas .aba { padding: 0 6px 0 14px; border-bottom: 2px solid transparent; color: var(--sv); }
window.gf .abas .aba.on { color: var(--tx); font-weight: 600; background: var(--c2); border-bottom-color: var(--ac); }
window.gf .abas button { padding: 2px; }

window.gf .lateral { min-width: 150px; }
window.gf .lateral > viewport > box { padding: 0 8px 10px 8px; }
window.gf button.loc { padding: 0 8px; min-height: 30px; color: var(--sv); font-weight: 400; }
window.gf button.loc.on { background: var(--c2); color: var(--tx); font-weight: 600; box-shadow: inset 2px 0 var(--ac); }
window.gf button.loc.on image { color: var(--ac); }
window.gf button.dev { min-height: 44px; }
window.gf button.dev label.livre { font-size: 11px; color: var(--fr); }
window.gf levelbar trough { background: var(--l2); min-height: 3px; border-radius: 2px; padding: 0; border: none; }
window.gf levelbar block { min-height: 3px; border: none; border-radius: 2px; background: transparent; }
window.gf levelbar block.filled { background: var(--ac); }
window.gf .copia { border-top: 1px solid var(--l1); padding: 9px 12px 7px 16px; font-size: 12.5px; }
window.gf progressbar trough { background: var(--l2); min-height: 4px; border-radius: 2px; border: none; }
window.gf progressbar progress { background: var(--ac); min-height: 4px; border-radius: 2px; border: none; }

window.gf scrolledwindow, window.gf viewport, window.gf listview, window.gf gridview, window.gf columnview, window.gf stack { background: none; color: inherit; border: none; box-shadow: none; }
window.gf scrollbar { background: none; border: none; }
window.gf scrollbar slider { background: var(--l2); border-radius: 4px; min-width: 5px; min-height: 5px; margin: 0; border: 2px solid transparent; background-clip: padding-box; }
window.gf gridview { padding: 10px; }
window.gf gridview > child { margin: 2px; }
window.gf gridview > child, window.gf listview > row { border-radius: 4px; background: none; color: inherit; border: 1px solid transparent; padding: 0; }
window.gf gridview > child:hover, window.gf listview > row:hover { background: var(--c1); }
window.gf gridview > child:selected, window.gf listview > row:selected { background: var(--a2); border-color: var(--al); font-weight: 600; }
window.gf listview.antes > row:selected { background: var(--c2); border-color: transparent; box-shadow: inset 2px 0 var(--ac); }
window.gf .celula { padding: 8px 4px; border-radius: 4px; border: 1px solid transparent; }
window.gf gridview.icones > child, window.gf gridview.icones > child:hover, window.gf gridview.icones > child:selected { background: none; border-color: transparent; }
window.gf .celula:hover { background: var(--c1); }
window.gf child:selected > .celula { background: var(--a2); border-color: var(--al); }
window.gf rubberband { background: var(--a2); border: 1px solid var(--al); border-radius: 3px; }
window.gf .linha { padding: 0 9px; min-height: 32px; }
window.gf .solta { background: var(--a2); border-radius: 4px; }
window.gf .cortado { opacity: .5; }
window.gf .col { border-right: 1px solid var(--l1); }
window.gf .cab { min-height: 34px; padding: 0 10px; }
window.gf columnview > header { background: none; border-bottom: 1px solid var(--l1); }
window.gf columnview > header > button { font-family: "JetBrains Mono", monospace; font-size: 10.5px; font-weight: 600; color: var(--fr); border: none; border-radius: 0; padding: 8px 9px; }
window.gf columnview > listview > row > cell { padding: 0; border: none; background: none; }
window.gf .painel-ativo .faixa { background: var(--ac); }
window.gf .faixa { min-height: 2px; background: transparent; }
window.gf .admin { padding: 6px 12px; background: color-mix(in srgb, var(--er) 14%, transparent); border-bottom: 1px solid var(--er); }
window.gf paned > separator { background: var(--l1); min-width: 1px; }
window.gf paned.divisa > separator { background: var(--l1); min-width: 1px; margin: 0; padding: 0; border: none; }
window.gf paned.divisa > separator:hover, window.gf paned.divisa > separator:active { background: var(--ac); box-shadow: 0 0 0 1px var(--ac); }
window.gf entry placeholder { color: var(--fr); opacity: .75; font-style: italic; }
window.gf .sinais image { color: var(--ac); -gtk-icon-size: 13px; }
window.gf .celula .sinais { background: var(--mn); border-radius: 8px; padding: 1px 4px; }
window.gf button.on image { color: var(--ac); }
window.gf .antes-de { box-shadow: inset 0 2px var(--ac); }
window.gf .depois-de { box-shadow: inset 0 -2px var(--ac); }
window.gf .antes-de.solta, window.gf .depois-de.solta { background: none; }
window.gf .favs.dica { padding: 6px 8px; font-size: 12px; font-style: italic; }
window.gf .pagina { padding: 18px 20px; }
window.gf button.lugar { background: var(--c1); border-color: var(--l1); padding: 11px 13px; min-height: 44px; color: var(--tx); }
window.gf button.lugar:hover { background: var(--c2); border-color: var(--al); }
window.gf button.lugar image { color: var(--ac); }
window.gf flowboxchild { padding: 0; background: none; border: none; }
window.gf .tocador { background: var(--mn); border: 1px solid var(--al); border-top: 2px solid var(--ac); border-radius: 8px; padding: 9px 12px; margin: 14px; box-shadow: 0 6px 20px rgba(0,0,0,.35); }
window.gf dropdown > button { border: 1px solid var(--l2); background: var(--c1); color: var(--tx); padding: 5px 9px; min-height: 20px; }
window.gf dropdown > button > box { border-spacing: 10px; }
window.gf dropdown popover row { padding: 5px 9px; border-radius: 4px; }
window.gf dropdown popover > contents { background: var(--mn); color: var(--tx); }
.gf-mao { background: none; color: #ffffff; }
.gf-mao .conta { background: #F6B800; color: #0c1a42; border-radius: 10px; padding: 1px 7px; font-weight: 700; font-size: 12px; }
.gf-mao.cartao-mao { background: #121d3d; border: 1px solid #F6B800; border-radius: 4px; padding: 6px 11px; }

window.gf .prev { min-width: 200px; padding: 0 16px 14px 16px; background: var(--c1); }
window.gf .foto { border-radius: 4px; border: 1px solid var(--l1); }
window.gf .par { border-bottom: 1px solid var(--l1); padding: 8px 0; }
window.gf .escolher-topo { min-height: 34px; padding: 0 16px; border-bottom: 1px solid var(--l1); }
window.gf .escolher-pe { border-top: 1px solid var(--l1); padding: 5px 0; }
window.gf .escolher-linha { min-height: 40px; padding: 3px 14px; }
window.gf .rodape { min-height: 31px; border-top: 1px solid var(--l1); padding: 0 14px; font-size: 12px; color: var(--sv); }
window.gf scale { min-height: 0; padding: 0; }
window.gf scale trough { background: var(--l2); min-height: 3px; border: none; }
window.gf scale highlight { background: var(--ac); border: none; }
window.gf scale slider { background: var(--ac); min-width: 12px; min-height: 12px; margin: -5px; border: none; box-shadow: none; }

window.gf .cartao { background: var(--c1); border: 1px solid var(--l1); border-radius: 4px; padding: 13px 14px; }
window.gf .cartao.destaque { border-color: var(--al); border-top: 2px solid var(--ac); }
window.gf .cartao.perigo { border-color: var(--er); }
window.gf.dlg:not(.vidro):not(.transl) { background: var(--dl); }
window.gf .titulo { min-height: 48px; padding: 0 12px; }
window.gf .titulo label { font-size: 13.5px; font-weight: 600; }
window.gf .corpo { padding: 18px; }
window.gf checkbutton check, window.gf checkbutton radio { background: var(--c1); border: 1px solid var(--l2); color: var(--sa); min-width: 16px; min-height: 16px; border-radius: 4px; box-shadow: none; }
window.gf checkbutton check:checked, window.gf checkbutton radio:checked { background: var(--ac); border-color: var(--ac); color: var(--sa); }
window.gf switch { background: var(--l2); border: none; border-radius: 12px; min-height: 20px; }
window.gf switch:checked { background: var(--ac); }
window.gf switch slider { background: #ffffff; border: none; box-shadow: none; min-width: 20px; min-height: 20px; margin: 1px; }
window.gf switch:checked slider { background: var(--sa); }
window.gf switch image { color: transparent; }
window.gf textview, window.gf textview text { background: none; color: var(--tx); font-family: "JetBrains Mono", monospace; font-size: 12.5px; }

popover.gf { font-family: Inter, sans-serif; font-size: 13.5px; color: var(--tx); background: none; }
popover.gf > contents { background: var(--mn); color: var(--tx); border: 1px solid var(--l2); border-radius: 8px; padding: 6px; box-shadow: 0 6px 20px rgba(0,0,0,.35); }
popover.gf button.mi { padding: 0 9px; min-height: 28px; font-weight: 400; color: var(--tx); }
popover.gf.justo button.mi { min-height: 22px; }
popover.gf.justissimo button.mi { min-height: 18px; }
popover.gf.justissimo separator { margin: 1px 4px; }
popover.gf.justo separator { margin: 2px 4px; }
popover.gf.justo .rot { padding: 2px 9px 1px 9px; }
popover.gf button.mi image { color: var(--sv); }
popover.gf button.mi:hover, popover.gf button.mi:focus { background: var(--c2); box-shadow: inset 2px 0 var(--ac); font-weight: 600; outline: none; }
popover.gf button.mi:disabled { opacity: .4; }
popover.gf separator { background: var(--l1); min-height: 1px; margin: 5px 4px; }
tooltip.background, tooltip.background > * { background: var(--mn); color: var(--tx); border-radius: 8px; }
tooltip.background { border: 1px solid var(--l2); border-top: 2px solid var(--ac); padding: 0; box-shadow: 0 4px 14px rgba(0,0,0,.28); }
tooltip.background label { color: var(--tx); }
tooltip.background > box { padding: 5px 9px; }
tooltip.background .balao { padding: 8px 10px 8px 6px; }
tooltip.background .balao label.forte { color: var(--tx); font-weight: 700; font-size: 13.5px; }
tooltip.background .balao label.fraco { color: var(--fr); }
"#;

thread_local! {
    static TROCOU: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static FOLHA: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
}

fn sistema_escuro() -> bool {
    let Some(s) = gtk::Settings::default() else { return true };
    match s.gtk_interface_color_scheme() {
        gtk::InterfaceColorScheme::Dark => true,
        gtk::InterfaceColorScheme::Light => false,
        _ => s.gtk_theme_name().is_some_and(|t| t.to_lowercase().contains("dark")),
    }
}

pub fn escuro() -> bool {
    if let Some(e) = aparencia::escuro_do_plasma() {
        return e;
    }
    match cfg(|c| c.tema) {
        Tema::Claro => false,
        Tema::Escuro => true,
        Tema::Sistema => sistema_escuro(),
    }
}

/// Os ícones pequenos vêm brancos ou pretos conforme o sistema. O tema Gurim muda a base dele alguns segundos depois
/// do Plasma, e aqui as cores podem ser as contrárias: vale o ícone que sai de verdade, não o nome do tema.
fn conferir_icones() {
    let (Some(s), Some(tela)) = (gtk::Settings::default(), gtk::gdk::Display::default()) else { return };
    let certa = if escuro() { "MacTahoe-dark" } else { "MacTahoe-light" };
    let gurim = |n: &str| n.starts_with("Gurim-Icones");
    if TROCOU.get() {
        if aparencia::tema_de_icones().is_none_or(|n| gurim(&n)) {
            s.set_gtk_icon_theme_name(Some(certa));
        } else {
            TROCOU.set(false);
            s.reset_property("gtk-icon-theme-name");
        }
        return;
    }
    let sai = gtk::IconTheme::for_display(&tela).lookup_icon("folder", &[], 16, 1, gtk::TextDirection::Ltr, gtk::IconLookupFlags::empty());
    let sai = sai.file().and_then(|f| f.path()).unwrap_or_default().to_string_lossy().into_owned();
    if gurim(&s.gtk_icon_theme_name().unwrap_or_default()) && sai.contains("/MacTahoe-") && !sai.contains(certa) {
        TROCOU.set(true);
        s.set_gtk_icon_theme_name(Some(certa));
    }
}

/// O GTK guarda o desenho antigo dos ícones já na tela quando o tema de ícones muda: escolhe todos de novo.
fn refazer_icones(w: &gtk::Widget) {
    if let Some(i) = w.downcast_ref::<gtk::Image>() {
        let t = i.pixel_size();
        if let Some(g) = i.gicon() {
            i.set_from_gicon(&g);
        } else if let Some(n) = i.icon_name() {
            i.set_icon_name(None);
            i.set_icon_name(Some(&n));
        }
        i.set_pixel_size(t);
        return;
    }
    let mut f = w.first_child();
    while let Some(x) = f {
        refazer_icones(&x);
        f = x.next_sibling();
    }
}

pub fn aplicar() {
    let Some(tela) = gtk::gdk::Display::default() else { return };
    conferir_icones();
    let css = format!(":root {{ {}{} }}\n{CSS}", if escuro() { ESCURO } else { CLARO }, aparencia::por_cima(escuro()));
    FOLHA.with_borrow_mut(|f| {
        let p = f.get_or_insert_with(|| {
            let p = gtk::CssProvider::new();
            // Acima do tema do usuário: um gtk.css pessoal não pode deixar texto sem contraste nos avisos.
            gtk::style_context_add_provider_for_display(&tela, &p, gtk::STYLE_PROVIDER_PRIORITY_USER + 1);
            p
        });
        p.load_from_string(&css);
    });
    for w in gtk::Window::list_toplevels() {
        if let Ok(w) = w.downcast::<gtk::Window>() {
            vestir(&w);
        }
    }
}

/// Classe da janela e, no vidro, o pedido de desfoque.
pub fn vestir(w: &gtk::Window) {
    if !w.has_css_class("gf") {
        return;
    }
    let a = cfg(|c| c.acabamento);
    let janela = !w.has_css_class("dlg") || super::aparencia::no_gurim();
    let vidro = janela && a == Acabamento::Vidro && super::desfoque::disponivel();
    // Sem desfoque no ambiente, o vidro vira translúcido, como nos outros apps.
    let transl = janela && !vidro && a != Acabamento::Opaco;
    for (c, sim) in [("vidro", vidro), ("transl", transl)] {
        if sim { w.add_css_class(c) } else { w.remove_css_class(c) }
    }
    super::desfoque::aplicar(w, vidro);
}

pub fn iniciar() {
    if let Some(s) = gtk::Settings::default() {
        s.connect_gtk_interface_color_scheme_notify(|_| aplicar());
        s.connect_gtk_theme_name_notify(|_| aplicar());
    }
    if let Some(t) = gtk::gdk::Display::default() {
        gtk::IconTheme::for_display(&t).connect_changed(|_| {
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(80), || {
                conferir_icones();
                gtk::Window::list_toplevels().iter().for_each(refazer_icones);
            });
        });
    }
    aparencia::vigiar(aplicar);
    aplicar();
}
