//! Leitor de fotos que roda isolado e fica ligado: `gurim-files --ajudante-de-imagens`.
//! Recebe pela entrada padrão um arquivo já aberto (só leitura) e devolve pontos crus. Não abre caminho nenhum.
//! Todos os leitores daqui são em Rust: um arquivo malfeito não estraga a memória, e o isolamento segura o resto.
use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags};
use std::fs::File;
use std::io::{Cursor, IoSliceMut, Read, Seek, SeekFrom, Write};
use std::mem::MaybeUninit;

pub const FOTO: u32 = 0;
pub const PROGRAMA_WINDOWS: u32 = 1;
const MAXIMO: u64 = 256 << 20;

pub fn rodar() -> std::process::ExitCode {
    let entrada = rustix::stdio::stdin();
    let mut saida = std::io::stdout().lock();
    loop {
        let mut pedido = [0u8; 8];
        let mut espaco = [MaybeUninit::<u8>::uninit(); 64];
        let mut anexo = RecvAncillaryBuffer::new(&mut espaco);
        let n = match rustix::net::recvmsg(entrada, &mut [IoSliceMut::new(&mut pedido)], &mut anexo, RecvFlags::CMSG_CLOEXEC) {
            Ok(r) => r.bytes,
            Err(rustix::io::Errno::INTR) => continue,
            Err(_) => return 1.into(),
        };
        if n != 8 {
            return 0.into();
        }
        let f = anexo.drain().find_map(|m| if let RecvAncillaryMessage::ScmRights(mut l) = m { l.next() } else { None });
        let (lado, tipo) = (u32::from_le_bytes(pedido[..4].try_into().unwrap()), u32::from_le_bytes(pedido[4..].try_into().unwrap()));
        let r = f.and_then(|f| {
            std::panic::catch_unwind(|| ler(File::from(f), lado.clamp(16, 2048), tipo)).ok().flatten()
        });
        let (l, a, b) = r.map(|i| { let i = i.into_rgba8(); (i.width(), i.height(), i.into_raw()) }).unwrap_or_default();
        let mut t = Vec::with_capacity(8 + b.len());
        t.extend(l.to_le_bytes());
        t.extend(a.to_le_bytes());
        t.extend(b);
        if saida.write_all(&t).and_then(|_| saida.flush()).is_err() {
            return 1.into();
        }
    }
}

fn ler(mut f: File, lado: u32, tipo: u32) -> Option<DynamicImage> {
    if tipo == PROGRAMA_WINDOWS {
        return abrir(&icone_do_exe(&mut f)?, lado);
    }
    let mut b = Vec::new();
    f.seek(SeekFrom::Start(0)).ok()?;
    f.take(MAXIMO).read_to_end(&mut b).ok()?;
    if b.starts_with(&[0xff, 0xd8]) {
        if let Some(i) = jpeg(&b, lado) {
            return Some(i);
        }
    }
    abrir(&b, lado)
}

fn caber(i: DynamicImage, lado: u32) -> DynamicImage {
    if i.width() <= lado && i.height() <= lado { i } else { i.thumbnail(lado, lado) }
}

fn abrir(b: &[u8], lado: u32) -> Option<DynamicImage> {
    let mut r = ImageReader::new(Cursor::new(b)).with_guessed_format().ok()?;
    let mut k = Limits::default();
    k.max_image_width = Some(30_000);
    k.max_image_height = Some(30_000);
    k.max_alloc = Some(1 << 30);
    r.limits(k);
    let mut d = r.into_decoder().ok()?;
    let giro = d.orientation().ok();
    let mut i = caber(DynamicImage::from_decoder(d).ok()?, lado);
    if let Some(g) = giro {
        i.apply_orientation(g);
    }
    Some(i)
}

