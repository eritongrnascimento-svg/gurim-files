fn main() -> gtk::glib::ExitCode {
    // Só o próprio programa chama isto, já dentro do isolamento.
    if std::env::args().nth(1).as_deref() == Some("--ajudante-de-imagens") {
        std::panic::set_hook(Box::new(|_| {}));
        let _ = gurim_files::ajudante::rodar();
        return gtk::glib::ExitCode::SUCCESS;
    }
    let a: Vec<_> = std::env::args().skip(1).collect();
    if a.iter().any(|x| x == "--versao" || x == "--version") {
        println!("Gurim Files {}", gurim_files::janela::versao());
        return gtk::glib::ExitCode::SUCCESS;
    }
    // Um erro com poder de administrador atinge o sistema inteiro: aqui ele não roda.
    if rustix::process::geteuid().is_root() {
        eprintln!("O Gurim Files não roda como administrador.");
        return gtk::glib::ExitCode::FAILURE;
    }
    match a.first().map(|x| x.as_str()) {
        Some("--gerente") => return gurim_files::gerente::servir(),
        Some("--portal") => return gurim_files::portal::servir(),
        Some("--escolher") => {
            repintura_completa();
            return gurim_files::janela::escolher();
        }
        _ => {}
    }
    repintura_completa();
    let pedido = match a.first().map(|x| x.as_str()) {
        Some("--mostrar") => Some("mostrar"),
        Some("--pastas") => Some(""),
        Some("--propriedades") => Some("propriedades"),
        _ => None,
    }.map(|como| (a[1..].iter().map(gtk::gio::File::for_commandline_arg).collect::<Vec<_>>(), como)).filter(|p| !p.0.is_empty());
    gurim_files::janela::rodar(pedido)
}

/// O GTK 4.22 calcula pequena demais a parte a repintar quando um texto muda, e sobra um risco do texto anterior.
/// Aqui a janela é sempre repintada inteira. Os programas abertos a partir dela não herdam a opção.
fn repintura_completa() {
    if std::env::var_os("GSK_DEBUG").is_some() {
        return;
    }
    std::env::set_var("GSK_DEBUG", "full-redraw");
    // A opção é lida quando nasce o primeiro desenhista.
    if gtk::init().is_ok() {
        drop(gtk::gsk::CairoRenderer::new());
    }
    std::env::remove_var("GSK_DEBUG");
}
