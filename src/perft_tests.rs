use crate::moves::Move;
use crate::perft::BulkCounting::SuperBulk;
use crate::perft::Parallelize::{Parallel, SingleThreaded};
use crate::perft::perft;
use crate::pos::Position;
use crate::test_positions::{
    CHESS_960_FENS, CUSTOM_FENS, ExpectedPerftRes, INVALID, STANDARD_FENS,
};
use rayon::prelude::*;
use std::io::{Write, stdout};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

#[test]
fn simple_test() {
    let mut pos = Position::from_fen("    8/7r/8/K1k5/8/8/4p3/8 b - - 10 11").unwrap();
    let mov = Move::parse("e2e1q", &pos).unwrap();
    pos.make_move(mov);
    let res = perft(pos, 5, SuperBulk, SingleThreaded);
    assert_eq!(res.nodes, 15010);
}

#[test]
fn simple_testpos() {
    let pos = Position::from_fen("8/8/8/8/8/1K6/p1N5/1k6 w - - 0 1").unwrap();
    let expected = [1, 11, 60, 542, 3980, 37102];
    for (depth, nodes) in expected.into_iter().enumerate() {
        let res = perft(pos, depth, SuperBulk, SingleThreaded);
        assert_eq!(res.nodes, nodes, "{depth}");
    }
}

#[test]
fn kiwipete_test() {
    let pos =
        Position::from_fen("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1")
            .unwrap();
    let res = perft(pos, 4, SuperBulk, Parallel);
    assert_eq!(res.nodes, 4_085_603);
    // kiwipete after white castles (cheaper to run than increasing the depth of kiwipete, and failed perft once in motors), SuperBulk
    let pos =
        Position::from_fen("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R4RK1 b kq - 1 1")
            .unwrap();
    let res = perft(pos, 4, SuperBulk, Parallel);
    assert_eq!(res.nodes, 4_119_629);
    // kiwipete after white plays a2a3
    let pos =
        Position::from_fen("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/P1N2Q1p/1PPBBPPP/R3K2R b KQkq - 0 1")
            .unwrap();
    let res = perft(pos, 4, SuperBulk, Parallel);
    assert_eq!(res.nodes, 4_627_439);
}

#[test]
fn leonids_position_test() {
    let pos =
        Position::from_fen("q2k2q1/2nqn2b/1n1P1n1b/2rnr2Q/1NQ1QN1Q/3Q3B/2RQR2B/Q2K2Q1 w - - 0 1")
            .unwrap();
    let res = perft(pos, 1, SuperBulk, SingleThreaded);
    assert_eq!(res.nodes, 99);
    assert!(res.time.as_millis() <= 20);
    let res = perft(pos, 2, SuperBulk, SingleThreaded);
    assert_eq!(res.nodes, 6271);
    let res = perft(pos, 3, SuperBulk, SingleThreaded);
    assert_eq!(res.nodes, 568_299);
    if cfg!(not(debug_assertions)) {
        let res = perft(pos, 4, SuperBulk, SingleThreaded);
        assert_eq!(res.nodes, 34_807_627);
    }
}

fn run_tests(test_positions: &[(&str, &[u64])]) {
    for (fen, expected) in test_positions {
        let pos = Position::from_fen(fen).unwrap();
        for depth in 0..expected.len() {
            let res = perft(pos, depth, SuperBulk, SingleThreaded);
            assert_eq!(res.nodes, expected[depth], "depth {depth}: {fen}");
        }
    }
}

#[test]
fn slider_test() {
    #[rustfmt::skip]
    let tests: &[(&str, &[u64])] = &[
        ("k7/8/1p1p1p1p/1P1P1P1P/8/8/8/KR1R1R1R w K - 0 1", &[1, 20, 60, 1581, 6400, 191652]),
        ("k1r1r1r1/8/1p1p1p1p/1P1P1P1P/8/8/3B4/KR1R1R1R b Bc - 0 1", &[1, 30, 775, 24687, 691245])
    ];
    run_tests(tests);
}

