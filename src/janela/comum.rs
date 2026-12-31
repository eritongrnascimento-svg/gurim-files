//! Peças usadas em todas as telas.
use gtk::prelude::*;
use gtk::{gio, glib};
use std::path::PathBuf;

pub const ATRIBUTOS: &str = "standard::*,time::modified,time::created,time::access,unix::uid,unix::mode,unix::is-mountpoint,trash::*,xattr::xdg.tags,xattr::gurim.cor";
/// Para listar uma pasta local: o tipo sai do nome, sem abrir cada arquivo. O tipo certo é lido quando faz falta.
pub const RAPIDOS: &str = "standard::type,standard::name,standard::display-name,standard::size,standard::is-hidden,standard::is-backup,standard::is-symlink,standard::fast-content-type,time::modified,time::created,time::access,unix::uid,unix::mode,xattr::xdg.tags,xattr::gurim.cor";

#[derive(Clone, Debug)]
pub struct Arq {
    pub file: gio::File,
    pub info: gio::FileInfo,
}

impl Arq {
    pub fn de(o: &glib::Object) -> Option<Arq> {
        let info = o.downcast_ref::<gio::FileInfo>()?.clone();
        let file = info.attribute_object("standard::file").and_downcast::<gio::File>()?;
        Some(Arq { file, info })
    }
    pub fn ler(file: &gio::File) -> Option<Arq> {
        let info = file.query_info(ATRIBUTOS, gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE).ok()?;
        info.set_icon(&icone_de(&info.content_type().unwrap_or_default(), file, info.file_type() == gio::FileType::Directory));
        Some(Arq { file: file.clone(), info })
    }
    /// O mesmo arquivo, com o tipo conferido pelo conteúdo e não só pelo nome.
    pub fn certo(&self) -> Arq {
        if self.pasta() || !self.file.is_native() { self.clone() } else { Arq::ler(&self.file).unwrap_or_else(|| self.clone()) }
    }
    pub async fn certo_depois(&self) -> Arq {
        if self.pasta() || !self.file.is_native() {
            return self.clone();
        }
        let Ok(info) = self.file.query_info_future(ATRIBUTOS, gio::FileQueryInfoFlags::NONE, glib::Priority::DEFAULT).await else { return self.clone() };
        info.set_icon(&icone_de(&info.content_type().unwrap_or_default(), &self.file, info.file_type() == gio::FileType::Directory));
        Arq { file: self.file.clone(), info }
    }
    /// O nome como está no disco, para procurar truques.
    pub fn nome_real(&self) -> String {
        self.info.display_name().into()
    }
    pub fn toca(&self) -> bool {
        let m = self.mime();
        m.starts_with("audio/") || m.starts_with("video/")
    }
    pub fn nome(&self) -> String {
        limpo(&self.info.display_name())
    }
    pub fn pasta(&self) -> bool {
        self.info.file_type() == gio::FileType::Directory
    }
    pub fn mime(&self) -> String {
        self.info.content_type().map(|m| m.to_string()).unwrap_or_default()
    }
    pub fn tamanho(&self) -> u64 {
        self.info.size().max(0) as u64
    }
    pub fn modificado(&self) -> i64 {
        if self.info.has_attribute("time::modified") { self.info.attribute_uint64("time::modified") as i64 } else { 0 }
    }
    pub fn caminho(&self) -> Option<PathBuf> {
        // De administrador não há caminho: nenhuma outra função do programa mexe nele por engano.
        self.file.path().filter(|_| !super::admin::e(&self.file))
    }
}

/// Tira do nome mostrado os sinais invisíveis que invertem ou escondem letras: com eles, "foto\u{202e}gpj.exe" aparece como
/// se fosse uma foto. O arquivo no disco não muda.
pub fn limpo(n: &str) -> String {
    n.chars().map(|c| if enganoso(c) { '\u{fffd}' } else if c == '\n' || c == '\r' { '␤' } else { c }).collect()
}
pub fn enganoso(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{ad}') || c.is_control() && c != '\n' && c != '\r'
}

