//! As escolhas de aparência que valem para todos os apps do Gurim, em ~/.config/gurim/apps.json, e as cores do Plasma.
//! O arquivo e as contas são os mesmos do gurim_aparencia.py: mudar num app muda nos outros, na hora.
use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

type Rgb = [u8; 3];
type Esquema = HashMap<(String, String), String>;

fn arquivo() -> PathBuf {
    glib::user_config_dir().join("gurim/apps.json")
}

fn tudo() -> serde_json::Map<String, serde_json::Value> {
    std::fs::read(arquivo()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// "cores", "destaque", "decoracao" ou "fundo". Vazio quando ninguém escolheu ainda.
pub fn ler(chave: &str) -> String {
    tudo().get(chave).and_then(|v| v.as_str()).unwrap_or_default().to_string()
}

/// Muda só uma escolha e preserva o resto, inclusive o que este programa não conhece.
pub fn gravar(chave: &str, valor: &str) {
    let mut m = tudo();
    m.insert(chave.into(), valor.into());
    let r = serde_json::to_vec_pretty(&m).map_err(std::io::Error::from).and_then(|t| super::config::trocar_arquivo(&arquivo(), &t));
    if let Err(e) = r {
        eprintln!("gurim-files: aparência não gravada: {e}");
    }
}

pub fn no_gurim() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|v| v.split(':').any(|x| x == "Gurim"))
}

pub fn barra_do_sistema() -> bool {
    !no_gurim() && ler("decoracao") == "sistema"
}

fn esquema(t: &str) -> Esquema {
    let mut grupo = String::new();
    let mut m = Esquema::new();
    for l in t.lines().map(str::trim) {
        if let Some(g) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            grupo = g.to_string();
        } else if let Some((k, v)) = l.split_once('=') {
            m.entry((grupo.clone(), k.trim().to_string())).or_insert(v.trim().to_string());
        }
    }
    m
}

fn cor(e: &Esquema, g: &str, k: &str) -> Option<Rgb> {
    let v = e.get(&(g.to_string(), k.to_string()))?;
    if let Some(h) = v.strip_prefix('#').filter(|h| h.is_ascii() && matches!(h.len(), 6 | 8)) {
        let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
        return Some([p(0)?, p(2)?, p(4)?]);
    }
    let n: Vec<u8> = v.split(',').map_while(|p| p.trim().parse().ok()).collect();
    Some([*n.first()?, *n.get(1)?, *n.get(2)?])
}

