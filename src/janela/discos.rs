//! Discos pelo UDisks2, o serviço do sistema. Este programa nunca grava direto num disco: pede ao serviço, e a senha
//! de administrador, quando precisa, é pedida pela janela do próprio sistema.
use super::comum::*;
use super::menu::Menu;
use super::{acoes, dialogos, fundo, Janela};
use gtk::prelude::*;
use gtk::{gio, glib};
use glib::variant::ObjectPath;
use glib::Variant;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const S: &str = "org.freedesktop.UDisks2";
type Props = HashMap<String, Variant>;
type Objetos = HashMap<ObjectPath, HashMap<String, Props>>;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Disco {
    pub obj: String,
    pub unidade: String,
    pub dev: String,
    pub nome: String,
    pub fs: String,
    pub uuid: String,
    pub tamanho: u64,
    pub onde: Vec<PathBuf>,
    pub modelo: String,
    pub serie: String,
    pub ssd: bool,
    pub tira: bool,
    pub so_leitura: bool,
    /// Faz parte do disco onde o sistema está. Nunca pode ser formatado por aqui.
    pub sistema: bool,
    pub cripto: bool,
    /// Registrado no /etc/fstab ou no crypttab: o computador conta com ele para ligar.
    pub fixo: bool,
    /// O aparelho trancado de onde este saiu, quando foi aberto com senha.
    pub base: String,
    /// Deve aparecer para a pessoa.
    pub mostra: bool,
}
impl Disco {
    /// Onde a pessoa encontra os arquivos dele.
    pub fn lugar(&self) -> Option<&PathBuf> {
        self.onde.iter().find(|p| lugar_comum(p))
    }
    /// Disco inteiro sem nada que o sistema reconheça: novo, ou com um formato de outro sistema.
    pub fn cru(&self) -> bool {
        self.fs.is_empty()
    }
}
/// Um lugar da pessoa, e não uma peça do sistema.
pub fn lugar_comum(p: &Path) -> bool {
    !["/", "/home", "/opt", "/srv"].iter().any(|x| p == Path::new(x))
        && (p.starts_with("/run/media") || !["/boot", "/efi", "/usr", "/var", "/etc", "/root", "/snap", "/run", "/sys", "/proc", "/dev", "/tmp"].iter().any(|x| p.starts_with(x)))
}

fn txt(p: &Props, k: &str) -> String {
    p.get(k).and_then(|v| v.get::<String>().or_else(|| v.get::<ObjectPath>().map(|o| o.as_str().to_string()))).unwrap_or_default()
}
fn bin(v: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::OsStr::from_bytes(v.strip_suffix(b"\0").unwrap_or(v)).into()
}
fn sim(p: &Props, k: &str) -> bool {
    p.get(k).and_then(|v| v.get()).unwrap_or(false)
}

fn do_sistema_op(p: &Path) -> bool {
    p == Path::new("/") || ["/boot", "/home", "/usr", "/var", "/opt", "/srv"].iter().any(|x| p.starts_with(x))
}

/// Monta a lista a partir do que o serviço informou. Fica separada para poder ser testada.
fn montar(o: &Objetos) -> Vec<Disco> {
    let bloco = |c: &str| o.iter().find(|(k, _)| k.as_str() == c).and_then(|(_, i)| i.get("org.freedesktop.UDisks2.Block"));
    // Segue a criptografia até o disco de verdade.
    let unidade = |p: &Props| {
        let mut p = p;
        for _ in 0..8 {
            let d = txt(p, "Drive");
            if d.len() > 1 { return d }
            match bloco(&txt(p, "CryptoBackingDevice")) { Some(x) => p = x, None => break }
        }
        String::new()
    };
    let tem = |i: &HashMap<String, Props>, n: &str| i.contains_key(&format!("org.freedesktop.UDisks2.{n}"));
    let bases: Vec<String> = o.values().filter_map(|i| i.get("org.freedesktop.UDisks2.Block")).map(|b| txt(b, "CryptoBackingDevice")).filter(|x| x.len() > 1).collect();
    let mut v = vec![];
    let (mut do_so, mut duvida) = (vec![], false);
    for (c, i) in o {
        let Some(b) = i.get("org.freedesktop.UDisks2.Block") else { continue };
        let onde: Vec<PathBuf> = i.get("org.freedesktop.UDisks2.Filesystem").and_then(|f| f.get("MountPoints")).and_then(|v| v.get::<Vec<Vec<u8>>>()).unwrap_or_default().iter().map(|x| bin(x)).collect();
        let un = unidade(b);
        let troca = i.get("org.freedesktop.UDisks2.Swapspace").is_some_and(|s| sim(s, "Active"));
        if onde.iter().any(|p| do_sistema_op(p)) || troca {
            // LVM e RAID escondem o disco de verdade: na dúvida, só pendrive pode ser formatado.
            if un.is_empty() { duvida |= !txt(b, "IdUsage").is_empty() || !onde.is_empty() } else { do_so.push(un.clone()) }
        }
        let d = o.iter().find(|(k, _)| k.as_str() == un).and_then(|(_, i)| i.get("org.freedesktop.UDisks2.Drive"));
        let g = |k: &str| d.map(|d| txt(d, k)).unwrap_or_default();
        // Conferido chave por chave: “x-gvfs-hide” é o pedido de quem montou o computador para não mostrar o disco.
        let conf: Vec<(String, Props)> = b.get("Configuration").and_then(|v| v.get()).unwrap_or_default();
        let campo = |k: &str| conf.iter().filter_map(|(_, p)| p.get(k).and_then(|v| v.get::<Vec<u8>>())).map(|x| bin(&x)).collect::<Vec<_>>();
        let escondido = campo("opts").iter().any(|x| x.to_string_lossy().split(',').any(|x| x == "x-gvfs-hide"));
        let (uso, fs, aparelho) = (txt(b, "IdUsage"), txt(b, "IdType"), b.get("Device").and_then(|v| v.get::<Vec<u8>>()).map(|x| bin(&x).to_string_lossy().into_owned()).unwrap_or_default());
        let tam: u64 = b.get("Size").and_then(|v| v.get()).unwrap_or(0);
        let mostra = !escondido && !onde.iter().any(|p| p == Path::new("/")) && if onde.is_empty() {
            !sim(b, "HintIgnore") && tam > 0 && campo("dir").iter().all(|p| lugar_comum(p)) && match uso.as_str() {
                "filesystem" => !fs.ends_with("_member"),
                "crypto" => !bases.iter().any(|x| x == c.as_str()),
                // Peças de RAID e LVM têm uso próprio e ficam de fora.
                "" => fs.is_empty() && d.is_some() && !aparelho.starts_with("/dev/sr") && !tem(i, "PartitionTable") && !tem(i, "Partition"),
                _ => false,
            }
        } else {
            onde.iter().any(|p| lugar_comum(p))
        };
        v.push(Disco {
            fixo: !conf.is_empty(), mostra, base: bloco(&txt(b, "CryptoBackingDevice")).and_then(|b| b.get("Device")).and_then(|v| v.get::<Vec<u8>>()).map(|x| bin(&x).to_string_lossy().into_owned()).unwrap_or_default(),
            obj: c.as_str().into(), dev: aparelho, nome: limpo(&txt(b, "IdLabel")), fs, uuid: txt(b, "IdUUID"),
            tamanho: tam, onde, modelo: limpo(format!("{} {}", g("Vendor"), g("Model")).trim()), serie: limpo(&g("Serial")),
            ssd: d.is_some_and(|d| d.get("RotationRate").and_then(|v| v.get::<i32>()) == Some(0)), tira: d.is_some_and(|d| sim(d, "Removable") || txt(d, "ConnectionBus") == "usb"),
            so_leitura: sim(b, "ReadOnly"), sistema: false, cripto: tem(i, "Encrypted"), unidade: un,
        });
    }
    for d in &mut v {
        d.sistema = do_so.contains(&d.unidade) || d.unidade.is_empty() || duvida && !d.tira;
    }
    v
}

