//! Leitura e vigia de uma pasta. A gtk::DirectoryList do GTK 4.22 usa memória já liberada quando a pasta
//! muda no mesmo instante em que a janela sai dela, e o programa cai; por isso a lista é nossa.
use super::comum::{icone_de, ATRIBUTOS, RAPIDOS};
use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

const LOTE: i32 = 1000;
/// O primeiro lote é pequeno: a pasta aparece na hora, por maior que seja.
const PRIMEIRO: i32 = 150;
/// Tempo para juntar mudanças seguidas numa atualização só.
const JUNTAR: Duration = Duration::from_millis(120);

pub struct Pasta {
    local: gio::File,
    pub itens: gio::ListStore,
    lendo: Cell<bool>,
    erro: RefCell<Option<glib::Error>>,
    mudou: RefCell<HashSet<PathBuf>>,
    marcado: Cell<bool>,
    vigia: RefCell<Option<gio::FileMonitor>>,
    ao_ler: RefCell<Vec<Rc<dyn Fn()>>>,
}

impl Drop for Pasta {
    fn drop(&mut self) {
        if let Some(v) = self.vigia.take() {
            v.cancel();
        }
    }
}

fn pronta(pasta: &gio::File, i: gio::FileInfo) -> gio::FileInfo {
    let f = pasta.child(i.name());
    let e_pasta = i.file_type() == gio::FileType::Directory;
    if !i.has_attribute("standard::content-type") {
        i.set_content_type(&if e_pasta { "inode/directory".into() } else { i.attribute_string("standard::fast-content-type").unwrap_or_default() });
    }
    if pasta.is_native() || e_pasta {
        i.set_icon(&icone_de(&i.content_type().unwrap_or_default(), &f, e_pasta));
    }
    // A chave da ordem por nome é calculada uma vez só, e não a cada comparação.
    i.set_attribute_object("gurim::chave", &glib::BoxedAnyObject::new(glib::FilenameCollationKey::from(i.display_name())));
    i.set_attribute_object("standard::file", &f);
    i
}

fn atributos(f: &gio::File) -> &'static str {
    if f.is_native() { RAPIDOS } else { ATRIBUTOS }
}

fn nosso_temporario(n: &std::path::Path) -> bool {
    n.as_os_str().as_encoded_bytes().starts_with(crate::motor::PREFIXO.as_bytes())
}

impl Pasta {
    pub fn nova(local: &gio::File) -> Rc<Self> {
        let p = Rc::new(Pasta {
            local: local.clone(),
            itens: gio::ListStore::new::<gio::FileInfo>(),
            lendo: Cell::new(false),
            erro: RefCell::default(),
            mudou: RefCell::default(),
            marcado: Cell::new(false),
            vigia: RefCell::default(),
            ao_ler: RefCell::default(),
        });
        p.ler();
        p
    }
    pub fn lendo(&self) -> bool {
        self.lendo.get()
    }
    pub fn erro(&self) -> Option<glib::Error> {
        self.erro.borrow().clone()
    }
    /// Chamado quando a leitura começa ou termina.
    pub fn ao_ler(&self, f: impl Fn() + 'static) {
        self.ao_ler.borrow_mut().push(Rc::new(f));
    }
    fn avisar(&self) {
        let v = self.ao_ler.borrow().clone();
        v.iter().for_each(|f| f());
    }