#[test]
fn castling_perft_test() {
    // this is not actually a reachable position, but we accept it, so we should handle it
    let fen = "r3k2r/ppp1pp1p/2nqb1Nn/3p4/4P3/2PP4/1PPPNBPP/2NRQK1R w KQkq -";
    let pos = Position::from_fen(fen).unwrap();
    let expected: &[u64] = &[
        33,
        1328,
        42079,
        1700714,
        #[cfg(not(debug_assertions))]
        53117779,
    ];
    for (depth, &perft_num) in expected.iter().enumerate() {
        assert_eq!(
            perft(pos, depth + 1, SuperBulk, SingleThreaded).nodes,
            perft_num,
            "{pos} {}",
            depth + 1
        );
    }
}

#[test]
fn no_choice_test() {
    let fen = "5b1k/4p1p1/4P1P1/8/8/1p1p4/1P1P4/K1B5 w - - 0 1";
    let pos = Position::from_fen(fen).unwrap();
    let res = perft(pos, 500, SuperBulk, SingleThreaded);
    assert_eq!(res.nodes, 1);
    let res = perft(pos, 500, SuperBulk, SingleThreaded);
    assert_eq!(res.nodes, 1);
}

#[test]
fn promotion_test() {
    #[rustfmt::skip]
    let tests: &[(&str, &[u64])] = &[
        ("k7/8/8/8/8/8/5Np1/4KN2 b - - 3 2", &[1, 11, 105, 1118, 12074, 160004]),
        ("k7/8/8/8/8/8/6p1/K4R2 b - - 1 2", &[1, 11, 104, 1044, 13143]),
        ("1Kr5/1P1k4/8/8/8/8/1p6/8 w - - 0 1", &[1, 5, 47, 421, 5344, 60304]),
    ];
    run_tests(tests);
}

// ** The following tests are based on tests by kz04px: <https://github.com/kz04px/rawr/blob/master/tests/perft_extra.rs> **

