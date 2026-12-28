//! Miniaturas e prévias. Nenhuma foto, vídeo ou PDF é aberto dentro do programa: quem abre é um processo
//! isolado (bubblewrap), sem rede, sem acesso às pastas da pessoa e que só enxerga aquele arquivo, em leitura.
//! Ele também não grava nada fora do isolamento: devolve a figura pela saída, e ela é relida por um leitor em Rust.
//! Se o isolamento não funcionar, não há prévia. Nunca existe um caminho "sem isolamento".
use crate::ajudante;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use rustix::fd::AsFd;
use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{IoSlice, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::time::Duration;

const LIMITE_SAIDA: u64 = 64 << 20;

/// Pontos crus (RGBA) de uma figura.
pub struct Bruta { pub l: u32, pub a: u32, pub p: Vec<u8> }

impl Bruta {
    pub fn textura(self) -> gdk::Texture {
        gdk::MemoryTexture::new(self.l as i32, self.a as i32, gdk::MemoryFormat::R8g8b8a8, &glib::Bytes::from_owned(self.p), self.l as usize * 4).upcast()
    }
}

/// Só a própria pessoa lê o que fica guardado: as miniaturas mostram o conteúdo dos arquivos dela.
pub fn pasta_guardada(nome: &str) -> PathBuf {
    let p = glib::user_cache_dir().join("gurim-files");
    let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(p.join(nome));
    p.join(nome)
}

fn pasta_miniaturas() -> &'static Path {
    static P: OnceLock<PathBuf> = OnceLock::new();
    P.get_or_init(|| pasta_guardada("miniaturas"))
}

/// Abre para leitura sem nunca ficar preso num canal (FIFO) nem mexer num aparelho.
pub fn abrir_leitura(p: &Path) -> Option<File> {
    let f = std::fs::OpenOptions::new().read(true).custom_flags((rustix::fs::OFlags::NONBLOCK | rustix::fs::OFlags::NOCTTY).bits() as i32).open(p).ok()?;
    f.metadata().ok()?.is_file().then_some(f)
}

/// Filtro do kernel para o processo isolado: recusa o que um leitor de fotos nunca usa e um ataque usaria.
fn filtro() -> &'static [u8] {
    static F: OnceLock<Vec<u8>> = OnceLock::new();
    F.get_or_init(|| {
        const LD: u16 = 0x20;
        const JEQ: u16 = 0x15;
        const JGE: u16 = 0x35;
        const JSET: u16 = 0x45;
        const RET: u16 = 0x06;
        const MATA: u32 = 0x8000_0000;
        const NAO: u32 = 0x0005_0001; // EPERM
        const SEM: u32 = 0x0005_0026; // ENOSYS
        // socket, ptrace, chaves, montagem, módulos, bpf, perf, io_uring, memória de outro processo, novos isolamentos, relógio…
        const RECUSA: [u32; 49] = [41, 101, 103, 134, 136, 139, 153, 154, 155, 156, 159, 161, 163, 164, 165, 166, 167, 168, 169, 172, 173, 175, 176, 179, 246, 248, 249, 250,
            272, 298, 303, 304, 308, 310, 311, 312, 313, 320, 321, 323, 425, 426, 427, 428, 429, 430, 432, 438, 442];
        let mut v: Vec<(u16, u8, u8, u32)> = vec![
            (LD, 0, 0, 4), (JEQ, 1, 0, 0xC000_003E), (RET, 0, 0, MATA),
            (LD, 0, 0, 0), (JGE, 0, 1, 0x4000_0000), (RET, 0, 0, MATA),
            (JEQ, 0, 1, 435), (RET, 0, 0, SEM), // clone3 esconde as opções: a glibc volta para o clone comum
            (JEQ, 0, 4, 56), (LD, 0, 0, 16), (JSET, 0, 1, 0x7E02_0000), (RET, 0, 0, NAO), (LD, 0, 0, 0),
        ];
        for n in RECUSA {
            v.push((JEQ, 0, 1, n));
            v.push((RET, 0, 0, NAO));
        }
        v.push((RET, 0, 0, 0x7fff_0000));
        v.iter().flat_map(|(c, t, f, k)| [&c.to_ne_bytes()[..], &[*t, *f], &k.to_ne_bytes()].concat()).collect()
    })
}