async fn barramento() -> Result<gio::DBusConnection, glib::Error> {
    gio::bus_get_future(gio::BusType::System).await
}

async fn chamar(obj: &str, iface: &str, metodo: &str, p: Option<Variant>, longo: bool) -> Result<Variant, glib::Error> {
    let r = barramento().await?.call_future(Some(S), obj, iface, metodo, p.as_ref(), None, gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION, if longo { i32::MAX } else { 120_000 }).await;
    r.map_err(|mut e| { gio::DBusError::strip_remote_error(&mut e); e })
}

pub async fn todos() -> Vec<Disco> {
    chamar("/org/freedesktop/UDisks2", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects", None, false).await.ok()
        .and_then(|v| v.child_value(0).get::<Objetos>()).map(|o| montar(&o)).unwrap_or_default()
}

thread_local! {
    static LISTA: RefCell<Vec<Disco>> = const { RefCell::new(vec![]) };
    static REDE: RefCell<Vec<PathBuf>> = const { RefCell::new(vec![]) };
    static VEZ: Cell<u32> = const { Cell::new(0) };
}
/// Os discos que o sistema conhece, como estavam no último aviso dele.
pub fn conhecidos() -> Vec<Disco> {
    LISTA.with_borrow(|l| l.clone())
}
/// Pastas de rede e de nuvem ligadas pelo sistema (fstab, rclone, sshfs).
pub fn de_rede() -> Vec<PathBuf> {
    REDE.with_borrow(|l| l.clone())
}
/// Lê de /proc/self/mountinfo o que não é disco: rede, nuvem e ZFS. O segundo valor diz se é rede.
fn ligados(t: &str) -> Vec<(PathBuf, bool)> {
    let mut v: Vec<(PathBuf, bool)> = t.lines().filter_map(|l| {
        let (a, b) = l.split_once(" - ")?;
        let fs = b.split(' ').next()?;
        let rede = ["nfs", "nfs4", "cifs", "smb3", "ceph", "glusterfs", "davfs", "fuse.sshfs", "fuse.rclone", "fuse.davfs2", "fuse.glusterfs", "fuse.s3fs"].contains(&fs);
        if !rede && !["zfs", "bcachefs", "fuse.mergerfs", "virtiofs", "9p"].contains(&fs) { return None }
        // Espaços e barras vêm escritos em octal.
        let mut p = vec![];
        let c = a.split(' ').nth(4)?.as_bytes();
        let mut i = 0;
        while i < c.len() {
            let o = (c[i] == b'\\').then(|| c.get(i + 1..i + 4)).flatten().and_then(|x| std::str::from_utf8(x).ok()).and_then(|x| u8::from_str_radix(x, 8).ok());
            p.push(o.unwrap_or(c[i]));
            i += if o.is_some() { 4 } else { 1 };
        }
        Some((bin(&p), rede)).filter(|(p, _)| lugar_comum(p))
    }).collect();
    v.sort();
    v.dedup();
    v
}
pub fn outros() -> Vec<(PathBuf, bool)> {
    std::fs::read_to_string("/proc/self/mountinfo").map(|t| ligados(&t)).unwrap_or_default()
}

/// Lê tudo de novo e só refaz a tela quando algo mudou de verdade.
fn reler() {
    let n = VEZ.get() + 1;
    VEZ.set(n);
    // Ligar um disco gera uma rajada de avisos: junta todos num só.
    glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
        if VEZ.get() != n { return }
        glib::spawn_future_local(async move {
            let mut v = todos().await;
            v.sort_by(|a, b| a.dev.cmp(&b.dev));
            let rede: Vec<PathBuf> = outros().into_iter().filter(|x| x.1).map(|x| x.0).collect();
            if REDE.replace(rede.clone()) != rede || LISTA.replace(v.clone()) != v {
                super::lateral::externos();
                super::refazer_laterais();
                super::paginas();
            }
        });
    });
}
/// Acompanha o serviço de discos: tudo o que é ligado, tirado, montado ou formatado chega por aqui.
pub fn acompanhar() {
    REDE.set(outros().into_iter().filter(|x| x.1).map(|x| x.0).collect());
    reler();
    glib::spawn_future_local(async {
        let Ok(c) = barramento().await else { return };
        for (i, m) in [("org.freedesktop.DBus.ObjectManager", "InterfacesAdded"), ("org.freedesktop.DBus.ObjectManager", "InterfacesRemoved"), ("org.freedesktop.DBus.Properties", "PropertiesChanged")] {
            std::mem::forget(c.subscribe_to_signal(Some(S), Some(i), Some(m), None, None, gio::DBusSignalFlags::NONE, |_| reler()));
        }
        // O serviço pode cair e voltar.
        std::mem::forget(c.subscribe_to_signal(Some("org.freedesktop.DBus"), Some("org.freedesktop.DBus"), Some("NameOwnerChanged"), None, Some(S), gio::DBusSignalFlags::NONE, |_| reler()));
        reler();
    });
}

/// O disco montado neste lugar, ou o de mesmo aparelho.
pub async fn achar(local: Option<PathBuf>, dev: Option<String>) -> Option<Disco> {
    todos().await.into_iter().find(|d| dev.as_ref().is_some_and(|x| *x == d.dev) || local.as_ref().is_some_and(|l| d.onde.contains(l)))
}

fn opcoes() -> Props {
    Props::new()
}
const SEM_PERMISSAO: &str = "A permissão não foi dada.";
pub fn explicar(e: &glib::Error) -> String {
    let m = e.message();
    if m.contains("passphrase") || m.contains("Failed to activate device") {
        return "A senha não foi aceita. Tente de novo.".into();
    }
    if m.contains("NotAuthorized") || m.contains("Not authorized") || m.contains("dismissed") {
        return SEM_PERMISSAO.into();
    }
    if ["wrong fs type", "bad superblock", "can't read superblock", "Structure needs cleaning"].iter().any(|x| m.contains(x)) {
        return "O sistema de arquivos deste disco parece ter erros. Nada foi mudado. Use “Verificar erros” no botão direito. Se o disco faz barulho ou some sozinho, copie antes o que é importante.".into();
    }
    if m.contains("target is busy") || m.contains("DeviceBusy") {
        return "O disco está em uso. Feche os programas e as pastas abertas nele e tente de novo.".into();
    }
    m.to_string()
}

async fn desmontar(d: &Disco) -> Result<(), glib::Error> {
    for _ in &d.onde {
        chamar(&d.obj, "org.freedesktop.UDisks2.Filesystem", "Unmount", Some((opcoes(),).to_variant()), true).await?;
    }
    Ok(())
}
async fn conectar(d: &Disco) -> Result<PathBuf, glib::Error> {
    let v = chamar(&d.obj, "org.freedesktop.UDisks2.Filesystem", "Mount", Some((opcoes(),).to_variant()), true).await?;
    Ok(v.child_value(0).get::<String>().unwrap_or_default().into())
}

