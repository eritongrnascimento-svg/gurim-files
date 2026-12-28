//! Ajudante que roda como administrador, chamado pelo `pkexec`: `por` recebe a foto pela entrada padrão, `voltar` devolve
//! o fundo original. Não recebe caminho nenhum: o tema vem da configuração do SDDM e a foto vai sempre para o mesmo lugar.
#[path = "../login.rs"]
#[allow(dead_code)]
mod login;

use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

type R<T> = Result<T, String>;

fn e(o: &str) -> impl Fn(std::io::Error) -> String + '_ {
    move |x| format!("{o}: {x}")
}

/// Grava ao lado, manda para o disco e só então troca: numa queda de energia sobra o arquivo antigo ou o novo, inteiros.
fn gravar(p: &Path, b: &[u8]) -> R<()> {
    let pasta = p.parent().ok_or("caminho inválido")?;
    let novo = pasta.join(format!(".gurim-files-{}", std::process::id()));
    let _ = std::fs::remove_file(&novo);
    let r = (|| {
        let mut f = OpenOptions::new().write(true).create_new(true).mode(0o644).open(&novo)?;
        f.set_permissions(std::fs::Permissions::from_mode(0o644))?;
        f.write_all(b)?;
        f.sync_all()?;
        std::fs::rename(&novo, p)?;
        File::open(pasta)?.sync_all()
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&novo);
    }
    r.map_err(e("não consegui gravar"))
}

/// Só mexe numa pasta que pertence ao administrador e em que ninguém mais grava.
fn segura(p: &Path) -> R<()> {
    let m = std::fs::symlink_metadata(p).map_err(e("pasta"))?;
    if m.is_dir() && m.uid() == 0 && m.mode() & 0o022 == 0 { Ok(()) } else { Err("a pasta do login não está protegida".into()) }
}

fn ler(p: &Path) -> R<String> {
    match std::fs::read_to_string(p) {
        Ok(t) => Ok(t),
        Err(x) if x.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(x) => Err(format!("não consegui ler a configuração do login: {x}")),
    }
}

fn antes(tema: &Path) -> PathBuf {
    Path::new(login::PASTA).join(format!("antes-{}.conf", tema.file_name().unwrap_or_default().to_string_lossy()))
}

fn por(tema: &Path) -> R<()> {
    let mut b = vec![];
    std::io::stdin().lock().take(login::LIMITE + 1).read_to_end(&mut b).map_err(e("foto"))?;
    if b.len() as u64 > login::LIMITE || login::jpeg(&b).is_none() {
        return Err("a foto recebida não é válida".into());
    }
    match DirBuilder::new().mode(0o755).create(login::PASTA) {
        Err(x) if x.kind() != std::io::ErrorKind::AlreadyExists => return Err(format!("não consegui criar a pasta: {x}")),
        _ => segura(Path::new(login::PASTA))?,
    }
    let conf = tema.join("theme.conf.user");
    let t = ler(&conf)?;
    if !login::trocado(tema) {
        gravar(&antes(tema), t.as_bytes())?;
    }
    gravar(Path::new(login::FOTO), &b)?;
    gravar(&conf, login::mudar(&t, &[("background", Some(login::FOTO)), ("type", Some("image"))]).as_bytes())
}

fn voltar(tema: &Path) -> R<()> {
    if !login::trocado(tema) {
        return Ok(());
    }
    let (conf, a) = (tema.join("theme.conf.user"), antes(tema));
    let velho = ler(&a)?;
    let (f, t) = (login::valor(&velho, "General", "background"), login::valor(&velho, "General", "type"));
    gravar(&conf, login::mudar(&ler(&conf)?, &[("background", f.as_deref()), ("type", t.as_deref())]).as_bytes())?;
    let _ = std::fs::remove_file(a);
    let _ = std::fs::remove_file(login::FOTO);
    Ok(())
}

fn main() -> std::process::ExitCode {
    let a: Vec<_> = std::env::args().skip(1).collect();
    let r = (|| {
        if std::fs::metadata("/proc/self").map_err(e("sistema"))?.uid() != 0 {
            return Err("precisa da permissão de administrador".to_string());
        }
        let tema = login::tema().ok_or("a tela de login deste computador não aceita trocar o fundo por aqui")?;
        segura(&tema)?;
        match a.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            ["por"] => por(&tema),
            ["voltar"] => voltar(&tema),
            _ => Err("uso: gurim-files-login por|voltar".into()),
        }
    })();
    match r {
        Ok(()) => 0.into(),
        Err(m) => {
            eprintln!("{m}");
            1.into()
        }
    }
}
