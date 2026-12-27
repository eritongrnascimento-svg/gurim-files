//! Compartilhar: celular, e-mail, Bluetooth, pendrives e área de transferência. Só aparece o que está instalado.
use super::comum::*;
use super::menu::Menu;
use super::{acoes, dialogos, operacoes};
use gtk::{gio, prelude::*};
use std::path::PathBuf;
use std::process::Command;

fn chamar(prog: PathBuf, antes: &[&str], entre: Option<&str>, c: &[PathBuf]) {
    let mut k = Command::new(prog);
    k.args(antes);
    for x in c {
        if let Some(e) = entre { k.arg(e); }
        k.arg(x);
    }
    if let Err(e) = lancar(&mut k) {
        dialogos::aviso("Não consegui compartilhar", &e.to_string());
    }
}

pub fn menu(m: &Menu, a: &[Arq]) {
    let c: Vec<PathBuf> = a.iter().filter_map(|a| a.caminho()).collect();
    let so_arquivos = a.iter().all(|a| !a.pasta());
    if let Some(p) = do_sistema("gurim-smart") {
        let c = c.clone();
        m.item("smartphone", "Celular (Gurim Smart)", "", move || chamar(p.clone(), &["--enviar"], None, &c)).set_sensitive(so_arquivos);
    }
    if let Some(p) = do_sistema("bluedevil-sendfile") {
        let c = c.clone();
        m.item("bluetooth", "Bluetooth…", "", move || chamar(p.clone(), &[], Some("--files"), &c)).set_sensitive(so_arquivos);
    }
    if let Some(p) = do_sistema("xdg-email") {
        let c = c.clone();
        m.item("email", "E-mail…", "", move || chamar(p.clone(), &["--utf8"], Some("--attach"), &c)).set_sensitive(so_arquivos);
    }
    m.risco();
    for x in gio::VolumeMonitor::get().mounts().into_iter().filter(|m| !m.is_shadowed() && m.drive().is_some_and(|d| d.is_removable() || d.is_media_removable())) {
        let Some(d) = x.default_location().path() else { continue };
        let c = c.clone();
        m.item("drive-removable-media-usb", &format!("Copiar para {}", limpo(&x.name())), "", move || operacoes::levar(crate::motor::Tipo::Copiar, c.clone(), d.clone()));
    }
    let a1 = a.to_vec();
    m.item("edit-copy", "Copiar para colar em outro app", "Ctrl+C", move || acoes::copiar(&a1, false));
    if !so_arquivos {
        m.rotulo("Pastas: compacte antes de enviar");
    }
}