const WINDOWS: &str = "O Windows foi desligado pela metade (inicialização rápida ou hibernação), ou o disco precisa de conserto. Gravar nele agora poderia estragar arquivos.\n\nPara usar normalmente, ligue o Windows e escolha Reiniciar. Enquanto isso, dá para ver e copiar os arquivos sem mudar nada.\n\nSe este disco não é usado para ligar o Windows, use “Corrigir erros” no botão direito dele.";
/// Conecta e abre. Um disco do Windows que ficou hibernado não pode ser gravado sem risco: aí só a leitura é oferecida.
pub fn abrir(d: Disco, j: &Rc<Janela>) {
    // Solto para ser verificado: ligar agora atrapalharia o trabalho.
    if d.onde.is_empty() && !livre_agora(&d) { return }
    let j = j.clone();
    if d.cru() {
        return dialogos::aviso("Disco sem formato conhecido", &format!("O computador encontrou este disco ({}{}), mas não reconhece o que há nele. Ele pode ser novo, ou ter arquivos de outro sistema.\n\nSe for novo, use “Formatar” no botão direito. Se tiver arquivos, não formate.",
            tamanho(d.tamanho), if d.modelo.is_empty() { String::new() } else { format!(", {}", d.modelo) }));
    }
    if d.cripto {
        return destrancar(d, &j);
    }
    glib::spawn_future_local(async move {
        let ir = |p: PathBuf| {
            let preso = !d.so_leitura && rustix::fs::statvfs(&p).is_ok_and(|s| s.f_flag.contains(rustix::fs::StatVfsMountFlags::RDONLY));
            j.painel().ir(&gio::File::for_path(p));
            if preso && d.fs.starts_with("ntfs") {
                dialogos::aviso("Disco aberto só para leitura", WINDOWS);
            } else if preso {
                super::recado("Disco aberto só para leitura.");
            }
        };
        // Pode ter sido conectado por outro programa neste meio-tempo.
        if let Some(p) = achar(None, Some(d.dev.clone())).await.and_then(|d| d.lugar().cloned()) { return ir(p) }
        let e = match conectar(&d).await { Ok(p) => return ir(p), Err(e) => e };
        let t = explicar(&e);
        if !d.fs.starts_with("ntfs") || t == SEM_PERMISSAO {
            return dialogos::aviso("Não consegui conectar o disco", &t);
        }
        let j1 = j.clone();
        dialogos::perguntar(j.win.upcast_ref(), "Este disco precisa de cuidado", WINDOWS,
            "Abrir só para leitura", "pri", move || {
            let (d, j) = (d.clone(), j1.clone());
            glib::spawn_future_local(async move {
                let o = Props::from([("options".to_string(), "ro".to_variant())]);
                match chamar(&d.obj, "org.freedesktop.UDisks2.Filesystem", "Mount", Some((o,).to_variant()), true).await {
                    Ok(v) => {
                        j.painel().ir(&gio::File::for_path(v.child_value(0).get::<String>().unwrap_or_default()));
                        super::recado("Disco aberto só para leitura.");
                    }
                    Err(e) => dialogos::aviso("Não consegui conectar o disco", &explicar(&e)),
                }
            });
        });
    });
}
/// Abre um disco com senha. Ela vai direto para o serviço de discos e não fica guardada.
fn destrancar(d: Disco, j: &Rc<Janela>) {
    let (w, c) = dialogos::base("Disco com senha", Some(j.win.upcast_ref()), 480, 200);
    c.append(&rotulo(&format!("“{}” está trancado. Escreva a senha dele.", nome_de(&d)), "suave"));
    let s = gtk::PasswordEntry::builder().show_peek_icon(true).activates_default(true).build();
    c.append(&s);
    let p = caixa(gtk::Orientation::Horizontal, 8, "");
    p.set_halign(gtk::Align::End);
    let w1 = w.clone();
    p.append(&bt("Cancelar", "", move |_| w1.close()));
    let (w1, j, s1) = (w.clone(), j.clone(), s.clone());
    let b = bt("Abrir", "pri", move |_| {
        let (d, j, t) = (d.clone(), j.clone(), s1.text().to_string());
        w1.close();
        glib::spawn_future_local(async move {
            match chamar(&d.obj, "org.freedesktop.UDisks2.Encrypted", "Unlock", Some((t, opcoes()).to_variant()), true).await {
                Ok(v) => {
                    let o = v.child_value(0).get::<ObjectPath>().map(|o| o.as_str().to_string());
                    match todos().await.into_iter().find(|x| Some(&x.obj) == o.as_ref()) { Some(x) => abrir(x, &j), None => reler() }
                }
                Err(e) if explicar(&e) == SEM_PERMISSAO => dialogos::aviso("Disco com senha", SEM_PERMISSAO),
                Err(_) => dialogos::aviso("Disco com senha", "Não abriu. Confira a senha e tente de novo."),
            }
        });
    });
    p.append(&b);
    c.append(&p);
    w.set_default_widget(Some(&b));
    w.present();
    s.grab_focus();
}

/// Sai das pastas do disco, para ele poder ser solto.
fn sair(d: &Disco) {
    for p in &d.onde {
        let raiz = gio::File::for_path(p);
        super::cada_painel(|x| if x.local().equal(&raiz) || x.local().has_prefix(&raiz) { x.ir(&gio::File::for_path(glib::home_dir())) });
    }
}

pub fn nome_de(d: &Disco) -> String {
    if d.onde.iter().any(|p| p == Path::new("/")) { "Sistema".into() } else if !d.nome.is_empty() { d.nome.clone() } else if d.cru() { format!("Disco sem formato ({})", tamanho(d.tamanho)) } else { format!("Disco de {}", tamanho(d.tamanho)) }
}

/// As janelas não ficam presas durante um trabalho em disco: aqui é que se evita começar outro no mesmo disco.
fn livre_agora(d: &Disco) -> bool {
    let Some(t) = fundo::no_disco(&d.obj) else { return true };
    dialogos::aviso("Este disco está ocupado", &format!("{t}. Espere terminar ou pare pelo pé da lateral."));
    false
}

/// Janela com o que está acontecendo. Pode ser fechada: o trabalho continua, e o andamento fica na lateral.
fn trabalho(titulo: &str, fazendo: &str, d: &Disco, j: &gtk::Window) -> (Rc<fundo::Obra>, gtk::Label) {
    let (w, c) = dialogos::base(titulo, Some(j), 520, 200);
    let o = fundo::nova(&format!("{fazendo} {}", nome_de(d)), Some(d.obj.clone()), &w, None);
    let l = rotulo("Trabalhando…", "suave");
    l.set_wrap(true);
    l.set_max_width_chars(60);
    c.append(&l);
    let b = gtk::ProgressBar::new();
    c.append(&b);
    let nota = rotulo("Pode fechar esta janela: o trabalho continua, e o andamento fica na lateral.", "suave");
    nota.set_wrap(true);
    nota.set_max_width_chars(60);
    c.append(&nota);
    let o1 = o.clone();
    // Vai e volta: aqui o sistema não informa a porcentagem.
    glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
        if o1.terminou() { return glib::ControlFlow::Break }
        b.pulse();
        o1.andou(-1.0, "Em andamento");
        glib::ControlFlow::Continue
    });
    w.present();
    (o, l)
}

