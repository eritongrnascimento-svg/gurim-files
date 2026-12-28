//! Pastas abertas como administrador. O programa continua sem poder nenhum: quem lê e grava é o `gvfsd-admin` do sistema,
//! que pede a senha pelo polkit. Só os endereços `admin://` passam por ele, e só dentro deste programa.
use super::comum::*;
use super::{dialogos, recado, Janela};
use crate::motor::{nome_valido, Andamento, Conflito, Controle, Lado, Relatorio, Resposta, Tela, Tipo, PREFIXO};
use gtk::prelude::*;
use gtk::{gio, glib};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const NADA: Option<&gio::Cancellable> = gio::Cancellable::NONE;
const SEM_ATALHO: gio::FileQueryInfoFlags = gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS;

pub fn e(f: &gio::File) -> bool {
    f.has_uri_scheme("admin")
}
/// O mesmo lugar, lido como administrador.
pub fn de(f: &gio::File) -> Option<gio::File> {
    let u = gio::File::for_path(f.path().filter(|_| f.is_native())?).uri();
    Some(gio::File::for_uri(&format!("admin://{}", u.strip_prefix("file://")?)))
}
/// O mesmo lugar, sem o poder de administrador.
pub fn comum(f: &gio::File) -> gio::File {
    match f.uri().strip_prefix("admin://") {
        Some(r) if e(f) => gio::File::for_uri(&format!("file://{r}")),
        _ => f.clone(),
    }
}
pub fn caminho(f: &gio::File) -> PathBuf {
    comum(f).path().or_else(|| f.basename()).unwrap_or_default()
}

/// Pastas sem as quais o sistema não liga. Nem como administrador elas saem do lugar.
fn essencial(p: &Path) -> bool {
    const RAIZ: [&str; 23] = ["bin", "boot", "dev", "etc", "home", "lib", "lib32", "lib64", "libx32", "media", "mnt", "opt", "proc", "root", "run", "sbin", "srv", "sys", "tmp", "usr", "var", "bin.usr-is-merged", "lib.usr-is-merged"];
    const MAIS: [&str; 9] = ["/boot/efi", "/boot/grub", "/etc/pam.d", "/etc/systemd", "/etc/polkit-1", "/etc/apt", "/var/lib", "/var/lib/dpkg", "/run/media"];
    // O caminho de verdade: por um atalho, /x/usr pode ser o /usr.
    let real = p.parent().and_then(|d| d.canonicalize().ok()).and_then(|d| Some(d.join(p.file_name()?))).unwrap_or_else(|| p.to_owned());
    let fixa = |p: &Path| {
        let pai = p.parent();
        pai.is_none() || p.file_name().is_none()
            || pai == Some(Path::new("/")) && p.file_name().is_some_and(|n| RAIZ.iter().any(|x| n == *x))
            || pai == Some(Path::new("/usr")) || pai == Some(Path::new("/home"))
            || MAIS.iter().any(|x| p == Path::new(x))
    };
    fixa(p) || fixa(&real)
}
/// Lugares que não são disco: gravar neles muda o núcleo do sistema.
fn do_nucleo(p: &Path) -> bool {
    let real = p.canonicalize().unwrap_or_else(|_| p.to_owned());
    ["/proc", "/sys", "/dev"].iter().any(|x| p.starts_with(x) || real.starts_with(x))
}
const ESSENCIAL: &str = "O sistema precisa desta pasta para ligar. Ela não pode ser apagada, movida nem trocar de nome por aqui.";
const NUCLEO: &str = "Este lugar é do próprio sistema em funcionamento. Nada é gravado nele por aqui.";

fn erro(e: glib::Error) -> String {
    match e.kind::<gio::IOErrorEnum>() {
        Some(gio::IOErrorEnum::PermissionDenied) => "Sem permissão. A senha de administrador não foi confirmada, ou o sistema protege este item.".into(),
        _ => super::operacoes::erro_gio(e),
    }
}