#[test]
fn perft_enpassant() {
    #[rustfmt::skip]
    let tests: &[(&str, &[u64])] = &[
        // EP
        ("8/8/8/8/1k1PpN1R/8/8/4K3 b - d3 0 1", &[1, 9, 193, 1322]),
        ("8/8/8/8/1k1Ppn1R/8/8/4K3 b - d3 0 1", &[1, 17, 220, 3001]),
        ("4k3/8/8/2PpP3/8/8/8/4K3 w - d6 0 1", &[1, 9, 47, 376, 2321]),
        ("4k3/8/8/8/2pPp3/8/8/4K3 b - d3 0 1", &[1, 9, 47, 376, 2321]),
        // EP - pinned diagonal
        ("8/5k2/8/2Pp4/8/1B6/8/6K1 w - d6 0 1", &[1, 13, 101, 1336]),
        ("4k3/b7/8/2Pp4/8/4B3/8/6K1 w - d6 0 1", &[1, 14, 123, 1559]),
        ("4k3/B7/8/2Pp4/8/8/8/6K1 w - d6 0 1", &[1, 9, 50, 496]),
        ("4k3/b7/8/2Pp4/8/8/8/6K1 w - d6 0 1", &[1, 5, 45, 285]),
        ("4k3/7b/8/4pP2/8/8/8/1K6 w - e6 0 1", &[1, 5, 45, 285]),
        ("6k1/8/8/8/2pP4/8/B7/3K4 b - d3 0 1", &[1, 5, 45, 285]),
        ("1k6/8/8/8/4Pp2/8/7B/4K3 b - e3 0 1", &[1, 5, 45, 285]),
        ("4k3/b7/8/1pP5/8/8/8/6K1 w - b6 0 1", &[1, 6, 52, 324]),
        ("4k3/7b/8/5Pp1/8/8/8/1K6 w - g6 0 1", &[1, 6, 51, 318]),
        ("6k1/8/8/8/1Pp5/8/B7/4K3 b - b3 0 1", &[1, 6, 52, 324]),
        ("1k6/8/8/8/5pP1/8/7B/4K3 b - g3 0 1", &[1, 6, 51, 318]),
        ("4k3/K7/8/1pP5/8/8/8/6b1 w - b6 0 1", &[1, 6, 66, 370]),
        ("4k3/7K/8/5Pp1/8/8/8/1b6 w - g6 0 1", &[1, 6, 60, 296]),
        ("6B1/8/8/8/1Pp5/8/k7/4K3 b - b3 0 1", &[1, 6, 66, 370]),
        ("1B6/8/8/8/5pP1/8/7k/4K3 b - g3 0 1", &[1, 6, 60, 296]),
        ("4k3/b7/8/2Pp4/3K4/8/8/8 w - d6 0 1", &[1, 5, 44, 310]),
        ("4k3/8/1b6/2Pp4/3K4/8/8/8 w - d6 0 1", &[1, 6, 59, 438]),
        ("4k3/8/b7/1Pp5/2K5/8/8/8 w - c6 0 1", &[1, 6, 49, 371]),
        ("4k3/8/7b/5pP1/5K2/8/8/8 w - f6 0 1", &[1, 6, 49, 367]),
        ("4k3/7b/8/4pP2/4K3/8/8/8 w - e6 0 1", &[1, 5, 44, 310]),
        ("4k3/8/6b1/4pP2/4K3/8/8/8 w - e6 0 1", &[1, 6, 53, 393]),
        ("4k3/8/3K4/1pP5/8/q7/8/8 w - b6 0 1", &[1, 5, 114, 622]),
        ("7k/4K3/8/1pP5/8/q7/8/8 w - b6 0 1", &[1, 8, 171, 991]),
        // EP - pinned horizontal
        ("4k3/8/8/K2pP2r/8/8/8/8 w - d6 0 1", &[1, 6, 94, 640]),
        ("4k3/8/8/K2pP2q/8/8/8/8 w - d6 0 1", &[1, 6, 130, 857]),
        ("4k3/8/8/r1Pp3K/8/8/8/8 w - d6 0 1", &[1, 6, 88, 606]),
        ("4k3/8/8/r2pP2K/8/8/8/8 w - d6 0 1", &[1, 6, 87, 605]),
        ("4k3/8/8/q2pP2K/8/8/8/8 w - d6 0 1", &[1, 6, 129, 858]),
        ("8/8/8/8/1k1Pp2R/8/8/4K3 b - d3 0 1", &[1, 8, 125, 869]),
        ("8/8/8/8/1R1Pp2k/8/8/4K3 b - d3 0 1", &[1, 6, 87, 605]),
        ("8/8/8/8/1r1Pp2k/8/8/4K3 b - d3 0 1", &[1, 17, 88, 1591]),
        ("8/8/8/8/1R1PpP1k/8/8/4K3 b - d3 0 1", &[1, 6, 93, 549]),
        ("8/8/8/8/1r1PpP1k/8/8/4K3 b - d3 0 1", &[1, 16, 97, 1670]),
        ("8/8/8/8/1RpPp2k/8/8/4K3 b - d3 0 1", &[1, 9, 129, 958]),
        ("8/8/8/8/1rpPp2k/8/8/4K3 b - d3 0 1", &[1, 17, 88, 1577]),
        ("8/8/8/1k2pPR1/5K2/8/8/8 w - e6 0 1", &[1, 7, 58, 838]),
        // EP - pinned vertical
        ("k7/8/4r3/3pP3/8/8/8/4K3 w - d6 0 1", &[1, 5, 70, 497]),
        ("k3K3/8/8/3pP3/8/8/8/4r3 w - d6 0 1", &[1, 6, 91, 633]),
        ("br1knbqr/pp2p1pp/1n6/2p5/3pPpP1/2PQ3B/PP1P1P1P/BRNKN2R b HBhb e3 0 11", &[1, 30, 866]),
        ("5r2/1p3k2/pBp1p1b1/3rq1b1/PPR1pPpp/4Q1P1/4P1BP/5RK1 b - f3 0 28",&[1, 48, 2066]),
        // EP - in check
        ("4k3/8/8/4pP2/3K4/8/8/8 w - e6 0 1", &[1, 9, 49, 364]),
        ("8/8/8/4k3/5Pp1/8/8/3K4 b - f3 0 1", &[1, 9, 50, 374]),
        ("5r2/8/8/1k2pPR1/5K2/8/8/8 w - - 0 1", &[1, 6, 112, 1478]),
        // EP in one move
        ("8/8/8/8/1k2pN1R/8/3P4/4K3 w - - 0 1", &[1, 22, 163, 3713, 24873]),
        ("8/8/8/8/1k2pn1R/8/3P4/4K3 w - - 0 1", &[1, 14, 212, 3123, 41422]),
        ("4k3/3p4/8/2P1P3/8/8/8/4K3 b - - 0 1", &[1, 6, 46, 315, 2733, 19088]),
        ("4k3/8/8/8/2p1p3/8/3P4/4K3 w - - 0 1", &[1, 6, 46, 315, 2733, 19088]),
        ("8/2P2k2/8/3p4/8/1B6/8/6K1 b - - 0 1", &[1, 8, 120, 808, 14283, 92550]),
        ("4k3/3p4/8/K3P2r/8/8/8/8 b - - 0 1", &[1, 16, 83, 1461, 9814, 177048]),
        ("8/8/8/8/1Rp1p2k/8/3P4/4K3 w - - 0 1", &[1, 15, 103, 1732, 13498, 231701]),
        ("k7/3p4/4r3/4P3/8/8/8/4K3 b - - 0 1", &[1, 15, 81, 1312, 8963, 153083]),
        ("4k3/4p3/8/5P2/3K4/8/8/8 b - - 0 1", &[1, 6, 54, 343, 2810, 19228]),
        ("8/k1p5/8/1P1p4/8/8/8/K5B1 b - - 0 1", &[1, 5, 51, 285, 3343, 20284, 256354]),
        ("3k4/2p1pp2/8/1P1P2P1/2pb3B/8/1P6/K2R4 b - - 0 1", &[1, 22, 382, 7163, 135208]),
    ];
    run_tests(tests)
}