fn terminou(o: &fundo::Obra, titulo: &str, t: &str) {
    o.fechar();
    dialogos::aviso(titulo, t);
    super::refazer_laterais();
}

const MUDOU: &str = "Este não é mais o mesmo disco, ou ele foi retirado. Nada foi mudado.";
/// O disco como está agora, se ainda for o mesmo de quando o menu abriu.
async fn o_mesmo(d: &Disco) -> Option<Disco> {
    todos().await.into_iter().find(|a| (&a.obj, &a.serie, &a.uuid, a.tamanho, &a.dev) == (&d.obj, &d.serie, &d.uuid, d.tamanho, &d.dev))
}
/// Nada mexe num disco enquanto há arquivos sendo gravados.
fn gravando() -> bool {
    let s = super::operacoes::ocupado();
    if s { dialogos::aviso("Espere a operação terminar", "Há arquivos sendo gravados. Tente de novo quando a fila acabar.") }
    s
}

const HIBERNADO: &str = "O Windows está hibernado neste disco, e mexer nele agora poderia estragar o Windows. Nada foi mudado. Ligue o Windows, escolha Reiniciar e tente de novo.";
/// O Windows guardou a memória neste disco? Olha só para leitura. O reparo do sistema recusa esses discos, mas já depois
/// de gravar neles, por isso a pergunta vem antes.
async fn hibernado(d: &Disco) -> Result<bool, glib::Error> {
    let o = Props::from([("options".to_string(), "ro".to_variant())]);
    let v = chamar(&d.obj, "org.freedesktop.UDisks2.Filesystem", "Mount", Some((o,).to_variant()), true).await?;
    let p = PathBuf::from(v.child_value(0).get::<String>().unwrap_or_default());
    let h = gio::spawn_blocking(move || std::fs::read_dir(&p).map(|l| l.flatten().any(|e| {
        e.file_name().eq_ignore_ascii_case("hiberfil.sys") && {
            let mut b = [0u8; 4];
            // Se não der para ler, vale como hibernado.
            std::fs::File::open(e.path()).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b)).is_err_and(|e| e.kind() != std::io::ErrorKind::UnexpectedEof) || b.eq_ignore_ascii_case(b"hibr")
        }
    })).unwrap_or(true)).await.unwrap_or(true);
    chamar(&d.obj, "org.freedesktop.UDisks2.Filesystem", "Unmount", Some((opcoes(),).to_variant()), true).await?;
    Ok(h)
}

/// Verifica ou corrige o sistema de arquivos. O disco é solto antes e volta depois.
pub fn conferir(d: Disco, corrigir: bool, j: gtk::Window) {
    if gravando() || !livre_agora(&d) { return }
    let t = if corrigir { "Corrigir o disco" } else { "Verificar o disco" };
    let n = nome_de(&d);
    dialogos::perguntar(&j.clone(), t, &format!("“{n}” será desconectado por alguns minutos para {}. Feche os arquivos abertos nele.{}", if corrigir { "corrigir os erros" } else { "ser conferido. Nada é mudado" },
        if corrigir { " Se o disco estiver com defeito físico, copie antes o que é importante." } else { "" }), if corrigir { "Corrigir" } else { "Verificar" }, if corrigir { "perigo" } else { "pri" }, move || {
        let (d, j) = (d.clone(), j.clone());
        glib::spawn_future_local(async move {
            let (metodo, consulta) = if corrigir { ("Repair", "CanRepair") } else { ("Check", "CanCheck") };
            let pode = chamar("/org/freedesktop/UDisks2/Manager", "org.freedesktop.UDisks2.Manager", consulta, Some((d.fs.clone(),).to_variant()), false).await;
            let falta = match pode.map(|v| v.child_value(0).get::<(bool, String)>()) {
                Ok(Some((true, _))) => None,
                Ok(Some((_, f))) if !f.is_empty() => Some(format!("Falta o programa “{f}” para este tipo de disco ({}).", d.fs)),
                Ok(_) => Some(format!("O sistema não sabe fazer isso em discos {}.", d.fs)),
                Err(e) => Some(explicar(&e)),
            };
            if let Some(f) = falta {
                return dialogos::aviso(t, &f);
            }
            let Some(d) = o_mesmo(&d).await.filter(|_| !gravando()) else { return dialogos::aviso(t, MUDOU) };
            if !livre_agora(&d) { return }
            let (w, l) = trabalho(t, if corrigir { "Corrigindo" } else { "Verificando" }, &d, &j);
            l.set_label(&format!("Trabalhando em “{}”. Não tire o disco nem desligue o computador.", nome_de(&d)));
            sair(&d);
            let estava = !d.onde.is_empty();
            let r = async { desmontar(&d).await?; if corrigir && d.fs.starts_with("ntfs") && hibernado(&d).await? { return Err(glib::Error::new(gio::IOErrorEnum::Failed, HIBERNADO)) } chamar(&d.obj, "org.freedesktop.UDisks2.Filesystem", metodo, Some((opcoes(),).to_variant()), true).await }.await;
            // Solto pela metade ou não, tenta devolver como estava e conta se não der.
            let volta = if estava && o_mesmo(&d).await.is_some_and(|d| d.onde.is_empty()) { conectar(&d).await.is_ok() } else { true };
            let bom = r.as_ref().ok().and_then(|v| v.child_value(0).get::<bool>());
            let fim = match (r, bom) {
                (Err(e), _) => explicar(&e),
                (_, Some(true)) if corrigir => "Pronto. O disco foi corrigido e está em ordem.".into(),
                (_, Some(true)) => "Nenhum erro encontrado neste disco.".into(),
                _ if corrigir => "Nem todos os erros puderam ser corrigidos. Copie o que é importante para outro disco.".into(),
                _ => "Foram encontrados erros. Use “Corrigir” no menu do disco, depois de copiar o que é importante.".to_string(),
            };
            terminou(&w, t, &if volta { fim } else { format!("{fim}\n\nO disco não voltou a ser conectado. Clique nele na lateral para abrir.") });
        });
    });
}

