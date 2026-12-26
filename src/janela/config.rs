//! Preferências do usuário, em ~/.config/gurim/files.json.
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

macro_rules! escolhas {
    ($n:ident { $($v:ident),+ }) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
        #[serde(rename_all = "lowercase")]
        pub enum $n { $($v),+ }
    };
}
escolhas!(Modo { Tradicional, Colunas });
escolhas!(Exibicao { Icones, Compacto, Detalhes });
escolhas!(Tema { Sistema, Claro, Escuro });
escolhas!(Acabamento { Opaco, Translucido, Vidro });
escolhas!(Ordem { Nome, Data, Tamanho, Tipo });

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub modo: Modo,
    pub exibicao: Exibicao,
    pub lembrar_por_pasta: bool,
    pub por_pasta: BTreeMap<String, (Modo, Exibicao)>,
    pub ordem: Ordem,
    pub inverso: bool,
    pub pastas_primeiro: bool,
    pub ocultos: bool,
    pub painel: bool,
    pub tamanho: i32,
    pub miniaturas: bool,
    pub um_clique: bool,
    pub tema: Tema,
    pub acabamento: Acabamento,
    pub confirmar_lixeira: bool,
    pub avisar_programa: bool,
    pub menu_gurim: bool,
    pub menu_terminal: bool,
    pub menu_abrir_com: bool,
    pub fixados: Vec<String>,
    pub largura: i32,
    pub altura: i32,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            modo: Modo::Tradicional, exibicao: Exibicao::Icones, lembrar_por_pasta: false, por_pasta: BTreeMap::new(), ordem: Ordem::Nome,
            inverso: false, pastas_primeiro: true, ocultos: false, painel: true, tamanho: 80, miniaturas: true, um_clique: false,
            tema: Tema::Sistema, acabamento: acabamento_do_gurim(), confirmar_lixeira: false, avisar_programa: true, menu_gurim: true,
            menu_terminal: true, menu_abrir_com: true, fixados: vec![], largura: 1280, altura: 760,
        }
    }
}

fn pasta() -> PathBuf {
    gtk::glib::user_config_dir().join("gurim")
}

/// Na primeira vez, segue o fundo já escolhido para os outros apps do Gurim.
fn acabamento_do_gurim() -> Acabamento {
    match super::aparencia::ler("fundo").as_str() {
        "vidro" => Acabamento::Vidro,
        "translucido" => Acabamento::Translucido,
        _ => Acabamento::Opaco,
    }
}

thread_local! {
    static C: RefCell<Config> = RefCell::new(
        std::fs::read(pasta().join("files.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
}

pub fn cfg<R>(f: impl FnOnce(&Config) -> R) -> R {
    C.with_borrow(f)
}

/// Troca o arquivo de uma vez, para uma queda não deixar as preferências pela metade.
pub fn trocar_arquivo(alvo: &Path, t: &[u8]) -> std::io::Result<()> {
    let pasta = alvo.parent().unwrap_or(Path::new("/"));
    std::fs::create_dir_all(pasta)?;
    let tmp = pasta.join(format!(".{}.{}", alvo.file_name().unwrap_or_default().to_string_lossy(), std::process::id()));
    let mut a = std::fs::File::create(&tmp)?;
    a.write_all(t)?;
    a.sync_all()?;
    std::fs::rename(&tmp, alvo)
}

/// Muda e grava.
pub fn mudar(f: impl FnOnce(&mut Config)) {
    let t = C.with_borrow_mut(|c| {
        f(c);
        serde_json::to_vec_pretty(c)
    });
    if let Err(e) = t.map_err(std::io::Error::from).and_then(|t| trocar_arquivo(&pasta().join("files.json"), &t)) {
        eprintln!("gurim-files: preferências não gravadas: {e}");
    }
}
