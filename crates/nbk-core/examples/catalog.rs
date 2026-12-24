//! Prints every operation and type as JSON, for generating a client:
//! `cargo run -p nbk-core --example catalog`

fn main() {
    println!("{:#}", nbk_core::catalog());
}
