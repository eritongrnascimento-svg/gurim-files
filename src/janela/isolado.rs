//! Miniaturas e prévias. Nenhuma foto, vídeo ou PDF é aberto dentro do programa: quem abre é um processo
//! isolado (bubblewrap), sem rede, sem acesso às pastas da pessoa e que só enxerga aquele arquivo, em leitura.
//! Se o isolamento não funcionar, não há prévia. Nunca existe um caminho "sem isolamento".
use gtk::{gdk, gio, glib};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

const LIMITE_SAIDA: u64 = 64 << 20;

fn pasta_miniaturas() -> PathBuf {
    glib::user_cache_dir().join("gurim-files/miniaturas")
}

/// Roda um programa isolado. `{e}` vira o arquivo de entrada e `{s}` a pasta de saída, já dentro do isolamento.
fn rodar(arquivo: &Path, saida: Option<&Path>, seg: u32, args: &[&str]) -> Option<Vec<u8>> {
    // Abre aqui e passa o descritor: o caminho não pode ser trocado por outro no meio.
    let f = std::fs::File::open(arquivo).ok()?;
    if !f.metadata().ok()?.is_file() {
        return None;
    }
    let ext: String = arquivo.extension().and_then(|e| e.to_str()).unwrap_or("").chars().filter(char::is_ascii_alphanumeric).take(8).collect();
    let dentro = format!("/e/arquivo.{ext}");
    let mut c = Command::new("/usr/bin/bwrap");
    c.env_clear().args(["--unshare-all", "--die-with-parent", "--new-session", "--clearenv", "--cap-drop", "ALL"]);
    for (k, v) in [("PATH", "/usr/bin"), ("HOME", "/tmp"), ("LANG", "C.UTF-8")] {
        c.args(["--setenv", k, v]);
    }
    c.args(["--ro-bind", "/usr", "/usr", "--symlink", "usr/bin", "/bin", "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64"]);
    for p in ["/etc/fonts", "/etc/alternatives", "/etc/ld.so.cache", "/var/cache/fontconfig"] {
        c.args(["--ro-bind-try", p, p]);
    }
    c.args(["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp", "--dir", "/e", "--ro-bind-fd"]).arg(f.as_raw_fd().to_string()).arg(&dentro);
    if let Some(s) = saida {
        c.arg("--bind").arg(s).arg("/s");
    }
    c.args(["--chdir", "/tmp", "--", "/usr/bin/timeout", "-s", "KILL", &seg.to_string(), "/usr/bin/nice", "-n", "10", "/usr/bin/prlimit",
        "--as=4294967296", "--nproc=256", "--core=0", &format!("--fsize={LIMITE_SAIDA}")]);
    c.args(args.iter().map(|a| a.replace("{e}", &dentro).replace("{s}", "/s")));
    // SAFETY: entre o fork e o exec só há uma chamada de sistema, que deixa este descritor passar para o bwrap.
    unsafe {
        c.pre_exec(move || Ok(rustix::io::fcntl_setfd(&f, rustix::io::FdFlags::empty())?));
    }
    let mut filho = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut b = Vec::new();
    let leu = std::io::Read::read_to_end(&mut std::io::Read::take(filho.stdout.take()?, 4 << 20), &mut b);
    let r = filho.wait().ok()?;
    (leu.is_ok() && r.success()).then_some(b)
}

pub fn tem_previa(mime: &str) -> bool {
    (mime.starts_with("image/") && mime != "image/x-xcf") || mime.starts_with("video/") || mime == "application/pdf" || escritorio(mime)
}

fn escritorio(m: &str) -> bool {
    m.starts_with("application/vnd.oasis.opendocument") || m.starts_with("application/vnd.openxmlformats")
}