/// Pede a senha e abre a pasta numa aba nova. A aba que já estava aberta continua como era.
pub fn abrir(j: &Rc<Janela>, f: &gio::File) {
    let Some(a) = de(f) else { return };
    let (j, a1) = (j.clone(), a.clone());
    a.mount_enclosing_volume(gio::MountMountFlags::NONE, None::<&gio::MountOperation>, NADA, move |r| {
        if let Err(e) = r.map_err(|e| e.kind::<gio::IOErrorEnum>().map_or((None, e.message().to_string()), |k| (Some(k), e.message().to_string()))) {
            match e.0 {
                Some(gio::IOErrorEnum::AlreadyMounted) => {}
                Some(gio::IOErrorEnum::NotSupported) => return dialogos::aviso("Não deu para abrir como administrador", "Falta o suporte do sistema (pacote gvfs-backends)."),
                Some(gio::IOErrorEnum::PermissionDenied | gio::IOErrorEnum::Cancelled | gio::IOErrorEnum::FailedHandled) => return recado("A senha não foi confirmada. A pasta continua como estava."),
                _ => return dialogos::aviso("Não deu para abrir como administrador", &limpo(&e.1)),
            }
        }
        // A senha é pedida na primeira leitura: aqui, para a janela não ficar presa esperando por ela.
        glib::spawn_future_local(async move {
            match a1.query_info_future("standard::type", gio::FileQueryInfoFlags::NONE, glib::Priority::DEFAULT).await {
                Ok(_) => j.nova_aba(&a1),
                Err(e) if e.matches(gio::IOErrorEnum::PermissionDenied) => recado("A senha não foi confirmada. A pasta continua como estava."),
                Err(e) => dialogos::aviso("Não deu para abrir como administrador", &erro(e)),
            }
        });
    });
}

/// A faixa que fica em cima da pasta enquanto ela está aberta como administrador.
pub fn faixa(sair: impl Fn() + 'static) -> gtk::Box {
    let b = caixa(gtk::Orientation::Horizontal, 10, "admin");
    b.append(&simbolo("escudo"));
    b.set_tooltip_text(Some("O que você mudar aqui vale para o sistema inteiro e não dá para desfazer. O que você abrir daqui abre sem o poder de administrador."));
    let t = rotulo("Administrador: vale para todo o sistema", "forte");
    t.set_hexpand(true);
    t.set_ellipsize(gtk::pango::EllipsizeMode::End);
    b.append(&t);
    b.append(&bt("Sair", "baixo", move |_| sair()));
    b
}

/// Os aplicativos abrem o arquivo com o poder da pessoa, nunca com o de administrador.
pub fn para_abrir(a: &Arq) -> Option<Arq> {
    if !e(&a.file) {
        return Some(a.clone());
    }
    let f = comum(&a.file);
    let le = f.path().is_some_and(|p| rustix::fs::access(&p, rustix::fs::Access::READ_OK).is_ok());
    if !le {
        dialogos::aviso("Só o administrador lê este arquivo", "Os aplicativos abrem sempre sem o poder de administrador. Para ver o conteúdo, copie o arquivo para uma pasta sua.");
        return None;
    }
    Arq::ler(&f)
}

pub fn criar(pai: &str, nome: &str, pasta: bool) -> Result<PathBuf, String> {
    nome_valido(nome.as_ref())?;
    let pai = gio::File::for_uri(pai);
    if do_nucleo(&caminho(&pai)) {
        return Err(NUCLEO.into());
    }
    let f = pai.child(nome);
    let r = if pasta { f.make_directory(NADA) } else { f.create(gio::FileCreateFlags::NONE, NADA).and_then(|s| s.close(NADA)) };
    r.map_err(|e| if e.matches(gio::IOErrorEnum::Exists) { format!("Já existe “{nome}” nesta pasta.") } else { erro(e) })?;
    // Só o administrador grava no que ele cria.
    f.set_attribute_uint32("unix::mode", if pasta { 0o755 } else { 0o644 }, SEM_ATALHO, NADA).map_err(erro)?;
    Ok(caminho(&f))
}

pub fn renomear(f: &str, nome: &str) -> Result<PathBuf, String> {
    nome_valido(nome.as_ref())?;
    let f = gio::File::for_uri(f);
    let p = caminho(&f);
    if p.file_name().is_some_and(|n| n == nome) {
        return Ok(p);
    }
    if essencial(&p) { return Err(ESSENCIAL.into()) }
    if do_nucleo(&p) { return Err(NUCLEO.into()) }
    let novo = f.parent().ok_or("Lugar inválido.")?.child(nome);
    f.move_(&novo, gio::FileCopyFlags::NOFOLLOW_SYMLINKS | gio::FileCopyFlags::NO_FALLBACK_FOR_MOVE, NADA, None)
        .map_err(|e| if e.matches(gio::IOErrorEnum::Exists) { format!("Já existe “{nome}”. Nada foi trocado.") } else { erro(e) })?;
    Ok(p.with_file_name(nome))
}

