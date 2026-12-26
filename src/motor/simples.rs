//! Operações de um passo só: criar, renomear e apagar para sempre.
use super::executar::{abrir_pai, abrir_pasta, firmar, fragil, gravar_pasta, nomes};
use super::{explicar, Controle, Falha, PREFIXO};
use rustix::fs::{AtFlags, FileType, Mode, OFlags, RenameFlags, StatxAttributes, StatxFlags};
use rustix::io::Errno;
use std::ffi::OsStr;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

pub fn nome_valido(n: &OsStr) -> Result<(), String> {
    let b = n.as_bytes();
    if b.is_empty() {
        return Err("Escreva um nome.".into());
    }
    if b == b"." || b == b".." || b.contains(&b'/') || b.contains(&0) {
        return Err("Esse nome não pode ser usado. A barra (/) não é aceita.".into());
    }
    if b.len() > 255 {
        return Err("O nome é longo demais.".into());
    }
    if b.starts_with(PREFIXO.as_bytes()) {
        return Err("Esse começo de nome é reservado para cópias em andamento.".into());
    }
    Ok(())
}

fn texto(f: Falha) -> String {
    match f {
        Falha::Cancelado => "Cancelado.".into(),
        Falha::Item(t) | Falha::Geral(t) => t,
    }
}

/// Troca o nome dentro da mesma pasta. Nunca passa por cima de outro arquivo.
pub fn renomear(de: &Path, para: &OsStr) -> Result<PathBuf, String> {
    nome_valido(para)?;
    let (d, n) = abrir_pai(de).map_err(texto)?;
    if n == para {
        return Ok(de.to_owned());
    }
    sem_substituir(&d, &n, &d, para).map_err(explicar)?;
    if fragil(&d) {
        firmar(&d).map_err(texto)?;
    }
    gravar_pasta(&d).map_err(texto)?;
    Ok(de.with_file_name(para))
}

/// Troca de nome que falha se o destino já existe, inclusive em discos que não conhecem essa opção.
pub(super) fn sem_substituir(d1: &OwnedFd, n1: &OsStr, d2: &OwnedFd, n2: &OsStr) -> Result<(), Errno> {
    match rustix::fs::renameat_with(d1, n1, d2, n2, RenameFlags::NOREPLACE) {
        Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
            // Primeiro por ligação, que também recusa um nome ocupado; sem isso, olhar antes de trocar.
            match rustix::fs::linkat(d1, n1, d2, n2, AtFlags::empty()) {
                Ok(()) => return rustix::fs::unlinkat(d1, n1, AtFlags::empty()),
                Err(Errno::EXIST) => return Err(Errno::EXIST),
                Err(_) => {}
            }
            match rustix::fs::statat(d2, n2, AtFlags::SYMLINK_NOFOLLOW) {
                Err(Errno::NOENT) => rustix::fs::renameat(d1, n1, d2, n2),
                Ok(_) => Err(Errno::EXIST),
                Err(e) => Err(e),
            }
        }
        r => r,
    }
}

pub fn criar_pasta(pai: &Path, nome: &OsStr) -> Result<PathBuf, String> {
    nome_valido(nome)?;
    let d = abrir_pasta(rustix::fs::CWD, pai.as_os_str(), true).map_err(explicar)?;
    rustix::fs::mkdirat(&d, nome, Mode::from_raw_mode(0o777)).map_err(explicar)?;
    gravar_pasta(&d).map_err(texto)?;
    Ok(pai.join(nome))
}

pub fn criar_arquivo(pai: &Path, nome: &OsStr) -> Result<PathBuf, String> {
    nome_valido(nome)?;
    let d = abrir_pasta(rustix::fs::CWD, pai.as_os_str(), true).map_err(explicar)?;
    let m = OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let f = rustix::fs::openat(&d, nome, m, Mode::from_raw_mode(0o666)).map_err(explicar)?;
    rustix::fs::fsync(&f).map_err(explicar)?;
    gravar_pasta(&d).map_err(texto)?;
    Ok(pai.join(nome))
}

/// Apaga para sempre, sem seguir atalhos e sem entrar em outro disco montado dentro da pasta.
pub fn apagar(itens: &[PathBuf], ctl: &Controle, mut andou: impl FnMut(u64)) -> (u64, Vec<(PathBuf, String)>) {
    let (mut n, mut erros) = (0, Vec::new());
    for p in itens {
        let r = abrir_pai(p).and_then(|(d, nome)| apagar_um(&d, &nome, p, ctl, &mut n, &mut andou, &mut erros));
        match r {
            Err(Falha::Cancelado) => break,
            Err(e) => erros.push((p.clone(), texto(e))),
            Ok(()) => {}
        }
    }
    (n, erros)
}

fn apagar_um(d: &OwnedFd, nome: &OsStr, cam: &Path, ctl: &Controle, n: &mut u64, andou: &mut impl FnMut(u64),
             erros: &mut Vec<(PathBuf, String)>) -> Result<(), Falha> {
    ctl.passar()?;
    let st = rustix::fs::statat(d, nome, AtFlags::SYMLINK_NOFOLLOW)?;
    if FileType::from_raw_mode(st.st_mode) != FileType::Directory {
        rustix::fs::unlinkat(d, nome, AtFlags::empty())?;
    } else {
        let x = rustix::fs::statx(d, nome, AtFlags::SYMLINK_NOFOLLOW, StatxFlags::BASIC_STATS)?;
        if x.stx_attributes.contains(StatxAttributes::MOUNT_ROOT) {
            return Err(Falha::Item("É um disco conectado. Desconecte antes de apagar a pasta.".into()));
        }
        let f = abrir_pasta(d, nome, false)?;
        let antes = erros.len();
        for e in nomes(&f)? {
            let c = cam.join(&e);
            match apagar_um(&f, &e, &c, ctl, n, andou, erros) {
                Err(Falha::Cancelado) => return Err(Falha::Cancelado),
                Err(x) => erros.push((c, texto(x))),
                Ok(()) => {}
            }
        }
        if erros.len() > antes {
            return Ok(());
        }
        rustix::fs::unlinkat(d, nome, AtFlags::REMOVEDIR)?;
    }
    *n += 1;
    andou(*n);
    Ok(())
}