/// JPEG já reduzido durante a leitura: várias vezes mais rápido que abrir a foto inteira.
fn jpeg(b: &[u8], lado: u32) -> Option<DynamicImage> {
    let mut d = jpeg_decoder::Decoder::new(b);
    d.set_max_decoding_buffer_size(512 << 20);
    d.read_info().ok()?;
    let l = lado as u16;
    let i = d.info()?;
    // `scale` garante pelo menos um dos lados; aqui a conta é pelo maior, para a foto não sair borrada.
    let (mut pl, mut pa) = (l, l);
    if i.width > i.height { pa = (l as u32 * i.height as u32 / i.width.max(1) as u32) as u16 } else { pl = (l as u32 * i.width as u32 / i.height.max(1) as u32) as u16 }
    let (w, h) = d.scale(pl.max(1), pa.max(1)).ok()?;
    let p = d.decode().ok()?;
    let (w, h) = (w as u32, h as u32);
    let giro = d.exif_data().and_then(image::metadata::Orientation::from_exif_chunk);
    let i = match d.info()?.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => DynamicImage::ImageRgb8(image::RgbImage::from_raw(w, h, p)?),
        jpeg_decoder::PixelFormat::L8 => DynamicImage::ImageLuma8(image::GrayImage::from_raw(w, h, p)?),
        _ => return None,
    };
    let mut i = caber(i, lado);
    if let Some(g) = giro {
        i.apply_orientation(g);
    }
    Some(i)
}

// ------------------------------------------------------------ ícone de um programa do Windows

struct Pe<'a> {
    f: &'a mut File,
    secoes: Vec<(u32, u32, u32)>,
    raiz: u64,
}

fn u16_(b: &[u8], k: usize) -> Option<u32> {
    Some(u16::from_le_bytes(b.get(k..k + 2)?.try_into().ok()?) as u32)
}
fn u32_(b: &[u8], k: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(k..k + 4)?.try_into().ok()?))
}

impl Pe<'_> {
    fn trecho(&mut self, de: u64, n: usize) -> Option<Vec<u8>> {
        if n > 8 << 20 {
            return None;
        }
        self.f.seek(SeekFrom::Start(de)).ok()?;
        let mut b = vec![0; n];
        self.f.read_exact(&mut b).ok()?;
        Some(b)
    }
    fn posicao(&self, rva: u32) -> Option<u64> {
        self.secoes.iter().find(|(v, t, _)| rva >= *v && rva - v < *t).map(|(v, _, p)| (rva - v) as u64 + *p as u64)
    }
    /// Entradas de uma pasta de recursos: (número, para onde aponta, é outra pasta).
    fn pasta(&mut self, onde: u32) -> Option<Vec<(u32, u32, bool)>> {
        let de = self.raiz + onde as u64;
        let c = self.trecho(de, 16)?;
        let n = (u16_(&c, 12)? + u16_(&c, 14)?).min(4096) as usize;
        let b = self.trecho(de + 16, n * 8)?;
        (0..n).map(|k| { let p = u32_(&b, k * 8 + 4)?; Some((u32_(&b, k * 8)?, p & 0x7fff_ffff, p >> 31 == 1)) }).collect()
    }
    /// Primeiro idioma de um recurso já escolhido.
    fn dados(&mut self, mut onde: u32, mut pasta: bool) -> Option<Vec<u8>> {
        for _ in 0..3 {
            if !pasta {
                let e = self.trecho(self.raiz + onde as u64, 8)?;
                let de = self.posicao(u32_(&e, 0)?)?;
                return self.trecho(de, u32_(&e, 4)? as usize);
            }
            let (_, o, p) = *self.pasta(onde)?.first()?;
            (onde, pasta) = (o, p);
        }
        None
    }
}

