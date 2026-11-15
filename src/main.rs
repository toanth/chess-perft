use chess_perft::pos::Position;
use chess_perft::{attacks, run};
use std::env::args;
use std::io;

fn print_info() {
    let debug = if cfg!(debug_assertions) { "on" } else { "off" };
    if cfg!(all(target_arch = "x86_64", not(target_feature = "avx2"))) {
        println!("Generic target; compile with '-C target-cpu=native' for better performance")
    }
    println!(
        "Compiled for {} on {}, debug assertions are {debug}",
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    let fallback = if cfg!(target_feature = "avx2") {
        "avx2"
    } else {
        "generic"
    };
    if !cfg!(feature = "pext-lookup") {
        println!("The PEXT feature is disabled, using {fallback} fallback");
    } else if !cfg!(target_feature = "bmi2") {
        println!("PEXT is unavailable, using {fallback} fallback");
    }
}

fn main() {
    attacks::force_init();
    print_info();
    let mut pos = Position::new();
    let Some(()) = run(&mut pos, args().skip(1)) else {
        return;
    };
    println!("Enter a depth and FEN, or 'x' to quit");
    _ = run(&mut pos, io::stdin().lines().map(|l| l.unwrap()));
}
