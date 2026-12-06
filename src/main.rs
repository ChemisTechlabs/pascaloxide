use std::io;

use pascaloxide::features::general;
use pascaloxide::server::handlers;
use pascaloxide::server::settings::ServerSettings;

fn print_help() {
    let settings = ServerSettings::default();
    println!("Environment variables:");
    for var in ["PP", "FPCDIR", "LAZARUSDIR", "FPCTARGET", "FPCTARGETCPU"] {
        println!(
            "  {var} = {}",
            std::env::var(var).unwrap_or_else(|_| "<unset>".to_string())
        );
    }
    println!("\ninitializationOptions (defaults):");
    println!(
        "{}",
        serde_json::to_string_pretty(&settings).unwrap_or_else(|_| "{}".to_string())
    );
    println!("\nCapabilities:");
    println!(
        "{}",
        serde_json::to_string_pretty(&general::capabilities()).unwrap_or_else(|_| "{}".to_string())
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print_help();
        return;
    }
    let mut initial = Vec::new();
    let mut i = 0;
    while i + 1 < args.len() {
        let method = args[i].clone();
        match std::fs::read_to_string(&args[i + 1]) {
            Ok(text) => match serde_json::from_str(&text) {
                Ok(value) => initial.push((method, value)),
                Err(e) => eprintln!("pascaloxide: invalid json in {}: {e}", args[i + 1]),
            },
            Err(e) => eprintln!("pascaloxide: cannot read {}: {e}", args[i + 1]),
        }
        i += 2;
    }
    let stdin = io::stdin();
    let stdout = io::stdout();
    if let Err(e) = handlers::run(stdin.lock(), stdout.lock(), &initial) {
        eprintln!("pascaloxide: {e}");
        std::process::exit(1);
    }
}
