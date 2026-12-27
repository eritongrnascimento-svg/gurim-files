//! Mini player de áudio e vídeo. Quem abre o arquivo é o ffmpeg isolado (sem rede, sem ver as pastas da pessoa); para cá
//! só vêm som e quadros crus. O som sai pelo servidor de áudio da sessão.
use super::comum::*;
use super::config::{cfg, mudar};
use super::isolado::{self, isolar, Ver};
use super::painel::Painel;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const HZ: u64 = 48_000;
const QPS: u64 = 25;

/// O que as linhas de som e de imagem dividem com a tela.
struct Estado {
    parar: AtomicBool,
    pausa: AtomicBool,
    fim: AtomicBool,
    mudo: AtomicBool,
    /// Posição em milésimos de segundo.
    agora: AtomicU64,
    volume: AtomicU64,
    quadro: Mutex<Option<Vec<u8>>>,
}

struct Matar(Child);
impl Drop for Matar {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn saida() -> Option<Command> {
    let mut c;
    if let Some(p) = do_sistema("pacat") {
        c = Command::new(p);
        c.args(["--playback", "--raw", "--format=s16le", "--rate=48000", "--channels=2", "--latency-msec=120", "--client-name=Gurim Files", "--stream-name=Mini player"]);
    } else {
        c = Command::new(do_sistema("pw-cat")?);
        c.args(["--playback", "--raw", "--format=s16", "--rate=48000", "--channels=2", "--latency=120ms", "-"]);
    }
    c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    Some(c)
}

fn ffmpeg(arq: &std::path::Path, de: f64, fim: &[&str]) -> Option<Matar> {
    let de = format!("{de:.3}");
    let mut a = vec!["/usr/bin/ffmpeg", "-nostdin", "-v", "error", "-protocol_whitelist", "file,pipe", "-ss", &de, "-i", "{e}"];
    a.extend(fim);
    Some(Matar(isolar(Ver::Arquivo(arq), 0, 4 << 30, &[], &a)?.stdout(Stdio::piped()).spawn().ok()?))
}

/// Dita o tempo: o que já foi entregue ao som é onde a música está.
fn som(arq: PathBuf, de: f64, e: Arc<Estado>) -> Option<()> {
    let mut f = ffmpeg(&arq, de, &["-vn", "-sn", "-dn", "-map", "0:a:0", "-ac", "2", "-ar", "48000", "-f", "s16le", "pipe:1"])?;
    let mut s = Matar(saida()?.spawn().ok()?);
    let (mut ent, mut sai) = (f.0.stdout.take()?, s.0.stdin.take()?);
    let (mut b, mut n) = ([0u8; 3840], 0u64);
    let inicio = (de * 1000.0) as u64;
    let mut base = Instant::now();
    loop {
        while e.pausa.load(Relaxed) && !e.parar.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(15));
            base = Instant::now() - Duration::from_millis(n * 1000 / HZ);
        }
        if e.parar.load(Relaxed) { return Some(()) }
        let mut k = 0;
        while k < b.len() {
            match ent.read(&mut b[k..]) { Ok(0) | Err(_) => break, Ok(x) => k += x }
        }
        if k < 4 { break }
        let v = if e.mudo.load(Relaxed) { 0 } else { (e.volume.load(Relaxed) as i32).min(1000) };
        for x in b[..k].chunks_exact_mut(2) {
            let a = (i16::from_le_bytes([x[0], x[1]]) as i32 * v / 1000) as i16;
            x.copy_from_slice(&a.to_le_bytes());
        }
        sai.write_all(&b[..k]).ok()?;
        n += k as u64 / 4;
        let feito = n * 1000 / HZ;
        // O som aceita um pouco adiantado; o relógio não pode correr na frente dele.
        let relogio = base.elapsed().as_millis() as u64;
        if feito > relogio + 200 { std::thread::sleep(Duration::from_millis(feito - relogio - 200)) }
        if relogio > feito + 100 { base = Instant::now() - Duration::from_millis(feito) }
        e.agora.store(inicio + feito.saturating_sub(120), Relaxed);
    }
    drop(sai);
    let _ = s.0.wait();
    Some(())
}

