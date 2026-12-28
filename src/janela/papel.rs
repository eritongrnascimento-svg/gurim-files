//! Usar uma foto como papel de parede: área de trabalho, tela de bloqueio e tela de login.
//! A área e o bloqueio usam os comandos do Plasma. O login é do sistema: a foto é relida no isolamento, regravada
//! como JPEG e entregue ao ajudante `gurim-files-login`, que pede a senha.
use super::comum::*;
use super::menu::Menu;
use super::{dialogos, isolado, recado};
use crate::login;
use gtk::{gio, glib};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const AJUDANTE: &str = "/usr/libexec/gurim-files-login";
/// Letras que estragam o endereço da foto no Plasma: a aspa é recusada e, com as outras, o fundo fica vazio.
const PROIBIDOS: [char; 6] = ['\'', '"', '\\', '#', '%', '?'];
/// O que o Plasma abre sem complemento. O resto vira JPEG.
const DO_PLASMA: [&str; 7] = ["image/jpeg", "image/png", "image/webp", "image/gif", "image/bmp", "image/tiff", "image/svg+xml"];

fn plasma(n: &str) -> Option<PathBuf> {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|d| d == "KDE")).then(|| do_sistema(n)).flatten()
}
fn tema() -> Option<PathBuf> {
    (Path::new(AJUDANTE).is_file() && do_sistema("pkexec").is_some()).then(login::tema).flatten()
}

pub fn serve(a: &Arq) -> bool {
    let m = a.mime();
    !a.pasta() && m.starts_with("image/") && isolado::tem_previa(&m) && a.caminho().is_some() && (plasma("plasma-apply-wallpaperimage").is_some() || tema().is_some())
}

#[derive(Clone, Copy, PartialEq)]
enum Onde { Area, Bloqueio, Login }

pub fn menu(m: &Menu, a: &Arq) {
    let Some(c) = a.caminho() else { return };
    let mut todos = vec![];
    let mut por = |ic: &str, t: &str, o: Onde| {
        let (c, mime) = (c.clone(), a.mime());
        m.item(ic, t, "", move || usar(c.clone(), mime.clone(), vec![o]));
        todos.push(o);
    };
    if plasma("plasma-apply-wallpaperimage").is_some() { por("user-desktop", "Área de trabalho", Onde::Area) }
    if plasma("kwriteconfig6").is_some() { por("cadeado", "Tela de bloqueio", Onde::Bloqueio) }
    let t = tema();
    if t.is_some() { por("user-home", "Tela de login…", Onde::Login) }
    if todos.len() > 1 {
        m.risco();
        let (c, mime, n) = (c.clone(), a.mime(), if todos.len() == 3 { "Nas três" } else { "Nas duas" });
        m.item("folder-pictures", &if todos.contains(&Onde::Login) { format!("{n}…") } else { n.into() }, "", move || usar(c.clone(), mime.clone(), todos.clone()));
    }
    if t.is_some_and(|t| login::trocado(&t)) {
        m.risco();
        m.item("edit-undo", "Voltar ao login original…", "", || {
            glib::spawn_future_local(async {
                match gio::spawn_blocking(|| ajudante("voltar", vec![])).await.unwrap_or_else(|_| Err("Tente de novo.".into())) {
                    Ok(()) => recado("A tela de login voltou ao fundo original."),
                    Err(e) => dialogos::aviso("Tela de login", &e),
                }
            });
        });
    }
}

fn usar(c: PathBuf, mime: String, onde: Vec<Onde>) {
    recado("Preparando a foto…");
    glib::spawn_future_local(async move {
        let o = onde.clone();
        let (feitos, erros) = gio::spawn_blocking(move || trocar(&c, &mime, &o)).await.unwrap_or_else(|_| (vec![], vec!["Não deu certo. Tente de novo.".into()]));
        recado(&match feitos[..] {
            [] => "O papel de parede não mudou.".into(),
            [Onde::Area] => "Papel de parede da área de trabalho trocado.".into(),
            [Onde::Bloqueio] => "Tela de bloqueio trocada. Aparece na próxima vez que ela abrir.".into(),
            [Onde::Login] => "Tela de login trocada. Aparece ao sair da sessão ou ligar o computador.".to_string(),
            _ => format!("Papel de parede trocado em {} lugares.", feitos.len()),
        });
        if !erros.is_empty() {
            dialogos::aviso("Papel de parede", &erros.join("\n\n"));
        }
    });
}

fn trocar(c: &Path, mime: &str, onde: &[Onde]) -> (Vec<Onde>, Vec<String>) {
    let (mut feitos, mut erros) = (vec![], vec![]);
    let mut ver = |o: Onde, r: Result<(), String>| match r { Ok(()) => feitos.push(o), Err(e) => erros.push(e) };
    if onde.iter().any(|o| *o != Onde::Login) {
        match guardar(c, mime) {
            Ok(p) => {
                if onde.contains(&Onde::Area) { ver(Onde::Area, area(&p)) }
                if onde.contains(&Onde::Bloqueio) { ver(Onde::Bloqueio, bloqueio(&p)) }
            }
            Err(e) => ver(Onde::Area, Err(e)),
        }
    }
    if onde.contains(&Onde::Login) {
        ver(Onde::Login, em_jpeg(c, mime).and_then(|b| ajudante("por", b)));
    }
    (feitos, erros)
}

