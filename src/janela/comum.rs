//! Peças usadas em todas as telas.
use gtk::prelude::*;
use gtk::{gio, glib};
use std::path::PathBuf;

pub const ATRIBUTOS: &str = "standard::*,time::modified,unix::mode,unix::is-mountpoint,access::*,trash::*,xattr::xdg.tags";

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
        Some(Arq { file: file.clone(), info })
    }
    pub fn nome(&self) -> String {
        self.info.display_name().replace(['\n', '\r'], "␤")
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
        self.file.path()
    }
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
    if f.uri() == "trash:///" {
        return "Lixeira".into();
    }
    if let Some(p) = f.path() {
        if p == glib::home_dir() {
            return "Início".into();
        }
        if p.as_os_str() == "/" {
            return "Sistema".into();
        }
    }
    f.basename().map(|b| b.to_string_lossy().into_owned()).unwrap_or_else(|| f.uri().to_string())
}

pub fn na_lixeira(f: &gio::File) -> bool {
    f.has_uri_scheme("trash")
}

/// Volta para a linha principal da janela a partir de outra linha.
pub fn na_janela(f: impl FnOnce() + Send + 'static) {
    glib::MainContext::default().invoke(f);
}