/// Apaga um item e o que há dentro dele, sem seguir atalhos. Serve também para servidores e celulares.
pub fn apagar(f: &gio::File, ctl: &Controle) -> Result<(), String> {
    if e(f) {
        let p = caminho(f);
        if essencial(&p) { return Err(ESSENCIAL.into()) }
        if do_nucleo(&p) { return Err(NUCLEO.into()) }
    }
    tirar(f, ctl)
}
fn tirar(f: &gio::File, ctl: &Controle) -> Result<(), String> {
    if ctl.cancelado() {
        return Err("Cancelado antes do fim. O que já tinha saído não volta.".into());
    }
    if !na_lixeira(f) && f.query_file_type(SEM_ATALHO, NADA) == gio::FileType::Directory {
        let l = f.enumerate_children("standard::name", SEM_ATALHO, NADA).map_err(erro)?;
        for i in l {
            tirar(&f.child(i.map_err(erro)?.name()), ctl)?;
        }
    }
    f.delete(NADA).map_err(erro)
}

const DADOS: &str = "standard::type,standard::size,standard::symlink-target,time::modified,unix::mode,unix::uid,unix::gid";

struct Copia<'a> {
    ctl: &'a Controle,
    tela: &'a mut dyn Tela,
    a: Andamento,
    aviso: Instant,
    /// De administrador para administrador: dono e permissões continuam os mesmos.
    donos: bool,
}
impl Copia<'_> {
    fn andar(&mut self, ja: bool) {
        if ja || self.aviso.elapsed() > Duration::from_millis(120) {
            self.aviso = Instant::now();
            self.tela.andamento(&self.a);
        }
    }
    fn passar(&self) -> Result<(), String> {
        while self.ctl.pausado() && !self.ctl.cancelado() {
            std::thread::sleep(Duration::from_millis(80));
        }
        if self.ctl.cancelado() { Err("Cancelado.".into()) } else { Ok(()) }
    }
    fn somar(&mut self, f: &gio::File) {
        let Ok(i) = f.query_info(DADOS, SEM_ATALHO, NADA) else { return };
        self.a.total_itens += 1;
        match i.file_type() {
            gio::FileType::Directory if !self.ctl.cancelado() => {
                for x in f.enumerate_children("standard::name", SEM_ATALHO, NADA).into_iter().flatten().flatten() {
                    self.somar(&f.child(x.name()));
                }
            }
            gio::FileType::Regular => self.a.total_bytes += i.size().max(0) as u64,
            _ => {}
        }
    }
    fn ler(&mut self, f: &gio::File, mut faz: impl FnMut(&[u8]) -> Result<(), String>) -> Result<Option<glib::GString>, String> {
        let r = f.read(NADA).map_err(erro)?;
        let mut k = glib::Checksum::new(glib::ChecksumType::Sha256).ok_or("Falta memória.")?;
        loop {
            self.passar()?;
            let b = r.read_bytes(1 << 20, NADA).map_err(erro)?;
            if b.is_empty() {
                return Ok(k.string().map(Into::into));
            }
            k.update(&b);
            faz(&b)?;
            if !self.a.conferindo { self.a.bytes += b.len() as u64 }
            self.andar(false);
        }
    }
    /// Copia para um nome que ainda não existe. O arquivo é relido e comparado antes de valer.
    fn copiar(&mut self, de: &gio::File, para: &gio::File) -> Result<(), String> {
        self.passar()?;
        let i = de.query_info(DADOS, SEM_ATALHO, NADA).map_err(erro)?;
        self.a.atual = caminho(de).to_string_lossy().into();
        self.a.conferindo = false;
        match i.file_type() {
            gio::FileType::SymbolicLink => {
                para.make_symbolic_link(i.symlink_target().ok_or("Atalho sem destino.")?, NADA).map_err(erro)?;
            }
            gio::FileType::Directory => {
                para.make_directory(NADA).map_err(erro)?;
                for x in de.enumerate_children("standard::name", SEM_ATALHO, NADA).map_err(erro)? {
                    let n = x.map_err(erro)?.name();
                    self.copiar(&de.child(&n), &para.child(&n))?;
                }
                self.jeito(&i, para)?;
            }
            gio::FileType::Regular => {
                let s = para.create(gio::FileCreateFlags::PRIVATE, NADA).map_err(erro)?;
                let a = self.ler(de, |b| s.write_all(b, NADA).map_err(erro).and_then(|(_, e)| e.map_or(Ok(()), |e| Err(erro(e)))))?;
                s.close(NADA).map_err(erro)?;
                self.a.conferindo = true;
                let b = self.ler(para, |_| Ok(()))?;
                self.a.conferindo = false;
                if a.is_none() || a != b {
                    return Err("A cópia ficou diferente do original e foi descartada.".into());
                }
                self.jeito(&i, para)?;
            }
            _ => return Err("Este item não é um arquivo comum e não foi copiado.".into()),
        }
        self.a.itens += 1;
        self.andar(false);
        Ok(())
    }
    /// Permissões e data. O que vem de uma pasta comum chega do administrador, sem que outros possam gravar.
    fn jeito(&self, i: &gio::FileInfo, para: &gio::File) -> Result<(), String> {
        let m = i.attribute_uint32("unix::mode") & 0o7777;
        if e(para) {
            if self.donos {
                dono(i, para)?;
            }
            para.set_attribute_uint32("unix::mode", if self.donos { m } else { m & 0o755 }, SEM_ATALHO, NADA).map_err(erro)?;
        } else {
            // Um pendrive pode não guardar permissões.
            let _ = para.set_attribute_uint32("unix::mode", m & 0o755 | 0o600, SEM_ATALHO, NADA);
        }
        let _ = para.set_attribute_uint64("time::modified", i.attribute_uint64("time::modified"), SEM_ATALHO, NADA);
        Ok(())
    }
}
fn dono(i: &gio::FileInfo, para: &gio::File) -> Result<(), String> {
    for x in ["unix::uid", "unix::gid"] {
        para.set_attribute_uint32(x, i.attribute_uint32(x), SEM_ATALHO, NADA).map_err(erro)?;
    }
    Ok(())
}

