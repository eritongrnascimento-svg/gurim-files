//! O que os menus e atalhos fazem com os arquivos escolhidos.
use super::comum::*;
use super::config::cfg;
use super::dialogos;
use super::operacoes::{self, Trabalho};
use crate::motor::Tipo;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::RefCell;
use std::path::PathBuf;

const KDE: &str = "application/x-kde-cutselection";
const GNOME: &str = "x-special/gnome-copied-files";

thread_local! {
    static CORTADOS: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
}

pub fn esta_cortado(f: &gio::File) -> bool {
    CORTADOS.with_borrow(|c| !c.is_empty() && c.iter().any(|u| *u == f.uri()))
}

pub fn copiar(a: &[Arq], cortar: bool) {
    let (Some(t), false) = (gdk::Display::default(), a.is_empty()) else { return };
    let f: Vec<gio::File> = a.iter().map(|a| a.file.clone()).collect();
    let uris: Vec<String> = f.iter().map(|f| f.uri().to_string()).collect();
    let g = format!("{}\n{}", if cortar { "cut" } else { "copy" }, uris.join("\n"));
    let v = [
        gdk::ContentProvider::for_value(&gdk::FileList::from_array(&f).to_value()),
        gdk::ContentProvider::for_bytes(GNOME, &glib::Bytes::from_owned(g.into_bytes())),
        gdk::ContentProvider::for_bytes(KDE, &glib::Bytes::from_static(if cortar { b"1" } else { b"0" })),
    ];
    let _ = t.clipboard().set_content(Some(&gdk::ContentProvider::new_union(&v)));
    CORTADOS.with_borrow_mut(|c| *c = if cortar { uris } else { vec![] });
    super::redesenhar();
}

pub fn copiar_texto(t: &str) {
    if let Some(d) = gdk::Display::default() {
        d.clipboard().set_text(t);
    }
}

pub fn pode_colar() -> bool {
    gdk::Display::default().is_some_and(|d| d.clipboard().formats().contains_type(gdk::FileList::static_type()))
}

/// Só arquivos com caminho no sistema podem ser gravados com as garantias do motor.
pub fn caminhos(f: &[gio::File]) -> Option<Vec<PathBuf>> {
    let v: Option<Vec<_>> = f.iter().map(|f| f.path()).collect();
    if v.is_none() {
        dialogos::aviso("Ainda não disponível", "Esta versão beta não copia deste lugar. Use o Dolphin para isso.");
    }
    v
}

pub fn colar(destino: &gio::File) {
    let (Some(t), Some(d)) = (gdk::Display::default(), destino.path()) else { return };
    let c = t.clipboard();
    glib::spawn_future_local(async move {
        let Ok(v) = c.read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT).await else { return };
        let Ok(l) = v.get::<gdk::FileList>() else { return };
        let mut cortar = false;
        if c.formats().contain_mime_type(KDE) {
            if let Ok((s, _)) = c.read_future(&[KDE], glib::Priority::DEFAULT).await {
                cortar = s.read_bytes_future(8, glib::Priority::DEFAULT).await.is_ok_and(|b| b.starts_with(b"1"));
            }
        } else if c.formats().contain_mime_type(GNOME) {
            if let Ok((s, _)) = c.read_future(&[GNOME], glib::Priority::DEFAULT).await {
                cortar = s.read_bytes_future(8, glib::Priority::DEFAULT).await.is_ok_and(|b| b.starts_with(b"cut"));
            }
        }
        if let Some(p) = caminhos(&l.files()) {
            operacoes::levar(if cortar { Tipo::Mover } else { Tipo::Copiar }, p, d);
        }
        if cortar {
            // Recortado só cola uma vez.
            let _ = c.set_content(gdk::ContentProvider::NONE);
            CORTADOS.with_borrow_mut(|c| c.clear());
        }
    });
}

pub fn lixeira(a: &[Arq], pai: &gtk::Window) {
    let f: Vec<_> = a.iter().map(|a| a.file.clone()).collect();
    if f.is_empty() {
        return;
    }
    if f.iter().any(na_lixeira) {
        return apagar(a, pai);
    }
    let t = plural(f.len(), "item", "itens");
    let ir = move || operacoes::por(format!("Mandando {t} para a lixeira"), Trabalho::Lixeira(f.clone()), None);
    if cfg(|c| c.confirmar_lixeira) {
        dialogos::perguntar(pai, "Mandar para a lixeira?", &format!("{} vai para a lixeira. Dá para restaurar depois.", quem(a)), "Mover para a lixeira", "pri", ir);
    } else {
        ir();
    }
}