/// O que um processo isolado pode ver.
pub enum Ver<'a> {
    Arquivo(&'a Path),
    /// Uma pasta inteira, em leitura (verificação de vírus).
    Lugar(&'a Path),
    Nada,
}

/// Monta o comando isolado. `{e}` vira o arquivo de entrada, já dentro do isolamento. `seg` 0 é sem prazo.
/// `extra` são outras pastas do sistema, em leitura.
pub fn isolar(ver: Ver, seg: u32, memoria: u64, extra: &[&str], args: &[&str]) -> Option<Command> {
    let mut dentro = "/e".to_string();
    let mut fds: Vec<OwnedFd> = vec![];
    let mut c = Command::new("/usr/bin/bwrap");
    c.env_clear().args(["--unshare-all", "--unshare-user", "--disable-userns", "--die-with-parent", "--new-session", "--clearenv", "--cap-drop", "ALL"]);
    for (k, v) in [("PATH", "/usr/bin"), ("HOME", "/tmp"), ("LANG", "C.UTF-8")] {
        c.args(["--setenv", k, v]);
    }
    c.args(["--ro-bind", "/usr", "/usr", "--symlink", "usr/bin", "/bin", "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64"]);
    for p in ["/etc/fonts", "/etc/alternatives", "/etc/ld.so.cache", "/var/cache/fontconfig"].iter().chain(extra) {
        c.args(["--ro-bind-try", p, p]);
    }
    c.args(["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"]);
    match ver {
        Ver::Arquivo(p) => {
            // Abre aqui e passa o descritor: o caminho não pode ser trocado por outro no meio.
            let f = abrir_leitura(p)?;
            let ext: String = p.extension().and_then(|e| e.to_str()).unwrap_or("").chars().filter(char::is_ascii_alphanumeric).take(8).collect();
            dentro = format!("/e/arquivo.{ext}");
            c.args(["--dir", "/e", "--ro-bind-fd"]).arg(f.as_raw_fd().to_string()).arg(&dentro);
            fds.push(f.into());
        }
        Ver::Lugar(p) => {
            c.arg("--ro-bind").arg(p).arg("/e");
        }
        Ver::Nada => {}
    }
    let m = rustix::fs::memfd_create("filtro", rustix::fs::MemfdFlags::CLOEXEC).ok()?;
    let mut m = File::from(m);
    m.write_all(filtro()).ok()?;
    std::io::Seek::rewind(&mut m).ok()?;
    c.arg("--seccomp").arg(m.as_raw_fd().to_string());
    fds.push(m.into());
    c.args(["--remount-ro", "/", "--chdir", "/tmp", "--"]);
    if seg > 0 {
        c.args(["/usr/bin/timeout", "-s", "KILL", &seg.to_string()]);
    }
    c.args(["/usr/bin/prlimit", &format!("--as={memoria}"), "--nproc=256", "--core=0", "--nofile=256", &format!("--fsize={LIMITE_SAIDA}")]);
    c.args(args.iter().map(|a| a.replace("{e}", &dentro)));
    // SAFETY: entre o fork e o exec só há chamadas de sistema, que deixam estes descritores passarem para o bwrap.
    unsafe {
        c.pre_exec(move || {
            for f in &fds {
                rustix::io::fcntl_setfd(f, rustix::io::FdFlags::empty())?;
            }
            Ok(())
        });
    }
    c.stdin(Stdio::null()).stderr(Stdio::null());
    Some(c)
}

const GIGA: u64 = 1 << 30;

fn rodar(arquivo: &Path, seg: u32, limite: u64, args: &[&str]) -> Option<Vec<u8>> {
    let mut a = vec!["/usr/bin/nice", "-n", "5"];
    a.extend(args);
    let mut filho = isolar(Ver::Arquivo(arquivo), seg, 3 * GIGA, &[], &a)?.stdout(Stdio::piped()).spawn().ok()?;
    let mut b = Vec::new();
    let leu = filho.stdout.take()?.take(limite).read_to_end(&mut b);
    let r = filho.wait().ok()?;
    (leu.is_ok() && r.success()).then_some(b)
}

/// Relê a figura que veio do isolamento. O leitor é em Rust e tem limite de tamanho.
fn conferir(b: &[u8], lado: u32) -> Option<Bruta> {
    let mut r = image::ImageReader::with_format(std::io::Cursor::new(b), image::ImageFormat::Png);
    let mut k = image::Limits::default();
    k.max_image_width = Some(4096);
    k.max_image_height = Some(4096);
    k.max_alloc = Some(128 << 20);
    r.limits(k);
    let i = r.decode().ok()?;
    let i = if i.width() > lado || i.height() > lado { i.thumbnail(lado, lado) } else { i }.into_rgba8();
    Some(Bruta { l: i.width(), a: i.height(), p: i.into_raw() })
}

pub const EXE: [&str; 6] = ["application/vnd.microsoft.portable-executable", "application/x-ms-dos-executable", "application/x-msdownload", "application/x-dosexec", "application/x-ms-ne-executable", "application/x-msdos-program"];
pub const APPIMAGE: [&str; 2] = ["application/vnd.appimage", "application/x-iso9660-appimage"];

pub fn tem_previa(mime: &str) -> bool {
    (mime.starts_with("image/") && mime != "image/x-xcf") || mime.starts_with("video/") || mime == "application/pdf" || escritorio(mime)
}
/// Além das prévias, os programas mostram o ícone que trazem dentro.
pub fn tem_miniatura(mime: &str) -> bool {
    tem_previa(mime) || EXE.contains(&mime) || APPIMAGE.contains(&mime)
}

fn escritorio(m: &str) -> bool {
    m.starts_with("application/vnd.oasis.opendocument") || m.starts_with("application/vnd.openxmlformats")
}

// ------------------------------------------------------------------ leitor de fotos sempre ligado

/// Um processo isolado que fica à espera. Assim cada foto não paga o preço de ligar um programa.
struct Ajudante { filho: Child, fio: UnixStream }

impl Drop for Ajudante {
    fn drop(&mut self) {
        let _ = self.filho.kill();
        let _ = self.filho.wait();
    }
}

impl Ajudante {
    fn novo() -> Option<Self> {
        let (fio, dele) = UnixStream::pair().ok()?;
        fio.set_read_timeout(Some(Duration::from_secs(12))).ok()?;
        let eu = std::env::current_exe().ok()?;
        let eu = eu.to_str()?;
        let mut c = isolar(Ver::Nada, 0, 3 * GIGA, &[eu], &["/usr/bin/nice", "-n", "5", eu, "--ajudante-de-imagens"])?;
        let filho = c.stdin(OwnedFd::from(dele.try_clone().ok()?)).stdout(OwnedFd::from(dele)).spawn().ok()?;
        Some(Ajudante { filho, fio })
    }
    /// `Err` é o ajudante que caiu ou passou do prazo; `Ok(None)` é uma figura que ele não entende.
    fn pedir(&mut self, f: &File, lado: u32, tipo: u32) -> std::io::Result<Option<Bruta>> {
        let mut p = [0; 8];
        p[..4].copy_from_slice(&lado.to_le_bytes());
        p[4..].copy_from_slice(&tipo.to_le_bytes());
        let mut e = [std::mem::MaybeUninit::uninit(); 64];
        let mut an = SendAncillaryBuffer::new(&mut e);
        let fds = [f.as_fd()];
        an.push(SendAncillaryMessage::ScmRights(&fds));
        rustix::net::sendmsg(&self.fio, &[IoSlice::new(&p)], &mut an, SendFlags::NOSIGNAL)?;
        self.fio.read_exact(&mut p)?;
        let (l, a) = (u32::from_le_bytes(p[..4].try_into().unwrap()), u32::from_le_bytes(p[4..].try_into().unwrap()));
        if l == 0 || a == 0 {
            return Ok(None);
        }
        if l > lado || a > lado {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        let mut b = vec![0; l as usize * a as usize * 4];
        self.fio.read_exact(&mut b)?;
        Ok(Some(Bruta { l, a, p: b }))
    }
}

fn pelo_ajudante(aj: &mut Option<Ajudante>, arquivo: &Path, lado: u32, tipo: u32) -> Option<Bruta> {
    let f = abrir_leitura(arquivo)?;
    if aj.is_none() {
        *aj = Ajudante::novo();
    }
    for vez in 0..2 {
        match aj.as_mut()?.pedir(&f, lado, tipo) {
            Ok(r) => return r,
            // Pode ter caído antes, parado à espera: tenta uma vez com um novo.
            Err(_) => *aj = if vez == 0 { Ajudante::novo() } else { None },
        }
    }
    None
}

const RAPIDAS: [&str; 7] = ["image/jpeg", "image/png", "image/webp", "image/gif", "image/bmp", "image/vnd.microsoft.icon", "image/tiff"];

/// Figura de até `lado` pontos. `pagina` só vale para PDF. Bloqueia: chamar fora da linha da janela.
fn gerar(aj: &mut Option<Ajudante>, arquivo: &Path, mime: &str, lado: u32, pagina: u32) -> Option<Bruta> {
    if EXE.contains(&mime) {
        return pelo_ajudante(aj, arquivo, lado, ajudante::PROGRAMA_WINDOWS);
    }
    if RAPIDAS.contains(&mime) {
        if let Some(b) = pelo_ajudante(aj, arquivo, lado, ajudante::FOTO) {
            return Some(b);
        }
    }
    let l = lado.to_string();
    let escala = format!("scale='min({l},iw)':'min({l},ih)':force_original_aspect_ratio=decrease");
    let pg = pagina.to_string();
    let tenta = |a: &[&str]| rodar(arquivo, 20, LIMITE_SAIDA, a).and_then(|b| conferir(&b, lado));
    let ff = |pre: &[&'static str]| {
        let mut v = vec!["/usr/bin/ffmpeg", "-nostdin", "-v", "error", "-protocol_whitelist", "file,pipe", "-threads", "2"];
        v.extend(pre);
        v.extend(["-i", "{e}", "-an", "-sn", "-dn", "-frames:v", "1", "-vf", &escala, "-c:v", "png", "-compression_level", "1", "-f", "image2pipe", "pipe:1"]);
        tenta(&v)
    };
    match mime {
        "application/pdf" => tenta(&["/usr/bin/pdftocairo", "-png", "-singlefile", "-f", &pg, "-l", &pg, "-scale-to", &l, "{e}", "-"]),
        "image/svg+xml" | "image/svg+xml-compressed" => tenta(&["/usr/bin/rsvg-convert", "-a", "-w", &l, "-h", &l, "{e}"]),
        "image/heif" | "image/heic" | "image/avif" => tenta(&["/bin/sh", "-c", "/usr/bin/heif-thumbnailer -s \"$1\" \"$2\" /tmp/p.png >/dev/null && cat /tmp/p.png", "x", &l, "{e}"]).or_else(|| ff(&[])),
        m if APPIMAGE.contains(&m) => {
            let de = deslocamento(arquivo)?.to_string();
            // Só os ícones da raiz saem do pacote, e só para dentro do isolamento. O programa não é executado.
            tenta(&["/bin/sh", "-c", "unsquashfs -n -q -no-xattrs -o \"$2\" -d /tmp/x \"$3\" .DirIcon '*.png' '*.svg' 'usr/share/icons/hicolor/*/apps/*' 'usr/share/pixmaps/*' >/dev/null 2>&1
                cd /tmp/x || exit 1
                for f in .DirIcon *.png *.svg usr/share/icons/hicolor/256x256/apps/*.png usr/share/icons/hicolor/scalable/apps/*.svg usr/share/icons/hicolor/*/apps/*.png; do
                    [ -s \"$f\" ] || continue
                    rsvg-convert -a -w \"$1\" -h \"$1\" \"$f\" -o /tmp/p.png 2>/dev/null || ffmpeg -nostdin -v error -y -i \"$f\" -frames:v 1 /tmp/p.png || continue
                    cat /tmp/p.png; exit 0
                done; exit 1", "x", &l, &de, "{e}"])
        }
        m if escritorio(m) => tenta(&["/bin/sh", "-c", "/usr/bin/gsf-office-thumbnailer -i \"$2\" -o /tmp/p.png -s \"$1\" && cat /tmp/p.png", "x", &l, "{e}"]),
        m if m.starts_with("video/") => ff(&["-skip_frame", "nokey", "-noaccurate_seek", "-ss", "3"]).or_else(|| ff(&[])),
        _ => ff(&[]),
    }
}

/// Fim da parte ELF de um AppImage: é onde começa o pacote de arquivos dele.
fn deslocamento(p: &Path) -> Option<u64> {
    let mut b = [0; 64];
    abrir_leitura(p)?.read_exact(&mut b).ok()?;
    if &b[..6] != b"\x7fELF\x02\x01" {
        return None;
    }
    let onde = u64::from_le_bytes(b[40..48].try_into().unwrap());
    onde.checked_add(u16::from_le_bytes([b[58], b[59]]) as u64 * u16::from_le_bytes([b[60], b[61]]) as u64)
}

/// Prévia grande, para uma pessoa olhando: tem um ajudante só dela.
pub fn imagem(arquivo: &Path, mime: &str, lado: u32, pagina: u32) -> Option<gdk::Texture> {
    static AJ: Mutex<Option<Ajudante>> = Mutex::new(None);
    if !RAPIDAS.contains(&mime) {
        return gerar(&mut None, arquivo, mime, lado, pagina).map(Bruta::textura);
    }
    gerar(&mut AJ.lock().unwrap_or_else(|e| e.into_inner()), arquivo, mime, lado, pagina).map(Bruta::textura)
}

/// Os pontos da figura, para regravar. Usa um ajudante só para isso: é raro e pesado.
pub fn bruta(arquivo: &Path, mime: &str, lado: u32) -> Option<Bruta> {
    gerar(&mut None, arquivo, mime, lado, 1)
}

/// Texto curto sobre o conteúdo, também lido no isolamento: páginas, duração, lista de um ZIP.
pub fn paginas(arquivo: &Path) -> Option<u32> {
    let t = rodar(arquivo, 10, 4 << 20, &["/usr/bin/pdfinfo", "{e}"])?;
    String::from_utf8_lossy(&t).lines().find_map(|l| l.strip_prefix("Pages:")?.trim().parse().ok())
}

pub fn midia(arquivo: &Path) -> Vec<(String, String)> {
    let Some(t) = rodar(arquivo, 10, 4 << 20, &["/usr/bin/ffprobe", "-v", "error", "-protocol_whitelist", "file", "-show_entries",
        "format=duration:format_tags=title,artist,album:stream=codec_type,codec_name,width,height", "-of", "json", "{e}"]) else { return vec![] };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&t) else { return vec![] };
    let mut r = vec![];
    if let Some(s) = v["format"]["duration"].as_str().and_then(|s| s.parse::<f64>().ok()).filter(|s| *s >= 1.0) {
        let s = s.round() as u64;
        r.push(("Duração".into(), if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }));
    }
    for s in v["streams"].as_array().into_iter().flatten().filter(|s| s["codec_type"] == "video").take(1) {
        if let (Some(l), Some(a)) = (s["width"].as_u64(), s["height"].as_u64()) {
            r.push(("Dimensões".into(), format!("{l} × {a}")));
        }
    }
    for (k, n) in [("title", "Título"), ("artist", "Artista"), ("album", "Álbum")] {
        let g = v["format"]["tags"].as_object().and_then(|o| o.iter().find(|(c, _)| c.eq_ignore_ascii_case(k))).and_then(|(_, v)| v.as_str());
        if let Some(g) = g.filter(|g| !g.is_empty()) {
            r.push((n.into(), g.chars().take(80).collect()));
        }
    }
    r
}

/// (duração em segundos, tem vídeo, tem som). Capa de música não conta como vídeo.
pub fn sonda(arquivo: &Path) -> Option<(f64, bool, bool)> {
    let t = rodar(arquivo, 10, 4 << 20, &["/usr/bin/ffprobe", "-v", "error", "-protocol_whitelist", "file", "-show_entries", "format=duration:stream=codec_type:stream_disposition=attached_pic", "-of", "json", "{e}"])?;
    let v: serde_json::Value = serde_json::from_slice(&t).ok()?;
    let s = v["streams"].as_array()?;
    let (video, som) = (s.iter().any(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1), s.iter().any(|s| s["codec_type"] == "audio"));
    (video || som).then(|| (v["format"]["duration"].as_str().and_then(|s| s.parse().ok()).filter(|d: &f64| d.is_finite() && *d >= 0.0).unwrap_or(0.0), video, som))
}

/// Nomes dentro de um arquivo compactado, sem extrair nada.
pub fn compactado(arquivo: &Path) -> Option<Vec<(String, u64, bool)>> {
    let t = rodar(arquivo, 15, 4 << 20, &["/usr/bin/7z", "l", "-slt", "-ba", "-p-", "{e}"])?;
    let t = String::from_utf8_lossy(&t);
    let mut v: Vec<(String, u64, bool)> = vec![];
    for l in t.lines() {
        if let Some(n) = l.strip_prefix("Path = ") {
            v.push((n.to_string(), 0, false));
        } else if let Some(u) = v.last_mut() {
            if let Some(n) = l.strip_prefix("Size = ") {
                u.1 = n.parse().unwrap_or(0);
            } else if l.starts_with("Folder = +") || l.starts_with("Attributes = D") {
                u.2 = true;
            }
        }
        if v.len() > 2000 {
            break;
        }
    }
    Some(v)
}

// ------------------------------------------------------------------ fila de miniaturas

type Pronto = Box<dyn FnOnce(Option<gdk::Texture>)>;
struct Tarefa { chave: String, caminho: PathBuf, uri: String, mime: String, mudou: i64, lado: u32 }
type Fila = Arc<(Mutex<VecDeque<Tarefa>>, Condvar)>;

thread_local! {
    static MEMORIA: RefCell<super::comum::Guardados<gdk::Texture>> = RefCell::default();
    static ESPERA: RefCell<HashMap<String, Vec<Pronto>>> = RefCell::default();
}

/// Lugares cujas miniaturas nunca vão para o disco do sistema: pendrives, cofres e celulares.
static SEM_RASTRO: RwLock<Vec<PathBuf>> = RwLock::new(vec![]);

pub fn sem_rastro(v: Vec<PathBuf>) {
    *SEM_RASTRO.write().unwrap_or_else(|e| e.into_inner()) = v;
}
fn deixa_rastro(p: &Path) -> bool {
    !SEM_RASTRO.read().unwrap_or_else(|e| e.into_inner()).iter().any(|x| p.starts_with(x))
}

fn entregar(t: Tarefa, tex: Option<gdk::Texture>) {
    super::comum::na_janela(move || {
        if let Some(x) = &tex {
            let b = x.width() as usize * x.height() as usize * 4;
            MEMORIA.with_borrow_mut(|m| m.por(t.chave.clone(), x.clone(), b, 160 << 20));
        }
        for p in ESPERA.with_borrow_mut(|e| e.remove(&t.chave)).unwrap_or_default() {
            p(tex.clone());
        }
    });
}

/// Miniatura que outro programa já fez (padrão freedesktop), se for deste arquivo e desta data.
fn do_sistema(t: &Tarefa) -> Option<Bruta> {
    let mut k = glib::Checksum::new(glib::ChecksumType::Md5)?;
    k.update(t.uri.as_bytes());
    let n = format!("{}.png", k.string()?);
    for p in ["large", "x-large", "xx-large"] {
        let Ok(b) = std::fs::read(glib::user_cache_dir().join("thumbnails").join(p).join(&n)) else { continue };
        let (mut i, mut certa) = (8, false);
        while let Some(c) = b.get(i..i + 8).filter(|c| &c[4..] != b"IDAT") {
            let tam = u32::from_be_bytes(c[..4].try_into().unwrap()) as usize;
            if let Some(v) = b.get(i + 8..(i + 8).saturating_add(tam)).filter(|_| &c[4..] == b"tEXt").and_then(|d| d.strip_prefix(b"Thumb::MTime\0")) {
                certa = std::str::from_utf8(v).ok().and_then(|v| v.split('.').next()?.parse().ok()) == Some(t.mudou);
            }
            i = i.saturating_add(tam).saturating_add(12);
        }
        if certa {
            return conferir(&b, t.lado);
        }
    }
    None
}

fn tirar(f: &Fila) -> Tarefa {
    let mut g = f.0.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        if let Some(t) = g.pop_front() { return t }
        g = f.1.wait(g).unwrap_or_else(|e| e.into_inner());
    }
}
fn por(f: &Fila, t: Tarefa) {
    f.0.lock().unwrap_or_else(|e| e.into_inner()).push_back(t);
    f.1.notify_one();
}

/// Duas filas: a primeira só relê o que já está pronto, para um vídeo lento não segurar as fotos guardadas.
fn filas() -> &'static [Fila; 2] {
    static F: OnceLock<[Fila; 2]> = OnceLock::new();
    F.get_or_init(|| {
        let f: [Fila; 2] = Default::default();
        for _ in 0..2 {
            let f = f.clone();
            std::thread::spawn(move || loop {
                let t = tirar(&f[0]);
                let dest = pasta_miniaturas().join(format!("{}.png", t.chave));
                match std::fs::read(&dest) {
                    Ok(b) if b.is_empty() => entregar(t, None),
                    Ok(b) => { let x = conferir(&b, t.lado).map(Bruta::textura); entregar(t, x) }
                    Err(_) => match do_sistema(&t) {
                        Some(b) => entregar(t, Some(b.textura())),
                        None => por(&f[1], t),
                    },
                }
            });
        }
        for _ in 0..std::thread::available_parallelism().map_or(3, |n| n.get()).clamp(2, 6) {
            let f = f[1].clone();
            std::thread::spawn(move || {
                let mut aj = None;
                loop {
                    let t = tirar(&f);
                    let tex = gerar(&mut aj, &t.caminho, &t.mime, t.lado, 1).map(Bruta::textura);
                    let guarda = deixa_rastro(&t.caminho).then(|| (pasta_miniaturas().join(format!("{}.png", t.chave)), tex.clone()));
                    // Primeiro a tela, depois o disco.
                    entregar(t, tex);
                    if let Some((d, x)) = guarda {
                        // Marca vazia: não tenta de novo o mesmo arquivo.
                        let b = x.map(|x| x.save_to_png_bytes().to_vec()).unwrap_or_default();
                        let tmp = d.with_extension("novo");
                        if std::fs::write(&tmp, b).is_ok() {
                            let _ = std::fs::rename(tmp, d);
                        }
                    }
                }
            });
        }
        f
    })
}

/// Chama `pronto` quando a miniatura existir. Quem chama confere se a célula ainda mostra o mesmo arquivo.
/// Devolve a chave, para desistir se a célula sair da tela.
pub fn miniatura(caminho: &Path, uri: &str, mime: &str, mudou: i64, tamanho: i64, lado: u32, pronto: impl FnOnce(gdk::Texture) + 'static) -> Option<String> {
    if !tem_miniatura(mime) || caminho.starts_with(glib::user_cache_dir()) {
        return None;
    }
    let mut h = blake3::Hasher::new();
    h.update(caminho.as_os_str().as_encoded_bytes());
    h.update(format!("\0{mudou}\0{tamanho}\0{lado}\x004").as_bytes());
    let chave = h.finalize().to_hex().to_string();
    if let Some(t) = MEMORIA.with_borrow(|m| m.ver(&chave)) {
        pronto(t);
        return None;
    }
    let novo = ESPERA.with_borrow_mut(|e| {
        let v = e.entry(chave.clone()).or_default();
        v.push(Box::new(move |t| if let Some(t) = t { pronto(t) }));
        v.len() == 1
    });
    if novo {
        por(&filas()[0], Tarefa { chave: chave.clone(), caminho: caminho.to_owned(), uri: uri.to_owned(), mime: mime.to_owned(), mudou, lado });
    }
    Some(chave)
}

/// Passa para a frente as que a pessoa está vendo agora.
pub fn na_frente(v: &std::collections::HashSet<String>) {
    for f in filas() {
        f.0.lock().unwrap_or_else(|e| e.into_inner()).make_contiguous().sort_by_key(|t| !v.contains(&t.chave));
    }
}
pub fn esperando(chave: &str) -> bool {
    ESPERA.with_borrow(|e| e.contains_key(chave))
}

/// A célula saiu da tela: se ninguém mais espera esta miniatura, ela sai da fila.
pub fn desistir(chave: &str) {
    let so = ESPERA.with_borrow(|e| e.get(chave).is_some_and(|v| v.len() == 1));
    if so && filas().iter().any(|f| {
        let mut g = f.0.lock().unwrap_or_else(|e| e.into_inner());
        g.iter().position(|t| t.chave == chave).and_then(|k| g.remove(k)).is_some()
    }) {
        ESPERA.with_borrow_mut(|e| e.remove(chave));
    }
}

/// Apaga miniaturas com mais de 30 dias (ou todas) e os restos de versões antigas. Roda uma vez por abertura.
pub fn limpar_antigas(todas: bool) {
    std::thread::spawn(move || {
        use std::os::unix::fs::PermissionsExt;
        let base = pasta_guardada("miniaturas");
        for p in [base.parent().unwrap_or(&base), &base] {
            let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700));
        }
        let _ = std::fs::remove_dir_all(base.with_file_name("previas"));
        for e in std::fs::read_dir(&base).into_iter().flatten().flatten() {
            let velho = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d.as_secs() > 30 * 86400));
            if velho || todas {
                let _ = if e.path().is_dir() { std::fs::remove_dir_all(e.path()) } else { std::fs::remove_file(e.path()) };
            }
        }
    });
    if todas {
        MEMORIA.with_borrow_mut(|m| m.limpar());
    }
}

pub fn espaco_das_miniaturas() -> u64 {
    std::fs::read_dir(pasta_miniaturas()).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}

/// Começo de um arquivo de texto. Texto puro não precisa de isolamento: só é lido e mostrado.
pub fn texto(caminho: &Path) -> Option<String> {
    let mut b = Vec::new();
    abrir_leitura(caminho)?.take(256 << 10).read_to_end(&mut b).ok()?;
    if b.iter().take(4096).any(|c| *c == 0) {
        return None;
    }
    // Uma linha gigante travaria o desenho do texto.
    Some(String::from_utf8_lossy(&b).lines().map(|l| if l.len() > 4000 { l.chars().take(1000).chain("…".chars()).collect() } else { l.to_string() }).collect::<Vec<_>>().join("\n"))
}

pub fn e_texto(mime: &str) -> bool {
    mime.starts_with("text/") || gio::content_type_is_a(mime, "text/plain")
}

#[cfg(test)]
mod testes {
    use super::*;

    /// O que um arquivo malicioso conseguiria fazer se tomasse conta do leitor. Tudo tem de falhar.
    #[test]
    fn isolamento_segura() {
        let casa = std::env::temp_dir().join(format!("gurim-files-alvo-{}", std::process::id()));
        std::fs::create_dir_all(&casa).unwrap();
        let segredo = casa.join("segredo.jpg");
        std::fs::write(&segredo, "conteúdo secreto").unwrap();
        let s = segredo.to_str().unwrap();
        let tenta = |t: &str| rodar(&segredo, 10, 1 << 20, &["/bin/sh", "-c", t, "x", "{e}", s]).map(|b| String::from_utf8_lossy(&b).into_owned());
        assert_eq!(tenta("cat \"$1\"").as_deref(), Some("conteúdo secreto"), "o próprio arquivo precisa ser lido");
        for (n, t) in [("ler outro caminho", "cat \"$2\""), ("ler a pasta pessoal", "ls /home/* /root"), ("ler senhas", "cat /etc/shadow || cat /etc/passwd"), ("ver processos de fora", "ls /proc | grep -E '^[0-9]{4,}$'"),
            ("gravar no arquivo", "echo x > \"$1\""), ("gravar no sistema", "touch /usr/x || touch /x || touch /e/x"), ("rede", "python3 -c 'import socket;socket.socket()'"),
            ("novo isolamento", "unshare -U true"), ("montar", "mount -t tmpfs x /mnt"), ("espionar processo", "python3 -c 'import ctypes,sys;sys.exit(0 if ctypes.CDLL(None).ptrace(0,0,0,0)==0 else 1)'"),
            ("io_uring", "python3 -c 'import ctypes,sys;sys.exit(0 if ctypes.CDLL(None).syscall(425,1,0)!=-1 else 1)'"), ("barramento da sessão", "ls /run/user/*/bus"), ("aparelhos", "cat /dev/sda || cat /dev/input/event0")] {
            assert!(tenta(t).is_none(), "o isolamento deixou: {n}");
        }
        // Um canal no lugar de uma foto não pode prender o programa.
        let fifo = casa.join("canal.jpg");
        assert!(Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        assert!(abrir_leitura(&fifo).is_none());
        std::fs::remove_dir_all(&casa).unwrap();
    }
}
