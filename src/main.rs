// gives a warning for being unused when pext is not enabled
// (e.g. with `RUSTFLAGS="-C target-cpu=..."`)

#![allow(unused_features)]
#![feature(alloc_slice_into_array)]
#![feature(portable_simd)]
#![feature(adt_const_params)]
#![feature(stdarch_const_x86)]
use crate::core::Res;
use crate::moves::Move;
use crate::perft::BulkCounting::{Bulk, NoBulk};
use crate::perft::Parallelize::{Parallel, SingleThreaded};
use crate::perft::{BulkCounting, PerftRes, perft_impl, splitperft};
use crate::pos::Position;
use crate::test_positions::{ExpectedPerftRes, STANDARD_FENS};
use std::cmp::min;
use std::env::args;
use std::io;
use std::ops::ControlFlow;
use std::ops::ControlFlow::{Break, Continue};
use std::time::Instant;

mod attacks;
mod core;
mod movegen;
mod moves;
mod perft;
#[cfg(test)]
mod perft_tests;
mod pos;
mod test_positions;

fn parse_pos(mut input: &str) -> Res<Position> {
    input = input.strip_prefix("position ").unwrap_or(input);
    input = input.strip_prefix("fen ").unwrap_or(input);
    let Some((fen, moves)) = input.split_once(" moves ") else {
        return Position::from_fen(&input);
    };
    let mut pos = Position::from_fen(&fen)?;
    for m in moves.split_ascii_whitespace() {
        let m = Move::parse(m, &pos)?;
        if !pos.is_probably_legal(m) {
            return Err(format!("Move '{m}' is not legal in {pos}"));
        }
        pos.make_move(m);
    }
    Ok(pos)
}

fn handle_input(mut line: &str, pos: &mut Position) -> Res<ControlFlow<()>> {
    line = line.trim_ascii();
    if line == "x" || line == "quit" {
        return Ok(Break(()));
    } else if line == "help" {
        print_help();
        return Ok(Continue(()));
    } else if line == "uci" {
        println!("id name chess-perft");
        println!("id author ToTheAnd");
        println!("uciok");
        return Ok(Continue(()));
    } else if line == "ucinewgame" {
        return Ok(Continue(()));
    } else if line.starts_with("position ") {
        *pos = parse_pos(line)?;
        return Ok(Continue(()));
    } else if line == "show" || line == "debug" || line == "d" {
        println!("{pos}");
        return Ok(Continue(()));
    }
    let mut bulk = Bulk;
    let mut parse_bulk = |line: &mut &str| {
        if let Some(rest) = line.strip_prefix("no_bulk") {
            bulk = NoBulk;
            *line = rest.trim_ascii();
        }
    };
    parse_bulk(&mut line);
    let mut parallelize = SingleThreaded;
    let mut parse_parallelize = |line: &mut &str| {
        if let Some(rest) = line
            .strip_prefix("parallel")
            .or_else(|| line.strip_prefix("p"))
        {
            parallelize = Parallel;
            *line = rest.trim_ascii();
        }
    };
    parse_parallelize(&mut line);
    line = line.strip_prefix("go ").unwrap_or(line);
    line = line.strip_prefix("perft ").unwrap_or(line);
    line = line.strip_prefix("depth ").unwrap_or(line);

    let (depth, mut fen) = line.split_once(" ").unwrap_or((line, ""));
    let depth = depth
        .parse::<usize>()
        .map_err(|_| format!("Failed to parse depth '{depth}'"))?;
    parse_bulk(&mut fen);
    parse_parallelize(&mut fen);
    if !fen.is_empty() {
        *pos = parse_pos(fen)?;
    }
    println!("{}", splitperft(*pos, depth, bulk, parallelize));
    Ok(Continue(()))
}

fn run(pos: &mut Position, lines: impl Iterator<Item = String>) -> Option<()> {
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if line == "--help" || line == "-h" {
            print_help();
            return None;
        } else if line == "--benchmark" || line == "-b" {
            benchmark(Bulk);
            return None;
        } else if line == "-bench-no-bulk" || line == "-bnb" {
            benchmark(NoBulk);
            return None;
        }
        match handle_input(&line, pos) {
            Err(err) => {
                println!("{err}");
                continue;
            }
            Ok(Break(())) => return None,
            Ok(Continue(())) => {}
        };
    }
    Some(())
}

