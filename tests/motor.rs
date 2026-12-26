//! Uso comum do motor, em pastas temporárias. Quedas e outros discos: testes/queda.py, só em máquina virtual.
use gurim_files::motor::*;
use std::fs;
use std::path::{Path, PathBuf};

struct T(Resposta, u32);
impl Tela for T {
    fn conflito(&mut self, _: &Conflito) -> Decisao {
        self.1 += 1;
        Decisao { resposta: self.0, para_todos: false }
    }
    fn andamento(&mut self, _: &Andamento) {}
}

fn pasta(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("gurim-files-teste-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(d.join("o/P/sub")).unwrap();
    fs::create_dir_all(d.join("d")).unwrap();
    fs::write(d.join("o/P/a.txt"), "a").unwrap();
    fs::write(d.join("o/P/sub/b.bin"), vec![7u8; 3_000_000]).unwrap();
    // Cada teste roda no próprio processo de estado, sem tocar no da pessoa.
    std::env::set_var("XDG_STATE_HOME", std::env::temp_dir().join(format!("gurim-files-estado-{}", std::process::id())));
    d
}

fn fazer(tipo: Tipo, o: &Path, d: &Path, r: Resposta) -> (Relatorio, u32) {
    let mut t = T(r, 0);
    let p = Pedido { tipo, itens: vec![o.to_owned().into()], destino: d.to_owned() };
    (executar(&p, &Controle::default(), &mut t), t.1)
}

#[test]
fn copiar_mover_e_apagar() {
    let d = pasta("ciclo");
    let (r, _) = fazer(Tipo::Copiar, &d.join("o/P"), &d.join("d"), Resposta::Pular);
    assert!(r.erros.is_empty(), "{:?}", r.erros);
    assert_eq!(fs::read(d.join("d/P/sub/b.bin")).unwrap(), fs::read(d.join("o/P/sub/b.bin")).unwrap());
    fs::create_dir(d.join("m")).unwrap();
    let (r, _) = fazer(Tipo::Mover, &d.join("o/P"), &d.join("m"), Resposta::Pular);
    assert!(r.erros.is_empty() && !d.join("o/P").exists() && d.join("m/P/a.txt").exists());
    let (n, e) = apagar(&[d.join("m/P")], &Controle::default(), |_| {});
    assert!(n == 4 && e.is_empty() && !d.join("m/P").exists());
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn conflito_nunca_passa_por_cima_sem_pedir() {
    let d = pasta("conflito");
    fs::write(d.join("d/a.txt"), "antigo").unwrap();
    let o = d.join("o/P/a.txt");
    let (_, n) = fazer(Tipo::Copiar, &o, &d.join("d"), Resposta::Pular);
    assert!(n == 1 && fs::read_to_string(d.join("d/a.txt")).unwrap() == "antigo");
    fazer(Tipo::Copiar, &o, &d.join("d"), Resposta::ManterDois);
    assert_eq!(fs::read_to_string(d.join("d/a (2).txt")).unwrap(), "a");
    fazer(Tipo::Copiar, &o, &d.join("d"), Resposta::Substituir);
    assert_eq!(fs::read_to_string(d.join("d/a.txt")).unwrap(), "a");
    assert!(renomear(&d.join("d/a.txt"), "a (2).txt".as_ref()).is_err());
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn nomes_e_tamanhos() {
    for n in ["", ".", "..", "a/b", ".gurim-files-x"] {
        assert!(nome_valido(n.as_ref()).is_err(), "{n}");
    }
    assert!(nome_valido("Relatório (2).pdf".as_ref()).is_ok());
    assert_eq!((humano(999), humano(1500), humano(38_200_000_000)), ("999 B".into(), "1,5 KB".into(), "38,2 GB".into()));
}