fn lado(f: &gio::File, i: &gio::FileInfo) -> Lado {
    Lado { caminho: caminho(f), tamanho: i.size().max(0) as u64, modificado: i.attribute_uint64("time::modified") as i64, pasta: i.file_type() == gio::FileType::Directory }
}

fn outro_nome(d: &gio::File, n: &Path) -> gio::File {
    let (b, e) = (n.file_stem().unwrap_or_default().to_string_lossy(), n.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default());
    (2..).map(|k| d.child(format!("{b} ({k}){e}"))).find(|f| f.query_info("standard::type", SEM_ATALHO, NADA).is_err_and(|e| e.matches(gio::IOErrorEnum::NotFound)) || !f.has_parent(Some(d))).unwrap_or_else(|| d.child(n))
}

/// Copia ou move quando a origem ou o destino é de administrador. Cada item chega com um nome provisório e só recebe o
/// nome final depois de conferido; ao mover, o original só sai no fim.
pub fn levar(tipo: Tipo, itens: &[gio::File], destino: &gio::File, ctl: &Controle, tela: &mut dyn Tela) -> Relatorio {
    let mut rel = Relatorio::default();
    let d = caminho(destino);
    if e(destino) && do_nucleo(&d) {
        rel.erros.push((d, NUCLEO.into()));
        return rel;
    }
    let mut c = Copia { ctl, tela, a: Andamento::default(), aviso: Instant::now(), donos: false };
    itens.iter().for_each(|f| c.somar(f));
    let mut sempre = None;
    for f in itens {
        if ctl.cancelado() {
            break;
        }
        match um(tipo, f, destino, &mut c, &mut sempre) {
            Ok(true) => rel.feitos += 1,
            Ok(false) => rel.pulados += 1,
            Err(_) if ctl.cancelado() => {}
            Err(e) => rel.erros.push((caminho(f), e)),
        }
    }
    rel.cancelado = ctl.cancelado();
    rel
}

