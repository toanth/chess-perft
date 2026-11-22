use crate::movegen::MoveCallback;
use crate::moves::Move;
use crate::perft::BulkCounting::*;
use crate::pos::Position;
use rayon::prelude::*;
use std::fmt;
use std::fmt::Display;
use std::marker::ConstParamTy;
use std::time::{Duration, Instant};

#[derive(Debug, Copy, Clone, Eq, PartialEq, ConstParamTy)]
pub enum BulkCounting {
    NoBulk,
    D1Bulk,
    SuperBulk,
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum Parallelize {
    Parallel,
    SingleThreaded,
}

const MIN_PARALLELIZE_DEPTH: usize = 5;

fn perft_impl<const B: BulkCounting>(pos: Position, depth: usize, parallelize: Parallelize) -> u64 {
    match B {
        NoBulk => {
            if depth == 0 {
                return 1;
            }
        }
        D1Bulk => {
            debug_assert!(depth >= 1);
            if depth == 1 {
                return pos.num_moves() as u64;
            }
        }
        SuperBulk => {
            debug_assert!(depth >= 3);
            if depth == 3 {
                return pos.num_grand_grandchildren() as u64;
            }
        }
    }
    if parallelize == Parallelize::Parallel && depth >= MIN_PARALLELIZE_DEPTH {
        let moves = pos.legal_moves();
        moves
            .par_iter()
            .map(|&m| {
                let mut child = pos;
                child.make_move(m);
                perft_impl::<B>(child, depth - 1, parallelize)
            })
            .sum()
    } else {
        let mut res = 0;
        let f = |m: Move| {
            let mut new_pos = pos;
            new_pos.make_move(m);
            res += perft_impl::<B>(new_pos, depth - 1, parallelize);
        };
        pos.legal_moves_impl(MoveCallback { f });
        res
    }
}

pub fn do_perft(pos: Position, depth: usize, bulk: BulkCounting, parallelize: Parallelize) -> u64 {
    match bulk {
        NoBulk => perft_impl::<{ NoBulk }>(pos, depth, parallelize),
        D1Bulk => match depth {
            0 => 1,
            _ => perft_impl::<{ D1Bulk }>(pos, depth, parallelize),
        },
        SuperBulk => match depth {
            0 => 1,
            1 => pos.num_moves() as u64,
            2 => pos.num_grandchildren() as u64,
            _ => perft_impl::<{ SuperBulk }>(pos, depth, parallelize),
        },
    }
}

pub fn perft(
    pos: Position,
    depth: usize,
    bulk: BulkCounting,
    parallelize: Parallelize,
) -> PerftRes {
    let start = Instant::now();
    let nodes = do_perft(pos, depth, bulk, parallelize);
    PerftRes {
        time: start.elapsed(),
        nodes,
        depth,
        parallelize,
    }
}

pub fn splitperft(
    pos: Position,
    depth: usize,
    bulk: BulkCounting,
    parallelize: Parallelize,
) -> SplitPerftRes {
    assert!(depth > 0);
    let mut children = vec![];
    let mut nodes = 0;
    let start = Instant::now();
    for m in pos.legal_moves() {
        let mut child = pos;
        child.make_move(m);
        let child_nodes = do_perft(child, depth - 1, bulk, parallelize);
        nodes += child_nodes;
        children.push((m, child_nodes));
    }
    let time = start.elapsed();
    let perft_res = PerftRes {
        time,
        nodes,
        depth,
        parallelize,
    };
    SplitPerftRes {
        perft_res,
        children,
    }
}

fn format_time(time: Duration) -> String {
    let time = time.as_millis();
    if time < 10_000 {
        format!("{}ms", time)
    } else if time < 60_000 {
        format!("{:.1}s", time as f64 / 1000.)
    } else {
        format!("{:.1}min", time as f64 / 60_000.)
    }
}

fn format_nps(nodes: u64, time: Duration) -> String {
    let mut nps = nodes as f64 / time.as_secs_f64();
    let suffix = ["", "K", "M", "B", "T", "Q"];
    for suffix in suffix {
        if nps < 10_000. {
            return format!("{nps:.1}{suffix}");
        }
        nps /= 1_000.;
    }
    format!("{:.0}Q", nps * 1_000.)
}

#[derive(Copy, Clone, Debug)]
pub struct PerftRes {
    pub time: Duration,
    pub nodes: u64,
    pub depth: usize,
    pub parallelize: Parallelize,
}

impl Display for PerftRes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let time = format_time(self.time);
        let nps = format_nps(self.nodes, self.time);
        let parallel = match self.parallelize {
            Parallelize::Parallel => " parallel",
            Parallelize::SingleThreaded => "",
        };
        write!(
            f,
            "Finished{parallel} perft depth {depth} in {time} ({nps}nps)\nNodes: {nodes}",
            depth = self.depth,
            nodes = self.nodes,
        )
    }
}

#[derive(Debug)]
pub struct SplitPerftRes {
    pub perft_res: PerftRes,
    pub children: Vec<(Move, u64)>,
}

impl Display for SplitPerftRes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for child in &self.children {
            writeln!(f, "{0}\t{1}", child.0, child.1)?;
        }
        let nodes = self.perft_res.nodes;
        let time = self.perft_res.time;
        let nps = format_nps(nodes, time);
        let time = format_time(time);
        let parallel = match self.perft_res.parallelize {
            Parallelize::Parallel => " parallel",
            Parallelize::SingleThreaded => "",
        };
        write!(
            f,
            "Finished{parallel} splitperft depth {depth} with {children} children in {time} ({nps}nps)\nNodes: {nodes}",
            depth = self.perft_res.depth,
            children = self.children.len(),
        )?;
        Ok(())
    }
}