thread_local! {
    static ICONES: std::cell::RefCell<std::collections::HashMap<String, gio::Icon>> = Default::default();
    static ESPECIAIS: Vec<(PathBuf, &'static str)> = {
        use glib::UserDirectory as U;
        let casa = glib::home_dir();
        let mut v: Vec<_> = [(U::Desktop, "user-desktop"), (U::Documents, "folder-documents"), (U::Downloads, "folder-download"), (U::Pictures, "folder-pictures"), (U::Music, "folder-music"),
            (U::Videos, "folder-videos"), (U::PublicShare, "folder-publicshare"), (U::Templates, "folder-templates")].into_iter()
            .filter_map(|(d, n)| Some((glib::user_special_dir(d).filter(|p| *p != casa)?, n))).collect();
        v.push((casa, "user-home"));
        v
    };
}

/// Ícone do tipo, sempre com um substituto: nenhum arquivo fica sem figura porque o tema não conhece o tipo dele.
pub fn icone_de(mime: &str, f: &gio::File, pasta: bool) -> gio::Icon {
    if pasta {
        let n = f.path().and_then(|p| ESPECIAIS.with(|e| e.iter().find(|x| x.0 == p).map(|x| x.1))).unwrap_or("folder");
        return gio::ThemedIcon::from_names(&[n, "folder"]).upcast();
    }
    if let Some(i) = ICONES.with_borrow(|m| m.get(mime).cloned()) {
        return i;
    }
    let mut n: Vec<String> = gio::content_type_get_icon(mime).downcast_ref::<gio::ThemedIcon>().map(|i| i.names().iter().filter(|n| !n.ends_with("-symbolic")).map(|n| n.to_string()).collect()).unwrap_or_default();
    let e = |v: &[&str]| v.contains(&mime);
    let mais: &[&str] = if super::isolado::EXE.contains(&mime) || e(&["application/x-msi", "application/x-ms-shortcut", "application/x-bat"]) {
        &["application-x-ms-dos-executable", "application-x-msdownload", "application-x-executable"]
    } else if super::isolado::APPIMAGE.contains(&mime) || e(&["application/x-executable", "application/x-pie-executable", "application/x-sharedlib", "application/x-desktop", "application/x-object"]) {
        &["application-x-executable", "application-x-executable-script"]
    } else if ["zip", "compressed", "tar", "7z", "rar", "package", "archive", "flatpak"].iter().any(|x| mime.contains(x)) {
        &["package-x-generic", "application-x-archive"]
    } else if mime.starts_with("application/") && !e(&["application/octet-stream"]) {
        &["x-office-document", "text-x-generic"]
    } else {
        &["text-x-generic", "unknown"]
    };
    // O genérico do sistema vem antes do nosso só quando ele diz algo do tipo.
    n.retain(|x| x != "application-x-generic");
    n.extend(mais.iter().map(|x| x.to_string()));
    let i: gio::Icon = gio::ThemedIcon::from_names(&n.iter().map(String::as_str).collect::<Vec<_>>()).upcast();
    ICONES.with_borrow_mut(|m| m.insert(mime.to_string(), i.clone()));
    i
}

pub fn tamanho(n: u64) -> String {
    crate::motor::humano(n)
}

pub fn data(seg: i64) -> String {
    if seg <= 0 {
        return "—".into();
    }
    glib::DateTime::from_unix_local(seg).and_then(|d| d.format("%d/%m/%Y, %H:%M")).map(|s| s.to_string()).unwrap_or("—".into())
}

pub fn tipo(mime: &str, pasta: bool) -> String {
    match mime {
        _ if pasta => "Pasta".into(),
        "" | "application/octet-stream" => "Arquivo".into(),
        // O sistema só tem o nome em inglês para alguns tipos comuns.
        "text/plain" => "Texto simples".into(),
        "application/x-zerosize" => "Arquivo vazio".into(),
        "application/x-cd-image" | "application/vnd.efi.iso" | "application/x-iso9660-image" => "Imagem de disco (ISO)".into(),
        _ => gio::content_type_get_description(mime).to_string(),
    }
}

pub fn plural(n: usize, um: &str, varios: &str) -> String {
    if n == 1 { format!("1 {um}") } else { format!("{n} {varios}") }
}

/// Área de tamanho fixo: a foto se ajusta a ela e nunca empurra o resto.
pub fn moldura(w: &impl IsA<gtk::Widget>, l: i32, a: i32) -> gtk::Overlay {
    let b = caixa(gtk::Orientation::Horizontal, 0, "");
    b.set_size_request(l, a);
    let o = gtk::Overlay::builder().child(&b).build();
    o.add_overlay(w);
    o
}

