//! Preferências do usuário, em ~/.config/gurim/files.json.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};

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
    /// Usar a nossa janela quando outro programa pede para abrir ou salvar.
    pub escolher: bool,
    pub esc_largura: i32,
    pub esc_altura: i32,
    pub esc_painel: bool,
    pub esc_pasta: String,
    pub esc_modo: Option<(Modo, Exibicao)>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            modo: Modo::Tradicional, exibicao: Exibicao::Icones, lembrar_por_pasta: false, por_pasta: BTreeMap::new(), ordem: Ordem::Nome,
            inverso: false, ordem_por_pasta: true, ordens: BTreeMap::new(), ocultos_fim: false, maximizada: false, menu_sem: vec![], pastas_primeiro: true, ocultos: false, painel: true, tamanho: 80, miniaturas: true, um_clique: false,
            tema: Tema::Sistema, acabamento: acabamento_do_gurim(), confirmar_lixeira: false, avisar_programa: true, menu_gurim: true,
            menu_terminal: true, menu_abrir_com: true, fixados: vec![], largura: 1280, altura: 760,
            larg_lateral: 216, larg_info: 332, inicio: Inicio::Computador, inicio_pasta: String::new(), ultimas: vec![], linhas_nome: 2, balao: true, soltar: Soltar::Perguntar,
            abrir_ao_passar: true, caminho_completo: false, confirmar_fechar: true, duplo_sobe: false, col_permissoes: false, col_dono: false, col_criado: false,
            prev_imagens: true, prev_videos: true, prev_documentos: true, prev_programas: true, prev_pastas: true, prev_limite: 0, prev_externos: false,
            menu_ia: true, menu_enviar: true, menu_marcar: true, menu_verificar: true, menu_fora: vec![], cores: BTreeMap::new(), servidores: vec![], ia_ciente: vec![], volume: 0.8,
            escolher: true, esc_largura: 1020, esc_altura: 660, esc_painel: false, esc_pasta: String::new(), esc_modo: None,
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
    static C: RefCell<Config> = RefCell::new(do_disco());
}

pub fn do_disco() -> Config {
    std::fs::read(pasta().join("files.json")).ok().map(|b| aproveitar(&b)).unwrap_or_default()
}

/// Painel de informações: a janela de abrir e salvar tem a sua própria escolha.
pub fn painel() -> bool {
    cfg(|c| if super::escolher::ativo() { c.esc_painel } else { c.painel })
}
pub fn virar_painel() {
    let v = !painel();
    mudar(|c| if super::escolher::ativo() { c.esc_painel = v } else { c.painel = v });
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

/// O que falta gravar. Quem grava é outra linha: o disco pode demorar segundos, e a janela não pode esperar por ele.
struct Escrita {
    /// Como estavam as preferências na última vez que este processo e o disco concordaram.
    base: Value,
    nova: Option<Value>,
    vez: u64,
    gravando: bool,
}
static ESCRITA: Mutex<Option<Escrita>> = Mutex::new(None);
static AVISO: Condvar = Condvar::new();

fn tranca() -> std::sync::MutexGuard<'static, Option<Escrita>> {
    ESCRITA.lock().unwrap_or_else(|e| e.into_inner())
}

/// Passa para `disco` só o que mudou de `antes` para `depois`: a janela de abrir e salvar é outro processo e usa o mesmo
/// arquivo, e um não pode apagar as escolhas do outro.
fn juntar(disco: &mut Value, antes: &Value, depois: &Value) {
    let (Value::Object(d), Value::Object(a), Value::Object(n)) = (disco, antes, depois) else { return };
    for (k, v) in n {
        if a.get(k) == Some(v) {
            continue;
        }
        match (d.get_mut(k), a.get(k)) {
            // Listas por pasta (ordem, cor, modo): junta item por item.
            (Some(x @ Value::Object(_)), Some(y @ Value::Object(_))) if v.is_object() => juntar(x, y, v),
            _ => { d.insert(k.clone(), v.clone()); }
        }
    }
    for k in a.keys().filter(|k| !n.contains_key(*k)) {
        d.remove(k);
    }
}