/// Uma foto de pendrive, de outro disco ou da rede sumiria junto com ele: vai uma cópia para a pasta pessoal.
/// Também são copiados os nomes que o Plasma recusa (aspas, # e %) e convertidos os formatos que ele pode não abrir.
fn guardar(c: &Path, mime: &str) -> Result<PathBuf, String> {
    let disco = |p: &Path| std::fs::metadata(p).map(|m| m.dev()).ok();
    let meu = disco(c).ok_or("Não consegui ler a foto.")?;
    let abre = DO_PLASMA.contains(&mime);
    let texto = c.to_str().filter(|t| !t.contains(PROIBIDOS) && !t.contains(char::is_control));
    if abre && texto.is_some() && [glib::home_dir().as_path(), Path::new("/")].iter().any(|p| disco(p) == Some(meu)) {
        return Ok(c.into());
    }
    copiar(c, mime, abre, &glib::user_data_dir().join("wallpapers"))
}

fn copiar(c: &Path, mime: &str, abre: bool, pasta: &Path) -> Result<PathBuf, String> {
    let falha = |e: std::io::Error| format!("Não consegui guardar uma cópia da foto: {e}.");
    let mut dados = vec![];
    if abre {
        isolado::abrir_leitura(c).ok_or("Não consegui ler a foto.")?.take((512 << 20) + 1).read_to_end(&mut dados).map_err(falha)?;
        if dados.len() > 512 << 20 {
            return Err("A foto é grande demais.".into());
        }
    } else {
        dados = em_jpeg(c, mime)?;
    }
    let limpa = |t: std::borrow::Cow<str>| t.chars().filter(|x| !x.is_control() && !PROIBIDOS.contains(x) && !"/\u{fffd}".contains(*x)).take(60).collect::<String>();
    let nome = limpa(c.file_stem().unwrap_or_default().to_string_lossy());
    let nome = Some(nome.trim_matches(['.', ' '])).filter(|n| !n.is_empty()).unwrap_or("Papel de parede").to_string();
    let ext = if abre { limpa(c.extension().unwrap_or_default().to_string_lossy()).to_lowercase() } else { "jpg".into() };
    let ext = if ext.is_empty() { mime.trim_start_matches("image/").trim_end_matches("+xml").into() } else { ext };
    std::fs::create_dir_all(pasta).map_err(falha)?;
    let tmp = pasta.join(format!(".gurim-files-{}", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let r = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
        f.write_all(&dados)?;
        f.sync_all()?;
        for k in 1..1000 {
            let p = pasta.join(if k == 1 { format!("{nome}.{ext}") } else { format!("{nome} ({k}).{ext}") });
            // Nunca troca um arquivo que já existe; se for a mesma foto, usa a que está lá.
            match rustix::fs::renameat_with(rustix::fs::CWD, &tmp, rustix::fs::CWD, &p, rustix::fs::RenameFlags::NOREPLACE) {
                Ok(()) => return Ok(p),
                Err(rustix::io::Errno::EXIST) => {
                    if std::fs::metadata(&p).is_ok_and(|m| m.is_file() && m.len() == dados.len() as u64) && std::fs::read(&p).is_ok_and(|b| b == dados) {
                        return Ok(p);
                    }
                }
                Err(e) => return Err(e.into()),
            }
        }
        Err(std::io::ErrorKind::AlreadyExists.into())
    })();
    let _ = std::fs::remove_file(&tmp);
    r.map_err(falha)
}

fn rodar(c: &mut Command) -> bool {
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn area(p: &Path) -> Result<(), String> {
    let k = do_sistema("plasma-apply-wallpaperimage").ok_or("Falta um programa do Plasma.")?;
    if rodar(Command::new(k).arg(p)) { Ok(()) } else { Err("O Plasma não aceitou a foto na área de trabalho.".into()) }
}

fn bloqueio(p: &Path) -> Result<(), String> {
    let k = do_sistema("kwriteconfig6").ok_or("Falta um programa do Plasma.")?;
    let u = gio::prelude::FileExt::uri(&gio::File::for_path(p));
    let por = |g: &[&str], chave: &str, v: &str| {
        let mut c = Command::new(&k);
        c.args(["--file", "kscreenlockerrc"]);
        g.iter().for_each(|g| { c.args(["--group", g]); });
        rodar(c.args(["--key", chave, v]))
    };
    let g = ["Greeter", "Wallpaper", "org.kde.image", "General"];
    if por(&g, "Image", &u) && por(&g, "PreviewImage", &u) && por(&["Greeter"], "WallpaperPlugin", "org.kde.image") { Ok(()) } else { Err("Não consegui mudar a tela de bloqueio.".into()) }
}

/// Relida no isolamento e regravada em JPEG, sem os dados da câmera (lugar, data, aparelho).
fn em_jpeg(c: &Path, mime: &str) -> Result<Vec<u8>, String> {
    let i = isolado::bruta(c, mime, 3840).ok_or("Não consegui abrir esta foto.")?;
    let mut rgb = Vec::with_capacity(i.p.len() / 4 * 3);
    // Partes transparentes ficam sobre o azul-marinho do Gurim.
    for p in i.p.chunks_exact(4) {
        let a = p[3] as u32;
        for (k, f) in [18u32, 27, 58].iter().enumerate() {
            rgb.push(((p[k] as u32 * a + f * (255 - a)) / 255) as u8);
        }
    }
    if i.l < 16 || i.a < 16 {
        return Err("A foto é pequena demais.".into());
    }
    let mut b = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, 93).encode(&rgb, i.l, i.a, image::ExtendedColorType::Rgb8).map_err(|_| "Não consegui converter esta foto.")?;
    Ok(b)
}

