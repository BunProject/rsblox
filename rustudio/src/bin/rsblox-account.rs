fn main() {
    if let Err(error) = rsblox::account_tool::run(std::env::args().skip(1)) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
