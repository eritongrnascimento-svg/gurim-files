//! “Mostrar na pasta” dos outros programas (org.freedesktop.FileManager1).
//!
//! Só repassa o pedido: para uma janela do Gurim Files, se ele for o gerenciador padrão, ou para o gerenciador que a
//! pessoa escolheu.
use gtk::{gio, glib, prelude::*};
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;

const NOME: &str = "org.freedesktop.FileManager1";
const CAMINHO: &str = "/org/freedesktop/FileManager1";
const XML: &str = r#"<node><interface name="org.freedesktop.FileManager1">
<method name="ShowFolders"><arg type="as" name="URIs" direction="in"/><arg type="s" name="StartupId" direction="in"/></method>
<method name="ShowItems"><arg type="as" name="URIs" direction="in"/><arg type="s" name="StartupId" direction="in"/></method>
<method name="ShowItemProperties"><arg type="as" name="URIs" direction="in"/><arg type="s" name="StartupId" direction="in"/></method>
</interface></node>"#;

/// O pedido vem de qualquer programa: só endereços de arquivo, sem nada que pareça uma opção.
fn limpos(v: Vec<String>) -> Vec<String> {
    v.into_iter().filter(|u| u.len() < 8192 && ["file:///", "trash:///"].iter().any(|x| u.starts_with(x)) && !u.chars().any(char::is_control)).take(12).collect()
}

fn comando(programa: &std::path::Path, metodo: &str, u: &[String]) -> Option<Command> {
    let padrao = gio::AppInfo::default_for_type("inode/directory", false);
    let id = padrao.as_ref().and_then(|a| a.id()).unwrap_or_default();
    if id != format!("{}.desktop", crate::janela::ID) {
        let dolphin = PathBuf::from("/usr/bin/dolphin");
        if id == "org.kde.dolphin.desktop" && dolphin.is_file() {
            let mut c = Command::new(dolphin);
            c.arg(if metodo == "ShowFolders" { "--new-window" } else { "--select" }).args(u);
            return Some(c);
        }
        if let Some(a) = padrao {
            // Os outros gerenciadores abrem ao menos a pasta certa.
            let mut f: Vec<gio::File> = vec![];
            for x in u.iter().map(|u| gio::File::for_uri(u)).filter_map(|x| if metodo == "ShowFolders" { Some(x) } else { x.parent() }) {
                if !f.iter().any(|y| y.equal(&x)) { f.push(x) }
            }
            if a.launch(&f, gio::AppLaunchContext::NONE).is_ok() {
                return None;
            }
        }
    }
    let mut c = Command::new(programa);
    c.arg(match metodo { "ShowFolders" => "--pastas", "ShowItems" => "--mostrar", _ => "--propriedades" }).args(u.iter().map(OsString::from));
    Some(c)
}

pub fn servir() -> glib::ExitCode {
    let Ok(programa) = std::env::current_exe() else { return glib::ExitCode::FAILURE };
    let laco = glib::MainLoop::new(None, false);
    let con = match gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
        Ok(c) => c,
        Err(e) => { eprintln!("gurim-files: {}", e.message()); return glib::ExitCode::FAILURE }
    };
    let no = gio::DBusNodeInfo::for_xml(XML).expect("xml");
    let iface = no.lookup_interface(NOME).expect("interface");
    let ok = con.register_object(CAMINHO, &iface).method_call(move |_, _, _, _, metodo, v, inv| {
        let (u, vez): (Vec<String>, String) = v.get().unwrap_or_default();
        let u = limpos(u);
        if !u.is_empty() {
            if let Some(mut c) = comando(&programa, metodo, &u) {
                if !vez.is_empty() && vez.len() < 512 && !vez.contains('\0') {
                    c.env("XDG_ACTIVATION_TOKEN", &vez).env("DESKTOP_STARTUP_ID", &vez);
                }
                match c.stdin(std::process::Stdio::null()).spawn() {
                    Ok(mut f) => { std::thread::spawn(move || f.wait()); }
                    Err(e) => eprintln!("gurim-files: {e}"),
                }
            }
        }
        inv.return_value(None);
    }).build();
    if let Err(e) = ok {
        eprintln!("gurim-files: {}", e.message());
        return glib::ExitCode::FAILURE;
    }
    let l = laco.clone();
    let dono = gio::bus_own_name_on_connection(&con, NOME, gio::BusNameOwnerFlags::NONE, |_, _| {}, move |_, _| l.quit());
    laco.run();
    gio::bus_unown_name(dono);
    glib::ExitCode::SUCCESS
}

#[cfg(test)]
mod testes {
    #[test]
    fn enderecos() {
        let v = ["file:///a b", "--ajuda", "/etc", "smb://x/y", "admin:///etc", "file:///a\nb", "trash:///x"].map(String::from).to_vec();
        assert_eq!(super::limpos(v), ["file:///a b", "trash:///x"]);
        assert_eq!(super::limpos(vec!["file:///x".into(); 50]).len(), 12);
    }
}
