//! Janela de abrir e salvar dos outros programas (org.freedesktop.impl.portal.FileChooser).
//!
//! Este serviço não desenha nada. Cada pedido abre um processo próprio (`--escolher`). Se o Gurim Files não for o gerenciador
//! padrão, ou se a janela falhar, o pedido segue para a janela do Plasma: ninguém fica sem conseguir abrir um arquivo.
use gtk::{gio, glib, prelude::*};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

const NOME: &str = "org.freedesktop.impl.portal.desktop.gurimfiles";
const CAMINHO: &str = "/org/freedesktop/portal/desktop";
const TELA: &str = "org.freedesktop.impl.portal.FileChooser";
const PEDIDO: &str = "org.freedesktop.impl.portal.Request";
/// Quem atende quando não somos nós, nesta ordem.
const RESERVAS: [&str; 2] = ["org.freedesktop.impl.portal.desktop.kde", "org.freedesktop.impl.portal.desktop.gtk"];
/// Tempo para a janela aparecer. Depois disso, vale a reserva.
const ESPERA: Duration = Duration::from_secs(20);

const XML: &str = r#"<node><interface name="org.freedesktop.impl.portal.FileChooser">
<method name="OpenFile"><arg type="o" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="a{sv}" direction="in"/><arg type="u" direction="out"/><arg type="a{sv}" direction="out"/></method>
<method name="SaveFile"><arg type="o" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="a{sv}" direction="in"/><arg type="u" direction="out"/><arg type="a{sv}" direction="out"/></method>
<method name="SaveFiles"><arg type="o" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="a{sv}" direction="in"/><arg type="u" direction="out"/><arg type="a{sv}" direction="out"/></method>
<property name="version" type="u" access="read"/></interface>
<interface name="org.freedesktop.impl.portal.Request"><method name="Close"/></interface></node>"#;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Tipo {
    #[default]
    Abrir,
    Pasta,
    Salvar,
    SalvarVarios,
}

