//! Usa o motor pela linha de comando, só para os testes. Não entra no pacote.
//!   prova copiar|mover pular|trocar|dois ORIGEM... DESTINO     prova retomar RESPOSTA     prova apagar ITEM...
use gurim_files::motor::*;
struct T(Resposta);
impl Tela for T {
    fn conflito(&mut self, _: &Conflito) -> Decisao { Decisao { resposta: self.0, para_todos: false } }
    fn andamento(&mut self, _: &Andamento) {}
}
fn dizer(r: &Relatorio) -> i32 {
    for (p, e) in &r.erros { eprintln!("erro: {}: {e}", p.display()) }
    println!("feitos={} pulados={} erros={} cancelado={}", r.feitos, r.pulados, r.erros.len(), r.cancelado);
    (!r.erros.is_empty()) as i32
}
fn main() {
    let a: Vec<_> = std::env::args_os().skip(1).collect();
    let resp = |s: &std::ffi::OsStr| match s.to_str() { Some("trocar") => Resposta::Substituir, Some("dois") => Resposta::ManterDois, _ => Resposta::Pular };
    let c = Controle::default();
    let sai = match a[0].to_str() {
        Some("retomar") => { let mut s = 0; for i in interrompidas() { s |= dizer(&retomar(i, &c, &mut T(resp(&a[1])))) } s }
        Some("apagar") => { let (n, e) = apagar(&a[1..].iter().map(Into::into).collect::<Vec<_>>(), &c, |_| {}); println!("apagados={n} erros={e:?}"); 0 }
        t => {
            let k = a.len() - 1;
            let p = Pedido { tipo: if t == Some("mover") { Tipo::Mover } else { Tipo::Copiar },
                itens: a[2..k].iter().map(|x| std::path::PathBuf::from(x).into()).collect(), destino: (&a[k]).into() };
            dizer(&executar(&p, &c, &mut T(resp(&a[1]))))
        }
    };
    std::process::exit(sai)
}
