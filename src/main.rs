fn main() -> gtk::glib::ExitCode {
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
    gurim_files::janela::rodar()
}