#[test]
fn perft_double_checked() {
    let tests: &[(&str, &[u64])] = &[
        ("4k3/8/4r3/8/8/8/3p4/4K3 w - - 0 1", &[1, 4, 80, 320]),
        ("4k3/8/4q3/8/8/8/3b4/4K3 w - - 0 1", &[1, 4, 143, 496]),
    ];
    run_tests(tests)
}

#[test]
fn perft_pins() {
    #[rustfmt::skip]
    let tests: &[(&str, &[u64])] = & [
        ("4k3/8/8/8/1b5b/8/3Q4/4K3 w - - 0 1", &[1, 3, 54, 1256, 20328]),
        ("4k3/8/8/8/1b5b/8/3R4/4K3 w - - 0 1", &[1, 3, 54, 836, 14835]),
        ("4k3/8/8/8/1b5b/2Q5/5P2/4K3 w - - 0 1", &[1, 6, 98, 2274, 34581]),
        ("4k3/8/8/8/1b5b/2R5/5P2/4K3 w - - 0 1", &[1, 4, 72, 1300, 23118]),
        ("4k3/8/8/8/1b2r3/8/3Q4/4K3 w - - 0 1", &[1, 3, 66, 1390, 29093]),
        ("4k3/8/8/8/1b2r3/8/3QP3/4K3 w - - 0 1", &[1, 6, 119, 2074, 40736]),
        // Additional position with some rather tricky cases
        ("1k6/8/1q3b2/2R1P3/r1RK1B1r/8/8/8 w - - 0 1", &[1, 8, 276, 4995, 180603]),
        // castling out of a pin
        ("3k4/4r3/8/8/8/4B3/8/R3K3 w Q - 0 1", &[1, 16, 214, 4814, 72521]),
        // even more weird pins
        ("3q3r/7R/3r3Q/B2R2rk/1b3B1p/2B1Pp2/1qNKBR2/4B3 b - - 21 42", &[1, 2, 84, 3342, 130469]),
        ("k7/8/2r5/b3b3/8/r1RN3r/2K5/8 w - - 0 1", &[1, 16, 743, 10670, 476010]),
        ("1k6/1rp5/8/8/1B6/1R6/8/1K6 w - - 0 1", &[1, 22, 193, 3420, 37823]),
    ];
    run_tests(tests)
}

