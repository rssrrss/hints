fn main() {
    std::process::exit(hints::cli::main(std::env::args().skip(1).collect()));
}
