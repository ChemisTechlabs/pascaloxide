use pascaloxide::cli;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match cli::parse(&args) {
        Ok(parsed) => std::process::exit(cli::run(parsed)),
        Err(e) => {
            eprintln!("pascaloxide: {e}");
            eprintln!("{}", cli::USAGE_LINE);
            std::process::exit(2);
        }
    }
}
