//! `weft`

fn main() {
    let code = weft_cli::run(
        std::env::args(),
        |key| std::env::var(key).ok(),
        &mut std::io::stdin().lock(),
        &mut std::io::stdout().lock(),
        &mut std::io::stderr().lock(),
    );
    std::process::exit(code);
}
