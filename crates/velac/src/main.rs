//! `velac` — the Vela compiler driver and experimentation CLI.

mod cli;
mod commands;
mod playground;

fn main() {
    let command = match cli::parse_args(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("velac: {error}\n");
            eprint!("{}", cli::usage());
            std::process::exit(2);
        }
    };
    std::process::exit(commands::run(&command));
}