pub fn simbolo(nome: &str) -> gtk::Image {
    let i = gtk::Image::from_icon_name(&format!("gf-{nome}-symbolic"));
    i.set_pixel_size(17);
    i
}

pub fn botao(nome: &str, dica: &str, f: impl Fn(&gtk::Button) + 'static) -> gtk::Button {
    let b = gtk::Button::builder().child(&simbolo(nome)).tooltip_text(dica).valign(gtk::Align::Center).build();
    b.update_property(&[gtk::accessible::Property::Label(dica)]);
    b.connect_clicked(f);
    b
}

/// Usa os mesmos símbolos da barra GTK do Gurim. A área clicável continua
/// maior do que o círculo desenhado e o nome acessível fica no botão.
pub fn controle_janela(nome: &str, dica: &str, f: impl Fn(&gtk::Button) + 'static) -> gtk::Button {
    let b = botao(nome, dica, f);
    b.add_css_class("jan");
    if std::path::Path::new("/usr/share/gurim/gtk/botoes/close.svg").is_file() {
        b.add_css_class("gurim-controle");
        b.add_css_class(nome);
    }
    b
}

pub fn controles_na_barra(barra: &gtk::Box, controles: &gtk::Box) {
    barra.append(controles);
    if !super::aparencia::no_gurim() {
        return;
    }
    let pasta = glib::user_config_dir().join("gurim-desktop");
    let painel = pasta.join("painel.json");
    let b = barra.downgrade();
    let c = controles.downgrade();
    let atualizar = move || {
        let (Some(b), Some(c)) = (b.upgrade(), c.upgrade()) else { return };
        let esquerda = std::fs::read(&painel).ok()
            .and_then(|dados| serde_json::from_slice::<serde_json::Value>(&dados).ok())
            .is_some_and(|v| v["compositor"]["appearance.title_bar.button_position"] == "left");
        let direcao = if esquerda { gtk::TextDirection::Rtl } else { gtk::TextDirection::Ltr };
        c.set_direction(direcao);
        if esquerda {
            b.reorder_child_after(&c, gtk::Widget::NONE);
        } else if let Some(ultimo) = b.last_child().filter(|w| w != c.upcast_ref::<gtk::Widget>()) {
            b.reorder_child_after(&c, Some(&ultimo));
        }
    };
    atualizar();
    if let Ok(m) = gio::File::for_path(pasta).monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) {
        m.connect_changed(move |_, arq, outro, _| {
            let painel = |f: &gio::File| f.basename().is_some_and(|n| n == std::path::Path::new("painel.json"));
            if painel(arq) || outro.is_some_and(painel) {
                atualizar();
            }
        });
        controles.connect_destroy(move |_| { m.cancel(); });
    }
}

pub fn rotulo(t: &str, classe: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(t).xalign(0.0).build();
    for c in classe.split_whitespace() {
        l.add_css_class(c);
    }
    l
}

pub fn caixa(o: gtk::Orientation, esp: i32, classe: &str) -> gtk::Box {
    let b = gtk::Box::new(o, esp);
    for c in classe.split_whitespace() {
        b.add_css_class(c);
    }
    b
}

/// Botão com texto, no estilo da skill.
pub fn bt(t: &str, classe: &str, f: impl Fn(&gtk::Button) + 'static) -> gtk::Button {
    let b = gtk::Button::builder().label(t.to_uppercase()).valign(gtk::Align::Center).build();
    b.add_css_class("bt");
    for c in classe.split_whitespace() {
        b.add_css_class(c);
    }
    b.connect_clicked(f);
    b
}