#[test]
fn perft_dfrc() {
    #[rustfmt::skip]
    let tests: &[(&str, &[u64])] = &[
        ("4k3/8/8/8/8/8/8/4KR2 w F - 0 1", &[1, 14, 47, 781, 4432, 82020]),
        ("4kr2/8/8/8/8/8/8/4K3 w f - 0 1", &[1, 3, 42, 246, 4263, 23822]),
        ("4k3/8/8/8/8/8/8/2R1K3 w C - 0 1", &[1, 16, 71, 1277, 7106, 133771]),
        ("2r1k3/8/8/8/8/8/8/4K3 w c - 0 1", &[1, 5, 80, 448, 7889, 45278]),
        ("rkr5/8/8/8/8/8/8/5RKR w HFca - 0 1", &[1, 22, 442, 10217, 231403]),
        ("2r1kr2/8/8/8/8/8/8/1R2K1R1 w GBfc - 0 1", &[1, 22, 501, 11459, 264663]),
        ("2r3kr/8/8/8/8/8/8/2KRR3 w h - 3 2", &[1, 3, 72, 1371, 31532]),
        ("5rkr/8/8/8/8/8/8/RKR5 w CAhf - 0 1", &[1, 22, 442, 10206, 231664]),
        ("3rkr2/8/8/8/8/8/8/R3K2R w HAfd - 0 1", &[1, 20, 452, 9873, 222757]),
        ("r2kr3/8/N7/8/8/3b4/8/R5KR w AHae - 0 1", &[1, 24, 712, 18091, 507731]),
        ("rq1kr3/P7/8/8/8/8/8/R5KR w AHae - 0 1", &[1, 25, 658, 14162, 427588]),
        ("r3k2r/8/2N5/8/8/8/4b3/R3K2R w KQq - 2 2", &[1, 30, 818, 23200, 642567]),
        ("2rk3r/1P6/8/8/8/8/1p6/RKR5 w KQkq - 0 1", &[1, 29, 642, 15605, 346227]),
        ("rN2k3/3p4/8/8/8/8/8/7K w q - 4 3", &[1, 6, 84, 688, 10795, 92425]),
        ("1k3r2/7b/8/8/8/8/P4PQ1/R4KQ1 w Af - 0 1", &[1, 28, 466, 15202, 259494]),
        ("1rk5/8/7p/8/Q7/8/2K5/8 w q - 0 1", &[1, 24, 229, 5590, 71356]),
        ("R1rk1r1R/8/N4p2/8/8/8/8/3K4 w cf - 0 1", &[1, 19, 182, 3986, 54937, 1271142]),
        ("rk6/8/8/8/8/8/7r/rnR1K1R1 b CGa - 0 1", &[1, 31, 628, 17664, 364317]),
        ("Qrk1br2/3ppppp/1b3nn1/ppp5/P7/3P4/1PPBPPPP/1RK2RNN w FBfb - 1 3", &[1, 39, 931, 35086, 879941]),
        ("rB3k2/2q5/8/8/8/8/8/4K3 w q - 3 3", &[1, 7, 230, 2040, 64037, 627369]),
        ("rB2k2r/2q5/8/4B3/8/8/8/R3K2R w KQkq - 3 3", &[1, 38, 1491, 48313, 1838319]),
        ("rB3kbr/1pqp1ppp/2pnpb2/p7/7P/2P5/PPNPPPP1/RNQBK2R w ha - 3 3", &[1, 26, 807, 21874, 699876]),
        ("1N2r1kr/P1q5/8/8/8/8/8/RK3R2 b AFeh - 0 1", &[1, 44, 969, 39174, 942008]),
    ];
    run_tests(tests)
}

