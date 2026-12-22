//! `weft`

fn main() {
    let code = weft_cli::run(
        std::env::args(),
        |key| std::env::var(key).ok(),
        &mut std::io::stdin().lock(),
        &mut weft_cli::terminal::output(),
        &mut weft_cli::terminal::errors(),
    );
    std::process::exit(code);
}