fn formatar(d: Disco, j: gtk::Window) {
    if gravando() || !livre_agora(&d) { return }
    let (w, c) = dialogos::base("Formatar o disco", Some(&j), 560, 440);
    let k = caixa(gtk::Orientation::Vertical, 3, "cartao perigo");
    k.append(&rotulo("Formatar apaga tudo o que está neste disco.", "erro"));
    k.append(&rotulo(&format!("{} · {} · {} · {}", nome_de(&d), tamanho(d.tamanho), if d.modelo.is_empty() { "modelo desconhecido" } else { &d.modelo }, d.dev), "suave"));
    c.append(&k);
    c.append(&rotulo("USAR EM", "mono"));
    let tipo = Rc::new(Cell::new("exfat"));
    let t1 = tipo.clone();
    let explica = rotulo("Funciona em Linux, Windows, Mac, TVs e celulares. É o melhor para pendrive.", "suave");
    let e1 = explica.clone();
    c.append(&super::preferencias::segmento(&[("Tudo (exFAT)", "exfat"), ("Windows (NTFS)", "ntfs"), ("Só Linux (ext4)", "ext4"), ("Aparelhos antigos (FAT32)", "vfat")], "exfat", move |v| {
        t1.set(v);
        e1.set_label(match v { "ntfs" => "Para discos usados também no Windows.", "ext4" => "O mais seguro para quedas de energia. O Windows não abre.", "vfat" => "Não aceita arquivos com mais de 4 GB.", _ => "Funciona em Linux, Windows, Mac, TVs e celulares. É o melhor para pendrive." });
    }));
    c.append(&explica);
    c.append(&rotulo("NOME NOVO", "mono"));
    let nome = gtk::Entry::builder().text(if d.nome.is_empty() { "DISCO" } else { &d.nome }).max_length(11).build();
    c.append(&nome);
    c.append(&rotulo("PARA CONFIRMAR, ESCREVA “FORMATAR”", "mono"));
    let ok = gtk::Entry::new();
    c.append(&ok);
    let p = caixa(gtk::Orientation::Horizontal, 8, "");
    p.set_halign(gtk::Align::End);
    let w1 = w.clone();
    p.append(&bt("Cancelar", "pri", move |_| w1.close()));
    let w1 = w.clone();
    let vai = bt("Formatar", "perigo", move |_| {
        w1.close();
        let (d, j, f, n) = (d.clone(), j.clone(), tipo.get(), nome.text().to_string());
        glib::spawn_future_local(async move {
            const T: &str = "Formatar o disco";
            // Confere de novo agora: outro disco pode ter tomado o lugar deste desde que o menu abriu.
            let Some(a) = o_mesmo(&d).await.filter(|a| !a.sistema && !a.fixo && !a.so_leitura) else { return dialogos::aviso(T, MUDOU) };
            if gravando() || !livre_agora(&a) { return }
            let (w, l) = trabalho(T, "Formatando", &a, &j);
            l.set_label("Formatando. Não tire o disco nem desligue o computador.");
            sair(&a);
            let mut o = opcoes();
            o.insert("label".into(), n.to_variant());
            o.insert("update-partition-type".into(), true.to_variant());
            if f == "ext4" {
                o.insert("take-ownership".into(), true.to_variant());
            }
            let r = async { desmontar(&a).await?; chamar(&a.obj, "org.freedesktop.UDisks2.Block", "Format", Some((f, o).to_variant()), true).await?; conectar(&a).await }.await;
            terminou(&w, T, &match r { Ok(p) => format!("Pronto. O disco está vazio em {}.", p.display()), Err(e) => explicar(&e) });
        });
    });
    vai.set_sensitive(false);
    let v1 = vai.clone();
    ok.connect_changed(move |e| v1.set_sensitive(e.text().trim().to_uppercase() == "FORMATAR"));
    p.append(&vai);
    let v = caixa(gtk::Orientation::Vertical, 0, "");
    v.set_vexpand(true);
    c.append(&v);
    c.append(&p);
    w.present();
}

fn otimizar(d: Disco, j: gtk::Window) {
    let Some(p) = d.onde.first().cloned() else { return };
    if !livre_agora(&d) { return }
    let (prog, args): (&str, Vec<&std::ffi::OsStr>) = match (d.ssd, d.fs.as_str()) {
        (true, _) => ("fstrim", vec!["-v".as_ref(), p.as_os_str()]),
        (false, "ext4") => ("e4defrag", vec![p.as_os_str()]),
        _ => return dialogos::aviso("Otimizar", &format!("Discos {} deste tipo não precisam de otimização no Linux. Para encontrar erros, use “Verificar”.", d.fs)),
    };
    let (Some(k), Some(prog)) = (do_sistema("pkexec"), do_sistema(prog)) else { return dialogos::aviso("Otimizar", "Falta um programa do sistema para isso.") };
    let mut c = std::process::Command::new(k);
    c.arg(prog).args(args).stdin(std::process::Stdio::null());
    let (w, l) = trabalho("Otimizar o disco", "Otimizando", &d, &j);
    l.set_label(if d.ssd { "Avisando ao SSD quais espaços estão livres. Os arquivos não são tocados." } else { "Juntando pedaços de arquivos espalhados. Pode demorar bastante." });
    glib::spawn_future_local(async move {
        let r = gio::spawn_blocking(move || c.output()).await;
        terminou(&w, "Otimizar o disco", &match r {
            Ok(Ok(o)) if o.status.success() => "Pronto. O disco foi otimizado.".to_string(),
            Ok(Ok(o)) if matches!(o.status.code(), Some(126 | 127)) => "A permissão não foi dada.".into(),
            Ok(Ok(o)) => { let t = String::from_utf8_lossy(&o.stderr).into_owned(); if t.contains("not supported") { "Este disco não aceita essa otimização.".into() } else { t.lines().last().unwrap_or("Não deu certo.").to_string() } }
            _ => "Não consegui começar.".into(),
        });
    });
}

