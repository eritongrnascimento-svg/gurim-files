//! Diário das operações: o que foi pedido e, antes de cada troca de nome, para onde cada arquivo vai.
//! Se a energia cair ou o processo morrer, o arquivo continua aqui e a próxima abertura oferece continuar.
use super::{pasta_do_estado, Falha, Item, Pedido, Tipo, PREFIXO};
use rustix::fs::{AtFlags, FileType, FlockOperation, Mode, OFlags, CWD};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize)]
enum Linha {
    Pedido { tipo: Tipo, itens: Vec<(String, Option<String>)>, destino: String },
    Vai { de: String, para: String },
    /// A cópia de `de` está firme no disco, com esta impressão BLAKE3; o original vai ser apagado.
    Firme { de: String, data: i64, impressao: String },
}

/// Nome de arquivo no Linux pode ter qualquer byte: o que não é texto simples vira %XX.
fn escrever(p: &OsStr) -> String {
    let mut s = String::new();
    for &b in p.as_bytes() {
        if (0x20..0x7f).contains(&b) && b != b'%' { s.push(b as char) } else { s += &format!("%{b:02X}") }
    }
    s
}

fn ler(s: &str) -> Option<OsString> {
    let b = s.as_bytes();
    let (mut v, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            v.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            v.push(b[i]);
            i += 1;
        }
    }
    Some(OsString::from_vec(v))
}

fn pasta() -> PathBuf {
    pasta_do_estado().join("diario")
}

pub(super) struct Diario {
    pub id: String,
    caminho: PathBuf,
    arq: File,
}

impl Diario {
    pub fn novo(p: &Pedido) -> Result<Self, Falha> {
        let dir = pasta();
        std::fs::create_dir_all(&dir)?;
        rustix::fs::chmod(&dir, Mode::RWXU)?;
        let agora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        for t in 0..100u32 {
            let id = format!("{:x}{:x}{t:x}", agora, std::process::id());
            let caminho = dir.join(format!("{id}.jsonl"));
            let m = OFlags::CREATE | OFlags::EXCL | OFlags::APPEND | OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOFOLLOW;
            let arq: File = match rustix::fs::openat(CWD, &caminho, m, Mode::RUSR | Mode::WUSR) {
                Ok(f) => f.into(),
                Err(rustix::io::Errno::EXIST) => continue,
                Err(e) => return Err(e.into()),
            };
            rustix::fs::flock(&arq, FlockOperation::NonBlockingLockExclusive)?;
            let mut d = Diario { id, caminho, arq };
            let itens = p.itens.iter().map(|i| (escrever(i.origem.as_os_str()), i.nome.as_deref().map(escrever))).collect();
            d.linha(&Linha::Pedido { tipo: p.tipo, itens, destino: escrever(p.destino.as_os_str()) })?;
            d.gravar()?;
            sincronizar_pasta(&dir)?;
            return Ok(d);
        }
        Err(Falha::Geral("Não consegui criar o diário da operação.".into()))
    }
    fn linha(&mut self, l: &Linha) -> Result<(), Falha> {
        let mut s = serde_json::to_string(l).map_err(|e| Falha::Geral(e.to_string()))?;
        s.push('\n');
        Ok(self.arq.write_all(s.as_bytes())?)
    }
    pub fn vai(&mut self, de: &Path, para: &Path) -> Result<(), Falha> {
        self.linha(&Linha::Vai { de: escrever(de.as_os_str()), para: escrever(para.as_os_str()) })
    }
    pub fn firme(&mut self, de: &Path, data: i64, impressao: &str) -> Result<(), Falha> {
        self.linha(&Linha::Firme { de: escrever(de.as_os_str()), data, impressao: impressao.into() })
    }
    pub fn gravar(&self) -> Result<(), Falha> {
        Ok(self.arq.sync_data()?)
    }
    /// A operação terminou: não há nada a recuperar.
    pub fn fechar(self) {
        let _ = std::fs::remove_file(&self.caminho);
        let _ = sincronizar_pasta(&pasta());
    }
}

fn sincronizar_pasta(p: &Path) -> Result<(), Falha> {
    Ok(File::open(p)?.sync_all()?)
}

/// Uma operação que não chegou ao fim. Enquanto existir, fica travada para outros processos.
pub struct Interrompida {
    pub pedido: Pedido,
    pub(super) vai: HashMap<PathBuf, PathBuf>,
    pub(super) firmes: HashMap<PathBuf, (i64, String)>,
    id: String,
    caminho: PathBuf,
    arq: File,
}