    fn ler(self: &Rc<Self>) {
        if self.lendo.replace(true) {
            return;
        }
        // Vigia antes de ler: o que mudar durante a leitura é conferido no fim dela.
        // A de administrador não é vigiada: um aviso do sistema pediria a senha de novo, sozinho.
        let v = (!super::admin::e(&self.local)).then(|| self.local.monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE).ok()).flatten();
        if let Some(v) = &v {
            let eu = Rc::downgrade(self);
            v.connect_changed(move |_, a, b, e| {
                if let Some(p) = eu.upgrade() {
                    p.evento(a, b, e);
                }
            });
        }
        if let Some(velho) = self.vigia.replace(v) {
            velho.cancel();
        }
        self.itens.remove_all();
        *self.erro.borrow_mut() = None;
        self.avisar();
        let (eu, local) = (Rc::downgrade(self), self.local.clone());
        glib::spawn_future_local(async move {
            let r = Self::encher(&eu, &local).await;
            let Some(p) = eu.upgrade() else { return };
            *p.erro.borrow_mut() = r.err();
            p.lendo.set(false);
            p.avisar();
            p.marcar();
        });
    }

    async fn encher(eu: &Weak<Self>, local: &gio::File) -> Result<(), glib::Error> {
        let e = local.enumerate_children_future(atributos(local), gio::FileQueryInfoFlags::NONE, glib::Priority::DEFAULT).await?;
        let mut lote = PRIMEIRO;
        loop {
            let v = e.next_files_future(lote, glib::Priority::DEFAULT).await?;
            lote = LOTE;
            // A janela já saiu desta pasta: para de ler.
            let Some(p) = eu.upgrade() else { return Ok(()) };
            if v.is_empty() {
                return Ok(());
            }
            let v: Vec<_> = v.into_iter().filter(|i| !nosso_temporario(&i.name())).map(|i| pronta(local, i)).collect();
            p.itens.extend_from_slice(&v);
        }
    }

    fn evento(self: &Rc<Self>, a: &gio::File, b: Option<&gio::File>, e: gio::FileMonitorEvent) {
        use gio::FileMonitorEvent as E;
        if a.equal(&self.local) {
            if matches!(e, E::Deleted | E::Unmounted | E::MovedOut) {
                self.ler();
            }
            return;
        }
        for f in [Some(a), b].into_iter().flatten().filter(|f| f.has_parent(Some(&self.local))) {
            if let Some(n) = f.basename().filter(|n| !nosso_temporario(n)) {
                self.mudou.borrow_mut().insert(n);
            }
        }
        self.marcar();
    }

    fn marcar(self: &Rc<Self>) {
        if self.lendo.get() || self.mudou.borrow().is_empty() || self.marcado.replace(true) {
            return;
        }
        let (eu, local) = (Rc::downgrade(self), self.local.clone());
        glib::spawn_future_local(async move {
            glib::timeout_future(JUNTAR).await;
            let Some(nomes) = eu.upgrade().map(|p| p.mudou.take()) else { return };
            // Cada nome é conferido no disco: o que vale é o que está lá agora, não a ordem dos avisos.
            let mut novos = HashMap::new();
            for n in nomes {
                let r = local.child(&n).query_info_future(atributos(&local), gio::FileQueryInfoFlags::NONE, glib::Priority::DEFAULT).await;
                match r {
                    Ok(i) => { novos.insert(n, Some(pronta(&local, i))); }
                    Err(e) if e.matches(gio::IOErrorEnum::NotFound) => { novos.insert(n, None); }
                    Err(_) => {}
                }
            }
            let Some(p) = eu.upgrade() else { return };
            p.marcado.set(false);
            if p.lendo.get() {
                // Outra leitura começou no meio: confere de novo quando ela acabar.
                p.mudou.borrow_mut().extend(novos.into_keys());
                return;
            }
            p.trocar(novos);
            p.marcar();
        });
    }

    fn trocar(&self, mut novos: HashMap<PathBuf, Option<gio::FileInfo>>) {
        let mut k = 0;
        while let Some(i) = self.itens.item(k).and_downcast::<gio::FileInfo>() {
            if novos.is_empty() {
                return;
            }
            match novos.remove(&i.name()) {
                Some(Some(n)) => self.itens.splice(k, 1, &[n]),
                Some(None) => {
                    self.itens.remove(k);
                    continue;
                }
                None => {}
            }
            k += 1;
        }
        let v: Vec<_> = novos.into_values().flatten().collect();
        self.itens.extend_from_slice(&v);
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::fs;

    fn rodar(ms: u64) {
        glib::MainContext::default().block_on(glib::timeout_future(Duration::from_millis(ms)));
    }
    fn nomes(p: &Pasta) -> Vec<String> {
        let mut v: Vec<_> = p.itens.iter::<gio::FileInfo>().map(|i| i.unwrap().name().display().to_string()).collect();
        v.sort();
        v
    }
    fn no_disco(d: &std::path::Path) -> Vec<String> {
        let mut v: Vec<_> = fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| !n.starts_with(crate::motor::PREFIXO)).collect();
        v.sort();
        v
    }

    #[test]
    fn acompanha_a_pasta() {
        let d = std::env::temp_dir().join(format!("gurim-files-vigia-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        (0..1200).for_each(|i| fs::write(d.join(format!("a{i}")), "x").unwrap());
        let p = Pasta::nova(&gio::File::for_path(&d));
        fs::write(d.join("durante a leitura"), "x").unwrap();
        rodar(1500);
        assert!(!p.lendo() && p.erro().is_none());
        assert_eq!(nomes(&p), no_disco(&d));

        (0..600).for_each(|i| fs::remove_file(d.join(format!("a{i}"))).unwrap());
        (600..700).for_each(|i| fs::rename(d.join(format!("a{i}")), d.join(format!("b{i}"))).unwrap());
        fs::rename(d.join("a800"), d.join("a801")).unwrap();
        fs::write(d.join(format!("{}x.parte", crate::motor::PREFIXO)), "x").unwrap();
        fs::write(d.join("a900"), "conteúdo maior").unwrap();
        rodar(2500);
        assert_eq!(nomes(&p), no_disco(&d));
        let i = p.itens.iter::<gio::FileInfo>().map(|i| i.unwrap()).find(|i| i.name().as_os_str() == "a900").unwrap();
        assert_eq!(i.size(), "conteúdo maior".len() as i64);

        // Sair da pasta com mudanças a caminho: era aqui que a lista do GTK derrubava o programa.
        for i in 0..200 {
            let q = Pasta::nova(&gio::File::for_path(&d));
            rodar(3);
            fs::write(d.join("a900"), format!("{i}")).unwrap();
            rodar(i % 7);
            drop(q);
        }
        fs::remove_dir_all(&d).unwrap();
        rodar(1500);
        assert!(nomes(&p).is_empty() && p.erro().is_some_and(|e| e.matches(gio::IOErrorEnum::NotFound)));
    }
}
