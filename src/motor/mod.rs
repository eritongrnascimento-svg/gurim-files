//! Motor de arquivos do Gurim Files.
//!
//! Regra que vale em todo o módulo: em nenhum momento pode existir só uma cópia incompleta.
//!   1. o conteúdo vai para um arquivo temporário na pasta de destino;
//!   2. o disco confirma a gravação (syncfs + fsync);
//!   3. a cópia é relida e comparada com o que foi lido do original;
//!   4. só então recebe o nome final, com uma troca de nome atômica;
//!   5. num "mover" entre discos, o original só sai depois que o nome final está gravado no disco.
//!
//! Todo acesso é feito por descritor de pasta e sem seguir atalhos, para que uma pasta trocada por um
//! atalho no meio da operação não leve a escrita ou a exclusão para outro lugar.
mod diario;
mod executar;
mod simples;

pub use diario::{descartar, interrompidas, Interrompida};
pub use executar::{executar, humano, retomar};
pub use simples::{apagar, criar_arquivo, criar_pasta, nome_valido, renomear};

use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};

/// Começo do nome de todo arquivo temporário do programa.
pub const PREFIXO: &str = ".gurim-files-";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tipo {
    Copiar,
    Mover,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub origem: PathBuf,
    /// Nome no destino; `None` mantém o nome atual.
    pub nome: Option<OsString>,
}

impl From<PathBuf> for Item {
    fn from(origem: PathBuf) -> Self {
        Item { origem, nome: None }
    }
}

#[derive(Clone, Debug)]
pub struct Pedido {
    pub tipo: Tipo,
    pub itens: Vec<Item>,
    pub destino: PathBuf,
}

#[derive(Clone, Debug)]
pub struct Lado {
    pub caminho: PathBuf,
    pub tamanho: u64,
    pub modificado: i64,
    pub pasta: bool,
}

#[derive(Clone, Debug)]
pub struct Conflito {
    pub novo: Lado,
    pub atual: Lado,
    /// Falso quando um é pasta e o outro não: substituir apagaria coisas diferentes.
    pub pode_substituir: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resposta {
    Pular,
    Substituir,
    ManterDois,
    Cancelar,
}

#[derive(Clone, Copy, Debug)]
pub struct Decisao {
    pub resposta: Resposta,
    pub para_todos: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Andamento {
    pub atual: String,
    pub bytes: u64,
    pub total_bytes: u64,
    pub itens: u64,
    pub total_itens: u64,
    pub conferindo: bool,
}

/// Quem mostra o andamento e responde às perguntas. O motor não conhece a janela.
pub trait Tela {
    fn conflito(&mut self, c: &Conflito) -> Decisao;
    fn andamento(&mut self, a: &Andamento);
}

#[derive(Clone, Debug, Default)]
pub struct Relatorio {
    pub feitos: u64,
    pub pulados: u64,
    pub cancelado: bool,
    pub erros: Vec<(PathBuf, String)>,
    /// O disco falhou no meio: o diário ficou guardado e a operação pode ser continuada.
    pub guardado: bool,
    /// Itens principais que chegaram inteiros e com nome novo (origem, destino). Serve para desfazer.
    pub criados: Vec<(PathBuf, PathBuf)>,
}

#[derive(Default)]
pub struct Controle {
    cancelar: AtomicBool,
    pausado: Mutex<bool>,
    aviso: Condvar,
}

impl Controle {
    pub fn cancelar(&self) {
        self.cancelar.store(true, Ordering::SeqCst);
        self.pausar(false);
    }
    pub fn cancelado(&self) -> bool {
        self.cancelar.load(Ordering::SeqCst)
    }
    pub fn pausar(&self, sim: bool) {
        *self.pausado.lock().unwrap_or_else(|e| e.into_inner()) = sim;
        self.aviso.notify_all();
    }
    pub fn pausado(&self) -> bool {
        *self.pausado.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Espera enquanto estiver pausado; devolve erro se foi cancelado.
    fn passar(&self) -> Result<(), Falha> {
        let mut p = self.pausado.lock().unwrap_or_else(|e| e.into_inner());
        while *p && !self.cancelado() {
            p = self.aviso.wait(p).unwrap_or_else(|e| e.into_inner());
        }
        if self.cancelado() { Err(Falha::Cancelado) } else { Ok(()) }
    }
}

#[derive(Debug)]
pub enum Falha {
    /// Para tudo, sem ser erro.
    Cancelado,
    /// Só este item falhou; os outros continuam.
    Item(String),
    /// O destino não serve mais (cheio, desconectado, só leitura): parar tudo.
    Geral(String),
}

impl From<rustix::io::Errno> for Falha {
    fn from(e: rustix::io::Errno) -> Self {
        use rustix::io::Errno as N;
        let t = explicar(e);
        match e {
            N::NOSPC | N::DQUOT | N::ROFS | N::NODEV | N::NXIO | N::NOTCONN | N::STALE => Falha::Geral(t),
            _ => Falha::Item(t),
        }
    }
}

impl From<std::io::Error> for Falha {
    fn from(e: std::io::Error) -> Self {
        match rustix::io::Errno::from_io_error(&e) {
            Some(n) => n.into(),
            None => Falha::Item(e.to_string()),
        }
    }
}

/// Texto simples para os erros mais comuns do sistema.
pub fn explicar(e: rustix::io::Errno) -> String {
    use rustix::io::Errno as N;
    match e {
        N::NOSPC => "O destino ficou sem espaço.".into(),
        N::DQUOT => "Sua cota de espaço no destino acabou.".into(),
        N::ROFS => "O disco está protegido contra gravação.".into(),
        N::ACCESS | N::PERM => "Você não tem permissão.".into(),
        N::NOENT => "O arquivo não existe mais.".into(),
        N::EXIST => "Já existe um item com esse nome.".into(),
        N::NOTEMPTY => "A pasta não está vazia.".into(),
        N::FBIG => "O arquivo é grande demais para este disco (o FAT32 aceita até 4 GB).".into(),
        N::NAMETOOLONG => "O nome é longo demais.".into(),
        N::INVAL => "O disco não aceita este nome ou esta operação.".into(),
        N::IO => "O disco deu erro de leitura ou gravação. Verifique ou repare o disco antes de tentar de novo.".into(),
        N::NODEV | N::NXIO | N::NOTCONN | N::STALE => "O disco foi desconectado.".into(),
        N::LOOP | N::NOTDIR => "O caminho mudou durante a operação.".into(),
        N::BUSY => "O item está em uso pelo sistema.".into(),
        _ => format!("Erro do sistema: {}.", std::io::Error::from(e)),
    }
}

/// Lugar do diário e das configurações internas.
pub fn pasta_do_estado() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| Path::new(&std::env::var_os("HOME").unwrap_or_default()).join(".local/state"))
        .join("gurim-files")
}

/// Ponto de queda para os testes. Sem o recurso `falhas`, não existe no programa.
#[cfg(feature = "falhas")]
pub(crate) fn ponto(nome: &str) {
    use std::sync::atomic::AtomicU32;
    static VEZES: AtomicU32 = AtomicU32::new(0);
    if let Ok(v) = std::env::var("GURIM_FALHA") {
        let (n, k) = v.split_once(':').unwrap_or((&v, "1"));
        if n == nome && VEZES.fetch_add(1, Ordering::SeqCst) + 1 == k.parse().unwrap_or(1) {
            rustix::process::kill_process(rustix::process::getpid(), rustix::process::Signal::KILL).ok();
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
    }
}
#[cfg(not(feature = "falhas"))]
#[inline(always)]
pub(crate) fn ponto(_: &str) {}