/// Saúde que o próprio disco informa (SMART), em frases simples. O primeiro valor diz se está bem.
async fn saude(d: &Disco) -> (Option<bool>, Vec<(String, String)>) {
    let v = chamar("/org/freedesktop/UDisks2", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects", None, false).await.ok().and_then(|v| v.child_value(0).get::<Objetos>()).unwrap_or_default();
    let Some(i) = v.into_iter().find(|(k, _)| k.as_str() == d.unidade).map(|x| x.1) else { return (None, vec![]) };
    let mut r = vec![];
    let g = |p: &Props, k: &str| p.get(k).cloned();
    if let Some(a) = i.get("org.freedesktop.UDisks2.Drive.Ata").filter(|a| sim(a, "SmartSupported")) {
        let mau = sim(a, "SmartFailing");
        if let Some(t) = g(a, "SmartTemperature").and_then(|v| v.get::<f64>()).filter(|t| *t > 1.0) { r.push(("Temperatura".into(), format!("{:.0} °C", t - 273.15))) }
        if let Some(h) = g(a, "SmartPowerOnSeconds").and_then(|v| v.get::<u64>()).filter(|h| *h > 0) { r.push(("Tempo ligado".into(), format!("{} horas", h / 3600))) }
        let ruins = g(a, "SmartNumBadSectors").and_then(|v| v.get::<i64>()).unwrap_or(-1);
        if ruins >= 0 { r.push(("Blocos ruins".into(), if ruins == 0 { "Nenhum".into() } else { ruins.to_string() })) }
        return (Some(!mau && ruins <= 0), r);
    }
    if let Some(a) = i.get("org.freedesktop.UDisks2.NVMe.Controller") {
        let av = g(a, "SmartCriticalWarning").and_then(|v| v.get::<Vec<String>>()).unwrap_or_default();
        if let Some(t) = g(a, "SmartTemperature").and_then(|v| v.get::<u16>()).filter(|t| *t > 0) { r.push(("Temperatura".into(), format!("{} °C", t as i32 - 273))) }
        if let Some(h) = g(a, "SmartPowerOnHours").and_then(|v| v.get::<u64>()).filter(|h| *h > 0) { r.push(("Tempo ligado".into(), format!("{h} horas"))) }
        if !av.is_empty() { r.push(("Avisos do disco".into(), av.join(", "))) }
        return (Some(av.is_empty()), r);
    }
    (None, r)
}

/// Lê o disco inteiro procurando blocos que não respondem. Só leitura.
fn testar(d: Disco, j: gtk::Window) {
    let (w, c) = dialogos::base("Testar o disco", Some(&j), 600, 380);
    let k = caixa(gtk::Orientation::Vertical, 0, "cartao");
    c.append(&k);
    let l = rotulo("O teste lê o disco inteiro e procura blocos que não respondem. Nada é gravado nem apagado. Num disco grande leva horas: pode fechar esta janela, o teste continua e o andamento fica na lateral.", "suave");
    l.set_wrap(true);
    l.set_max_width_chars(66);
    c.append(&l);
    let b = gtk::ProgressBar::new();
    c.append(&b);
    let v = caixa(gtk::Orientation::Vertical, 0, "");
    v.set_vexpand(true);
    c.append(&v);
    let p = caixa(gtk::Orientation::Horizontal, 8, "");
    p.set_halign(gtk::Align::End);
    let parar = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let w1 = w.downgrade();
    let fechar = bt("Fechar", "", move |_| if let Some(w) = w1.upgrade() { w.close() });
    let p1 = parar.clone();
    let para = bt("Parar", "", move |b| { p1.store(true, std::sync::atomic::Ordering::Relaxed); b.set_sensitive(false) });
    para.set_visible(false);
    let (d1, k1) = (d.clone(), k.downgrade());
    glib::spawn_future_local(async move {
        let (bom, v) = saude(&d1).await;
        let Some(k) = k1.upgrade() else { return };
        super::visao::par(&k, "Disco", &format!("{} · {}", nome_de(&d1), if d1.modelo.is_empty() { &d1.dev } else { &d1.modelo }));
        super::visao::par(&k, "Saúde", match bom { Some(true) => "Boa, segundo o próprio disco", Some(false) => "Ruim: copie seus arquivos para outro disco o quanto antes", None => "Este disco não informa a saúde dele" });
        v.iter().for_each(|(a, b)| super::visao::par(&k, a, b));
    });
    let (l1, b1, para1, w1) = (l.clone(), b.clone(), para.clone(), w.downgrade());
    let comeca = bt("Começar o teste", "pri", move |bot| {
        let Some(w) = w1.upgrade().filter(|_| livre_agora(&d)) else { return };
        bot.set_visible(false);
        para1.set_visible(true);
        let obra = fundo::nova(&format!("Testando {}", nome_de(&d)), Some(d.obj.clone()), &w, Some(parar.clone()));
        let (d, pa, l, b, para) = (d.clone(), parar.clone(), l1.clone(), b1.clone(), para1.clone());
        l.set_label("Esperando a permissão do sistema para ler o disco…");
        glib::spawn_future_local(async move {
            let (l2, o2) = (l.clone(), obra.clone());
            let acabou = move |t: &str| { l.set_label(t); para.set_visible(false); obra.concluir(t) };
            let fd = async {
                let c = barramento().await?;
                let (r, f) = c.call_with_unix_fd_list_future(Some(S), &d.obj, "org.freedesktop.UDisks2.Block", "OpenDevice", Some(&("r", opcoes()).to_variant()), None, gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION, 120_000, gio::UnixFDList::NONE).await?;
                let k = r.child_value(0).get::<glib::variant::Handle>().map_or(0, |h| h.0);
                f.ok_or_else(|| glib::Error::new(gio::IOErrorEnum::Failed, "O sistema não abriu o disco."))?.get(k)
            }.await;
            let fd: OwnedFd = match fd { Ok(f) => f, Err(e) => return acabou(&explicar(&e)) };
            let (tx, rx) = std::sync::mpsc::channel::<(u64, u64, f64, bool)>();
            let total = d.tamanho.max(1);
            std::thread::spawn(move || ler_tudo(&std::fs::File::from(fd), total, &pa, |a, r, v, f| tx.send((a, r, v, f)).is_ok()));
            glib::timeout_add_local(std::time::Duration::from_millis(300), move || {
                let (lido, ruins, vel, fim) = match rx.try_recv() {
                    Ok(x) => rx.try_iter().last().unwrap_or(x),
                    Err(std::sync::mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                    Err(_) => { acabou("O teste parou antes de terminar."); return glib::ControlFlow::Break }
                };
                let f = (lido as f64 / total as f64).min(1.0);
                b.set_fraction(f);
                let r = if ruins == 0 { "nenhum bloco ruim".to_string() } else { plural(ruins as usize, "trecho ruim", "trechos ruins") };
                if !fim {
                    let t = format!("{} de {} · {}/s · {r}", tamanho(lido), tamanho(total), tamanho(vel as u64));
                    l2.set_label(&t);
                    o2.andou(f, &t);
                    return glib::ControlFlow::Continue;
                }
                acabou(&if ruins > 0 { format!("O disco tem {r}. Copie o que é importante para outro disco: ele pode parar de funcionar.") } else if lido >= total { "Teste completo: todos os blocos responderam.".into() } else { format!("Parado em {}: {r} até aqui.", tamanho(lido)) });
                glib::ControlFlow::Break
            });
        });
    });
    p.append(&fechar);
    p.append(&para);
    p.append(&comeca);
    c.append(&p);
    w.present();
}

/// Lê de ponta a ponta. Onde um trecho grande falha, relê em pedaços pequenos para contar só o que está ruim.
fn ler_tudo(f: &std::fs::File, total: u64, parar: &std::sync::atomic::AtomicBool, avisar: impl Fn(u64, u64, f64, bool) -> bool) {
    use std::os::unix::fs::FileExt;
    const G: usize = 4 << 20;
    let (mut b, mut onde, mut ruins) = (vec![0u8; G], 0u64, 0u64);
    let (mut antes, mut em) = (std::time::Instant::now(), 0u64);
    let mut vel = 0.0;
    while onde < total && !parar.load(std::sync::atomic::Ordering::Relaxed) {
        let n = (total - onde).min(G as u64) as usize;
        match f.read_at(&mut b[..n], onde) {
            Ok(0) => break,
            Ok(k) => onde += k as u64,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => {
                for k in (0..n as u64).step_by(64 << 10) {
                    // Num disco com defeito cada pedaço pode levar segundos: o Parar vale no meio.
                    if parar.load(std::sync::atomic::Ordering::Relaxed) { break }
                    if f.read_at(&mut b[..(64 << 10).min(n - k as usize)], onde + k).is_err() { ruins += 1 }
                }
                onde += n as u64;
            }
        }
        // O que já foi lido sai da memória: o teste não toma o lugar dos programas abertos.
        let _ = rustix::fs::fadvise(f, 0, std::num::NonZeroU64::new(onde), rustix::fs::Advice::DontNeed);
        if antes.elapsed().as_millis() > 400 {
            vel = (onde - em) as f64 / antes.elapsed().as_secs_f64();
            (antes, em) = (std::time::Instant::now(), onde);
            if !avisar(onde, ruins, vel, false) { return }
        }
    }
    avisar(onde, ruins, vel, true);
}

pub fn propriedades(d: Disco, j: &gtk::Window) {
    let (w, c) = dialogos::base(&format!("Propriedades de {}", nome_de(&d)), Some(j), 700, 470);
    let h = caixa(gtk::Orientation::Horizontal, 14, "");
    h.set_homogeneous(true);
    h.set_vexpand(true);
    let (e, f) = (caixa(gtk::Orientation::Vertical, 0, "cartao"), caixa(gtk::Orientation::Vertical, 0, "cartao"));
    e.append(&rotulo("ESPAÇO", "mono"));
    use super::visao::par;
    if let Some((l, t)) = d.onde.first().and_then(|p| super::lateral::livre(&gio::File::for_path(p))) {
        let b = gtk::LevelBar::for_interval(0.0, 1.0);
        b.set_value(1.0 - l as f64 / t.max(1) as f64);
        b.set_margin_top(10);
        b.set_margin_bottom(6);
        e.append(&b);
        par(&e, "Usado", &format!("{} ({:.0}%)", tamanho(t - l), 100.0 - l as f64 * 100.0 / t.max(1) as f64));
        par(&e, "Livre", &tamanho(l));
    }
    par(&e, "Tamanho", &tamanho(d.tamanho));
    par(&e, "Formato", if d.fs.is_empty() { "Sem formato" } else { &d.fs });
    par(&e, "Aberto em", &d.onde.first().map(|p| p.to_string_lossy().into_owned()).unwrap_or("Desconectado".into()));
    par(&e, "Gravação", if d.so_leitura { "Só leitura" } else { "Permitida" });
    f.append(&rotulo("APARELHO", "mono"));
    par(&f, "Modelo", if d.modelo.is_empty() { "Não informado" } else { &d.modelo });
    par(&f, "Tipo", match (d.tira, d.ssd) { (true, _) => "Pendrive ou disco externo", (_, true) => "SSD", _ => "Disco rígido (HD)" });
    par(&f, "Endereço", &d.dev);
    par(&f, "Número de série", if d.serie.is_empty() { "Não informado" } else { &d.serie });
    par(&f, "Sistema", if d.sistema { "Sim, o Gurim OS usa este disco" } else { "Não" });
    let (d1, f1) = (d.clone(), f.downgrade());
    glib::spawn_future_local(async move {
        let (b, v) = saude(&d1).await;
        if let (Some(f), Some(b)) = (f1.upgrade(), b) {
            par(&f, "Saúde", if b { "Boa" } else { "Ruim: faça uma cópia dos arquivos" });
            v.iter().for_each(|(k, x)| par(&f, k, x));
        }
    });
    for x in [e, f] {
        h.append(&gtk::ScrolledWindow::builder().child(&x).hscrollbar_policy(gtk::PolicyType::Never).build());
    }
    c.append(&h);
    let p = caixa(gtk::Orientation::Horizontal, 8, "");
    p.set_halign(gtk::Align::End);
    let w1 = w.clone();
    p.append(&bt("Fechar", "pri", move |_| w1.close()));
    c.append(&p);
    w.present();
}

/// Menu do botão direito num disco da lateral ou de “Meu computador”.
pub fn menu(j: &Rc<Janela>, local: Option<PathBuf>, dev: Option<String>, m: Option<gio::Mount>, onde: gtk::Widget, x: f64, y: f64) {
    if super::escolher::ativo() {
        return;
    }
    let j = j.clone();
    glib::spawn_future_local(async move {
        let d = achar(local.clone(), dev).await;
        let k = Menu::novo();
        let w: gtk::Window = j.win.clone().upcast();
        k.rotulo(&d.as_ref().map(nome_de).or(m.as_ref().map(|m| limpo(&m.name()))).unwrap_or("Disco".into()));
        let raiz = m.as_ref().map(|m| m.default_location()).or(local.map(gio::File::for_path));
        if let Some(f) = raiz.clone().filter(|_| m.is_some() || d.as_ref().is_some_and(|d| !d.onde.is_empty())) {
            let (j1, f1) = (j.clone(), f.clone());
            k.item("document-open", "Abrir", "", move || j1.painel().ir(&f1));
            let j1 = j.clone();
            k.item("tab-new", "Abrir em nova aba", "", move || j1.nova_aba(&f));
        } else if let Some(d) = d.clone().filter(|d| !d.cru()) {
            let j1 = j.clone();
            k.item("document-open", "Conectar e abrir", "", move || {
                abrir(d.clone(), &j1);
            });
        }
        if let Some(d) = d.clone().filter(|d| m.is_none() && !d.onde.is_empty() && !d.onde.iter().any(|p| do_sistema_op(p))) {
            k.item("media-eject", "Desconectar com segurança", "", move || {
                soltar_direto(&d);
            });
        }
        if let Some(m) = m.filter(|m| (m.can_unmount() || m.can_eject()) && !d.as_ref().is_some_and(|d| d.onde.iter().any(|p| do_sistema_op(p)))) {
            let j1 = j.clone();
            k.item("media-eject", "Desconectar com segurança", "", move || soltar(&j1, &m));
        }
        if let Some(d) = d {
            let vivo = d.onde.iter().any(|p| do_sistema_op(p));
            k.risco();
            let (d1, w1) = (d.clone(), w.clone());
            k.item("dialog-ok-apply", if vivo { "Verificar erros (disco em uso pelo sistema)" } else { "Verificar erros…" }, "", move || conferir(d1.clone(), false, w1.clone())).set_sensitive(!vivo && !d.cru() && !d.cripto);
            let (d1, w1) = (d.clone(), w.clone());
            k.item("ferramenta", "Corrigir erros…", "", move || conferir(d1.clone(), true, w1.clone())).set_sensitive(!vivo && !d.so_leitura && !d.cru() && !d.cripto);
            let (d1, w1) = (d.clone(), w.clone());
            k.item("velocimetro", "Otimizar", "", move || otimizar(d1.clone(), w1.clone())).set_sensitive(!d.onde.is_empty() && !d.so_leitura);
            let (d1, w1) = (d.clone(), w.clone());
            k.item("escudo", "Testar saúde e blocos ruins…", "", move || testar(d1.clone(), w1.clone()));
            k.risco();
            if let Some(p) = d.onde.first().cloned() {
                k.item("utilities-terminal", "Abrir terminal aqui", "", move || acoes::terminal(&p));
            }
            let (d1, w1) = (d.clone(), w.clone());
            k.item("edit-delete", if d.sistema { "Formatar (bloqueado: disco do sistema)" } else if d.fixo { "Formatar (bloqueado: registrado para ligar com o PC)" } else { "Formatar…" }, "", move || formatar(d1.clone(), w1.clone())).set_sensitive(!d.sistema && !d.fixo && !d.so_leitura);
            k.risco();
            k.item("document-properties", "Propriedades", "", move || propriedades(d.clone(), &w));
        }
        k.abrir(&onde, x, y);
    });
}

/// Solta um disco pelo serviço de discos. De um pendrive com várias partições, solta todas: só assim ele pode ser tirado.
pub fn soltar_direto(d: &Disco) {
    if gravando() || !livre_agora(d) { return }
    let d = d.clone();
    glib::spawn_future_local(async move {
        let v: Vec<Disco> = todos().await.into_iter().filter(|x| !x.onde.is_empty() && (x.obj == d.obj || d.tira && !d.unidade.is_empty() && x.unidade == d.unidade)).collect();
        for x in &v {
            sair(x);
            if let Err(e) = desmontar(x).await { return dialogos::aviso("Ainda está em uso", &explicar(&e)) }
        }
        super::recado(&if d.tira { format!("Pode tirar “{}” com segurança.", nome_de(&d)) } else { format!("“{}” desconectado.", nome_de(&d)) });
    });
}

/// Solta um disco, celular ou servidor, saindo antes das pastas dele.
pub fn soltar(j: &Rc<Janela>, m: &gio::Mount) {
    if super::operacoes::ocupado() {
        return dialogos::aviso("Espere a operação terminar", "Há arquivos sendo gravados. Desconecte quando a fila acabar.");
    }
    let raiz = m.root();
    super::cada_painel(|p| if p.local().has_prefix(&raiz) || p.local().equal(&raiz) { p.ir(&gio::File::for_path(glib::home_dir())) });
    let op = gtk::MountOperation::new(Some(&j.win));
    let (n, rede) = (limpo(&m.name()), !m.root().is_native());
    let fim = move |r: Result<(), glib::Error>| match r {
        Ok(()) => super::recado(&if rede { format!("“{n}” desconectado.") } else { format!("Pode tirar “{n}” com segurança.") }),
        Err(e) if e.matches(gio::IOErrorEnum::FailedHandled) => {}
        Err(e) => dialogos::aviso("Ainda está em uso", e.message()),
    };
    if m.can_eject() { m.eject_with_operation(gio::MountUnmountFlags::NONE, Some(&op), gio::Cancellable::NONE, fim) } else { m.unmount_with_operation(gio::MountUnmountFlags::NONE, Some(&op), gio::Cancellable::NONE, fim) }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn bloco(o: &mut Objetos, n: &str, drive: &str, montado: &str, cripto: &str) {
        let mut b = Props::new();
        b.insert("Drive".into(), ObjectPath::try_from(drive).unwrap().to_variant());
        b.insert("CryptoBackingDevice".into(), ObjectPath::try_from(cripto).unwrap().to_variant());
        b.insert("Device".into(), format!("/dev/{n}\0").as_bytes().to_vec().to_variant());
        b.insert("IdUsage".into(), "filesystem".to_variant());
        b.insert("IdType".into(), "ext4".to_variant());
        b.insert("Size".into(), (1u64 << 30).to_variant());
        let mut i = HashMap::from([("org.freedesktop.UDisks2.Block".to_string(), b)]);
        if !montado.is_empty() {
            i.insert("org.freedesktop.UDisks2.Filesystem".into(), HashMap::from([("MountPoints".to_string(), vec![format!("{montado}\0").into_bytes()].to_variant())]));
        }
        o.insert(ObjectPath::try_from(format!("/b/{n}")).unwrap(), i);
    }
    fn unidade(o: &mut Objetos, n: &str, usb: bool) {
        let d = Props::from([("Removable".to_string(), usb.to_variant())]);
        o.insert(ObjectPath::try_from(n).unwrap(), HashMap::from([("org.freedesktop.UDisks2.Drive".to_string(), d)]));
    }

    #[test]
    fn teste_do_disco_para_quando_mandam() {
        use std::sync::atomic::AtomicBool;
        let f = std::fs::File::from(rustix::fs::memfd_create("disco", rustix::fs::MemfdFlags::CLOEXEC).unwrap());
        let total = (4 << 20) + 19;
        f.set_len(total).unwrap();
        for para in [false, true] {
            let fim = Cell::new(None);
            ler_tudo(&f, total, &AtomicBool::new(para), |l, r, _, f| { if f { fim.set(Some((l, r))) } true });
            assert_eq!(fim.get(), Some((if para { 0 } else { total }, 0)));
        }
    }

    #[test]
    fn quem_aparece() {
        let mut o = Objetos::new();
        unidade(&mut o, "/d/a", false);
        unidade(&mut o, "/d/b", false);
        for (n, m) in [("raiz", "/"), ("efi", "/boot/efi"), ("casa", "/home"), ("mnt", "/mnt/dados"), ("solto", "/jogos"), ("pessoa", "/home/x/HD"), ("srv", "/srv/dados"), ("media", "/run/media/x/A"), ("docker", "/var/lib/docker"), ("livre", "")] {
            bloco(&mut o, n, if m == "/" { "/d/a" } else { "/d/b" }, m, "/");
        }
        let mexe = |o: &mut Objetos, n: &str, k: &str, v: Variant| { o.get_mut(&ObjectPath::try_from(format!("/b/{n}")).unwrap()).unwrap().get_mut("org.freedesktop.UDisks2.Block").unwrap().insert(k.into(), v); };
        for n in ["trancado", "aberto", "novo", "raid", "oculto", "zfs"] { bloco(&mut o, n, "/d/b", "", "/") }
        bloco(&mut o, "claro", "/", "", "/b/aberto");
        for n in ["trancado", "aberto"] { mexe(&mut o, n, "IdUsage", "crypto".to_variant()) }
        mexe(&mut o, "novo", "IdUsage", "".to_variant());
        mexe(&mut o, "novo", "IdType", "".to_variant());
        mexe(&mut o, "raid", "IdUsage", "raid".to_variant());
        mexe(&mut o, "zfs", "IdType", "zfs_member".to_variant());
        mexe(&mut o, "oculto", "HintIgnore", true.to_variant());
        let mut v: Vec<String> = montar(&o).into_iter().filter(|d| d.mostra).map(|d| d.dev[5..].into()).collect();
        v.sort();
        assert_eq!(v, ["claro", "livre", "media", "mnt", "novo", "pessoa", "solto", "srv", "trancado"]);
        // Quem depende do fstab para ligar aparece, mas é marcado.
        let c = vec![("fstab".to_string(), Props::from([("dir".to_string(), b"/mnt/dados\0".to_vec().to_variant()), ("opts".to_string(), b"defaults\0".to_vec().to_variant())]))];
        mexe(&mut o, "livre", "Configuration", c.to_variant());
        assert!(montar(&o).iter().any(|d| d.dev == "/dev/livre" && d.fixo && d.mostra));
        let c = vec![("fstab".to_string(), Props::from([("opts".to_string(), b"defaults,x-gvfs-hide\0".to_vec().to_variant())]))];
        mexe(&mut o, "livre", "Configuration", c.to_variant());
        assert!(montar(&o).iter().any(|d| d.dev == "/dev/livre" && !d.mostra));
    }

    #[test]
    fn rede_e_zfs() {
        let t = "36 25 0:32 / /mnt/nas\\040casa rw shared:1 - cifs //srv/x rw\n37 25 0:33 / / rw - btrfs /dev/sda2 rw\n38 25 0:34 / /tanque rw - zfs tanque rw\n39 25 0:35 / /var/x rw - nfs4 a:/x rw\n40 25 8:1 / /mnt/dados rw - ext4 /dev/sdb1 rw";
        assert_eq!(ligados(t), [(PathBuf::from("/mnt/nas casa"), true), (PathBuf::from("/tanque"), false)]);
    }

    #[test]
    fn disco_do_sistema_nunca_formata() {
        let mut o = Objetos::new();
        unidade(&mut o, "/d/a", false);
        unidade(&mut o, "/d/b", false);
        unidade(&mut o, "/d/u", true);
        bloco(&mut o, "sda1", "/d/a", "/boot/efi", "/");
        bloco(&mut o, "sda2", "/d/a", "", "/");
        bloco(&mut o, "dm0", "/", "/", "/b/sda2");
        bloco(&mut o, "sdb1", "/d/b", "/run/media/x/Dados", "/");
        bloco(&mut o, "sdu1", "/d/u", "", "/");
        let s = |v: &[Disco], n: &str| v.iter().find(|d| d.dev == format!("/dev/{n}")).unwrap().sistema;
        let v = montar(&o);
        assert!(s(&v, "sda1") && s(&v, "sda2") && s(&v, "dm0"));
        assert!(!s(&v, "sdb1") && !s(&v, "sdu1"));
        // Sistema em LVM: não dá para saber em que disco está. Só o pendrive continua liberado.
        bloco(&mut o, "dm0", "/", "/", "/");
        let v = montar(&o);
        assert!(s(&v, "sdb1") && !s(&v, "sdu1"));
    }
}
