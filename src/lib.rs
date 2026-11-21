#![allow(unused_features)]
#![feature(alloc_slice_into_array)]
#![feature(portable_simd)]
#![feature(adt_const_params)]
#![feature(stmt_expr_attributes)]
#![cfg_attr(target_feature = "avx2", feature(stdarch_const_x86))]
#![warn(unused_results)]
use crate::core::Res;
use crate::moves::Move;
use crate::perft::BulkCounting::*;
use crate::perft::Parallelize::{Parallel, SingleThreaded};
use crate::perft::{BulkCounting, PerftRes, do_perft, perft, splitperft};
use crate::pos::Position;
use crate::test_positions::{ExpectedPerftRes, STANDARD_FENS};
use std::cmp::min;
use std::ops::ControlFlow;
use std::ops::ControlFlow::{Break, Continue};
use std::time::Instant;

pub mod attacks;
pub mod core;
pub mod grandchildren;
pub mod movegen;
pub mod moves;
pub mod perft;
#[cfg(test)]
mod perft_tests;
pub mod pos;
pub mod test_positions;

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

fn parse_percentage(input: &str) -> Res<u64> {
    let input = input.trim_ascii();
    if input.is_empty() {
        return Ok(100);
    }
    input
        .parse()
        .map_err(|_| format!("Invalid percentage '{input}'"))
}

fn handle_input(mut line: &str, pos: &mut Position) -> Res<ControlFlow<()>> {
    line = line.trim_ascii();

    if let Some(rest) = line
        .strip_prefix("-bench-no-bulk")
        .or_else(|| line.strip_prefix("-bnb"))
    {
        benchmark(NoBulk, parse_percentage(rest)?);
        return Ok(Break(()));
    } else if let Some(rest) = line
        .strip_prefix("--bench-d1-bulk")
        .or_else(|| line.strip_prefix("-bd1b"))
    {
        benchmark(D1Bulk, parse_percentage(rest)?);
        return Ok(Break(()));
    } else if let Some(rest) = line
        .strip_prefix("--benchmark")
        .or_else(|| line.strip_prefix("-b"))
    {
        benchmark(SuperBulk, parse_percentage(rest)?);
        return Ok(Break(()));
    } else if line == "x" || line == "quit" {
        return Ok(Break(()));
    } else if line == "help" || line == "-h" || line == "--help" {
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
    let mut split = true;
    let mut parse_split = |line: &mut &str| {
        if let Some(rest) = line.strip_prefix("no_split") {
            split = false;
            *line = rest.trim_ascii();
        }
    };
    parse_split(&mut line);
    let mut bulk = SuperBulk;
    let mut parse_bulk = |line: &mut &str| {
        if let Some(rest) = line.strip_prefix("no_bulk") {
            bulk = NoBulk;
            *line = rest.trim_ascii();
        } else if let Some(rest) = line.strip_prefix("d1_bulk") {
            bulk = D1Bulk;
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
    parse_split(&mut line);
    parse_bulk(&mut fen);
    parse_parallelize(&mut fen);
    if !fen.is_empty() {
        *pos = parse_pos(fen)?;
    }
    if split {
        println!("{}", splitperft(*pos, depth, bulk, parallelize));
    } else {
        println!("{}", perft(*pos, depth, bulk, parallelize));
    }
    Ok(Continue(()))
}

pub fn run(pos: &mut Position, lines: impl Iterator<Item = String>) -> Option<()> {
    for line in lines {
        if line.is_empty() {
            continue;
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
        "`[go] [no_split] [<bulk>] [<parallel>] [perft] [depth] <d> [[position] <fen_or_name> [moves <moves>]]`"
    );
    println!("`<d>` is the perft depth. Larger values take longer to finish.");
    println!("`no_split` disables showing the nodes per move of the root position");
    println!(
        "`<bulk>` can be `no_bulk` or `d1_bulk`. They disable bulk counting completely / past depth 1, which makes the program slower."
    );
    println!(
        "`<parallel>` can be `p` or `parallel` and makes the program use all available threads."
    );
    println!(
        "`<fen_or_name>` can be either `fen <FEN>`, `startpos` or `kiwipete`. <FEN> has to be a valid X-FEN or Shredder FEN."
    );
    println!("<moves> has to be a variation in (chess960) UCI notation.");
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
        "The `--benchmark`/`-b` flag runs a benchmark; `--bench-no-bulk`/`-bnb` runs the same without bulk counting \
        and `--bench-d1-bulk`/`-bd1b` with bulk counting only at depth 1."
    );
}

pub struct BenchmarkRes {
    pub nps: Vec<(f64, &'static str)>,
    pub res: PerftRes,
}

#[inline]
pub fn do_benchmark(
    bulk: BulkCounting,
    max_nodes: u64,
    expected: &[ExpectedPerftRes],
) -> BenchmarkRes {
    let mut nps = Vec::with_capacity(expected.len());
    let start = Instant::now();
    let mut nodes = 0;
    let mut min_depth = usize::MAX;
    for (i, r) in expected.iter().enumerate() {
        let depth = r.res.iter().rposition(|&n| n <= max_nodes).unwrap();
        let before = Instant::now();
        let perft_res = do_perft(
            Position::from_fen(r.fen).unwrap(),
            depth,
            bulk,
            SingleThreaded,
        );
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
    BenchmarkRes { nps, res }
}

pub fn benchmark(bulk: BulkCounting, percentage: u64) {
    let max_nodes = match bulk {
        NoBulk => 3_000_000 * percentage / 100,
        D1Bulk => 20_000_000 * percentage / 100,
        SuperBulk => 30_000_000 * percentage / 100,
    };
    let expected = STANDARD_FENS
        .iter()
        .map(|&f| ExpectedPerftRes::new(f))
        .collect::<Vec<_>>();
    let BenchmarkRes { mut nps, res } = do_benchmark(bulk, max_nodes, &expected);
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
