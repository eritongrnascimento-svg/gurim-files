//! Ajudante que roda como administrador, chamado pelo `pkexec`: `por` recebe a foto pela entrada padrão, `voltar` devolve
//! o fundo original e `cuidar`, no início do sistema, repõe a foto depois de uma troca de versão. Não recebe caminho nenhum: o tema vem da configuração do SDDM e a foto vai sempre para o mesmo lugar.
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

/// Que sistema é este. Só muda numa troca de versão.
fn versao() -> String {
    let t = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let v = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).unwrap_or_default().trim_matches('"').to_string();
    format!("{} {}\n", v("VERSION="), v("BUILD_ID="))
}
fn arq_versao() -> PathBuf {
    Path::new(login::PASTA).join("versao")
}

fn preparar() -> R<()> {
    for p in [Path::new(login::PASTA).parent().unwrap_or(Path::new("/")), Path::new(login::PASTA)] {
        match DirBuilder::new().mode(0o755).create(p) {
            Err(x) if x.kind() != std::io::ErrorKind::AlreadyExists => return Err(format!("não consegui criar a pasta: {x}")),
            _ => segura(p)?,
        }
    }
    Ok(())
}

/// Traz a foto e a cópia do fundo original do lugar usado até a beta 7.
fn mudar_de_casa(tema: &Path) -> R<()> {
    let velha = Path::new(login::ANTIGA);
    if !velha.is_dir() {
        return Ok(());
    }
    segura(velha)?;
    preparar()?;
    let nome = antes(tema).file_name().unwrap_or_default().to_owned();
    let conf = tema.join("theme.conf.user");
    let t = ler(&conf)?;
    if login::valor(&t, "General", "background").as_deref() == Some(login::FOTO_ANTIGA) {
        let b = std::fs::read(login::FOTO_ANTIGA).map_err(e("foto"))?;
        gravar(Path::new(login::FOTO), &b)?;
        gravar(&antes(tema), ler(&velha.join(&nome))?.as_bytes())?;
        gravar(&arq_versao(), versao().as_bytes())?;
        gravar(&conf, login::mudar(&t, &[("background", Some(login::FOTO)), ("type", Some("image"))]).as_bytes())?;
    }
    let _ = std::fs::remove_file(login::FOTO_ANTIGA);
    let _ = std::fs::remove_file(velha.join(nome));
    let _ = std::fs::remove_dir(velha);
    Ok(())
}

fn cuidar(tema: &Path) -> R<()> {
    mudar_de_casa(tema)?;
    if !Path::new(login::FOTO).is_file() {
        return Ok(());
    }
    preparar()?;
    let (guardada, agora) = (ler(&arq_versao())?, versao());
    if !login::trocado(tema) {
        // Na mesma versão, foi a pessoa que escolheu outro fundo: a escolha dela fica.
        if guardada.is_empty() || guardada == agora {
            return if guardada.is_empty() { Ok(()) } else { gravar(&arq_versao(), b"") };
        }
        let conf = tema.join("theme.conf.user");
        let t = ler(&conf)?;
        gravar(&antes(tema), t.as_bytes())?;
        gravar(&conf, login::mudar(&t, &[("background", Some(login::FOTO)), ("type", Some("image"))]).as_bytes())?;
    }
    if guardada != agora { gravar(&arq_versao(), agora.as_bytes()) } else { Ok(()) }
}

fn por(tema: &Path) -> R<()> {
    let mut b = vec![];
    std::io::stdin().lock().take(login::LIMITE + 1).read_to_end(&mut b).map_err(e("foto"))?;
    if b.len() as u64 > login::LIMITE || login::jpeg(&b).is_none() {
        return Err("a foto recebida não é válida".into());
    }
    preparar()?;
    mudar_de_casa(tema)?;
    let conf = tema.join("theme.conf.user");
    let t = ler(&conf)?;
    if !login::trocado(tema) {
        gravar(&antes(tema), t.as_bytes())?;
    }
    gravar(Path::new(login::FOTO), &b)?;
    gravar(&arq_versao(), versao().as_bytes())?;
    gravar(&conf, login::mudar(&t, &[("background", Some(login::FOTO)), ("type", Some("image"))]).as_bytes())
}

fn voltar(tema: &Path) -> R<()> {
    if !login::trocado(tema) {
        return Ok(());
    }
    mudar_de_casa(tema)?;
    let (conf, a) = (tema.join("theme.conf.user"), antes(tema));
    let velho = ler(&a)?;
    let (f, t) = (login::valor(&velho, "General", "background"), login::valor(&velho, "General", "type"));
    gravar(&conf, login::mudar(&ler(&conf)?, &[("background", f.as_deref()), ("type", t.as_deref())]).as_bytes())?;
    let _ = std::fs::remove_file(a);
    let _ = std::fs::remove_file(login::FOTO);
    let _ = std::fs::remove_file(arq_versao());
    Ok(())
}

fn main() -> std::process::ExitCode {
    let a: Vec<_> = std::env::args().skip(1).collect();
    let r = (|| {
        if std::fs::metadata("/proc/self").map_err(e("sistema"))?.uid() != 0 {
            return Err("precisa da permissão de administrador".to_string());
        }
        if a == ["cuidar"] && login::tema().is_none() {
            return Ok(());
        }
        let tema = login::tema().ok_or("a tela de login deste computador não aceita trocar o fundo por aqui")?;
        segura(&tema)?;
        match a.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            ["por"] => por(&tema),
            ["voltar"] => voltar(&tema),
            ["cuidar"] => cuidar(&tema),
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
