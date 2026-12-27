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
escolhas!(Ordem { Nome, Data, Criacao, Acesso, Tipo, Extensao, Tamanho, Etiqueta, Dono, Permissoes, Excluido });

impl Ordem {
    pub const TODAS: [(Ordem, &str); 10] = [(Ordem::Nome, "Nome"), (Ordem::Data, "Última modificação"), (Ordem::Criacao, "Data de criação"), (Ordem::Acesso, "Último acesso"), (Ordem::Tipo, "Tipo"),
        (Ordem::Extensao, "Extensão"), (Ordem::Tamanho, "Tamanho"), (Ordem::Etiqueta, "Etiqueta"), (Ordem::Dono, "Dono"), (Ordem::Permissoes, "Permissões")];
    /// Nome da ordem normal e da inversa.
    pub fn sentidos(self) -> [&'static str; 2] {
        match self {
            Ordem::Data | Ordem::Criacao | Ordem::Acesso | Ordem::Excluido => ["Mais novos primeiro", "Mais antigos primeiro"],
            Ordem::Tamanho => ["Maiores primeiro", "Menores primeiro"],
            Ordem::Nome | Ordem::Tipo | Ordem::Extensao => ["De A a Z", "De Z a A"],
            _ => ["Ordem normal", "Ordem inversa"],
        }
    }
}
escolhas!(Inicio { Casa, Computador, Ultima, Pasta });
escolhas!(Soltar { Perguntar, Automatico });

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub modo: Modo,
    pub exibicao: Exibicao,
    pub lembrar_por_pasta: bool,
    pub por_pasta: BTreeMap<String, (Modo, Exibicao)>,
    pub ordem: Ordem,
    pub inverso: bool,
    /// Cada pasta guarda a sua ordem; desligado, uma ordem só vale para todas.
    pub ordem_por_pasta: bool,
    pub ordens: BTreeMap<String, (Ordem, bool)>,
    pub ocultos_fim: bool,
    pub maximizada: bool,
    /// Itens que a pessoa tirou do menu do botão direito.
    pub menu_sem: Vec<String>,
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
    pub larg_lateral: i32,
    pub larg_info: i32,
    pub inicio: Inicio,
    pub inicio_pasta: String,
    pub ultimas: Vec<String>,
    pub linhas_nome: i32,
    pub balao: bool,
    pub soltar: Soltar,
    pub abrir_ao_passar: bool,
    pub caminho_completo: bool,
    pub confirmar_fechar: bool,
    pub duplo_sobe: bool,
    pub col_permissoes: bool,
    pub col_dono: bool,
    pub col_criado: bool,
    pub prev_imagens: bool,
    pub prev_videos: bool,
    pub prev_documentos: bool,
    pub prev_programas: bool,
    pub prev_pastas: bool,
    pub prev_limite: i32,
    pub prev_externos: bool,
    pub menu_ia: bool,
    pub menu_enviar: bool,
    pub menu_marcar: bool,
    pub menu_verificar: bool,
    pub menu_fora: Vec<String>,
    /// Cores de pastas em discos que não guardam essa informação.
    pub cores: BTreeMap<String, String>,
    /// Só endereços, nunca senhas.
    pub servidores: Vec<String>,
    pub ia_ciente: Vec<String>,
    pub volume: f64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            modo: Modo::Tradicional, exibicao: Exibicao::Icones, lembrar_por_pasta: false, por_pasta: BTreeMap::new(), ordem: Ordem::Nome,
            inverso: false, ordem_por_pasta: true, ordens: BTreeMap::new(), ocultos_fim: false, maximizada: false, menu_sem: vec![], pastas_primeiro: true, ocultos: false, painel: true, tamanho: 80, miniaturas: true, um_clique: false,
            tema: Tema::Sistema, acabamento: acabamento_do_gurim(), confirmar_lixeira: false, avisar_programa: true, menu_gurim: true,
            menu_terminal: true, menu_abrir_com: true, fixados: vec![], largura: 1280, altura: 760,
            larg_lateral: 216, larg_info: 332, inicio: Inicio::Casa, inicio_pasta: String::new(), ultimas: vec![], linhas_nome: 2, balao: true, soltar: Soltar::Perguntar,
            abrir_ao_passar: true, caminho_completo: false, confirmar_fechar: true, duplo_sobe: false, col_permissoes: false, col_dono: false, col_criado: false,
            prev_imagens: true, prev_videos: true, prev_documentos: true, prev_programas: true, prev_pastas: true, prev_limite: 0, prev_externos: false,
            menu_ia: true, menu_enviar: true, menu_marcar: true, menu_verificar: true, menu_fora: vec![], cores: BTreeMap::new(), servidores: vec![], ia_ciente: vec![], volume: 0.8,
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