fn um(tipo: Tipo, f: &gio::File, destino: &gio::File, c: &mut Copia, sempre: &mut Option<Resposta>) -> Result<bool, String> {
    static VEZ: AtomicU64 = AtomicU64::new(0);
    let (p, d) = (caminho(f), caminho(destino));
    let nome = f.basename().ok_or("Item inválido.")?;
    if !e(f) && f.path().is_none() {
        return Err("Traga este item primeiro para uma pasta do computador.".into());
    }
    if tipo == Tipo::Mover && e(f) {
        if essencial(&p) { return Err(ESSENCIAL.into()) }
        if do_nucleo(&p) { return Err(NUCLEO.into()) }
    }
    let i = f.query_info(DADOS, SEM_ATALHO, NADA).map_err(erro)?;
    if i.file_type() == gio::FileType::Directory && (d.starts_with(&p) || d.canonicalize().is_ok_and(|d| p.canonicalize().is_ok_and(|p| d.starts_with(p)))) {
        return Err("Uma pasta não cabe dentro dela mesma.".into());
    }
    let mesma = p.parent() == Some(d.as_path());
    if mesma && tipo == Tipo::Mover {
        return Ok(false);
    }
    let (mut final_, mut troca) = (destino.child(&nome), None);
    match final_.query_info(DADOS, SEM_ATALHO, NADA) {
        Err(e) if e.matches(gio::IOErrorEnum::NotFound) => {}
        Err(e) => return Err(erro(e)),
        Ok(x) => {
            let pode = !mesma && i.file_type() == gio::FileType::Regular && x.file_type() == gio::FileType::Regular;
            let r = match *sempre {
                _ if mesma => Resposta::ManterDois,
                Some(r) if r != Resposta::Substituir || pode => r,
                _ => {
                    let r = c.tela.conflito(&Conflito { novo: lado(f, &i), atual: lado(&final_, &x), pode_substituir: pode });
                    if r.para_todos { *sempre = Some(r.resposta) }
                    r.resposta
                }
            };
            match r {
                Resposta::Pular => return Ok(false),
                Resposta::Cancelar => { c.ctl.cancelar(); return Ok(false) }
                Resposta::ManterDois => final_ = outro_nome(destino, &nome),
                Resposta::Substituir if pode => troca = Some(x),
                Resposta::Substituir => return Ok(false),
            }
        }
    }
    let sem = gio::FileCopyFlags::NOFOLLOW_SYMLINKS | gio::FileCopyFlags::NO_FALLBACK_FOR_MOVE;
    c.donos = e(f) && e(destino);
    // No mesmo disco, mover é só trocar o endereço.
    if tipo == Tipo::Mover && c.donos && troca.is_none() {
        match f.move_(&final_, sem, NADA, None) {
            Ok(()) => return Ok(true),
            Err(e) if [gio::IOErrorEnum::Exists, gio::IOErrorEnum::PermissionDenied, gio::IOErrorEnum::ReadOnly].iter().any(|k| e.matches(*k)) => return Err(erro(e)),
            Err(_) => {}
        }
    }
    let meio = destino.child(format!("{PREFIXO}{}-{}-{}", std::process::id(), glib::real_time(), VEZ.fetch_add(1, Ordering::Relaxed)));
    let r = c.copiar(f, &meio).and_then(|()| {
        // O arquivo trocado mantém o dono e as permissões que o sistema espera dele.
        if let Some(x) = troca.as_ref().filter(|_| e(destino)) {
            dono(x, &meio)?;
            meio.set_attribute_uint32("unix::mode", x.attribute_uint32("unix::mode") & 0o7777, SEM_ATALHO, NADA).map_err(erro)?;
        }
        // Tudo no disco antes de valer: numa queda de energia sobra o antigo ou o novo, inteiros.
        rustix::fs::sync();
        meio.move_(&final_, if troca.is_some() { sem | gio::FileCopyFlags::OVERWRITE } else { sem }, NADA, None).map_err(erro)
    });
    if let Err(t) = r {
        // Mesmo cancelado, o provisório sai.
        let _ = tirar(&meio, &Controle::default());
        return Err(t);
    }
    rustix::fs::sync();
    if tipo == Tipo::Mover {
        tirar(f, &Controle::default()).map_err(|t| format!("A cópia chegou inteira, mas o original não saiu: {t}"))?;
    }
    Ok(true)
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn enderecos() {
        let f = gio::File::for_path("/etc/a b#ç?");
        let a = de(&f).unwrap();
        assert!(e(&a) && !e(&f) && comum(&a).equal(&f) && comum(&f).equal(&f));
        assert_eq!(caminho(&a), Path::new("/etc/a b#ç?"));
        assert_eq!(caminho(&de(&gio::File::for_path("/")).unwrap()), Path::new("/"));
        assert!(de(&gio::File::for_uri("sftp://x/y")).is_none());
    }
    #[test]
    fn protege_o_sistema() {
        for p in ["/", "/usr", "/etc", "/usr/bin", "/home/ana", "/boot/efi", "/var/lib/dpkg", "/proc"] {
            assert!(essencial(Path::new(p)), "{p}");
        }
        for p in ["/etc/hosts", "/opt/x", "/usr/share/x", "/minha", "/home/ana/x"] {
            assert!(!essencial(Path::new(p)), "{p}");
        }
        assert!(do_nucleo(Path::new("/proc/sys/x")) && do_nucleo(Path::new("/dev/sda")) && !do_nucleo(Path::new("/etc")));
        let d = std::env::temp_dir().join(format!("gurim-files-adm-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::os::unix::fs::symlink("/", d.join("raiz")).unwrap();
        assert!(essencial(&d.join("raiz/usr")) && essencial(&d.join("raiz/usr/bin")) && !essencial(&d.join("raiz")));
        std::fs::remove_dir_all(d).unwrap();
    }
    struct Diz(Resposta);
    impl Tela for Diz {
        fn conflito(&mut self, _: &Conflito) -> crate::motor::Decisao { crate::motor::Decisao { resposta: self.0, para_todos: false } }
        fn andamento(&mut self, _: &Andamento) {}
    }
    /// O mesmo caminho do administrador, numa pasta comum: não precisa de senha.
    #[test]
    fn copia_e_move() {
        let d = std::env::temp_dir().join(format!("gurim-files-lev-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a/sub")).unwrap();
        std::fs::create_dir_all(d.join("b")).unwrap();
        std::fs::write(d.join("a/sub/x"), vec![7u8; 3 << 20]).unwrap();
        std::fs::write(d.join("a/f.txt"), "novo").unwrap();
        std::fs::write(d.join("b/f.txt"), "velho").unwrap();
        std::os::unix::fs::symlink("/nada", d.join("a/sub/l")).unwrap();
        let g = |p: &str| gio::File::for_path(d.join(p));
        let vai = |t, p: &[&str], r| levar(t, &p.iter().map(|x| g(x)).collect::<Vec<_>>(), &g("b"), &Controle::default(), &mut Diz(r));
        let r = vai(Tipo::Copiar, &["a/sub", "a/f.txt"], Resposta::ManterDois);
        assert!(r.erros.is_empty() && r.feitos == 2, "{:?}", r.erros);
        assert_eq!(std::fs::read(d.join("b/sub/x")).unwrap().len(), 3 << 20);
        assert_eq!(std::fs::read_link(d.join("b/sub/l")).unwrap(), Path::new("/nada"));
        assert_eq!((std::fs::read_to_string(d.join("b/f.txt")).unwrap(), std::fs::read_to_string(d.join("b/f (2).txt")).unwrap()), ("velho".into(), "novo".into()));
        assert_eq!(vai(Tipo::Mover, &["a/f.txt"], Resposta::Pular).pulados, 1);
        assert!(d.join("a/f.txt").exists());
        let r = vai(Tipo::Mover, &["a/f.txt"], Resposta::Substituir);
        assert!(r.erros.is_empty() && !d.join("a/f.txt").exists() && std::fs::read_to_string(d.join("b/f.txt")).unwrap() == "novo");
        let r = levar(Tipo::Copiar, &[g("a")], &g("a/sub"), &Controle::default(), &mut Diz(Resposta::Pular));
        assert_eq!(r.erros.len(), 1);
        let c = Controle::default();
        c.cancelar();
        assert!(levar(Tipo::Copiar, &[g("a")], &g("b"), &c, &mut Diz(Resposta::Pular)).cancelado && !d.join("b/a").exists());
        assert!(std::fs::read_dir(d.join("b")).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(PREFIXO)));
        apagar(&g("b"), &Controle::default()).unwrap();
        assert!(!d.join("b").exists() && d.join("a/sub/x").exists());
        std::fs::remove_dir_all(d).unwrap();
    }
}
