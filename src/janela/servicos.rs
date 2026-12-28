//! Ações que o Gurim já instala para o botão direito (converter, extrair, compactar…). São arquivos .desktop do
//! sistema, em /usr/share/kio/servicemenus. Os da pasta pessoal ficam de fora: qualquer programa poderia plantar um.
use super::comum::{do_sistema, lancar, Arq};
use super::config::cfg;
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
    /// Mexe no conteúdo (converter, editar, borda): vai para o submenu Ações.
    muda: bool,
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
        if cfg(|c| !c.menu_fora.is_empty() && c.menu_fora.iter().any(|n| p.file_name().is_some_and(|x| x == n.as_str()))) {
            continue;
        }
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
            v.push(Servico { grupo: l(g, "X-KDE-Submenu"), icone: s(g, "Icon"), gurim: nome.starts_with("gurim-"), muda: ["gurim-imagens", "gurim-videos", "gurim-audio"].iter().any(|x| nome.starts_with(x)), topo: s(g, "X-KDE-Priority") == "TopLevel", acoes });
        }
    }
    v
}

/// Monta a linha de comando sem passar por shell: nome de arquivo nunca vira comando.
fn comando(exec: &str, a: &[Arq]) -> Option<Vec<std::ffi::OsString>> {
    let mut v = vec![];
    let partes = glib::shell_parse_argv(exec).ok()?;
    let interprete = partes.windows(2).any(|p| {
        let n = std::path::Path::new(&p[0]).file_name().unwrap_or_default().to_string_lossy().into_owned();
        (["sh", "bash", "dash", "zsh", "ksh", "fish", "perl", "ruby", "lua", "php", "awk", "gawk", "osascript", "node"].contains(&n.as_str()) || n.starts_with("python")) && p[1].to_string_lossy().starts_with('-')
    }) || partes.iter().any(|x| x == "-c" || x == "eval");
    let mut antes = String::new();
    for x in partes {
        // Logo depois de “-c” ou “-e”, o interpretador lê o texto como programa: o nome do arquivo não pode cair ali.
        let veio = std::mem::replace(&mut antes, x.to_string_lossy().into_owned());
        if interprete && antes.starts_with('%') && veio.starts_with('-') && !veio.starts_with("--") {
            return None;
        }
        let caminhos = || a.iter().filter_map(|a| a.caminho()).map(|c| c.into_os_string());
        match x.to_str() {
            Some("%F" | "%f") => v.extend(caminhos().take(if x == "%f" { 1 } else { usize::MAX })),
            Some("%U" | "%u") => v.extend(a.iter().take(if x == "%u" { 1 } else { usize::MAX }).map(|a| a.file.uri().to_string().into())),
            Some(t) if t.contains('%') => {
                // Nome de arquivo dentro de um texto que vira código: um nome como `$(comando)` rodaria. Recusado.
                if interprete || t.contains(['$', '`', ';', '|', '&']) {
                    return None;
                }
                let c = caminhos().next()?.into_string().ok()?;
                v.push(t.replace("%f", &c).replace("%F", &c).replace("%u", &a[0].file.uri()).replace("%U", &a[0].file.uri()).replace("%%", "%").into())
            }
            _ => v.push(x),
        }
    }
    Some(v)
}

fn rodar(exec: &str, a: &[Arq]) {
    let Some(c) = comando(exec, a).filter(|c| !c.is_empty()) else {
        return dialogos::aviso("Ação recusada", "Esta ação junta o nome do arquivo a um comando, e um nome malicioso poderia rodar programas. Por segurança, ela não abre aqui.");
    };
    // Nome sem caminho: só vale o programa do sistema, nunca um de mesmo nome na pasta pessoal.
    let prog = std::path::Path::new(&c[0]);
    let prog = if prog.is_absolute() { Some(prog.to_owned()) } else { do_sistema(&c[0].to_string_lossy()) };
    let Some(prog) = prog else { return dialogos::aviso("A ação não abriu", &format!("O programa “{}” não está instalado.", c[0].to_string_lossy())) };
    if let Err(e) = lancar(std::process::Command::new(prog).args(&c[1..])) {
        dialogos::aviso("A ação não abriu", &e.to_string());
    }
}