#[test]
/// Only meant to make sure DFRC works assuming Chess960 and normal chess movegen already works.
fn dfrc_perft_test() {
    #[cfg(debug_assertions)]
    const FENS: [&str; 2] = [
        "r1q1k1rn/1p1ppp1p/1npb2b1/p1N3p1/8/1BP4P/PP1PPPP1/1RQ1KRBN w BFag - 0 9 ;D1 32 ;D2 1093 ;D3 34210 ;D4 1187103 ;D5 37188628", // ;D6 1308319545",
        "rk3r2/8/8/5r2/6R1/8/8/R3K1R1 w AGaf - 0 1 ;D1 31 ;D2 841 ;D3 23877 ;D4 711547 ;D5 20894205", // ;D6 644033568"
    ];
    #[cfg(not(debug_assertions))]
    const FENS: [&str; 2] = [
        "r1q1k1rn/1p1ppp1p/1npb2b1/p1N3p1/8/1BP4P/PP1PPPP1/1RQ1KRBN w BFag - 0 9 ;D1 32 ;D2 1093 ;D3 34210 ;D4 1187103 ;D5 37188628 ;D6 1308319545",
        "rk3r2/8/8/5r2/6R1/8/8/R3K1R1 w AGaf - 0 1 ;D1 31 ;D2 841 ;D3 23877 ;D4 711547 ;D5 20894205 ;D6 644033568",
    ];

    perft_test(&FENS);
}

#[test]
#[ignore]
fn standard_perft_test() {
    perft_test(STANDARD_FENS);
}

#[test]
#[ignore]
fn chess960_perft_test() {
    perft_test(&CHESS_960_FENS);
}

#[test]
#[ignore]
fn custom_perft_test() {
    perft_test(CUSTOM_FENS);
}

/// Parallelizes the perft testcases so that this, SuperBulk takes less time, but the chess960 suite still takes a very long time.
fn perft_test(fens: &'static [&'static str]) {
    let start_time = Instant::now();
    let solved_tests = AtomicU64::new(0);
    let solved_tests = &solved_tests;
    let f = |i: usize, testcase: &'static str| {
        let expected = ExpectedPerftRes::new(testcase);
        let pos = Position::from_fen(expected.fen).unwrap();
        println!("Running test on fen {0}, board\n{pos}", expected.fen);
        stdout().flush().unwrap();
        let fen = pos.to_string();
        let pos2 = Position::from_fen(&fen).unwrap();
        assert_eq!(
            pos, pos2,
            "Boards differ: '{pos }' vs '{pos2}', fen was '{}'\n{pos:?}\n{pos2:?}",
            expected.fen
        );

        for (depth, expected_count) in expected
            .res
            .iter()
            .enumerate()
            .filter(|&(_, x)| *x != INVALID)
        {
            let res = perft(pos, depth, SuperBulk, SingleThreaded);
            assert_eq!(res.depth, depth);
            assert_eq!(res.nodes, *expected_count, "{depth} {pos}");
            println!(
                "Perft depth {0} of pos {i} took {1} ms, total time so far: {2}ms",
                res.depth,
                res.time.as_millis(),
                start_time.elapsed().as_millis(),
            );
        }
        let solved = solved_tests.fetch_add(1, Ordering::Relaxed);
        println!("Finished {0} / {1} positions", solved + 1, fens.len());
    };
    fens.par_iter().enumerate().for_each(|(i, fen)| f(i, fen));
}