impl Interrompida {
    /// Apaga só os temporários desta operação. Arquivos com nome final nunca são tocados.
    pub fn limpar_sobras(&self) -> usize {
        let pre = format!("{PREFIXO}{}-", self.id);
        let mut n = 0;
        let Ok(d) = abrir_pasta(CWD, self.pedido.destino.as_os_str()) else { return 0 };
        n += limpar(&d, &pre, false, 0);
        for i in &self.pedido.itens {
            let nome = i.nome.as_deref().or_else(|| i.origem.file_name());
            if let Some(f) = nome.and_then(|x| abrir_pasta(&d, x).ok()) {
                n += limpar(&f, &pre, true, 0);
            }
        }
        n
    }
    /// Segue no mesmo diário: outra queda, ou um disco que falha de novo, não perde o que já se sabia.
    pub(super) fn diario(&self) -> Result<Diario, Falha> {
        let mut arq = self.arq.try_clone()?;
        arq.seek(SeekFrom::End(0))?;
        // A última linha pode ter sido cortada pela queda.
        arq.write_all(b"\n")?;
        Ok(Diario { id: self.id.clone(), caminho: self.caminho.clone(), arq })
    }
}

fn abrir_pasta(d: impl AsFd, n: &OsStr) -> rustix::io::Result<OwnedFd> {
    rustix::fs::openat(d, n, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty())
}

fn limpar(d: &OwnedFd, pre: &str, entrar: bool, nivel: u32) -> usize {
    let mut n = 0;
    let Ok(it) = rustix::fs::Dir::read_from(d) else { return 0 };
    let nomes: Vec<OsString> = it.flatten().map(|e| OsStr::from_bytes(e.file_name().to_bytes()).to_owned()).collect();
    for x in nomes {
        if x == "." || x == ".." {
            continue;
        }
        let Ok(st) = rustix::fs::statat(d, &x, AtFlags::SYMLINK_NOFOLLOW) else { continue };
        let tipo = FileType::from_raw_mode(st.st_mode);
        let nosso = x.as_bytes().starts_with(pre.as_bytes()) && x.as_bytes().ends_with(b".parte");
        if nosso && matches!(tipo, FileType::RegularFile | FileType::Symlink) {
            n += rustix::fs::unlinkat(d, &x, AtFlags::empty()).is_ok() as usize;
        } else if entrar && tipo == FileType::Directory && nivel < 400 {
            if let Ok(f) = abrir_pasta(d, &x) {
                n += limpar(&f, pre, true, nivel + 1);
            }
        }
    }
    n
}

/// Operações que pararam no meio e que nenhum outro processo está usando.
pub fn interrompidas() -> Vec<Interrompida> {
    let mut v = Vec::new();
    let Ok(dir) = std::fs::read_dir(pasta()) else { return v };
    for e in dir.flatten() {
        let caminho = e.path();
        let Some(id) = caminho.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".jsonl")) else { continue };
        if !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let id = id.to_string();
        let Ok(f) = rustix::fs::openat(CWD, &caminho, OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty()) else { continue };
        let f: File = f.into();
        if rustix::fs::flock(&f, FlockOperation::NonBlockingLockExclusive).is_err() {
            continue;
        }
        let Ok(copia) = f.try_clone() else { continue };
        let (mut pedido, mut vai, mut firmes) = (None, HashMap::new(), HashMap::new());
        // A última linha pode estar cortada pela queda: o que não se lê é ignorado.
        for l in BufReader::new(copia).split(b'\n').map_while(Result::ok) {
            match serde_json::from_slice::<Linha>(&l) {
                Ok(Linha::Pedido { tipo, itens, destino }) => {
                    let itens: Option<Vec<Item>> = itens
                        .iter()
                        .map(|(o, n)| Some(Item { origem: ler(o)?.into(), nome: match n { Some(n) => Some(ler(n)?), None => None } }))
                        .collect();
                    if let (Some(itens), Some(d)) = (itens, ler(&destino)) {
                        pedido = Some(Pedido { tipo, itens, destino: d.into() });
                    }
                }
                Ok(Linha::Vai { de, para }) => {
                    if let (Some(a), Some(b)) = (ler(&de), ler(&para)) {
                        vai.insert(PathBuf::from(a), PathBuf::from(b));
                    }
                }
                Ok(Linha::Firme { de, data, impressao }) => {
                    if let Some(a) = ler(&de) {
                        firmes.insert(PathBuf::from(a), (data, impressao));
                    }
                }
                Err(_) => {}
            }
        }
        match pedido {
            Some(pedido) => v.push(Interrompida { pedido, vai, firmes, id, caminho, arq: f }),
            // Caiu antes de gravar o pedido: nenhum arquivo foi tocado ainda.
            None => drop(std::fs::remove_file(&caminho)),
        }
    }
    v
}

/// Desiste de uma operação interrompida: tira os temporários e o diário.
pub fn descartar(i: Interrompida) -> usize {
    let n = i.limpar_sobras();
    let _ = std::fs::remove_file(&i.caminho);
    let _ = sincronizar_pasta(&pasta());
    n
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn nomes_com_qualquer_byte_voltam_iguais() {
        for b in [&b"foto.jpg"[..], b"a%b\nc\xff\xfe", "ação ç".as_bytes(), b"%", b"\x01\x7f"] {
            assert_eq!(ler(&escrever(OsStr::from_bytes(b))).unwrap().as_bytes(), b);
        }
        assert!(ler("%G1").is_none() && ler("%1").is_none());
    }
}