fn quem(a: &[Arq]) -> String {
    if a.len() == 1 { format!("“{}”", a[0].nome()) } else { format!("O grupo de {} itens", a.len()) }
}

pub fn apagar(a: &[Arq], pai: &gtk::Window) {
    if !a.is_empty() {
        dialogos::apagar(a, pai);
    }
}

/// Tipos que rodam alguma coisa ao abrir. Nunca abrem direto com dois cliques.
fn programa(a: &Arq) -> bool {
    let m = a.mime();
    ["application/x-ms-dos-executable", "application/vnd.microsoft.portable-executable", "application/x-msdownload", "application/x-msi", "application/x-ms-shortcut",
        "application/x-executable", "application/x-pie-executable", "application/x-sharedlib", "application/vnd.appimage", "application/x-iso9660-appimage",
        "application/x-desktop", "application/x-java-archive", "application/java-archive", "application/vnd.debian.binary-package", "application/vnd.flatpak.ref",
        "application/x-run", "application/x-makeself"].contains(&m.as_str())
        || (gio::content_type_can_be_executable(&m) && !m.starts_with("text/plain") && a.info.has_attribute("unix::mode") && a.info.attribute_uint32("unix::mode") & 0o111 != 0
            && gio::content_type_is_a(&m, "application/x-executable"))
}

fn contexto() -> gio::AppLaunchContext {
    gdk::Display::default().map(|d| d.app_launch_context().upcast()).unwrap_or_default()
}

pub fn abrir_arquivo(a: &Arq, pai: &gtk::Window) {
    let m = a.mime();
    // Um atalho de programa (.desktop) sempre abre como texto: o nome e o ícone dele podem mentir.
    if m == "application/x-desktop" {
        return abrir_no_padrao(a, "text/plain", pai);
    }
    if programa(a) && cfg(|c| c.avisar_programa) {
        let (a2, p2) = (a.clone(), pai.clone());
        return dialogos::perguntar(pai, "Isto é um programa", &format!("“{}” pode mudar coisas no computador. Abra só se você sabe de onde ele veio.", a.nome()),
            "Abrir mesmo assim", "perigo", move || abrir_no_padrao(&a2, &a2.mime(), &p2));
    }
    abrir_no_padrao(a, &m, pai);
}

fn abrir_no_padrao(a: &Arq, mime: &str, pai: &gtk::Window) {
    match gio::AppInfo::default_for_type(mime, false) {
        Some(app) => abrir_com(&app, std::slice::from_ref(a)),
        None => dialogos::abrir_com(std::slice::from_ref(a), pai),
    }
}

pub fn abrir_com(app: &gio::AppInfo, a: &[Arq]) {
    let f: Vec<_> = a.iter().map(|a| a.file.clone()).collect();
    if let Err(e) = app.launch(&f, Some(&contexto())) {
        dialogos::aviso("Não consegui abrir", e.message());
    }
}

pub fn terminal(p: &std::path::Path) {
    for t in ["konsole", "xdg-terminal-exec", "x-terminal-emulator"] {
        if glib::find_program_in_path(t).is_some()
            && std::process::Command::new(t).current_dir(p).spawn().map(|mut c| std::thread::spawn(move || c.wait())).is_ok() {
                return;
            }
    }
    dialogos::aviso("Terminal não encontrado", "Instale o Konsole para usar esta opção.");
}

/// Etiquetas no mesmo formato do Dolphin (user.xdg.tags).
pub const ETIQUETAS: [(&str, &str); 3] = [("Escolhidas", "#4a98f0"), ("Prontas", "#3fbf86"), ("Revisar", "#f0605f")];

pub fn etiquetas(a: &Arq) -> Vec<String> {
    a.info.attribute_string("xattr::xdg.tags").map(|s| s.split(',').filter(|t| !t.is_empty()).map(str::to_string).collect()).unwrap_or_default()
}

pub fn etiquetar(a: &[Arq], nome: &str) {
    let por = !a.iter().all(|a| etiquetas(a).iter().any(|t| t == nome));
    for x in a {
        let Some(p) = x.caminho() else { continue };
        let mut v = etiquetas(x);
        v.retain(|t| t != nome);
        if por {
            v.push(nome.to_string());
        }
        let r = if v.is_empty() { rustix::fs::removexattr(&p, "user.xdg.tags") } else { rustix::fs::setxattr(&p, "user.xdg.tags", v.join(",").as_bytes(), rustix::fs::XattrFlags::empty()) };
        if let Err(e) = r {
            return dialogos::aviso("Este disco não guarda etiquetas", &crate::motor::explicar(e));
        }
    }
}
