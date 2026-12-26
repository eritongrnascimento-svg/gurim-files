//! Copiar e mover. A ordem das etapas está descrita em `mod.rs`.
use super::diario::{Diario, Interrompida};
use super::simples::sem_substituir;
use super::*;
use rustix::fs::{AtFlags, FileType, Mode, OFlags, Stat, Timespec, Timestamps, CWD};
use rustix::io::Errno;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::rc::Rc;
use std::time::{Duration, Instant};

const BLOCO: usize = 1 << 20;
const LOTE_ITENS: usize = 64;
const LOTE_BYTES: u64 = 64 << 20;

pub(super) fn abrir_pasta(d: impl AsFd, n: &OsStr, seguir: bool) -> rustix::io::Result<OwnedFd> {
    let mut f = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    if !seguir {
        f |= OFlags::NOFOLLOW;
    }
    rustix::fs::openat(d, n, f, Mode::empty())
}

/// A pasta onde o item está (aberta) e o nome dele.
pub(super) fn abrir_pai(p: &Path) -> Result<(OwnedFd, OsString), Falha> {
    let (Some(pai), Some(nome)) = (p.parent(), p.file_name()) else {
        return Err(Falha::Item("Este item não pode ser alterado.".into()));
    };
    Ok((abrir_pasta(CWD, pai.as_os_str(), true)?, nome.to_owned()))
}

pub(super) fn nomes(d: &OwnedFd) -> Result<Vec<OsString>, Falha> {
    let mut v = Vec::new();
    for e in rustix::fs::Dir::read_from(d)? {
        let e = e?;
        let n = e.file_name().to_bytes();
        if n != b"." && n != b".." {
            v.push(OsString::from_vec(n.to_vec()));
        }
    }
    v.sort();
    Ok(v)
}

/// Discos sem diário próprio (FAT, exFAT) ou desconhecidos: neles, trocar um nome não é uma ação só. O FAT chega
/// a gravar o nome novo com tamanho zero e só depois o tamanho certo.
pub(super) fn fragil(d: &OwnedFd) -> bool {
    // ext2/3/4, btrfs, xfs, f2fs, tmpfs, zfs, bcachefs, overlay
    const FIRMES: [u32; 8] = [0xEF53, 0x9123_683E, 0x5846_5342, 0xF2F5_2010, 0x0102_1994, 0x2FC1_2FC1, 0xCA45_1A4E, 0x794C_7630];
    rustix::fs::fstatfs(d).map_or(true, |s| !FIRMES.contains(&(s.f_type as u32)))
}