fn gravar(base: &Value, nova: &Value) -> std::io::Result<Value> {
    let alvo = pasta().join("files.json");
    std::fs::create_dir_all(pasta())?;
    let trava = std::fs::File::create(pasta().join(".files.trava"))?;
    rustix::fs::flock(&trava, rustix::fs::FlockOperation::LockExclusive)?;
    let v = match std::fs::read(&alvo) {
        Ok(b) => {
            let mut d = serde_json::to_value(aproveitar(&b)).map_err(std::io::Error::from)?;
            juntar(&mut d, base, nova);
            d
        }
        Err(_) => nova.clone(),
    };
    trocar_arquivo(&alvo, &serde_json::to_vec_pretty(&v)?)?;
    Ok(v)
}

fn escrever() {
    loop {
        let (base, nova, vez) = {
            let mut e = tranca();
            loop {
                if let Some(x) = e.as_mut() {
                    if let Some(n) = x.nova.take() {
                        x.gravando = true;
                        break (x.base.clone(), n, x.vez);
                    }
                }
                e = AVISO.wait(e).unwrap_or_else(|e| e.into_inner());
            }
        };
        let r = gravar(&base, &nova);
        let mut e = tranca();
        if let Some(x) = e.as_mut() {
            x.gravando = false;
            match r {
                Ok(v) => {
                    x.base = nova.clone();
                    if v != nova {
                        // Outro processo mudou alguma coisa: vale aqui também.
                        super::comum::na_janela(move || receber(v, vez));
                    }
                }
                Err(e) => eprintln!("gurim-files: preferências não gravadas: {e}"),
            }
        }
        AVISO.notify_all();
    }
}

fn receber(v: Value, vez: u64) {
    let mut e = tranca();
    let Some(x) = e.as_mut().filter(|x| x.vez == vez) else { return };
    if let Ok(c) = serde_json::from_value(v.clone()) {
        x.base = v;
        C.set(c);
    }
}

/// Muda na hora e grava em seguida, sem segurar a janela.
pub fn mudar(f: impl FnOnce(&mut Config)) {
    let (antes, depois) = C.with_borrow_mut(|c| {
        let a = serde_json::to_value(&*c);
        f(c);
        (a, serde_json::to_value(&*c))
    });
    let (Ok(antes), Ok(depois)) = (antes, depois) else { return };
    if antes == depois {
        return;
    }
    let mut e = tranca();
    let x = e.get_or_insert_with(|| {
        std::thread::spawn(escrever);
        Escrita { base: antes, nova: None, vez: 0, gravando: false }
    });
    x.nova = Some(depois);
    x.vez += 1;
    AVISO.notify_all();
}

/// Ao sair, espera a última gravação. Um disco parado não segura o programa para sempre.
pub fn terminar() {
    let fim = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let mut e = tranca();
    while e.as_ref().is_some_and(|x| x.nova.is_some() || x.gravando) {
        let Some(t) = fim.checked_duration_since(std::time::Instant::now()) else { return };
        e = AVISO.wait_timeout(e, t).unwrap_or_else(|e| e.into_inner()).0;
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn dois_processos() {
        let v = |t: &str| serde_json::from_str::<Value>(t).unwrap();
        let base = v(r#"{"tamanho":80,"ocultos":false,"ordens":{"a":1,"b":2},"fixados":["x"]}"#);
        // O outro processo mudou o tamanho e a pasta "c"; este mudou os ocultos, tirou "b" e pôs "d".
        let mut disco = v(r#"{"tamanho":96,"ocultos":false,"ordens":{"a":1,"b":2,"c":3},"fixados":["x"]}"#);
        juntar(&mut disco, &base, &v(r#"{"tamanho":80,"ocultos":true,"ordens":{"a":1,"d":4},"fixados":["x"]}"#));
        assert_eq!(disco, v(r#"{"tamanho":96,"ocultos":true,"ordens":{"a":1,"c":3,"d":4},"fixados":["x"]}"#));
    }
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