/// Todos os menus de serviço instalados: arquivo e nome para mostrar nas Configurações.
pub fn todos() -> Vec<(String, String)> {
    let idioma = glib::language_names().first().map(|s| s.to_string());
    let mut v: Vec<_> = std::fs::read_dir(PASTA).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "desktop")).filter_map(|e| {
        let k = glib::KeyFile::new();
        k.load_from_file(e.path(), glib::KeyFileFlags::NONE).ok()?;
        let l = |g: &str, c: &str| k.locale_string(g, c, idioma.as_deref()).ok().map(|s| s.to_string()).filter(|s| !s.is_empty());
        let acoes: Vec<_> = k.string("Desktop Entry", "Actions").ok()?.split(';').filter(|x| !x.is_empty()).filter_map(|x| l(&format!("Desktop Action {x}"), "Name")).collect();
        let n = l("Desktop Entry", "X-KDE-Submenu").or_else(|| acoes.first().cloned())?;
        Some((e.file_name().to_string_lossy().into_owned(), n))
    }).collect();
    v.sort_by_key(|x| x.1.to_lowercase());
    v
}

/// Ações que ficam para o submenu Ações, com os arquivos escolhidos.
#[derive(Default)]
pub struct Resto(Vec<Servico>, Vec<Arq>);

fn por(m: &Menu, s: Servico, a: &[Arq]) {
    let itens = |m: &Menu, acoes: Vec<(String, String, String)>| {
        for (n, i, e) in acoes {
            let a = a.to_vec();
            m.com_imagem(icone(&i), &n, "", move || rodar(&e, &a));
        }
    };
    if s.grupo.is_empty() { itens(m, s.acoes) } else { m.sub(icone(&s.icone), &s.grupo, move |x| itens(x, s.acoes)) }
}

/// Põe no menu o que leva o arquivo a outro lugar (celular, pendrive, compactar, extrair) e devolve o resto.
pub fn por_no_menu(m: &Menu, a: &[Arq]) -> Resto {
    if a.iter().any(|a| a.caminho().is_none()) {
        return Resto::default();
    }
    let mut v = ler(a);
    v.sort_by_key(|s| (!s.gurim, !s.topo));
    let (g, o): (Vec<_>, Vec<_>) = v.into_iter().partition(|s| s.gurim && !s.muda);
    if !g.is_empty() {
        m.rotulo("Gurim");
        g.into_iter().for_each(|s| por(m, s, a));
    }
    m.risco();
    Resto(o, a.to_vec())
}

/// Converter, editar e borda; as ações de outros programas vão num grupo só.
pub fn nas_acoes(m: &Menu, Resto(v, a): Resto) {
    let (g, o): (Vec<_>, Vec<_>) = v.into_iter().partition(|s| s.gurim);
    g.into_iter().for_each(|s| por(m, s, &a));
    if !o.is_empty() {
        m.sub(icone("system-run"), "De outros programas", |x| o.into_iter().for_each(|s| por(x, s, &a)));
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nome_nunca_vira_comando() {
        let d = std::env::temp_dir().join(format!("gurim-files-serv-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("$(touch PWNED);`id`.txt");
        std::fs::write(&f, "x").unwrap();
        let a = [Arq::ler(&gio::File::for_path(&f)).unwrap()];
        for x in ["sh -c 'cat %f'", "bash -c \"echo %F\"", "/bin/sh -ec 'ls \"%f\"'", "python3 -c 'print(\"%f\")'", "env X=1 perl -e '%f'", "konsole -e sh -c 'cd %f'", "x \"$(cat %f)\"", "sh -c %f", "bash -xc %F"] {
            assert!(comando(x, &a).is_none(), "aceitou {x}");
        }
        assert_eq!(comando("sh -c 'cat \"$1\"' x %f", &a).unwrap().last().unwrap(), f.as_os_str());
        assert_eq!(comando("prog --arq=%f", &a).unwrap()[1].to_str().unwrap(), format!("--arq={}", f.display()));
        std::fs::remove_dir_all(d).unwrap();
    }
}