/// Manda ao disco tudo o que falta gravar nele, inclusive o tamanho dos arquivos que acabaram de mudar de nome.
/// Quem chama confirma depois com `gravar_pasta`.
pub(super) fn firmar(d: &OwnedFd) -> Result<(), Falha> {
    match rustix::fs::syncfs(d) {
        Err(Errno::INVAL | Errno::OPNOTSUPP | Errno::NOSYS) | Ok(()) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Até este tamanho, mover dentro de um disco frágil copia, confere e só então apaga o original.
const MOVER_COPIANDO: u64 = 1 << 30;

/// Garante no disco os nomes desta pasta. Quem não aceita fsync em pasta recebe syncfs.
pub(super) fn gravar_pasta(d: &OwnedFd) -> Result<(), Falha> {
    match rustix::fs::fsync(d) {
        // NOENT: no NTFS, a pasta que acabou de ser movida já não existe mais com esse nome.
        Err(Errno::INVAL | Errno::OPNOTSUPP | Errno::NOSYS | Errno::BADF | Errno::NOENT | Errno::STALE) => match rustix::fs::syncfs(d) {
            Err(Errno::INVAL | Errno::OPNOTSUPP | Errno::NOSYS) | Ok(()) => Ok(()),
            Err(e) => Err(e.into()),
        },
        r => Ok(r?),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Marca {
    disco: u64,
    numero: u64,
    tamanho: i64,
    seg: i64,
    nano: u64,
}

impl From<&Stat> for Marca {
    fn from(s: &Stat) -> Self {
        Marca { disco: s.st_dev as _, numero: s.st_ino as _, tamanho: s.st_size as _, seg: s.st_mtime as _, nano: s.st_mtime_nsec as _ }
    }
}

fn olhar(d: &OwnedFd, n: &OsStr) -> Result<Option<Stat>, Falha> {
    match rustix::fs::statat(d, n, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(s) => Ok(Some(s)),
        Err(Errno::NOENT) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn tipo(s: &Stat) -> FileType {
    FileType::from_raw_mode(s.st_mode)
}

enum Destino {
    Livre(OsString),
    Trocar(OsString, Marca),
    Pular,
    /// Já está lá, com o mesmo conteúdo (só ao continuar uma operação interrompida).
    JaChegou(OsString),
}

/// Um arquivo já copiado para o temporário, à espera de conferência e do nome final.
struct Pendente {
    pai_o: Rc<OwnedFd>,
    nome_o: OsString,
    cam_o: PathBuf,
    marca_o: Marca,
    pai_d: Rc<OwnedFd>,
    destino: Destino,
    cam_d: PathBuf,
    temp: OsString,
    arq: Option<File>,
    impressao: Option<blake3::Hash>,
    raiz: bool,
}

struct Exec<'a> {
    ctl: &'a Controle,
    tela: &'a mut dyn Tela,
    diario: Diario,
    mover: bool,
    vai: Option<HashMap<PathBuf, PathBuf>>,
    /// Cópias que já estavam firmes antes da queda: data do original e impressão.
    firmes: HashMap<PathBuf, (i64, String)>,
    n: u64,
    lote: Vec<Pendente>,
    lote_bytes: u64,
    sujas: Vec<Rc<OwnedFd>>,
    /// Pastas criadas: permissões e datas são aplicadas no fim, depois do conteúdo.
    pastas: Vec<(Rc<OwnedFd>, Rc<OwnedFd>)>,
    /// Pastas de origem a remover num "mover", só se ficarem vazias.
    vazias: Vec<(Rc<OwnedFd>, OsString)>,
    todos: Option<Resposta>,
    rel: Relatorio,
    and: Andamento,
    ultimo: Instant,
    buf: Vec<u8>,
}

pub fn executar(p: &Pedido, ctl: &Controle, tela: &mut dyn Tela) -> Relatorio {
    match Diario::novo(p) {
        Ok(d) => correr(p, ctl, tela, d, None, HashMap::new()),
        Err(Falha::Cancelado) => Relatorio { cancelado: true, ..Default::default() },
        Err(Falha::Item(t) | Falha::Geral(t)) => Relatorio { erros: vec![(p.destino.clone(), t)], ..Default::default() },
    }
}

/// Continua uma operação interrompida: tira os temporários e refaz só o que falta.
pub fn retomar(i: Interrompida, ctl: &Controle, tela: &mut dyn Tela) -> Relatorio {
    i.limpar_sobras();
    let r = match i.diario() {
        Ok(d) => correr(&i.pedido, ctl, tela, d, Some(i.vai.clone()), i.firmes.clone()),
        Err(Falha::Cancelado) => Relatorio { cancelado: true, ..Default::default() },
        Err(Falha::Item(t) | Falha::Geral(t)) => Relatorio { erros: vec![(i.pedido.destino.clone(), t)], guardado: true, ..Default::default() },
    };
    if !r.guardado {
        i.limpar_sobras();
    }
    r
}

fn contar(d: &OwnedFd, n: &OsStr, ctl: &Controle, a: &mut Andamento, nivel: u32) -> Result<(), Falha> {
    ctl.passar()?;
    let Some(s) = olhar(d, n)? else { return Ok(()) };
    a.total_itens += 1;
    match tipo(&s) {
        FileType::RegularFile => a.total_bytes += s.st_size as u64,
        FileType::Directory if nivel < 2000 => {
            // Sem permissão para listar: o erro aparece na hora de copiar.
            if let Ok(f) = abrir_pasta(d, n, false) {
                for x in nomes(&f).unwrap_or_default() {
                    contar(&f, &x, ctl, a, nivel + 1)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn correr(p: &Pedido, ctl: &Controle, tela: &mut dyn Tela, diario: Diario, vai: Option<HashMap<PathBuf, PathBuf>>, firmes: HashMap<PathBuf, (i64, String)>) -> Relatorio {
    // Pastas muito fundas usam vários descritores ao mesmo tempo.
    let l = rustix::process::getrlimit(rustix::process::Resource::Nofile);
    let _ = rustix::process::setrlimit(rustix::process::Resource::Nofile, rustix::process::Rlimit { current: l.maximum, maximum: l.maximum });
    // Numa retomada, os números não podem repetir os de um temporário que não deu para apagar.
    let n = if vai.is_some() { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_micros() as u64) } else { 0 };
    let mut e = Exec {
        ctl, tela, diario, mover: p.tipo == Tipo::Mover, vai, firmes, n, lote: vec![], lote_bytes: 0, sujas: vec![], pastas: vec![],
        vazias: vec![], todos: None, rel: Default::default(), and: Default::default(), ultimo: Instant::now(), buf: vec![0; BLOCO],
    };
    let r = e.tudo(p).and_then(|_| e.descarregar()).and_then(|_| e.acabar_pastas());
    if let Err(f) = r {
        e.jogar_lote_fora();
        // O que já tinha recebido o nome final continua valendo; falta só garantir as pastas no disco.
        let _ = e.acabar_pastas();
        match f {
            Falha::Cancelado => e.rel.cancelado = true,
            Falha::Item(t) | Falha::Geral(t) => {
                e.rel.guardado = e.rel.feitos > 0;
                e.rel.erros.push((PathBuf::from(&e.and.atual), t));
            }
        }
    }
    // Disco que falhou, encheu ou foi desligado no meio: o diário fica, para continuar quando ele voltar.
    e.rel.guardado |= e.vai.is_some() && !e.rel.erros.is_empty();
    e.mostrar(true);
    if !e.rel.guardado {
        e.diario.fechar();
    }
    e.rel
}

impl Exec<'_> {
    fn tudo(&mut self, p: &Pedido) -> Result<(), Falha> {
        let dest = Rc::new(abrir_pasta(CWD, p.destino.as_os_str(), true)?);
        let sd = rustix::fs::fstat(&*dest)?;
        let mut outro_disco = 0;
        for i in &p.itens {
            if let Ok((d, n)) = abrir_pai(&i.origem) {
                let antes = self.and.total_bytes;
                contar(&d, &n, self.ctl, &mut self.and, 0)?;
                if rustix::fs::fstat(&d)?.st_dev != sd.st_dev {
                    outro_disco += self.and.total_bytes - antes;
                }
            }
        }
        let v = rustix::fs::fstatvfs(&*dest)?;
        let livre = v.f_bavail.saturating_mul(v.f_frsize);
        if self.vai.is_none() && outro_disco > livre && livre > 0 {
            return Err(Falha::Geral(format!("Falta espaço no destino: são {} e há {} livres.", humano(outro_disco), humano(livre))));
        }
        for i in &p.itens {
            self.ctl.passar()?;
            if let Err(f) = self.raiz(i, &dest, p) {
                self.anotar(&i.origem, f)?;
            }
        }
        Ok(())
    }

    fn raiz(&mut self, i: &Item, dest: &Rc<OwnedFd>, p: &Pedido) -> Result<(), Falha> {
        let (d, n) = abrir_pai(&i.origem)?;
        let nome = i.nome.clone().unwrap_or_else(|| n.clone());
        super::nome_valido(&nome).map_err(Falha::Item)?;
        let Some(s) = olhar(&d, &n)? else {
            let ja = self.vai.is_some() && olhar(dest, &nome)?.is_some();
            return if ja { self.rel.feitos += 1; Ok(()) } else { Err(Errno::NOENT.into()) };
        };
        if tipo(&s) == FileType::Directory {
            // Uma pasta não pode ir para dentro dela mesma.
            let alvo = (s.st_dev, s.st_ino);
            let mut acima = rustix::io::dup(dest).map_err(Falha::from)?;
            loop {
                let a = rustix::fs::fstat(&acima)?;
                if (a.st_dev, a.st_ino) == alvo {
                    return Err(Falha::Item("Uma pasta não pode ir para dentro dela mesma.".into()));
                }
                let b = abrir_pasta(&acima, OsStr::new(".."), true)?;
                let sb = rustix::fs::fstat(&b)?;
                if (sb.st_dev, sb.st_ino) == (a.st_dev, a.st_ino) {
                    break;
                }
                acima = b;
            }
        }
        self.levar(&Rc::new(d), &n, &i.origem, dest, &nome, &p.destino.join(&nome), true)
    }

    /// Erro de um item não para os outros; os gerais param tudo.
    fn anotar(&mut self, c: &Path, f: Falha) -> Result<(), Falha> {
        match f {
            Falha::Item(t) => {
                self.rel.erros.push((c.to_owned(), t));
                Ok(())
            }
            f => Err(f),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn levar(&mut self, pai_o: &Rc<OwnedFd>, nome_o: &OsStr, cam_o: &Path, pai_d: &Rc<OwnedFd>, nome_d: &OsStr, cam_d: &Path, raiz: bool) -> Result<(), Falha> {
        self.ctl.passar()?;
        self.and.atual = cam_o.to_string_lossy().into_owned();
        self.mostrar(false);
        let s = olhar(pai_o, nome_o)?.ok_or(Errno::NOENT)?;
        let pasta = tipo(&s) == FileType::Directory;
        let trocar_nome = self.mover && !(fragil(pai_d) && cabe_copiar(pai_o, nome_o, pai_d, self.ctl)?);
        if self.mover {
            if let Some(a) = olhar(pai_d, nome_d)? {
                if (a.st_dev, a.st_ino) == (s.st_dev, s.st_ino) && a.st_nlink == 1 {
                    return Ok(()); // já está no lugar
                }
            }
        }
        if trocar_nome {
            match sem_substituir(pai_o, nome_o, pai_d, nome_d) {
                Ok(()) => {
                    ponto("renomeado");
                    if fragil(pai_d) {
                        firmar(pai_d)?;
                        gravar_pasta(pai_d)?;
                        gravar_pasta(pai_o)?;
                    }
                    self.sujas.push(pai_d.clone());
                    self.sujas.push(pai_o.clone());
                    self.rel.feitos += 1;
                    self.somar_arvore(pai_d, nome_d);
                    if raiz {
                        self.rel.criados.push((cam_o.to_owned(), cam_d.to_owned()));
                    }
                    return Ok(());
                }
                Err(Errno::EXIST | Errno::NOTEMPTY | Errno::ISDIR | Errno::NOTDIR | Errno::XDEV) => {}
                Err(e) => return Err(e.into()),
            }
        }
        if pasta {
            return self.levar_pasta(pai_o, nome_o, cam_o, pai_d, nome_d, cam_d, raiz);
        }
        if !matches!(tipo(&s), FileType::RegularFile | FileType::Symlink) {
            return Err(Falha::Item("É um item especial do sistema, não um arquivo comum.".into()));
        }
        let destino = self.escolher(pai_o, nome_o, cam_o, &s, pai_d, nome_d, cam_d)?;
        let marca_o = Marca::from(&s);
        let (cam_d, alvo) = match &destino {
            Destino::Pular => {
                self.rel.pulados += 1;
                self.and.itens += 1;
                self.and.bytes += s.st_size as u64;
                return Ok(());
            }
            Destino::JaChegou(n) | Destino::Livre(n) | Destino::Trocar(n, _) => (cam_d.with_file_name(n), n.clone()),
        };
        let mut p = Pendente {
            pai_o: pai_o.clone(), nome_o: nome_o.to_owned(), cam_o: cam_o.to_owned(), marca_o, pai_d: pai_d.clone(),
            destino, cam_d, temp: OsString::new(), arq: None, impressao: None, raiz,
        };
        if matches!(p.destino, Destino::JaChegou(_)) {
            // Garante no disco o que tinha chegado antes da queda; o original só sai depois.
            if tipo(&s) == FileType::RegularFile {
                p.arq = Some(rustix::fs::openat(&**pai_d, &alvo, OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty())?.into());
            }
            self.and.bytes += s.st_size as u64;
        } else {
            // Na mesma pasta e no mesmo disco, trocar de lugar um arquivo que substitui outro é uma só troca de nome.
            if self.mover && matches!(p.destino, Destino::Trocar(..)) && self.trocar_direto(&p)? {
                return Ok(());
            }
            self.n += 1;
            p.temp = format!("{PREFIXO}{}-{}.parte", self.diario.id, self.n).into();
            if let Err(e) = self.copiar(&mut p, &s) {
                let _ = rustix::fs::unlinkat(&*p.pai_d, &p.temp, AtFlags::empty());
                return Err(e);
            }
        }
        self.lote_bytes += s.st_size as u64;
        self.lote.push(p);
        if self.lote.len() >= LOTE_ITENS || self.lote_bytes >= LOTE_BYTES {
            self.descarregar()?;
        }
        Ok(())
    }

    fn trocar_direto(&mut self, p: &Pendente) -> Result<bool, Falha> {
        let Destino::Trocar(n, m) = &p.destino else { return Ok(false) };
        if m.disco != p.marca_o.disco || fragil(&p.pai_d) || olhar(&p.pai_d, n)?.map(|s| Marca::from(&s)) != Some(*m) {
            return Ok(false);
        }
        // O conteúdo novo precisa estar no disco antes de tomar o lugar do antigo.
        if let Ok(f) = rustix::fs::openat(&*p.pai_o, &p.nome_o, OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty()) {
            rustix::fs::fsync(&f)?;
        }
        match rustix::fs::renameat(&*p.pai_o, &p.nome_o, &*p.pai_d, n) {
            Ok(()) => {}
            Err(Errno::XDEV) => return Ok(false),
            Err(e) => return Err(e.into()),
        }
        self.sujas.push(p.pai_d.clone());
        self.sujas.push(p.pai_o.clone());
        self.rel.feitos += 1;
        self.and.itens += 1;
        self.and.bytes += p.marca_o.tamanho as u64;
        Ok(true)
    }

    fn somar_arvore(&mut self, d: &OwnedFd, n: &OsStr) {
        let mut a = Andamento::default();
        if contar(d, n, &Controle::default(), &mut a, 0).is_ok() {
            self.and.itens += a.total_itens;
            self.and.bytes += a.total_bytes;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn levar_pasta(&mut self, pai_o: &Rc<OwnedFd>, nome_o: &OsStr, cam_o: &Path, pai_d: &Rc<OwnedFd>, nome_d: &OsStr, cam_d: &Path, raiz: bool) -> Result<(), Falha> {
        let o = Rc::new(abrir_pasta(&**pai_o, nome_o, false)?);
        let so = rustix::fs::fstat(&*o)?;
        let (mut nome_d, mut cam_d) = (nome_d.to_owned(), cam_d.to_owned());
        let mut nova = false;
        if let Some(v) = self.vai.as_ref().and_then(|v| v.get(cam_o)).filter(|v| v.parent() == cam_d.parent()) {
            if let Some(n) = v.file_name() {
                nome_d = n.to_owned();
                cam_d = v.clone();
            }
        }
        match olhar(pai_d, &nome_d)? {
            Some(a) if tipo(&a) == FileType::Directory && (a.st_dev, a.st_ino) != (so.st_dev, so.st_ino) => {} // junta com a que existe
            Some(a) => {
                let mesma = (a.st_dev, a.st_ino) == (so.st_dev, so.st_ino);
                let r = if mesma { Resposta::ManterDois } else { self.perguntar(cam_o, &so, &cam_d, &a)? };
                match r {
                    Resposta::ManterDois => {
                        nome_d = nome_livre(pai_d, &nome_d, mesma, false)?;
                        cam_d = cam_d.with_file_name(&nome_d);
                        nova = true;
                    }
                    Resposta::Cancelar => return Err(Falha::Cancelado),
                    _ => {
                        self.rel.pulados += 1;
                        return Ok(());
                    }
                }
            }
            None => nova = true,
        }
        if nova {
            self.diario.vai(cam_o, &cam_d)?;
            self.diario.gravar()?;
            rustix::fs::mkdirat(&**pai_d, &nome_d, Mode::RWXU)?;
            self.sujas.push(pai_d.clone());
        }
        let d = Rc::new(abrir_pasta(&**pai_d, &nome_d, false)?);
        self.sujas.push(d.clone());
        for n in nomes(&o)? {
            let c = cam_o.join(&n);
            if let Err(f) = self.levar(&o, &n, &c, &d, &n, &cam_d.join(&n), false) {
                self.anotar(&c, f)?;
            }
        }
        if nova {
            self.pastas.push((o, d));
            if raiz {
                self.rel.criados.push((cam_o.to_owned(), cam_d));
            }
        }
        if self.mover {
            self.vazias.push((pai_o.clone(), nome_o.to_owned()));
        }
        self.and.itens += 1;
        self.rel.feitos += 1;
        Ok(())
    }

    /// Decide o nome no destino antes de copiar, para não copiar à toa.
    #[allow(clippy::too_many_arguments)]
    fn escolher(&mut self, pai_o: &OwnedFd, nome_o: &OsStr, cam_o: &Path, s: &Stat, pai_d: &OwnedFd, nome_d: &OsStr, cam_d: &Path) -> Result<Destino, Falha> {
        if let Some(v) = &self.vai {
            let combinado = v.get(cam_o).filter(|c| c.parent() == cam_d.parent()).and_then(|c| c.file_name());
            // A queda pegou o original sendo apagado: ele pode ter voltado cortado. A cópia firme é que vale.
            if let (Some(n), Some((data, h))) = (combinado, self.firmes.get(cam_o)) {
                if s.st_mtime == *data && impressao_de(pai_d, n, self.ctl).is_ok_and(|x| x.to_hex().as_str() == h) {
                    return Ok(Destino::JaChegou(n.to_owned()));
                }
            }
            for n in combinado.into_iter().chain([nome_d]) {
                if iguais(pai_o, nome_o, pai_d, n, self.ctl)? {
                    return Ok(Destino::JaChegou(n.to_owned()));
                }
            }
            // Nome anotado por nós e vazio, com original que tem conteúdo: foi a queda que deixou assim.
            if let Some(n) = combinado {
                if let Some(a) = olhar(pai_d, n)?.filter(|a| tipo(a) == FileType::RegularFile && a.st_size == 0 && s.st_size > 0 && tipo(s) == FileType::RegularFile) {
                    return Ok(Destino::Trocar(n.to_owned(), Marca::from(&a)));
                }
            }
        }
        let Some(a) = olhar(pai_d, nome_d)? else { return Ok(Destino::Livre(nome_d.to_owned())) };
        if (a.st_dev, a.st_ino) == (s.st_dev, s.st_ino) {
            // Copiar um arquivo para a própria pasta sempre cria outro.
            return Ok(Destino::Livre(nome_livre(pai_d, nome_d, true, true)?));
        }
        // No FAT, "ARQUIV~6.DAT" pode ser só o apelido de outro arquivo de nome longo. Trocar um apagaria o outro.
        if nome_d.as_bytes().contains(&b'~') && !nomes(pai_d)?.iter().any(|n| n == nome_d) {
            return Ok(Destino::Livre(nome_livre(pai_d, nome_d, false, true)?));
        }
        match self.perguntar(cam_o, s, cam_d, &a)? {
            Resposta::Pular => Ok(Destino::Pular),
            Resposta::ManterDois => Ok(Destino::Livre(nome_livre(pai_d, nome_d, false, true)?)),
            Resposta::Substituir if tipo(&a) != FileType::Directory => Ok(Destino::Trocar(nome_d.to_owned(), Marca::from(&a))),
            Resposta::Substituir => Ok(Destino::Pular),
            Resposta::Cancelar => Err(Falha::Cancelado),
        }
    }

    fn perguntar(&mut self, cam_o: &Path, o: &Stat, cam_d: &Path, d: &Stat) -> Result<Resposta, Falha> {
        let lado = |c: &Path, s: &Stat| Lado { caminho: c.to_owned(), tamanho: s.st_size as u64, modificado: s.st_mtime, pasta: tipo(s) == FileType::Directory };
        let c = Conflito { novo: lado(cam_o, o), atual: lado(cam_d, d), pode_substituir: tipo(o) != FileType::Directory && tipo(d) != FileType::Directory };
        if let Some(r) = self.todos {
            if r != Resposta::Substituir || c.pode_substituir {
                return Ok(r);
            }
        }
        let dec = self.tela.conflito(&c);
        if dec.para_todos {
            self.todos = Some(dec.resposta);
        }
        Ok(if dec.resposta == Resposta::Substituir && !c.pode_substituir { Resposta::Pular } else { dec.resposta })
    }

    fn copiar(&mut self, p: &mut Pendente, s: &Stat) -> Result<(), Falha> {
        if tipo(s) == FileType::Symlink {
            let alvo = rustix::fs::readlinkat(&*p.pai_o, &p.nome_o, Vec::new())?;
            rustix::fs::symlinkat(alvo, &*p.pai_d, &p.temp)?;
            let _ = rustix::fs::utimensat(&*p.pai_d, &p.temp, &datas(s), AtFlags::SYMLINK_NOFOLLOW);
            return Ok(());
        }
        let leitura = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
        let mut o: File = rustix::fs::openat(&*p.pai_o, &p.nome_o, leitura, Mode::empty())?.into();
        let novo = OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut d: File = rustix::fs::openat(&*p.pai_d, &p.temp, novo, Mode::RUSR | Mode::WUSR)?.into();
        ponto("temporario");
        for vez in 0..3 {
            let antes = rustix::fs::fstat(&o)?;
            if tipo(&antes) != FileType::RegularFile {
                return Err(Falha::Item("O arquivo foi trocado durante a operação.".into()));
            }
            let base = self.and.bytes;
            // Discos como o Btrfs duplicam na hora, sem copiar os dados: os blocos são os mesmos.
            let h = if rustix::fs::ioctl_ficlone(&d, &o).is_ok() { self.and.bytes += antes.st_size as u64; None } else { Some(self.conteudo(&mut o, &mut d, &antes)?) };
            let depois = rustix::fs::fstat(&o)?;
            if Marca::from(&antes) == Marca::from(&depois) && rustix::fs::fstat(&d)?.st_size == antes.st_size {
                p.marca_o = Marca::from(&antes);
                p.impressao = h;
                atributos(&o, &d, &antes);
                p.arq = Some(d);
                ponto("copiado");
                return Ok(());
            }
            // Alguém gravou no original durante a leitura: recomeça do zero.
            self.and.bytes = base;
            o.seek(SeekFrom::Start(0))?;
            d.set_len(0)?;
            d.seek(SeekFrom::Start(0))?;
            std::thread::sleep(Duration::from_millis(300 * (vez + 1)));
        }
        Err(Falha::Item("O arquivo está sendo alterado por outro programa. Feche-o e tente de novo.".into()))
    }

    fn conteudo(&mut self, o: &mut File, d: &mut File, s: &Stat) -> Result<blake3::Hash, Falha> {
        let _ = rustix::fs::fadvise(&*o, 0, None, rustix::fs::Advice::Sequential);
        let esparso = s.st_blocks * 512 < s.st_size;
        let mut h = blake3::Hasher::new();
        let mut buf = std::mem::take(&mut self.buf);
        let r = (|| loop {
            self.ctl.passar()?;
            let k = match o.read(&mut buf) {
                Ok(k) => k,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(Falha::from(e)),
            };
            if k == 0 {
                let fim = d.stream_position()?;
                d.set_len(fim)?;
                return Ok(h.finalize());
            }
            h.update(&buf[..k]);
            if esparso && buf[..k].iter().all(|b| *b == 0) {
                d.seek(SeekFrom::Current(k as i64))?;
            } else {
                d.write_all(&buf[..k])?;
            }
            ponto("bloco");
            self.and.bytes += k as u64;
            self.mostrar(false);
        })();
        self.buf = buf;
        r
    }

    /// Confere e dá o nome final a tudo o que está no lote. É aqui que as garantias são cumpridas.
    fn descarregar(&mut self) -> Result<(), Falha> {
        if self.lote.is_empty() {
            return self.gravar_sujas();
        }
        self.and.conferindo = true;
        self.mostrar(true);
        ponto("lote");
        // 1. O disco confirma os dados e o diário.
        for p in &self.lote {
            self.diario.vai(&p.cam_o, &p.cam_d)?;
        }
        self.diario.gravar()?;
        match rustix::fs::syncfs(&*self.lote[0].pai_d) {
            Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) | Ok(()) => {}
            Err(e) => return Err(Falha::Geral(explicar(e))),
        }
        let mut prontos = Vec::new();
        while !self.lote.is_empty() {
            self.ctl.passar()?;
            // Fica no lote até ter o nome final: assim um erro geral ainda encontra o temporário para limpar.
            let r = self.promover(0);
            let p = self.lote.remove(0);
            match r {
                Ok(()) => prontos.push(p),
                Err(e) => {
                    if !p.temp.is_empty() {
                        let _ = rustix::fs::unlinkat(&*p.pai_d, &p.temp, AtFlags::empty());
                    }
                    self.anotar(&p.cam_o, e)?;
                }
            }
        }
        self.lote_bytes = 0;
        ponto("promovido");
        // 2. Os nomes finais vão para o disco.
        self.gravar_sujas()?;
        ponto("gravado");
        // Um disco frágil pode devolver o original cortado se a energia cair enquanto ele é apagado: anota antes.
        if self.mover {
            let mut anotou = false;
            for p in &prontos {
                if let Some(h) = p.impressao.filter(|_| fragil(&p.pai_o)) {
                    self.diario.firme(&p.cam_o, p.marca_o.seg, h.to_hex().as_str())?;
                    anotou = true;
                }
            }
            if anotou {
                self.diario.gravar()?;
            }
        }
        // 3. Só agora, num "mover", os originais podem sair. Se mudaram nesse meio-tempo, ficam.
        for p in prontos {
            if self.mover {
                match olhar(&p.pai_o, &p.nome_o)? {
                    Some(s) if Marca::from(&s) == p.marca_o => {
                        if let Err(e) = rustix::fs::unlinkat(&*p.pai_o, &p.nome_o, AtFlags::empty()) {
                            self.rel.erros.push((p.cam_o.clone(), format!("Foi copiado, mas o original ficou: {}", explicar(e))));
                            continue;
                        }
                        self.sujas.push(p.pai_o.clone());
                        ponto("original");
                    }
                    Some(_) => {
                        self.rel.erros.push((p.cam_o.clone(), "Foi copiado, mas o original mudou depois e por isso ficou.".into()));
                        continue;
                    }
                    None => {}
                }
            }
            if p.raiz && !matches!(p.destino, Destino::Trocar(..)) {
                self.rel.criados.push((p.cam_o, p.cam_d));
            }
        }
        self.and.conferindo = false;
        self.gravar_sujas()
    }

    fn promover(&mut self, k: usize) -> Result<(), Falha> {
        let p = &mut self.lote[k];
        if let Some(f) = &mut p.arq {
            rustix::fs::fsync(&*f)?;
            if let Some(esperado) = p.impressao {
                // Tira da memória para reler do disco, não do que acabou de ser escrito.
                let _ = rustix::fs::fadvise(&*f, 0, None, rustix::fs::Advice::DontNeed);
                f.seek(SeekFrom::Start(0))?;
                let mut h = blake3::Hasher::new();
                loop {
                    self.ctl.passar()?;
                    let n = f.read(&mut self.buf)?;
                    if n == 0 {
                        break;
                    }
                    h.update(&self.buf[..n]);
                }
                if h.finalize() != esperado {
                    return Err(Falha::Item("A cópia saiu diferente do original e foi descartada. O disco de destino pode estar com defeito.".into()));
                }
            } else if self.mover && matches!(p.destino, Destino::JaChegou(_)) && fragil(&p.pai_o) {
                p.impressao = Some(somar(f, self.ctl)?);
            }
        }
        ponto("conferido");
        loop {
            let (cam_d, nome, r) = match &p.destino {
                Destino::JaChegou(_) => {
                    self.sujas.push(p.pai_d.clone());
                    break;
                }
                Destino::Pular => break,
                Destino::Livre(n) => (p.cam_d.clone(), n.clone(), sem_substituir(&p.pai_d, &p.temp, &p.pai_d, n)),
                Destino::Trocar(n, visto) => {
                    let agora = olhar(&p.pai_d, n)?;
                    let r = match agora {
                        None => sem_substituir(&p.pai_d, &p.temp, &p.pai_d, n),
                        Some(s) if Marca::from(&s) == *visto => rustix::fs::renameat(&*p.pai_d, &p.temp, &*p.pai_d, n),
                        // Mudou depois da pergunta: não é mais o arquivo que a pessoa aceitou trocar.
                        Some(_) => Err(Errno::EXIST),
                    };
                    (p.cam_d.clone(), n.clone(), r)
                }
            };
            match r {
                Ok(()) => {
                    self.sujas.push(p.pai_d.clone());
                    break;
                }
                Err(Errno::EXIST) => {
                    // Apareceu um arquivo com esse nome no meio da operação: fica com os dois.
                    let n = nome_livre(&p.pai_d, &nome, false, true)?;
                    p.cam_d = cam_d.with_file_name(&n);
                    p.destino = Destino::Livre(n);
                    self.diario.vai(&p.cam_o, &p.cam_d)?;
                    self.diario.gravar()?;
                }
                Err(e) => return Err(e.into()),
            }
        }
        self.rel.feitos += 1;
        self.and.itens += 1;
        p.arq = None;
        ponto("nomeado");
        Ok(())
    }

    fn gravar_sujas(&mut self) -> Result<(), Falha> {
        let mut v: Vec<Rc<OwnedFd>> = Vec::new();
        for d in self.sujas.drain(..) {
            if !v.iter().any(|x| Rc::ptr_eq(x, &d)) {
                v.push(d);
            }
        }
        // De trás para a frente: primeiro o conteúdo, depois a pasta que aponta para ele.
        let geral = |f| match f {
            Falha::Item(t) => Falha::Geral(t),
            f => f,
        };
        // Num disco frágil o tamanho do arquivo é gravado junto do nome: sem isto, ele pode ficar com zero.
        v.iter().filter(|d| fragil(d)).try_for_each(|d| firmar(d)).map_err(geral)?;
        v.iter().rev().try_for_each(|d| gravar_pasta(d)).map_err(geral)
    }

    fn acabar_pastas(&mut self) -> Result<(), Falha> {
        self.gravar_sujas()?;
        for (o, d) in std::mem::take(&mut self.pastas) {
            if let Ok(s) = rustix::fs::fstat(&*o) {
                atributos(&*o, &*d, &s);
                gravar_pasta(&d)?;
            }
        }
        // Só remove pasta vazia: se algo falhou lá dentro, ela fica com o que restou.
        for (d, n) in std::mem::take(&mut self.vazias) {
            if rustix::fs::unlinkat(&*d, &n, AtFlags::REMOVEDIR).is_ok() {
                self.sujas.push(d);
            }
        }
        self.gravar_sujas()
    }

    fn jogar_lote_fora(&mut self) {
        for p in self.lote.drain(..).filter(|p| !p.temp.is_empty()) {
            let _ = rustix::fs::unlinkat(&*p.pai_d, &p.temp, AtFlags::empty());
        }
    }

    fn mostrar(&mut self, ja: bool) {
        if ja || self.ultimo.elapsed() > Duration::from_millis(100) {
            self.ultimo = Instant::now();
            self.tela.andamento(&self.and);
        }
    }
}

fn datas(s: &Stat) -> Timestamps {
    Timestamps {
        last_access: Timespec { tv_sec: s.st_atime as _, tv_nsec: s.st_atime_nsec as _ },
        last_modification: Timespec { tv_sec: s.st_mtime as _, tv_nsec: s.st_mtime_nsec as _ },
    }
}

/// Permissões, etiquetas e datas. Discos como o FAT não guardam tudo isso; não é motivo para falhar.
fn atributos(o: impl AsFd, d: impl AsFd, s: &Stat) {
    let (o, d) = (o.as_fd(), d.as_fd());
    let mut lista = vec![0u8; 64 << 10];
    if let Ok(k) = rustix::fs::flistxattr(o, &mut lista[..]) {
        for nome in lista[..k].split(|b| *b == 0).filter(|n| n.starts_with(b"user.") || *n == b"system.posix_acl_access" || *n == b"system.posix_acl_default") {
            let nome = OsStr::from_bytes(nome);
            let mut v = vec![0u8; 64 << 10];
            if let Ok(t) = rustix::fs::fgetxattr(o, nome, &mut v[..]) {
                let _ = rustix::fs::fsetxattr(d, nome, &v[..t], rustix::fs::XattrFlags::empty());
            }
        }
    }
    // Sem setuid nem setgid: uma cópia nunca ganha poder de administrador.
    let _ = rustix::fs::fchmod(d, Mode::from_raw_mode(s.st_mode & 0o777));
    let _ = rustix::fs::futimens(d, &datas(s));
}

fn iguais(d1: &OwnedFd, n1: &OsStr, d2: &OwnedFd, n2: &OsStr, ctl: &Controle) -> Result<bool, Falha> {
    let (Some(a), Some(b)) = (olhar(d1, n1)?, olhar(d2, n2)?) else { return Ok(false) };
    if (a.st_dev, a.st_ino) == (b.st_dev, b.st_ino) || tipo(&a) != tipo(&b) {
        return Ok(false);
    }
    if tipo(&a) == FileType::Symlink {
        return Ok(rustix::fs::readlinkat(d1, n1, Vec::new())? == rustix::fs::readlinkat(d2, n2, Vec::new())?);
    }
    if tipo(&a) != FileType::RegularFile || a.st_size != b.st_size {
        return Ok(false);
    }
    Ok(impressao_de(d1, n1, ctl)? == impressao_de(d2, n2, ctl)?)
}

fn impressao_de(d: &OwnedFd, n: &OsStr, ctl: &Controle) -> Result<blake3::Hash, Falha> {
    let mut f: File = rustix::fs::openat(d, n, OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty())?.into();
    if tipo(&rustix::fs::fstat(&f)?) != FileType::RegularFile {
        return Err(Falha::Item("Não é um arquivo comum.".into()));
    }
    somar(&mut f, ctl)
}

fn somar(f: &mut File, ctl: &Controle) -> Result<blake3::Hash, Falha> {
    f.seek(SeekFrom::Start(0))?;
    let (mut h, mut b) = (blake3::Hasher::new(), vec![0; BLOCO]);
    loop {
        ctl.passar()?;
        let k = f.read(&mut b)?;
        if k == 0 {
            return Ok(h.finalize());
        }
        h.update(&b[..k]);
    }
}

/// Num disco frágil, trocar de pasta só pelo nome pode perder o item se a energia cair naquele instante.
/// Havendo espaço, e se não for grande demais, o caminho seguro é copiar.
fn cabe_copiar(o: &OwnedFd, n: &OsStr, d: &OwnedFd, ctl: &Controle) -> Result<bool, Falha> {
    let mut a = Andamento::default();
    contar(o, n, ctl, &mut a, 0)?;
    let v = rustix::fs::fstatvfs(d)?;
    Ok(a.total_bytes <= MOVER_COPIANDO && v.f_bavail.saturating_mul(v.f_frsize) > a.total_bytes + (64 << 20))
}

/// "foto.jpg" vira "foto (2).jpg", ou "foto (cópia).jpg" quando é na mesma pasta.
fn nome_livre(d: &OwnedFd, n: &OsStr, copia: bool, extensao: bool) -> Result<OsString, Falha> {
    let b = n.as_bytes();
    let corte = if extensao { b.iter().rposition(|c| *c == b'.').filter(|i| *i > 0).unwrap_or(b.len()) } else { b.len() };
    let (mut base, ext) = (&b[..corte], &b[corte..]);
    if base.ends_with(b".tar") {
        base = &base[..base.len() - 4];
    }
    let ext = &b[base.len()..b.len().max(base.len() + ext.len())];
    for i in 1..10_000u32 {
        let meio = match (copia, i) {
            (true, 1) => " (cópia)".to_string(),
            (true, i) => format!(" (cópia {i})"),
            (false, i) => format!(" ({})", i + 1),
        };
        // Nomes têm limite de 255 bytes: encurta sem partir uma letra acentuada.
        let mut k = base.len().min(255usize.saturating_sub(meio.len() + ext.len()));
        while k > 0 && k < base.len() && base[k] & 0xC0 == 0x80 {
            k -= 1;
        }
        let nome = OsString::from_vec([&base[..k], meio.as_bytes(), ext].concat());
        if olhar(d, &nome)?.is_none() {
            return Ok(nome);
        }
    }
    Err(Falha::Item("Há cópias demais com esse nome.".into()))
}

pub fn humano(n: u64) -> String {
    let (mut v, mut u) = (n as f64, 0);
    while v >= 1000.0 && u < 4 {
        v /= 1000.0;
        u += 1;
    }
    let t = if u == 0 || v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("{} {}", t.replace('.', ","), ["B", "KB", "MB", "GB", "TB"][u])
}