pub fn limpar(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

/// Nome para mostrar de uma pasta: "Início", "Lixeira" ou o nome dela.
pub fn nome_do_local(f: &gio::File) -> String {
    match f.uri().as_str() {
        "trash:///" => return "Lixeira".into(),
        "admin:///" => return "Sistema".into(),
        COMPUTADOR => return "Meu computador".into(),
        REDE => return "Rede".into(),
        _ => {}
    }
    // A raiz de um servidor chama-se "/": mostra o nome dele, sem o usuário.
    if !f.is_native() && f.parent().is_none() {
        if let Some((_, r)) = f.uri().split_once("://") {
            let r = glib::Uri::unescape_string(r.trim_end_matches('/'), None::<&str>).map(|s| s.to_string()).unwrap_or(r.into());
            let (h, resto) = r.split_once('/').unwrap_or((&r, ""));
            let h = h.rsplit_once('@').map_or(h, |x| x.1);
            return limpo(&if resto.is_empty() { h.to_string() } else { format!("{resto} em {h}") });
        }
    }
    if let Some(p) = f.path() {
        if p == glib::home_dir() {
            return "Início".into();
        }
        if p.as_os_str() == "/" {
            return "Sistema".into();
        }
    }
    f.basename().map(|b| limpo(&b.to_string_lossy())).unwrap_or_else(|| f.uri().to_string())
}

/// Páginas do programa que não são pastas.
pub const COMPUTADOR: &str = "computador:///";
pub const REDE: &str = "rede:///";
pub fn e_pagina(f: &gio::File) -> bool {
    f.has_uri_scheme("computador") || f.has_uri_scheme("rede")
}

/// Desenhos já prontos, com um limite em bytes: os mais antigos saem primeiro. Contar só a quantidade não bastava, porque
/// duas mil fotos grandes passavam de 2 GB.
pub struct Guardados<T> {
    v: std::collections::HashMap<String, (T, usize)>,
    ordem: std::collections::VecDeque<String>,
    bytes: usize,
}
impl<T> Default for Guardados<T> {
    fn default() -> Self {
        Guardados { v: Default::default(), ordem: Default::default(), bytes: 0 }
    }
}
impl<T: Clone> Guardados<T> {
    pub fn ver(&self, k: &str) -> Option<T> {
        self.v.get(k).map(|x| x.0.clone())
    }
    pub fn por(&mut self, k: String, x: T, bytes: usize, limite: usize) {
        match self.v.insert(k.clone(), (x, bytes)) {
            Some((_, b)) => self.bytes -= b,
            None => self.ordem.push_back(k),
        }
        self.bytes += bytes;
        while self.bytes > limite && self.ordem.len() > 1 {
            if let Some((_, b)) = self.ordem.pop_front().and_then(|k| self.v.remove(&k)) {
                self.bytes -= b;
            }
        }
    }
    pub fn limpar(&mut self) {
        self.v.clear();
        self.ordem.clear();
        self.bytes = 0;
    }
}

/// Programa instalado pelo sistema. O PATH da pessoa vem depois: nele, qualquer programa poderia plantar um `konsole` falso.
pub fn do_sistema(n: &str) -> Option<PathBuf> {
    ["/usr/bin", "/usr/sbin", "/bin", "/sbin"].iter().map(|d| std::path::Path::new(d).join(n)).find(|p| p.is_file())
}

/// Abre um programa sem esperar por ele.
pub fn lancar(c: &mut std::process::Command) -> std::io::Result<()> {
    let mut f = c.stdin(std::process::Stdio::null()).spawn()?;
    std::thread::spawn(move || f.wait());
    Ok(())
}

pub fn na_lixeira(f: &gio::File) -> bool {
    f.has_uri_scheme("trash")
}

/// Volta para a linha principal da janela a partir de outra linha.
pub fn na_janela(f: impl FnOnce() + Send + 'static) {
    // `invoke` pode rodar na linha de quem chama, quando a janela está entre dois passos: aqui a ordem espera a vez dela.
    let mut f = Some(f);
    glib::idle_add_full(glib::Priority::DEFAULT, move || {
        if let Some(f) = f.take() { f() }
        glib::ControlFlow::Break
    });
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn guardados_tem_limite() {
        let mut g = Guardados::default();
        for k in 0..100 {
            g.por(format!("{k}"), k, 10, 200);
        }
        assert_eq!((g.v.len(), g.ordem.len(), g.bytes), (20, 20, 200));
        assert!(g.ver("0").is_none() && g.ver("99") == Some(99));
        g.por("99".into(), 1, 50, 200);
        assert_eq!((g.ver("99"), g.bytes), (Some(1), 200));
        g.limpar();
        assert_eq!((g.ver("99"), g.bytes), (None, 0));
    }
}
