//! Ações que o Gurim já instala para o botão direito (converter, extrair, compactar…). São arquivos .desktop do
//! sistema, em /usr/share/kio/servicemenus. Os da pasta pessoal ficam de fora: qualquer programa poderia plantar um.
use super::comum::Arq;
use super::dialogos;
use super::menu::{icone, Menu};
use gtk::{gio, glib};
use gtk::prelude::*;

const PASTA: &str = "/usr/share/kio/servicemenus";

struct Servico {
    grupo: String,
    icone: String,
    gurim: bool,
    topo: bool,
    acoes: Vec<(String, String, String)>,
}

fn serve(tipos: &str, a: &Arq) -> bool {
    let m = a.mime();
    tipos.split(';').filter(|t| !t.is_empty()).any(|t| match t {
        "all/all" => true,
        "all/allfiles" => !a.pasta(),
        t if t.ends_with("/*") => m.starts_with(&t[..t.len() - 1]),
        t => m == t || gio::content_type_is_a(&m, t),
    })
}

fn ler(a: &[Arq]) -> Vec<Servico> {
    let mut v = vec![];
    let mut arqs: Vec<_> = std::fs::read_dir(PASTA).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "desktop")).collect();
    arqs.sort();
    for p in arqs {
        let k = glib::KeyFile::new();
        if k.load_from_file(&p, glib::KeyFileFlags::NONE).is_err() {
            continue;
        }
        let g = "Desktop Entry";
        let s = |g: &str, c: &str| k.string(g, c).map(|s| s.to_string()).unwrap_or_default();
        // Só o primeiro idioma: sem tradução vale o texto de origem, e não o inglês que vem no fim da lista do sistema.
        let idioma = glib::language_names().first().map(|s| s.to_string());
        let l = |g: &str, c: &str| k.locale_string(g, c, idioma.as_deref()).map(|s| s.to_string()).unwrap_or_default();
        if !a.iter().all(|a| serve(&s(g, "MimeType"), a)) {
            continue;
        }
        if s(g, "X-KDE-RequiredNumberOfUrls").split([',', ';']).filter_map(|n| n.trim().parse::<usize>().ok()).next().is_some_and(|n| n != a.len()) {
            continue;
        }
        let acoes: Vec<_> = s(g, "Actions").split(';').filter(|x| !x.is_empty() && *x != "_SEPARATOR_").filter_map(|x| {
            let sec = format!("Desktop Action {x}");
            let (n, e) = (l(&sec, "Name"), s(&sec, "Exec"));
            (!n.is_empty() && !e.is_empty()).then(|| (n, s(&sec, "Icon"), e))
        }).collect();
        if !acoes.is_empty() {
            let nome = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            v.push(Servico { grupo: l(g, "X-KDE-Submenu"), icone: s(g, "Icon"), gurim: nome.starts_with("gurim-"), topo: s(g, "X-KDE-Priority") == "TopLevel", acoes });
        }
    }
    v
}

/// Monta a linha de comando sem passar por shell: nome de arquivo nunca vira comando.
fn comando(exec: &str, a: &[Arq]) -> Option<Vec<std::ffi::OsString>> {
    let mut v = vec![];
    for x in glib::shell_parse_argv(exec).ok()? {
        let caminhos = || a.iter().filter_map(|a| a.caminho()).map(|c| c.into_os_string());
        match x.to_str() {
            Some("%F" | "%f") => v.extend(caminhos().take(if x == "%f" { 1 } else { usize::MAX })),
            Some("%U" | "%u") => v.extend(a.iter().take(if x == "%u" { 1 } else { usize::MAX }).map(|a| a.file.uri().to_string().into())),
            Some(t) if t.contains('%') => {
                let c = caminhos().next()?.into_string().ok()?;
                v.push(t.replace("%f", &c).replace("%F", &c).replace("%u", &a[0].file.uri()).replace("%U", &a[0].file.uri()).replace("%%", "%").into())
            }
            _ => v.push(x),
        }
    }
    Some(v)
}

fn rodar(exec: &str, a: &[Arq]) {
    let Some(c) = comando(exec, a).filter(|c| !c.is_empty()) else { return };
    let r = std::process::Command::new(&c[0]).args(&c[1..]).stdin(std::process::Stdio::null()).spawn();
    match r {
        Ok(mut f) => drop(std::thread::spawn(move || f.wait())),
        Err(e) => dialogos::aviso("A ação não abriu", &e.to_string()),
    }
}

pub fn por_no_menu(m: &Menu, a: &[Arq]) {
    if a.iter().any(|a| a.caminho().is_none()) {
        return;
    }
    let mut v = ler(a);
    v.sort_by_key(|s| (!s.gurim, !s.topo));
    let por = |m: &Menu, s: Servico| {
        let itens = |m: &Menu, acoes: Vec<(String, String, String)>| {
            for (n, i, e) in acoes {
                let a = a.to_vec();
                m.com_imagem(icone(&i), &n, "", move || rodar(&e, &a));
            }
        };
        if s.grupo.is_empty() { itens(m, s.acoes) } else { m.sub(icone(&s.icone), &s.grupo, move |x| itens(x, s.acoes)) }
    };
    let (g, o): (Vec<_>, Vec<_>) = v.into_iter().partition(|s| s.gurim);
    if !g.is_empty() {
        m.rotulo("Gurim");
        g.into_iter().for_each(|s| por(m, s));
    }
    if !o.is_empty() {
        m.sub(icone("system-run"), "Outras ações", |x| o.into_iter().for_each(|s| por(x, s)));
    }
    m.risco();
}