/// Lê só a tabela de recursos e devolve um .ico com a maior figura. Nada do programa é executado.
fn icone_do_exe(f: &mut File) -> Option<Vec<u8>> {
    let mut p = Pe { f, secoes: vec![], raiz: 0 };
    let c = p.trecho(0, 64)?;
    if &c[..2] != b"MZ" {
        return None;
    }
    let pe = u32_(&c, 60)? as u64;
    let c = p.trecho(pe, 24)?;
    if &c[..4] != b"PE\0\0" {
        return None;
    }
    let (n, opt) = (u16_(&c, 6)?.min(96) as usize, u16_(&c, 20)? as usize);
    let o = p.trecho(pe + 24, opt)?;
    let dirs = if u16_(&o, 0)? == 0x20b { 112 } else { 96 };
    let rva = u32_(&o, dirs + 16)?;
    let s = p.trecho(pe + 24 + opt as u64, n * 40)?;
    for k in 0..n {
        let b = &s[k * 40..];
        p.secoes.push((u32_(b, 12)?, u32_(b, 8)?.max(u32_(b, 16)?), u32_(b, 20)?));
    }
    p.raiz = p.posicao(rva)?;
    let tipos = p.pasta(0)?;
    let tipo = |t: u32| tipos.iter().find(|x| x.0 == t && x.2).map(|x| x.1);
    let (icones, grupos) = (tipo(3)?, tipo(14)?);
    let (_, onde, pasta) = *p.pasta(grupos)?.first()?;
    let g = p.dados(onde, pasta)?;
    // Maior largura (0 quer dizer 256) e, no empate, mais cores.
    let e = (0..u16_(&g, 4)?.min(64) as usize).filter_map(|k| g.get(6 + k * 14..20 + k * 14)).max_by_key(|e| (if e[0] == 0 { 256 } else { e[0] as u32 }, u16_(e, 6)))?;
    let id = u16_(e, 12)?;
    let (_, onde, pasta) = *p.pasta(icones)?.iter().find(|x| x.0 == id)?;
    let d = p.dados(onde, pasta)?;
    let mut ico = vec![0, 0, 1, 0, 1, 0];
    ico.extend(&e[..8]);
    ico.extend((d.len() as u32).to_le_bytes());
    ico.extend(22u32.to_le_bytes());
    ico.extend(d);
    Some(ico)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn arquivo(b: &[u8]) -> File {
        let f = File::from(rustix::fs::memfd_create("t", rustix::fs::MemfdFlags::CLOEXEC).unwrap());
        (&f).write_all(b).unwrap();
        f
    }

    /// Arquivos estragados de todo jeito: nunca pode travar nem cair fora do `catch_unwind`.
    #[test]
    fn aguenta_lixo() {
        let mut png = Vec::new();
        DynamicImage::new_rgb8(40, 30).write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let mut jpg = Vec::new();
        DynamicImage::new_rgb8(400, 300).write_to(&mut Cursor::new(&mut jpg), image::ImageFormat::Jpeg).unwrap();
        assert_eq!(ler(arquivo(&jpg), 64, FOTO).unwrap().width(), 64);
        let mut exe = vec![0u8; 4096];
        exe[..2].copy_from_slice(b"MZ");
        exe[60] = 64;
        exe[64..68].copy_from_slice(b"PE\0\0");
        exe[70] = 1;
        exe[84] = 240;
        exe[88..90].copy_from_slice(&[0x0b, 2]);
        let mut x = 12345u64;
        let mut acaso = || { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x };
        for k in 0..6000 {
            for (tipo, base) in [(FOTO, &png), (FOTO, &jpg), (PROGRAMA_WINDOWS, &exe)] {
                let mut b = base.clone();
                for _ in 0..1 + k % 12 {
                    let i = (acaso() as usize) % b.len();
                    b[i] = acaso() as u8;
                }
                b.truncate(b.len() - (acaso() as usize) % (b.len() / 2));
                let r = std::panic::catch_unwind(|| ler(arquivo(&b), 64, tipo).map(|i| (i.width(), i.height())));
                assert!(r.is_ok_and(|r| r.is_none_or(|(l, a)| l <= 64 && a <= 64)));
            }
        }
    }
}