fn ajudante(o: &str, foto: Vec<u8>) -> Result<(), String> {
    let k = do_sistema("pkexec").ok_or("Falta o programa que pede a senha.")?;
    let mut f = Command::new(k).args([AJUDANTE, o]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|_| "Não consegui pedir a senha.")?;
    if let Some(mut e) = f.stdin.take() {
        // Se a pessoa cancelar, o outro lado fecha: o resultado vem do código de saída.
        let _ = e.write_all(&foto);
    }
    let r = f.wait_with_output().map_err(|e| e.to_string())?;
    match r.status.code() {
        Some(0) => Ok(()),
        Some(126 | 127) => Err("A tela de login não mudou: a permissão não foi dada.".into()),
        _ => Err(format!("A tela de login não mudou: {}.", String::from_utf8_lossy(&r.stderr).lines().last().unwrap_or("o sistema recusou").trim())),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn copia_sem_trocar_nada() {
        let d = std::env::temp_dir().join(format!("gf-papel-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b, w) = (d.join("d'á#g%ua?.PNG"), d.join("dágua.png"), d.join("w"));
        std::fs::write(&a, b"um").unwrap();
        std::fs::write(&b, b"dois").unwrap();
        let p = copiar(&a, "image/png", true, &w).unwrap();
        assert_eq!(p, w.join("dágua.png"));
        assert_eq!(copiar(&a, "image/png", true, &w).unwrap(), p);
        assert_eq!(copiar(&b, "image/png", true, &w).unwrap(), w.join("dágua (2).png"));
        assert_eq!((std::fs::read(&p).unwrap(), std::fs::read_dir(&w).unwrap().count()), (b"um".to_vec(), 2));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn configuracao_do_login() {
        let t = "# meu\n[General]\nbackground=velho.png\nshowClock=true\n[Outro]\nbackground=x\n";
        let n = login::mudar(t, &[("background", Some("/n.jpg")), ("type", Some("image"))]);
        assert_eq!(n, "# meu\n[General]\nbackground=/n.jpg\ntype=image\nshowClock=true\n[Outro]\nbackground=x\n");
        assert_eq!(login::valor(&n, "General", "background").as_deref(), Some("/n.jpg"));
        assert_eq!(login::mudar("", &[("background", Some("a"))]), "[General]\nbackground=a\n");
        assert_eq!(login::mudar("", &[("background", None)]), "");
        let mut j = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut j, 90).encode(&vec![9; 64 * 32 * 3], 64, 32, image::ExtendedColorType::Rgb8).unwrap();
        assert_eq!(login::jpeg(&j), Some((64, 32)));
        for k in 0..j.len() {
            let _ = login::jpeg(&j[..k]);
            let mut x = j.clone();
            x[k] ^= 0xff;
            let _ = login::jpeg(&x);
        }
        assert!(login::jpeg(b"\xff\xd8\xff<script>\xff\xd9").is_none());
    }

    #[test]
    fn acha_o_tema() {
        let d = std::env::temp_dir().join(format!("gf-tema-{}", std::process::id()));
        for p in ["etc/sddm.conf.d", "etc/systemd/system", "usr/share/sddm/themes/um", "usr/share/sddm/themes/dois"] { std::fs::create_dir_all(d.join(p)).unwrap() }
        std::os::unix::fs::symlink("/usr/lib/systemd/system/sddm.service", d.join("etc/systemd/system/display-manager.service")).unwrap();
        for t in ["um", "dois"] { std::fs::write(d.join(format!("usr/share/sddm/themes/{t}/theme.conf")), "[General]\nbackground=a.jpg\n").unwrap() }
        std::fs::write(d.join("etc/sddm.conf.d/10.conf"), "[Theme]\nCurrent=um\n").unwrap();
        assert!(login::tema_em(&d).unwrap().ends_with("um"));
        std::fs::write(d.join("etc/sddm.conf"), "[Theme]\nCurrent=dois\n").unwrap();
        assert!(login::tema_em(&d).unwrap().ends_with("dois"));
        for ruim in ["../um", "", ".", "nada"] {
            std::fs::write(d.join("etc/sddm.conf"), format!("[Theme]\nCurrent={ruim}\n")).unwrap();
            assert!(login::tema_em(&d).is_none(), "{ruim}");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
