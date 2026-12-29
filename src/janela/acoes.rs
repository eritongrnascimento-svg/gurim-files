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
        dialogos::aviso("Não dá para copiar daqui", "Este lugar não aparece como pasta no sistema, e sem isso a cópia não pode ser conferida. Em celulares e servidores, instale o pacote gvfs-fuse e entre de novo na sessão.");
    }
    v
}

pub fn colar(destino: &gio::File) {
    let (Some(t), Some(d)) = (gdk::Display::default(), Some(destino.clone()).filter(|d| super::admin::e(d) || d.path().is_some())) else { return };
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
        operacoes::levar_arquivos(if cortar { Tipo::Mover } else { Tipo::Copiar }, l.files(), &d);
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
    // Para o administrador não há lixeira: a pergunta avisa que é para sempre.
    if f.iter().any(|f| na_lixeira(f) || super::admin::e(f)) {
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
pub fn e_programa(a: &Arq) -> bool {
    const TIPOS: [&str; 22] = ["application/x-msi", "application/x-ms-shortcut", "application/x-executable", "application/x-pie-executable", "application/x-sharedlib", "application/x-desktop",
        "application/x-java-archive", "application/java-archive", "application/vnd.debian.binary-package", "application/x-rpm", "application/vnd.flatpak.ref", "application/vnd.flatpak", "application/vnd.flatpak.repo",
        "application/x-run", "application/x-makeself", "application/x-bat", "application/x-ms-ne-executable", "application/vnd.snap", "application/x-java-jnlp-file", "application/hta", "text/x-ms-regedit", "application/x-powershell"];
    const EXT: [&str; 25] = ["exe", "msi", "bat", "cmd", "com", "scr", "pif", "cpl", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "ps1", "reg", "lnk", "jar", "jnlp", "appimage", "run", "desktop", "deb", "flatpakref"];
    let m = a.mime();
    // Um .js costuma abrir no editor: só conta se quem abre for um executor (visto em `abrir_no_padrao`).
    let ext = a.file.basename().and_then(|b| b.extension().map(|e| e.to_string_lossy().to_lowercase())).is_some_and(|e| e != "js" && EXT.contains(&e.as_str()));
    !a.pasta() && (ext || TIPOS.contains(&m.as_str()) || super::isolado::EXE.contains(&m.as_str()) || super::isolado::APPIMAGE.contains(&m.as_str()) || TIPOS[..5].iter().any(|t| gio::content_type_is_a(&m, t)))
}

/// Aplicativos que rodam o arquivo em vez de só mostrar.
fn executor(app: &gio::AppInfo) -> bool {
    let n = app.executable().file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    ["wine", "java", "javaws", "sh", "bash", "python", "python3", "perl", "bottles", "bottles-cli", "protontricks-launch", "appimagelauncher", "ailauncher", "qarma", "gdebi", "node"].iter().any(|x| n == *x || n.starts_with("wine") || n.starts_with("java"))
}

/// Site de onde o navegador disse que este arquivo veio.
pub fn veio_de(p: &std::path::Path) -> Option<String> {
    let mut b = [0u8; 2048];
    let n = rustix::fs::getxattr(p, "user.xdg.origin.url", &mut b[..]).ok()?;
    let u = String::from_utf8_lossy(&b[..n]).into_owned();
    let h = u.split_once("://")?.1.split(['/', '?', '#']).next()?.rsplit('@').next()?.to_string();
    (!h.is_empty()).then(|| limpo(&h))
}

fn contexto() -> gio::AppLaunchContext {
    gdk::Display::default().map(|d| d.app_launch_context().upcast()).unwrap_or_default()
}

pub fn abrir_arquivo(a: &Arq, pai: &gtk::Window) {
    let Some(a) = super::admin::para_abrir(a) else { return };
    let a = &a.certo();
    let m = a.mime();
    // Um atalho de programa (.desktop) sempre abre como texto: o nome e o ícone dele podem mentir.
    if m == "application/x-desktop" {
        return abrir_no_padrao(a, "text/plain", pai);
    }
    abrir_no_padrao(a, &m, pai);
}

/// Avisa antes, se abrir este arquivo com este aplicativo roda um programa.
pub fn abrir_escolhido(app: &gio::AppInfo, a: &[Arq], pai: &gtk::Window) {
    let risco = a.iter().find(|a| (e_programa(a) && a.mime() != "application/x-desktop") || executor(app));
    let Some(r) = risco.filter(|_| cfg(|c| c.avisar_programa)) else { return abrir_com(app, a) };
    let de = r.caminho().and_then(|p| veio_de(&p)).map(|h| format!(" Ele foi baixado de {h}.")).unwrap_or_default();
    let falso = super::verificar::disfarce(&r.nome_real()).map(|t| format!(" Atenção: {t}")).unwrap_or_default();
    let (app, a) = (app.clone(), a.to_vec());
    dialogos::perguntar(pai, "Isto é um programa", &format!("“{}” pode mudar coisas no computador e abre com {}.{de}{falso} Abra só se você sabe de onde ele veio.", r.nome(), app.name()),
        "Abrir mesmo assim", "perigo", move || abrir_com(&app, &a));
}

fn abrir_no_padrao(a: &Arq, mime: &str, pai: &gtk::Window) {
    match gio::AppInfo::default_for_type(mime, false) {
        Some(app) => abrir_escolhido(&app, std::slice::from_ref(a), pai),
        None => dialogos::abrir_com(std::slice::from_ref(a), pai),
    }
}

/// Roda um AppImage depois de um aviso. O arquivo ganha permissão de programa, que o AppImage exige.
pub fn rodar_appimage(a: &Arq, pai: &gtk::Window) {
    use std::os::unix::fs::PermissionsExt;
    let Some(p) = a.caminho() else { return };
    let de = veio_de(&p).map(|h| format!(" Foi baixado de {h}.")).unwrap_or_default();
    dialogos::perguntar(pai, "Executar este programa?", &format!("“{}” é um programa e pode ler e mudar os seus arquivos.{de} Rode só se você confia em quem fez.", a.nome()), "Executar", "perigo", move || {
        let r = std::fs::metadata(&p).and_then(|m| std::fs::set_permissions(&p, std::fs::Permissions::from_mode(m.permissions().mode() & 0o777 | 0o100)))
            .and_then(|_| lancar(std::process::Command::new(&p).current_dir(p.parent().unwrap_or(&p))));
        if let Err(e) = r {
            dialogos::aviso("Não consegui executar", &e.to_string());
        }
    });
}

/// Cria atalhos com um nome livre. Sem destino, ficam ao lado de cada item.
pub fn atalhos(f: &[gio::File], destino: Option<&gio::File>) {
    let v: Vec<(PathBuf, PathBuf)> = f.iter().filter_map(|x| Some((x.path()?, destino.and_then(|d| d.path()).or_else(|| x.parent().and_then(|p| p.path()))?))).collect();
    glib::spawn_future_local(async move {
    let falhas = gio::spawn_blocking(move || {
    let mut falhas = vec![];
    for (p, d) in v {
        let base = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mesmo = p.parent() == Some(d.as_path());
        for n in 0..1000 {
            let nome = match (n, mesmo) { (0, false) => base.clone(), (0, true) => format!("Atalho para {base}"), _ => format!("Atalho para {base} ({n})") };
            match std::os::unix::fs::symlink(&p, d.join(nome)) {
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => { falhas.push(format!("{base}: {e}")); break }
                Ok(()) => break,
            }
        }
    }
    falhas
    }).await.unwrap_or_default();
    if !falhas.is_empty() {
        dialogos::aviso("Não consegui criar o atalho", &falhas[..falhas.len().min(5)].join("\n"));
    }
    });
}

/// Submenu com os lugares mais usados: favoritos, pastas da pessoa e discos.
pub fn menu_levar(m: &super::menu::Menu, a: &[Arq]) {
    use glib::UserDirectory as U;
    let mut v: Vec<gio::File> = cfg(|c| c.fixados.iter().map(|u| gio::File::for_uri(u)).filter(|f| f.path().is_some_and(|p| p.is_dir())).take(8).collect());
    for d in [U::Desktop, U::Documents, U::Downloads, U::Pictures, U::Music, U::Videos] {
        if let Some(f) = glib::user_special_dir(d).filter(|p| p.is_dir()).map(gio::File::for_path) {
            if !v.iter().any(|x| x.equal(&f)) { v.push(f) }
        }
    }
    v.extend(gio::VolumeMonitor::get().mounts().into_iter().filter(|m| !m.is_shadowed()).map(|m| m.default_location()).filter(|f| f.path().is_some_and(|p| p != std::path::Path::new("/") && !p.starts_with("/boot"))));
    let c: Vec<PathBuf> = a.iter().filter_map(|a| a.caminho()).collect();
    for (t, tipo, ic) in [("Copiar para", Tipo::Copiar, "edit-copy"), ("Mover para", Tipo::Mover, "go-next")] {
        m.rotulo(t);
        for f in &v {
            let (c, d) = (c.clone(), f.path().unwrap_or_default());
            m.item(ic, &nome_do_local(f), "", move || operacoes::levar(tipo, c.clone(), d.clone()));
        }
        let c = c.clone();
        m.item("list-add", "Outra pasta…", "", move || {
            let (c, d) = (c.clone(), gtk::FileDialog::builder().title(t).modal(true).build());
            d.select_folder(super::app().and_then(|a| a.active_window()).as_ref(), gio::Cancellable::NONE, move |r| if let Some(d) = r.ok().and_then(|f| f.path()) { operacoes::levar(tipo, c, d) });
        });
    }
}

pub fn abrir_com(app: &gio::AppInfo, a: &[Arq]) {
    let f: Vec<_> = a.iter().map(|a| a.file.clone()).collect();
    if let Err(e) = app.launch(&f, Some(&contexto())) {
        dialogos::aviso("Não consegui abrir", e.message());
    }
}

/// Abre o terminal numa pasta, com ou sem um programa dentro. Os argumentos vão um a um, sem passar por shell.
pub fn no_terminal(p: &std::path::Path, prog: &[std::ffi::OsString]) {
    let terminal = "/usr/lib/gurim-desktop/comandos/terminal";
    let gurim = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default()
        .split(':').any(|nome| nome == "Gurim");
    let r = if gurim && std::path::Path::new(terminal).is_file() {
        let mut c = std::process::Command::new(terminal);
        if !prog.is_empty() { c.arg("-e").args(prog); }
        lancar(c.current_dir(p))
    } else if let Some(k) = do_sistema("konsole") {
        let mut c = std::process::Command::new(k);
        c.arg("--workdir").arg(p);
        if !prog.is_empty() { c.arg("-e").args(prog); }
        lancar(c.current_dir(p))
    } else if let Some(t) = do_sistema("xdg-terminal-exec").or_else(|| do_sistema("x-terminal-emulator")) {
        let mut c = std::process::Command::new(&t);
        if !prog.is_empty() {
            if t.ends_with("x-terminal-emulator") { c.arg("-e"); }
            c.args(prog);
        }
        lancar(c.current_dir(p))
    } else {
        return dialogos::aviso("Terminal não encontrado", "Instale um emulador de terminal para usar esta opção.");
    };
    if let Err(e) = r {
        dialogos::aviso("O terminal não abriu", &e.to_string());
    }
}
pub fn terminal(p: &std::path::Path) {
    no_terminal(p, &[]);
}

/// Etiquetas no mesmo formato do Dolphin (user.xdg.tags).
pub const ETIQUETAS: [(&str, &str); 3] = [("Escolhidas", "#4a98f0"), ("Prontas", "#3fbf86"), ("Revisar", "#f0605f")];

pub fn cor_da_etiqueta(n: &str) -> &'static str {
    ETIQUETAS.iter().find(|e| e.0 == n).map_or("#8b93a5", |e| e.1)
}

pub fn etiquetas(a: &Arq) -> Vec<String> {
    a.info.attribute_string("xattr::xdg.tags").map(|s| s.split(',').filter(|t| !t.is_empty()).map(str::to_string).collect()).unwrap_or_default()
}

pub fn etiquetar(a: &[Arq], nome: &str) {
    let por = !a.iter().all(|a| etiquetas(a).iter().any(|t| t == nome));
    let v: Vec<(PathBuf, Vec<String>)> = a.iter().filter_map(|x| {
        let mut v: Vec<String> = etiquetas(x).iter().map(|t| t.to_string()).filter(|t| t != nome).collect();
        if por {
            v.push(nome.to_string());
        }
        Some((x.caminho()?, v))
    }).collect();
    glib::spawn_future_local(async move {
        let r = gio::spawn_blocking(move || v.iter().try_for_each(|(p, v)| {
            if v.is_empty() { rustix::fs::removexattr(p, "user.xdg.tags") } else { rustix::fs::setxattr(p, "user.xdg.tags", v.join(",").as_bytes(), rustix::fs::XattrFlags::empty()) }
        })).await;
        if let Ok(Err(e)) = r {
            dialogos::aviso("Este disco não guarda etiquetas", &crate::motor::explicar(e));
        }
        super::remontar();
    });
}