fn luz(c: Rgb) -> f64 {
    let p = c.map(|x| {
        let x = x as f64 / 255.0;
        if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

fn contraste(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (luz(a), luz(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// A mesma cor, clareada ou escurecida só até o contraste com o fundo chegar a 4,5.
fn legivel(c: Rgb, fundo: Rgb) -> Rgb {
    let alvo = if luz(fundo) < 0.18 { 255.0 } else { 0.0 };
    (0..=100).map(|k| c.map(|x| (x as f64 + (alvo - x as f64) * k as f64 / 100.0).round() as u8)).find(|c| contraste(*c, fundo) >= 4.5).unwrap_or([alvo as u8; 3])
}

fn sobre(c: Rgb) -> Rgb {
    // Azul do Gurim ou branco. Em cores médias nenhum dos dois chega a 4,5, e o preto sempre chega.
    [[12, 26, 66], [255, 255, 255]].into_iter().filter(|t| contraste(*t, c) >= 4.5).max_by(|a, b| contraste(*a, c).total_cmp(&contraste(*b, c))).unwrap_or([0; 3])
}

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// Cores do Plasma: fundo da janela, fundo das listas e texto.
struct Plasma {
    fundo: Rgb,
    lista: Rgb,
    texto: Rgb,
}

fn plasma(e: &Esquema) -> Option<Plasma> {
    let fundo = cor(e, "Colors:Window", "BackgroundNormal")?;
    let texto = legivel(cor(e, "Colors:Window", "ForegroundNormal")?, fundo);
    Some(Plasma { fundo, lista: cor(e, "Colors:View", "BackgroundNormal").unwrap_or(fundo), texto })
}

fn do_sistema() -> Esquema {
    esquema(&std::fs::read_to_string(glib::user_config_dir().join("kdeglobals")).unwrap_or_default())
}

pub fn tema_de_icones() -> Option<String> {
    do_sistema().remove(&("Icons".to_string(), "Theme".to_string()))
}

/// Com "Usar tema do sistema", quem decide claro ou escuro é o esquema de cores do Plasma.
pub fn escuro_do_plasma() -> Option<bool> {
    (ler("cores") == "plasma").then(|| plasma(&do_sistema())).flatten().map(|p| luz(p.fundo) < 0.18)
}

fn cores(e: &Esquema, do_plasma: bool, destaque: bool, escuro: bool) -> String {
    let mut t = String::new();
    let mut fundo = if escuro { [20, 30, 58] } else { [243, 244, 248] };
    let mut ac = if escuro { [246, 184, 0] } else { [31, 63, 143] };
    let mut trocou = false;
    if let Some(p) = plasma(e).filter(|_| do_plasma) {
        let tx = p.texto;
        let f = |a: f64| format!("rgba({},{},{},{a})", tx[0], tx[1], tx[2]);
        let (o, l) = (hex(p.fundo), p.lista);
        let c1 = if escuro { f(0.045) } else { format!("rgba({},{},{},.7)", l[0], l[1], l[2]) };
        let mn = p.fundo.map(|x| if escuro { x.saturating_add(8) } else { x.saturating_add(6) });
        t += &format!("--op:{o};--tx:{};--sv:{};--fr:{};--c1:{c1};--c2:{};--l1:{};--l2:{};--mn:{};--dl:{o};--fd:rgba({},{},{},.76);",
            hex(tx), f(0.84), f(0.72), f(0.10), f(0.10), f(0.20), hex(mn), p.fundo[0], p.fundo[1], p.fundo[2]);
        fundo = if escuro { mn } else { p.fundo };
        trocou = true;
    }
    if let Some(c) = cor(e, "General", "AccentColor").or_else(|| cor(e, "Colors:Selection", "BackgroundNormal")).filter(|_| destaque) {
        ac = c;
        trocou = true;
    }
    if trocou {
        let a = legivel(ac, fundo);
        t += &format!("--ac:{};--sa:{};--a2:rgba({},{},{},.17);--al:rgba({},{},{},.6);", hex(a), hex(sobre(a)), a[0], a[1], a[2], a[0], a[1], a[2]);
    }
    t
}

/// O que muda por cima das cores do Gurim. Vazio quando tudo está no original.
pub fn por_cima(escuro: bool) -> String {
    let (p, d) = (ler("cores") == "plasma", ler("destaque") == "sistema");
    if p || d { cores(&do_sistema(), p, d, escuro) } else { String::new() }
}

thread_local! {
    static VIGIAS: RefCell<Vec<gio::FileMonitor>> = const { RefCell::new(vec![]) };
}

/// Chama `f` quando outro app do Gurim muda a aparência ou o Plasma muda as cores.
pub fn vigiar(f: impl Fn() + 'static) {
    let (f, n) = (Rc::new(f), Rc::new(Cell::new(0u32)));
    for a in [arquivo(), glib::user_config_dir().join("kdeglobals")] {
        let Ok(m) = gio::File::for_path(a).monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) else { continue };
        let (f, n) = (f.clone(), n.clone());
        m.connect_changed(move |_, _, _, _| {
            let k = n.get().wrapping_add(1);
            n.set(k);
            let (f, n) = (f.clone(), n.clone());
            glib::timeout_add_local_once(Duration::from_millis(200), move || if n.get() == k { f() });
        });
        VIGIAS.with_borrow_mut(|v| v.push(m));
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn token(t: &str, n: &str) -> Rgb {
        let h = t.split(&format!("--{n}:#")).nth(1).unwrap();
        std::array::from_fn(|i| u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).unwrap())
    }

    #[test]
    fn cores_sempre_legiveis() {
        let destaques = ["152,95,34", "255,255,0", "0,0,0", "255,255,255", "61,174,233", "120,120,120", "#ff80ab", "233,30,99"];
        for (fundo, lista, texto, escuro) in [("32,35,38", "20,22,24", "252,252,252", true), ("239,240,241", "255,255,255", "35,38,41", false),
            ("0,0,0", "0,0,0", "255,255,255", true), ("255,255,255", "255,255,255", "0,0,0", false)] {
            for d in destaques {
                let e = esquema(&format!("[Colors:Window]\nBackgroundNormal={fundo}\nForegroundNormal={texto}\n[Colors:Window][Inactive]\nBackgroundNormal=9,9,9\n[Colors:View]\nBackgroundNormal={lista}\n[General]\nAccentColor={d}\n"));
                assert_eq!(luz(plasma(&e).unwrap().fundo) < 0.18, escuro);
                for do_plasma in [true, false] {
                    let t = cores(&e, do_plasma, true, escuro);
                    let f = if do_plasma { token(&t, "op") } else if escuro { [10, 20, 48] } else { [243, 244, 248] };
                    assert!(contraste(token(&t, "ac"), f) >= 4.4, "{fundo} {d} {t}");
                    assert!(contraste(token(&t, "sa"), token(&t, "ac")) >= 4.5, "{fundo} {d} {t}");
                    if do_plasma {
                        assert!(contraste(token(&t, "tx"), f) >= 4.5);
                    }
                }
            }
        }
        assert_eq!(cores(&esquema("lixo\n[General\nAccentColor=1,2\n"), true, true, true), "");
    }
}