fn print_help() {
    println!("Usage: Enter commands with the following syntax:");
    println!(
        "`[go] [no_bulk] [<parallel>] [perft] [depth] <d> [[position] <fen_or_name> [moves <moves>]]`"
    );
    println!("`<d>` is the perft depth. Larger values take longer to finish.");
    println!("`no_bulk` disables bulk counting, which makes the program slower.");
    println!(
        "`<parallel>` can be `p` or `parallel` and makes the program use all available threads."
    );
    println!(
        "`<fen_or_name>` can be either `fen <FEN>`, `startpos` or `kiwipete`. <FEN> has to be a valid X-FEN or Shredder FEN."
    );
    println!("<moves> has to be a variation in UCI notation.");
    println!("An attempt is made to detect invalid FENs and moves, but no guarantees are given.");
    println!(
        "We support positions with up to 64 pieces (as long as each side has exactly one king)."
    );
    println!(
        "All other optional parts have no effect and only exist for compatibility with existing match/perft runners."
    );
    println!(
        "Also supported: UCI `position`, `uci`, `ucinewgame`, `quit` commands; `show` prints the current FEN."
    );
    println!(
        "\nCommand line arguments are interpreted the same way as user input, \
    e.g. `<program> '1' 'quit'` prints the legal moves in the default position (startpos) and then exits."
    );
    println!(
        "The `--benchmark`/`-b` flag runs a benchmark; `--bench-no-bulk`/`-bnb` runs the same without bulk counting."
    );
}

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

fn benchmark(bulk: BulkCounting) {
    let max_nodes = match bulk {
        NoBulk => 3_000_000,
        Bulk => 20_000_000,
    };
    let expected = STANDARD_FENS
        .iter()
        .map(|&f| ExpectedPerftRes::new(f))
        .collect::<Vec<_>>();
    let mut nps = Vec::with_capacity(expected.len());
    let start = Instant::now();
    let mut nodes = 0;
    let mut min_depth = usize::MAX;
    for (i, r) in expected.iter().enumerate() {
        let depth = r.res.iter().rposition(|&n| n <= max_nodes).unwrap();
        let before = Instant::now();
        let perft_res = match bulk {
            NoBulk => {
                perft_impl::<{ NoBulk }>(Position::from_fen(r.fen).unwrap(), depth, SingleThreaded)
            }
            Bulk => {
                perft_impl::<{ Bulk }>(Position::from_fen(r.fen).unwrap(), depth, SingleThreaded)
            }
        };
        nodes += perft_res;
        let elapsed = before.elapsed().as_secs_f64();
        nps.push((perft_res as f64 / elapsed / 1_000_000., r.fen));
        min_depth = min(min_depth, depth);
        assert_eq!(
            r.res[depth], perft_res,
            "position {i}, depth {depth}, FEN '{}'",
            r.fen
        );
    }
    let time = start.elapsed();
    let res = PerftRes {
        time,
        nodes,
        depth: min_depth,
        parallelize: SingleThreaded,
    };
    nps.sort_by(|(a_nps, _), (b_nps, _)| f64::total_cmp(a_nps, b_nps));
    let _fens = nps.iter().map(|(_, fen)| *fen).collect::<Vec<_>>();
    let n = nps.len();
    let nps = nps.iter().map(|(nps, _)| *nps).collect::<Vec<_>>();
    let avg = nps.iter().sum::<f64>() / n as f64;
    let median = nps[n / 2];
    let a = nps[n / 20];
    let b = nps[n * 19 / 20];
    let l = nps[1];
    let h = nps[n - 1];
    println!("{res}");
    println!(
        "Mnps: avg {avg:.1}, median {median:.1}, 5th/95th percentile [{a:.1}, {b:.1}], span[{l:.1}, {h:.1}]"
    );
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