/// Nome do filtro e as regras: 0 é um padrão de nome (*.png), 1 é um tipo (image/png).
pub type Filtro = (String, Vec<(u32, String)>);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Opcao {
    pub id: String,
    pub nome: String,
    /// Vazio: é uma caixa de marcar.
    pub valores: Vec<(String, String)>,
    pub inicial: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Pedido {
    pub tipo: Tipo,
    pub app: String,
    pub pai: String,
    pub titulo: String,
    pub aceitar: String,
    pub varios: bool,
    pub solta: bool,
    pub filtros: Vec<Filtro>,
    pub filtro: Option<usize>,
    pub opcoes: Vec<Opcao>,
    pub pasta: Option<PathBuf>,
    pub nome: String,
    pub arquivos: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Resposta {
    pub ok: bool,
    pub uris: Vec<String>,
    pub filtro: Option<usize>,
    pub opcoes: Vec<(String, String)>,
}

/// O texto vem de outro programa: tem limite de tamanho.
fn curto(t: &str, n: usize) -> String {
    t.chars().take(n).collect()
}

/// Só o nome do arquivo: uma sugestão nunca escolhe a pasta nem esconde a extensão com letras invisíveis.
pub fn nome_seguro(n: &str) -> String {
    let n: String = n.chars().filter(|c| !crate::janela::enganoso(*c) && !matches!(c, '\n' | '\r')).map(|c| if c == '/' { '_' } else { c }).collect();
    let mut n = n.trim().to_string();
    while n.len() > 255 {
        // Tira do meio do nome, e não da extensão.
        let fim = n.rfind('.').filter(|k| *k > 0 && n.len() - k <= 32).unwrap_or(n.len());
        match n[..fim].char_indices().last() { Some((k, _)) => { n.remove(k); } None => break }
    }
    if matches!(n.as_str(), "." | "..") { String::new() } else { n }
}

/// Um caminho em bytes, como o portal manda, terminado em zero.
fn caminho(v: &glib::Variant) -> Option<PathBuf> {
    let b: Vec<u8> = v.get()?;
    let b = b.split(|x| *x == 0).next()?;
    let p = PathBuf::from(<std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(b));
    p.is_absolute().then_some(p)
}

type FiltroCru = (String, Vec<(u32, String)>);
fn filtro_curto((n, r): FiltroCru) -> Filtro {
    (curto(&n, 120), r.into_iter().filter(|x| x.0 < 2).take(600).map(|(k, t)| (k, curto(&t, 200))).collect())
}

fn ler_pedido(metodo: &str, v: &glib::Variant) -> Option<Pedido> {
    let t = |k: usize| v.child_value(k).str().map(|s| s.to_string());
    let o = glib::VariantDict::new(Some(&v.child_value(4)));
    let texto = |k: &str| o.lookup_value(k, None).and_then(|v| v.str().map(String::from)).unwrap_or_default();
    let sim = |k: &str| o.lookup_value(k, None).and_then(|v| v.get::<bool>());
    let mut p = Pedido {
        tipo: match metodo { "OpenFile" if sim("directory") == Some(true) => Tipo::Pasta, "OpenFile" => Tipo::Abrir, "SaveFile" => Tipo::Salvar, "SaveFiles" => Tipo::SalvarVarios, _ => return None },
        app: curto(&t(1)?, 200), pai: curto(&t(2)?, 300), titulo: curto(&t(3)?, 160), aceitar: curto(&texto("accept_label"), 40),
        varios: sim("multiple") == Some(true), solta: sim("modal") == Some(false), nome: nome_seguro(&curto(&texto("current_name"), 400)),
        pasta: o.lookup_value("current_folder", None).and_then(|v| caminho(&v)), ..Default::default()
    };
    p.filtros = o.lookup_value("filters", None).and_then(|v| v.get::<Vec<FiltroCru>>()).unwrap_or_default().into_iter().take(100).map(filtro_curto).collect();
    if let Some(f) = o.lookup_value("current_filter", None).and_then(|v| v.get::<FiltroCru>()).map(filtro_curto) {
        p.filtro = p.filtros.iter().position(|x| *x == f);
        if p.filtros.is_empty() {
            p.filtros.push(f);
            p.filtro = Some(0);
        }
    }
    type Cru = (String, String, Vec<(String, String)>, String);
    p.opcoes = o.lookup_value("choices", None).and_then(|v| v.get::<Vec<Cru>>()).unwrap_or_default().into_iter().take(8)
        .map(|(id, nome, v, inicial)| Opcao { id, nome: curto(&nome, 80), valores: v.into_iter().take(60).map(|(a, b)| (a, curto(&b, 80))).collect(), inicial }).collect();
    if let Some(f) = o.lookup_value("current_file", None).and_then(|v| caminho(&v)) {
        p.nome = f.file_name().map(|n| nome_seguro(&n.to_string_lossy())).unwrap_or_default();
        p.pasta = f.parent().map(PathBuf::from).or(p.pasta);
    }
    if p.tipo == Tipo::SalvarVarios {
        let v: Vec<Vec<u8>> = o.lookup_value("files", None).and_then(|v| v.get()).unwrap_or_default();
        for b in v.into_iter().take(5000) {
            let n = String::from_utf8_lossy(b.split(|x| *x == 0).next().unwrap_or_default()).into_owned();
            let n = nome_seguro(n.rsplit('/').next().unwrap_or_default());
            if n.is_empty() {
                return None;
            }
            p.arquivos.push(n);
        }
    }
    Some(p)
}

fn variante(p: &Pedido, r: &Resposta) -> glib::Variant {
    let d = glib::VariantDict::new(None);
    if r.ok {
        d.insert_value("uris", &r.uris.to_variant());
        if !r.opcoes.is_empty() {
            d.insert_value("choices", &r.opcoes.to_variant());
        }
        if let Some(f) = r.filtro.and_then(|k| p.filtros.get(k)) {
            d.insert_value("current_filter", &f.to_variant());
        }
        if matches!(p.tipo, Tipo::Abrir | Tipo::Pasta) {
            d.insert_value("writable", &true.to_variant());
        }
    }
    glib::Variant::tuple_from_iter([(!r.ok as u32).to_variant(), d.end()])
}

/// O Gurim Files é o gerenciador padrão, e a pessoa não desligou esta janela?
fn somos_nos() -> bool {
    gio::AppInfo::default_for_type("inode/directory", false).and_then(|a| a.id()).is_some_and(|i| i == format!("{}.desktop", crate::janela::ID)) && crate::janela::janela_ligada()
}

/// Um pedido em andamento: o que fechar se o programa desistir.
#[derive(Default)]
struct Vez {
    filho: Option<gio::Subprocess>,
    reserva: Option<&'static str>,
    fechado: bool,
}

struct Servico {
    programa: PathBuf,
    vezes: RefCell<HashMap<String, Rc<RefCell<Vez>>>>,
}

impl Servico {
    /// Abre a janela e espera a resposta. `None`: a janela não funcionou.
    async fn janela(&self, p: &Pedido, vez: &Rc<RefCell<Vez>>) -> Option<Resposta> {
        let f = gio::Subprocess::newv(&[self.programa.as_os_str(), "--escolher".as_ref()], gio::SubprocessFlags::STDIN_PIPE | gio::SubprocessFlags::STDOUT_PIPE).ok()?;
        vez.borrow_mut().filho = Some(f.clone());
        let r = self.conversar(&f, p).await;
        if r.is_none() {
            f.force_exit();
        }
        vez.borrow_mut().filho = None;
        r
    }
    async fn conversar(&self, f: &gio::Subprocess, p: &Pedido) -> Option<Resposta> {
        let mut t = serde_json::to_vec(p).ok()?;
        t.push(b'\n');
        let s = f.stdin_pipe()?;
        let l = gio::DataInputStream::new(&f.stdout_pipe()?);
        let linha = || async { l.read_line_utf8_future(glib::Priority::DEFAULT).await.ok().flatten() };
        glib::future_with_timeout(ESPERA, async {
            s.write_all_future(t, glib::Priority::DEFAULT).await.ok()?;
            s.close_future(glib::Priority::DEFAULT).await.ok()?;
            while linha().await? != "pronto" {}
            Some(())
        }).await.ok()??;
        // Daqui em diante a pessoa escolhe com calma.
        loop {
            let t = linha().await?;
            if t.starts_with('{') {
                return serde_json::from_str(&t).ok();
            }
        }
    }

    async fn reserva(&self, con: &gio::DBusConnection, metodo: &str, v: &glib::Variant, vez: &Rc<RefCell<Vez>>) -> Result<glib::Variant, glib::Error> {
        let mut erro = None;
        for quem in RESERVAS {
            vez.borrow_mut().reserva = Some(quem);
            match con.call_future(Some(quem), CAMINHO, TELA, metodo, Some(v), None, gio::DBusCallFlags::NONE, i32::MAX).await {
                Ok(r) => return Ok(r),
                Err(e) => {
                    eprintln!("gurim-files: {quem}: {}", e.message());
                    erro = Some(e);
                }
            }
            if vez.borrow().fechado {
                break;
            }
        }
        Err(erro.unwrap_or_else(|| glib::Error::new(gio::IOErrorEnum::Failed, "sem janela de arquivos")))
    }

    async fn atender(self: Rc<Self>, con: gio::DBusConnection, metodo: String, v: glib::Variant, inv: gio::DBusMethodInvocation) {
        let id = v.child_value(0).str().unwrap_or_default().to_string();
        let vez = Rc::new(RefCell::new(Vez::default()));
        self.vezes.borrow_mut().insert(id.clone(), vez.clone());
        // O programa que pediu pode desistir.
        let (v1, c1, id1) = (vez.clone(), con.clone(), id.clone());
        let no = gio::DBusNodeInfo::for_xml(XML).expect("xml");
        let reg = no.lookup_interface(PEDIDO).and_then(|i| con.register_object(&id, &i).method_call(move |_, _, _, _, _, _, inv| {
            let mut z = v1.borrow_mut();
            z.fechado = true;
            if let Some(f) = &z.filho {
                f.force_exit();
            } else if let Some(q) = z.reserva {
                c1.call(Some(q), &id1, PEDIDO, "Close", None, None, gio::DBusCallFlags::NONE, 5000, gio::Cancellable::NONE, |_| {});
            }
            inv.return_value(None);
        }).build().ok());
        let mut r = None;
        if somos_nos() {
            if let Some(p) = ler_pedido(&metodo, &v) {
                r = self.janela(&p, &vez).await.map(|r| variante(&p, &r));
            }
        }
        if r.is_none() && vez.borrow().fechado {
            r = Some(variante(&Pedido::default(), &Resposta::default()));
        }
        let r = match r { Some(r) => Ok(r), None => self.reserva(&con, &metodo, &v, &vez).await };
        inv.return_result(r.map(Some));
        self.vezes.borrow_mut().remove(&id);
        if let Some(k) = reg {
            let _ = con.unregister_object(k);
        }
    }
}

/// Fica à espera dos pedidos, sem abrir a tela.
pub fn servir() -> glib::ExitCode {
    // Guardado agora: depois de uma atualização, o caminho do processo em uso deixa de existir.
    let Ok(programa) = std::env::current_exe() else { return glib::ExitCode::FAILURE };
    let s = Rc::new(Servico { programa, vezes: Default::default() });
    let laco = glib::MainLoop::new(None, false);
    let con = match gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
        Ok(c) => c,
        Err(e) => { eprintln!("gurim-files: {}", e.message()); return glib::ExitCode::FAILURE }
    };
    let no = gio::DBusNodeInfo::for_xml(XML).expect("xml");
    let iface = no.lookup_interface(TELA).expect("interface");
    let ok = con.register_object(CAMINHO, &iface).method_call(move |con, _, _, _, metodo, v, inv| {
        glib::MainContext::default().spawn_local(s.clone().atender(con, metodo.to_string(), v, inv));
    }).property(|_, _, _, _, _| 4u32.to_variant()).build();
    if let Err(e) = ok {
        eprintln!("gurim-files: {}", e.message());
        return glib::ExitCode::FAILURE;
    }
    let l = laco.clone();
    let dono = gio::bus_own_name_on_connection(&con, NOME, gio::BusNameOwnerFlags::NONE, |_, _| {}, move |_, _| l.quit());
    laco.run();
    gio::bus_unown_name(dono);
    glib::ExitCode::SUCCESS
}

/// `*.png`, `IMG_????.jp[e]g`: compara sem diferenciar maiúsculas, como os programas esperam.
pub fn combina(padrao: &str, nome: &str) -> bool {
    let p: Vec<char> = padrao.chars().flat_map(char::to_lowercase).collect();
    let n: Vec<char> = nome.chars().flat_map(char::to_lowercase).collect();
    // Uma posição do padrão, contra um caractere: quanto andar, se combinou.
    let um = |i: usize, c: char| -> Option<usize> {
        match p[i] {
            '?' => Some(1),
            '[' => match p[i + 1..].iter().skip(1).position(|x| *x == ']') {
                Some(k) => {
                    let d = &p[i + 1..i + 2 + k];
                    let (nao, d) = if matches!(d[0], '!' | '^') && d.len() > 1 { (true, &d[1..]) } else { (false, d) };
                    let (mut j, mut tem) = (0, false);
                    while j < d.len() {
                        if j + 2 < d.len() && d[j + 1] == '-' { tem |= (d[j]..=d[j + 2]).contains(&c); j += 3 } else { tem |= d[j] == c; j += 1 }
                    }
                    (tem != nao).then_some(k + 3)
                }
                None => (c == '[').then_some(1),
            },
            x => (x == c).then_some(1),
        }
    };
    let (mut i, mut j, mut volta) = (0, 0, None);
    while j < n.len() {
        if i < p.len() && p[i] == '*' {
            volta = Some((i + 1, j));
            i += 1;
        } else if let Some(k) = (i < p.len()).then(|| um(i, n[j])).flatten() {
            i += k;
            j += 1;
        } else if let Some((a, b)) = volta {
            volta = Some((a, b + 1));
            (i, j) = (a, b + 1);
        } else {
            return false;
        }
    }
    p[i..].iter().all(|x| *x == '*')
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn padroes() {
        for (p, n, r) in [("*.png", "a.PNG", true), ("*.[pP][nN][gG]", "foto.png", true), ("*", "", true), ("*.png", "png", false), ("a?c*", "abcdef", true), ("*.tar.*", "x.tar.tar.gz", true),
            ("[a-c]1", "b1", true), ("[!a-c]1", "b1", false), ("[", "[", true), ("*.[", "a.[", true), ("[]", "[]", true), ("", "a", false), ("a[", "ab", false), ("*.jp[e]g", "ÇÃO.JPEG", true)] {
            assert_eq!(combina(p, n), r, "{p} {n}");
        }
        assert!(!combina(&"*a".repeat(60), &"b".repeat(4000)));
    }
    #[test]
    fn nomes() {
        assert_eq!(nome_seguro("../../etc/passwd"), ".._.._etc_passwd");
        assert_eq!(nome_seguro("foto\u{202e}gnp.exe"), "fotognp.exe");
        assert_eq!(nome_seguro(".."), "");
        let n = nome_seguro(&format!("{}.pdf", "ã".repeat(300)));
        assert!(n.len() <= 255 && n.ends_with(".pdf"));
    }
    #[test]
    fn pedido() {
        let o = glib::VariantDict::new(None);
        o.insert_value("multiple", &true.to_variant());
        o.insert_value("filters", &vec![("Fotos".to_string(), vec![(0u32, "*.png".to_string()), (1, "image/jpeg".into()), (9, "x".into())])].to_variant());
        o.insert_value("current_folder", &b"/home/x\0".to_vec().to_variant());
        let v = glib::Variant::tuple_from_iter([glib::variant::ObjectPath::try_from("/a/b").unwrap().to_variant(), "app".to_variant(), "".to_variant(), "Abrir".to_variant(), o.end()]);
        let p = ler_pedido("OpenFile", &v).unwrap();
        assert!(p.varios && p.tipo == Tipo::Abrir && p.filtros[0].1.len() == 2);
        assert_eq!(p.pasta, Some("/home/x".into()));
        let r = variante(&p, &Resposta { ok: true, uris: vec!["file:///a".into()], filtro: Some(0), opcoes: vec![] });
        assert_eq!(r.type_().as_str(), "(ua{sv})");
        assert_eq!(r.child_value(0).get::<u32>(), Some(0));
        assert!(ler_pedido("Outro", &v).is_none());
    }
}