fn imagem(arq: PathBuf, de: f64, (l, a): (u32, u32), com_som: bool, e: Arc<Estado>) -> Option<()> {
    let vf = format!("fps={QPS},scale={l}:{a}:force_original_aspect_ratio=decrease,pad={l}:{a}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1");
    let mut f = ffmpeg(&arq, de, &["-an", "-sn", "-dn", "-map", "0:v:0", "-vf", &vf, "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"])?;
    let mut ent = f.0.stdout.take()?;
    let mut b = vec![0u8; (l * a * 4) as usize];
    let inicio = (de * 1000.0) as u64;
    let mut base = Instant::now();
    for k in 0u64.. {
        if e.parar.load(Relaxed) || ent.read_exact(&mut b).is_err() { break }
        let quando = k * 1000 / QPS;
        if k == 0 { base = Instant::now() }
        loop {
            if e.parar.load(Relaxed) { return Some(()) }
            if e.pausa.load(Relaxed) {
                base = Instant::now() - Duration::from_millis(quando);
                if k == 0 { break }
                std::thread::sleep(Duration::from_millis(15));
                continue;
            }
            let ja = if com_som && !e.fim.load(Relaxed) { e.agora.load(Relaxed).saturating_sub(inicio) } else { base.elapsed().as_millis() as u64 };
            if ja >= quando { break }
            std::thread::sleep(Duration::from_millis((quando - ja).min(20)));
        }
        let ja = e.agora.load(Relaxed).saturating_sub(inicio);
        // Atrasado: pula o quadro em vez de deixar a imagem para trás do som.
        if com_som && ja > quando + 200 && k % 10 != 0 { continue }
        if !com_som { e.agora.store(inicio + quando, Relaxed) }
        *e.quadro.lock().unwrap_or_else(|x| x.into_inner()) = Some(b.clone());
    }
    Some(())
}

pub struct Tocador {
    pub raiz: gtk::Box,
    tela: gtk::Picture,
    titulo: gtk::Label,
    tempo: gtk::Label,
    barra: gtk::Scale,
    play: gtk::Button,
    som: gtk::Button,
    estado: RefCell<Option<Arc<Estado>>>,
    atual: RefCell<Option<Arq>>,
    painel: RefCell<Weak<Painel>>,
    fila: RefCell<Vec<Arq>>,
    dur: Cell<f64>,
    tem: Cell<(bool, bool)>,
    grande: Cell<bool>,
    vez: Cell<u64>,
    mexendo: Cell<bool>,
    eu: RefCell<Weak<Tocador>>,
}

