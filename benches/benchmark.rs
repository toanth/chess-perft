use chess_perft::do_benchmark;
use chess_perft::perft::BulkCounting::SuperBulk;
use chess_perft::test_positions::{ExpectedPerftRes, STANDARD_FENS};
use criterion::{Criterion, criterion_group, criterion_main};
use std::hint::black_box;

pub fn main_benchmark(c: &mut Criterion) {
    let expected = STANDARD_FENS
        .iter()
        .map(|&f| ExpectedPerftRes::new(f))
        .collect::<Vec<_>>();
    c.bench_function("benchmark", |b| {
        b.iter(|| {
            let _ = do_benchmark(SuperBulk, 300_000, black_box(&expected));
        })
    });
}

criterion_group!(benches, main_benchmark);
criterion_main!(benches);
