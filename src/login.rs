//! Fundo da tela de login (SDDM). A janela só lê daqui; quem grava é o `gurim-files-login`, com a senha de administrador.
use std::path::{Path, PathBuf};

/// Fica dentro de uma pasta que o Gurim Update leva para a versão nova do sistema.
pub const PASTA: &str = "/var/lib/gurim/files-login";
pub const FOTO: &str = "/var/lib/gurim/files-login/login.jpg";
/// Lugar usado até a beta 7.
pub const ANTIGA: &str = "/var/lib/gurim-files";
pub const FOTO_ANTIGA: &str = "/var/lib/gurim-files/login.jpg";
pub const LIMITE: u64 = 40 << 20;

/// Valor de uma chave de um arquivo .conf do SDDM. Vale a última vez que ela aparece.
pub fn valor(t: &str, grupo: &str, chave: &str) -> Option<String> {
    let (mut g, mut r) = (String::new(), None);
    for l in t.lines().map(str::trim) {
        if let Some(n) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            g = n.into();
        } else if g == grupo && !l.starts_with(['#', ';']) {
            if let Some((_, v)) = l.split_once('=').filter(|(k, _)| k.trim() == chave) {
                r = Some(v.trim().trim_matches('"').to_string());
            }
        }
    }
    r
}

/// Muda (ou tira, com `None`) chaves do grupo General e mantém o resto do arquivo como está.
pub fn mudar(t: &str, novas: &[(&str, Option<&str>)]) -> String {
    let (mut r, mut g, mut feito) = (Vec::<String>::new(), String::new(), false);
    let por = |r: &mut Vec<String>| novas.iter().filter_map(|(k, v)| v.map(|v| format!("{k}={v}"))).for_each(|l| r.push(l));
    for l in t.lines() {
        let s = l.trim();
        if let Some(n) = s.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            g = n.into();
            r.push(l.into());
            if g == "General" && !feito {
                por(&mut r);
                feito = true;
            }
        } else if g != "General" || !s.split_once('=').is_some_and(|(k, _)| novas.iter().any(|(n, _)| *n == k.trim())) {
            r.push(l.into());
        }
    }
    if !feito && novas.iter().any(|(_, v)| v.is_some()) {
        r.push("[General]".into());
        por(&mut r);
    }
    r.iter().map(|l| format!("{l}\n")).collect()
}

/// Pasta do tema de login em uso, lida na mesma ordem do SDDM. `None` se o login não for dele ou o tema não usar foto.
pub fn tema() -> Option<PathBuf> {
    tema_em(Path::new("/"))
}
pub fn tema_em(raiz: &Path) -> Option<PathBuf> {
    let gestor = std::fs::read_link(raiz.join("etc/systemd/system/display-manager.service")).ok()?;
    if gestor.file_name()? != "sddm.service" {
        return None;
    }
    let mut arqs = vec![];
    for d in ["usr/lib/sddm/sddm.conf.d", "etc/sddm.conf.d"] {
        let mut v: Vec<_> = std::fs::read_dir(raiz.join(d)).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "conf")).collect();
        v.sort();
        arqs.extend(v);
    }
    arqs.push(raiz.join("etc/sddm.conf"));
    let (mut nome, mut pasta) = (String::new(), "/usr/share/sddm/themes".to_string());
    for t in arqs.iter().filter_map(|p| std::fs::read_to_string(p).ok()) {
        if let Some(v) = valor(&t, "Theme", "Current") { nome = v }
        if let Some(v) = valor(&t, "Theme", "ThemeDir").filter(|v| v.starts_with('/')) { pasta = v }
    }
    if nome.is_empty() || nome.starts_with('.') || nome.contains('/') {
        return None;
    }
    let p = std::fs::canonicalize(raiz.join(pasta.trim_start_matches('/')).join(nome)).ok()?;
    valor(&std::fs::read_to_string(p.join("theme.conf")).ok()?, "General", "background")?;
    Some(p)
}

/// O login está com uma foto posta por aqui?
pub fn trocado(tema: &Path) -> bool {
    std::fs::read_to_string(tema.join("theme.conf.user")).is_ok_and(|t| valor(&t, "General", "background").is_some_and(|v| v == FOTO || v == FOTO_ANTIGA))
}

/// Percorre os blocos de um JPEG até a imagem e devolve o tamanho. Não decodifica nada.
pub fn jpeg(b: &[u8]) -> Option<(u32, u32)> {
    if !b.starts_with(&[0xff, 0xd8, 0xff]) || !b.ends_with(&[0xff, 0xd9]) {
        return None;
    }
    let (mut i, mut r) = (2, None);
    loop {
        let c = b.get(i..i + 4)?;
        if c[0] != 0xff {
            return None;
        }
        let n = u16::from_be_bytes([c[2], c[3]]) as usize;
        match c[1] {
            0xc0..=0xc2 => {
                let s = b.get(i + 4..i + 9)?;
                let (a, l) = (u16::from_be_bytes([s[1], s[2]]) as u32, u16::from_be_bytes([s[3], s[4]]) as u32);
                if s[0] != 8 || !(16..=8192).contains(&a) || !(16..=8192).contains(&l) {
                    return None;
                }
                r = Some((l, a));
            }
            0xda => return r,
            0xc4 | 0xdb | 0xdd | 0xe0..=0xef | 0xfe => {}
            _ => return None,
        }
        if n < 2 {
            return None;
        }
        i += 2 + n;
    }
}