fn relogio(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn trocar(b: &gtk::Button, ic: &str, dica: &str) {
    b.set_child(Some(&simbolo(ic)));
    b.set_tooltip_text(Some(dica));
}

impl Tocador {
    pub fn novo() -> Rc<Self> {
        let raiz = caixa(gtk::Orientation::Vertical, 6, "tocador");
        raiz.set_halign(gtk::Align::End);
        raiz.set_valign(gtk::Align::End);
        raiz.set_visible(false);
        let t = Rc::new(Tocador {
            raiz, tela: gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).build(), titulo: rotulo("", "forte"), tempo: rotulo("0:00", "fraco"),
            barra: gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 1.0), play: botao("media-playback-pause", "Pausar", |_| {}), som: botao("som", "Tirar o som", |_| {}),
            estado: RefCell::default(), atual: RefCell::default(), painel: RefCell::new(Weak::new()), fila: RefCell::default(), dur: Cell::new(0.0), tem: Cell::new((false, false)),
            grande: Cell::new(false), vez: Cell::new(0), mexendo: Cell::new(false), eu: RefCell::new(Weak::new()),
        });
        *t.eu.borrow_mut() = Rc::downgrade(&t);
        let com = |f: fn(&Rc<Tocador>)| { let t = Rc::downgrade(&t); move |_: &gtk::Button| if let Some(t) = t.upgrade() { f(&t) } };
        let topo = caixa(gtk::Orientation::Horizontal, 6, "");
        t.titulo.set_hexpand(true);
        t.titulo.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        t.titulo.set_width_chars(10);
        topo.append(&simbolo("folder-music"));
        topo.append(&t.titulo);
        topo.append(&botao("ampliar", "Aumentar ou diminuir", com(|t| t.ampliar())));
        topo.append(&botao("window-close", "Fechar o player", com(|t| t.fechar())));
        t.raiz.append(&topo);
        t.tela.add_css_class("foto");
        t.raiz.append(&t.tela);
        t.barra.set_draw_value(false);
        t.barra.set_hexpand(true);
        t.barra.set_widget_name("posicao");
        t.raiz.append(&t.barra);
        let b = caixa(gtk::Orientation::Horizontal, 4, "");
        b.append(&botao("anterior", "Anterior", com(|t| t.andar(-1))));
        t.play.connect_clicked(com(|t| t.alternar()));
        b.append(&t.play);
        b.append(&botao("proximo", "Próximo", com(|t| t.andar(1))));
        t.tempo.set_hexpand(true);
        t.tempo.set_margin_start(6);
        b.append(&t.tempo);
        t.som.connect_clicked(com(|t| {
            if let Some(e) = &*t.estado.borrow() {
                let m = !e.mudo.fetch_xor(true, Relaxed);
                trocar(&t.som, if m { "sem-som" } else { "som" }, if m { "Voltar o som" } else { "Tirar o som" });
            }
        }));
        b.append(&t.som);
        let v = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.05);
        v.set_width_request(80);
        v.set_draw_value(false);
        v.set_tooltip_text(Some("Volume"));
        v.set_value(cfg(|c| c.volume));
        let t1 = Rc::downgrade(&t);
        v.connect_value_changed(move |v| {
            let x = v.value();
            mudar(|c| c.volume = x);
            if let Some(e) = t1.upgrade().and_then(|t| t.estado.borrow().clone()) { e.volume.store((x * x * 1000.0) as u64, Relaxed) }
        });
        b.append(&v);
        let t1 = Rc::downgrade(&t);
        b.append(&botao("document-open", "Abrir no programa de sempre", move |_| {
            let Some(t) = t1.upgrade() else { return };
            let a = t.atual.borrow().clone();
            let p = t.painel.borrow().upgrade();
            t.fechar();
            if let (Some(a), Some(p)) = (a, p) { p.abrir(&[a]) }
        }));
        t.raiz.append(&b);
        let t1 = Rc::downgrade(&t);
        t.barra.connect_change_value(move |_, _, v| {
            let Some(t) = t1.upgrade() else { return glib::Propagation::Proceed };
            // Espera a mão parar para recomeçar dali.
            t.mexendo.set(true);
            t.tempo.set_label(&format!("{} / {}", relogio(v), relogio(t.dur.get())));
            let n = t.vez.get() + 1;
            t.vez.set(n);
            let t2 = Rc::downgrade(&t);
            glib::timeout_add_local_once(Duration::from_millis(220), move || if let Some(t) = t2.upgrade().filter(|t| t.vez.get() == n) {
                t.mexendo.set(false);
                t.tocar_de(v.clamp(0.0, (t.dur.get() - 0.5).max(0.0)));
            });
            glib::Propagation::Proceed
        });
        t
    }

    pub fn aberto(&self) -> bool {
        self.raiz.is_visible()
    }

    pub fn abrir(&self, p: &Rc<Painel>, a: &Arq) {
        *self.painel.borrow_mut() = Rc::downgrade(p);
        *self.fila.borrow_mut() = p.vizinhos().into_iter().filter(|x| x.toca()).collect();
        self.carregar(a);
    }

    fn carregar(&self, a: &Arq) {
        let Some(c) = a.caminho() else { return };
        self.parar();
        *self.atual.borrow_mut() = Some(a.clone());
        self.titulo.set_label(&a.nome());
        self.titulo.set_tooltip_text(Some(&a.nome()));
        self.tempo.set_label("Abrindo…");
        self.tela.set_paintable(gdk::Paintable::NONE);
        self.raiz.set_visible(true);
        let n = self.vez.get() + 1;
        self.vez.set(n);
        let t = self.eu.borrow().clone();
        glib::spawn_future_local(async move {
            let s = gio::spawn_blocking(move || isolado::sonda(&c)).await.ok().flatten();
            let Some(t) = t.upgrade().filter(|t| t.vez.get() == n) else { return };
            let Some((dur, video, som)) = s else { return t.tempo.set_label("Não consegui tocar este arquivo.") };
            t.dur.set(dur);
            t.tem.set((video, som));
            t.barra.set_range(0.0, dur.max(1.0));
            t.barra.set_sensitive(dur > 0.0);
            t.tela.set_visible(video);
            t.medir();
            t.tocar_de(0.0);
        });
    }

    fn medir(&self) {
        let g = self.grande.get();
        let video = self.tem.get().0;
        let (l, a) = if g && video { (800, 450) } else { (380, 214) };
        self.raiz.set_size_request(l + 26, -1);
        self.tela.set_size_request(l, a);
    }

    fn ampliar(&self) {
        self.grande.set(!self.grande.get());
        self.medir();
        if self.tem.get().0 {
            let de = self.barra.value();
            self.tocar_de(de);
        }
    }

    fn tocar_de(&self, de: f64) {
        self.parar();
        let Some(c) = self.atual.borrow().as_ref().and_then(|a| a.caminho()) else { return };
        let (video, com_som) = self.tem.get();
        let v = cfg(|c| c.volume);
        let e = Arc::new(Estado { parar: false.into(), pausa: false.into(), fim: false.into(), mudo: false.into(), agora: ((de * 1000.0) as u64).into(), volume: ((v * v * 1000.0) as u64).into(), quadro: Mutex::new(None) });
        *self.estado.borrow_mut() = Some(e.clone());
        trocar(&self.play, "media-playback-pause", "Pausar");
        trocar(&self.som, "som", "Tirar o som");
        let escala = self.raiz.scale_factor().clamp(1, 2) as u32;
        let (l, a) = if self.grande.get() { (800 * escala, 450 * escala) } else { (380 * escala, 214 * escala) };
        let (e1, c1) = (e.clone(), c.clone());
        // Cada programa isolado morre com a linha que o abriu: por isso nasce dentro dela.
        std::thread::spawn(move || {
            let v = video.then(|| { let (e, c) = (e1.clone(), c1.clone()); std::thread::spawn(move || imagem(c, de, (l, a), com_som, e)) });
            if com_som { som(c1, de, e1.clone()); }
            if let Some(v) = v { if com_som { e1.fim.store(true, Relaxed) } let _ = v.join(); }
            e1.fim.store(true, Relaxed);
            e1.parar.store(true, Relaxed);
        });
        let t = self.eu.borrow().clone();
        glib::timeout_add_local(Duration::from_millis(1000 / QPS), move || {
            let Some(t) = t.upgrade().filter(|t| t.estado.borrow().as_ref().is_some_and(|x| Arc::ptr_eq(x, &e))) else {
                e.parar.store(true, Relaxed);
                return glib::ControlFlow::Break;
            };
            if let Some(q) = e.quadro.lock().unwrap_or_else(|x| x.into_inner()).take() {
                let q = gdk::MemoryTexture::new(l as i32, a as i32, gdk::MemoryFormat::R8g8b8a8, &glib::Bytes::from_owned(q), l as usize * 4);
                t.tela.set_paintable(Some(&q));
            }
            let s = e.agora.load(Relaxed) as f64 / 1000.0;
            if !t.mexendo.get() {
                t.barra.set_value(s);
                t.tempo.set_label(&format!("{} / {}", relogio(s), relogio(t.dur.get())));
            }
            if e.parar.load(Relaxed) && e.fim.load(Relaxed) {
                t.estado.borrow_mut().take();
                trocar(&t.play, "media-playback-start", "Tocar");
                // Terminou: segue para a próxima da pasta, até a última.
                if s + 2.0 >= t.dur.get() && t.posicao().is_some_and(|k| k + 1 < t.fila.borrow().len()) { t.andar(1) }
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    }

    fn posicao(&self) -> Option<usize> {
        let a = self.atual.borrow();
        let a = a.as_ref()?;
        self.fila.borrow().iter().position(|x| x.file.equal(&a.file))
    }
    fn andar(&self, d: i32) {
        let n = self.fila.borrow().len() as i32;
        if n == 0 { return }
        let k = (self.posicao().unwrap_or(0) as i32 + d).rem_euclid(n);
        let a = self.fila.borrow()[k as usize].clone();
        self.carregar(&a);
    }
    pub fn alternar(&self) {
        let e = self.estado.borrow().clone();
        match e {
            Some(e) => {
                let p = !e.pausa.fetch_xor(true, Relaxed);
                trocar(&self.play, if p { "media-playback-start" } else { "media-playback-pause" }, if p { "Continuar" } else { "Pausar" });
            }
            None => { let v = self.barra.value(); self.tocar_de(if v + 2.0 >= self.dur.get() { 0.0 } else { v }) }
        }
    }
    fn parar(&self) {
        if let Some(e) = self.estado.borrow_mut().take() { e.parar.store(true, Relaxed) }
    }
    pub fn fechar(&self) {
        self.vez.set(self.vez.get() + 1);
        self.parar();
        self.raiz.set_visible(false);
        self.tela.set_paintable(gdk::Paintable::NONE);
    }
}