/// Um valor que esta versão não entende não pode levar embora todas as outras escolhas.
fn aproveitar(b: &[u8]) -> Config {
    if let Ok(c) = serde_json::from_slice(b) {
        return c;
    }
    let mut c = Config::default();
    if let Ok(serde_json::Value::Object(lidas)) = serde_json::from_slice(b) {
        for (k, v) in lidas {
            let Ok(serde_json::Value::Object(mut t)) = serde_json::to_value(&c) else { break };
            t.insert(k, v);
            if let Ok(n) = serde_json::from_value(serde_json::Value::Object(t)) {
                c = n;
            }
        }
    }
    c
}

/// A ordem que vale nesta pasta, e se é a inversa.
pub fn ordem_de(uri: &str) -> (Ordem, bool) {
    cfg(|c| if c.ordem_por_pasta { c.ordens.get(uri).copied() } else { None }.unwrap_or((c.ordem, c.inverso)))
}
pub fn ordenar(uri: &str, o: Ordem, inverso: bool) {
    mudar(|c| if c.ordem_por_pasta || o == Ordem::Excluido {
        if c.ordens.len() >= 3000 {
            c.ordens.pop_first();
        }
        c.ordens.insert(uri.into(), (o, inverso));
    } else {
        (c.ordem, c.inverso) = (o, inverso);
    });
}
/// Aparece no menu do botão direito?
pub fn no_menu(id: &str) -> bool {
    cfg(|c| !c.menu_sem.iter().any(|x| x == id))
}

thread_local! {
    static C: RefCell<Config> = RefCell::new(
        std::fs::read(pasta().join("files.json")).ok().map(|b| aproveitar(&b)).unwrap_or_default());
}

pub fn cfg<R>(f: impl FnOnce(&Config) -> R) -> R {
    C.with_borrow(f)
}

/// Troca o arquivo de uma vez, para uma queda não deixar as preferências pela metade.
pub fn trocar_arquivo(alvo: &Path, t: &[u8]) -> std::io::Result<()> {
    let pasta = alvo.parent().unwrap_or(Path::new("/"));
    std::fs::create_dir_all(pasta)?;
    let tmp = pasta.join(format!(".{}.{}", alvo.file_name().unwrap_or_default().to_string_lossy(), std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let mut a = std::os::unix::fs::OpenOptionsExt::mode(std::fs::OpenOptions::new().write(true).create_new(true), 0o600).open(&tmp)?;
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

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn valor_estranho_nao_apaga_o_resto() {
        let c = aproveitar(br#"{"ordem":"tamanho","tema":"roxo","tamanho":96,"ordens":{"file:///a":["data",true]},"coisa_nova":1}"#);
        assert!(c.ordem == Ordem::Tamanho && c.tamanho == 96 && c.tema == Tema::Sistema);
        assert_eq!(c.ordens["file:///a"], (Ordem::Data, true));
        assert_eq!(aproveitar(b"{").tamanho, 80);
        // O arquivo da beta 3 continua valendo.
        assert!(aproveitar(br#"{"ordem":"data","inverso":true}"#).inverso);
    }
}