/// Gera um PNG de até `lado` pontos. `pagina` só vale para PDF.
pub fn imagem(arquivo: &Path, mime: &str, lado: u32, pagina: u32, destino: &Path) -> bool {
    let Some(pai) = destino.parent() else { return false };
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = pai.join(format!(".t{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    if std::fs::create_dir_all(&tmp).is_err() {
        return false;
    }
    let l = lado.to_string();
    let escala = format!("scale='min({l},iw)':'min({l},ih)':force_original_aspect_ratio=decrease");
    let pg = pagina.to_string();
    let ff = |pre: &[&'static str]| {
        let mut v = vec!["/usr/bin/ffmpeg", "-nostdin", "-v", "error", "-protocol_whitelist", "file"];
        v.extend(pre);
        v
    };
    let tenta = |a: &[&str]| rodar(arquivo, Some(&tmp), 20, a).is_some() && tmp.join("p.png").metadata().is_ok_and(|m| m.is_file() && m.len() > 0);
    let r = match mime {
        "application/pdf" => tenta(&["/usr/bin/pdftocairo", "-png", "-singlefile", "-f", &pg, "-l", &pg, "-scale-to", &l, "{e}", "{s}/p"]),
        "image/svg+xml" | "image/svg+xml-compressed" => tenta(&["/usr/bin/rsvg-convert", "-a", "-w", &l, "-h", &l, "-o", "{s}/p.png", "{e}"]),
        "image/heif" | "image/heic" | "image/avif" => tenta(&["/usr/bin/heif-thumbnailer", "-s", &l, "{e}", "{s}/p.png"]),
        m if escritorio(m) => tenta(&["/usr/bin/gsf-office-thumbnailer", "-i", "{e}", "-o", "{s}/p.png", "-s", &l]),
        m if m.starts_with("video/") => {
            let mut a = ff(&["-ss", "3", "-i", "{e}"]);
            a.extend(["-frames:v", "1", "-vf", &escala, "{s}/p.png"]);
            tenta(&a) || {
                let mut a = ff(&["-i", "{e}"]);
                a.extend(["-frames:v", "1", "-vf", &escala, "{s}/p.png"]);
                tenta(&a)
            }
        }
        _ => {
            let mut a = ff(&["-i", "{e}"]);
            a.extend(["-frames:v", "1", "-vf", &escala, "{s}/p.png"]);
            tenta(&a)
        }
    } && std::fs::rename(tmp.join("p.png"), destino).is_ok();
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

/// Texto curto sobre o conteúdo, também lido no isolamento: páginas, duração, lista de um ZIP.
pub fn paginas(arquivo: &Path) -> Option<u32> {
    let t = rodar(arquivo, None, 10, &["/usr/bin/pdfinfo", "{e}"])?;
    String::from_utf8_lossy(&t).lines().find_map(|l| l.strip_prefix("Pages:")?.trim().parse().ok())
}

pub fn midia(arquivo: &Path) -> Vec<(String, String)> {
    let Some(t) = rodar(arquivo, None, 10, &["/usr/bin/ffprobe", "-v", "error", "-protocol_whitelist", "file", "-show_entries",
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

/// Nomes dentro de um arquivo compactado, sem extrair nada.
pub fn compactado(arquivo: &Path) -> Option<Vec<(String, u64, bool)>> {
    let t = rodar(arquivo, None, 15, &["/usr/bin/7z", "l", "-slt", "-ba", "-p-", "{e}"])?;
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
struct Tarefa { chave: String, caminho: PathBuf, mime: String, lado: u32 }
type Fila = Arc<(Mutex<VecDeque<Tarefa>>, Condvar)>;

thread_local! {
    static MEMORIA: RefCell<HashMap<String, gdk::Texture>> = RefCell::default();
    static ESPERA: RefCell<HashMap<String, Vec<Pronto>>> = RefCell::default();
}

fn fila() -> &'static Fila {
    static F: OnceLock<Fila> = OnceLock::new();
    F.get_or_init(|| {
        let f: Fila = Default::default();
        for _ in 0..3 {
            let f = f.clone();
            std::thread::spawn(move || loop {
                let t = {
                    let mut g = f.0.lock().unwrap();
                    loop {
                        // A mais nova primeiro: é a que está na tela agora.
                        if let Some(t) = g.pop_back() { break t }
                        g = f.1.wait(g).unwrap();
                    }
                };
                let dest = pasta_miniaturas().join(format!("{}.png", t.chave));
                let ok = dest.exists() || imagem(&t.caminho, &t.mime, t.lado, 1, &dest);
                if !ok {
                    // Marca vazia: não tenta de novo o mesmo arquivo.
                    let _ = std::fs::write(&dest, b"");
                }
                let tex = if ok { gdk::Texture::from_filename(&dest).ok() } else { None };
                glib::MainContext::default().invoke(move || {
                    if let Some(x) = &tex {
                        MEMORIA.with_borrow_mut(|m| {
                            if m.len() > 1500 { m.clear() }
                            m.insert(t.chave.clone(), x.clone());
                        });
                    }
                    for p in ESPERA.with_borrow_mut(|e| e.remove(&t.chave)).unwrap_or_default() {
                        p(tex.clone());
                    }
                });
            });
        }
        f
    })
}

/// Chama `pronto` quando a miniatura existir. Quem chama confere se a célula ainda mostra o mesmo arquivo.
pub fn miniatura(caminho: &Path, mime: &str, mudou: i64, tamanho: i64, lado: u32, pronto: impl FnOnce(gdk::Texture) + 'static) {
    if !tem_previa(mime) || caminho.starts_with(glib::user_cache_dir()) {
        return;
    }
    let mut h = blake3::Hasher::new();
    h.update(caminho.as_os_str().as_encoded_bytes());
    h.update(format!("\0{mudou}\0{tamanho}\0{lado}").as_bytes());
    let chave = h.finalize().to_hex().to_string();
    if let Some(t) = MEMORIA.with_borrow(|m| m.get(&chave).cloned()) {
        return pronto(t);
    }
    let dest = pasta_miniaturas().join(format!("{chave}.png"));
    if dest.metadata().is_ok_and(|m| m.len() == 0) {
        return;
    }
    let novo = ESPERA.with_borrow_mut(|e| {
        let v = e.entry(chave.clone()).or_default();
        v.push(Box::new(move |t| if let Some(t) = t { pronto(t) }));
        v.len() == 1
    });
    if novo {
        let f = fila();
        f.0.lock().unwrap().push_back(Tarefa { chave, caminho: caminho.to_owned(), mime: mime.to_owned(), lado });
        f.1.notify_one();
    }
}

/// Apaga miniaturas com mais de 30 dias. Roda uma vez por abertura.
pub fn limpar_antigas() {
    std::thread::spawn(|| {
        let _ = std::fs::create_dir_all(pasta_miniaturas());
        for e in std::fs::read_dir(pasta_miniaturas()).into_iter().flatten().flatten() {
            let velho = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d.as_secs() > 30 * 86400));
            if velho {
                let _ = if e.path().is_dir() { std::fs::remove_dir_all(e.path()) } else { std::fs::remove_file(e.path()) };
            }
        }
    });
}

/// Começo de um arquivo de texto. Texto puro não precisa de isolamento: só é lido e mostrado.
pub fn texto(caminho: &Path) -> Option<String> {
    let f = std::fs::File::open(caminho).ok()?;
    let mut b = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(f, 256 << 10), &mut b).ok()?;
    if b.iter().take(4096).any(|c| *c == 0) {
        return None;
    }
    Some(String::from_utf8_lossy(&b).into_owned())
}

pub fn e_texto(mime: &str) -> bool {
    mime.starts_with("text/") || gio::content_type_is_a(mime, "text/plain")
}
