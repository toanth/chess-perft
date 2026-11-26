use crate::attacks::{
    ANTI_DIAGONALS, BISHOPS, DIAGONALS, KINGS, KNIGHTS, PAWN_CAPTS, RAYS_EXCLUSIVE, RAYS_INCLUSIVE,
    RAYS_INFINITE, ROOKS, all_knight_attacks, all_slider_attacks, bishop_attacks,
    horizontal_attacks, pawn_attacks, queen_attacks, rook_attacks, setwise_sliders,
};
use crate::core::Color::{Black, White};
use crate::core::PieceType::*;
use crate::core::{Bitboard, Color, PieceType, Rank, Square};
use crate::moves::{Move, MoveFlags, MoveList};
use crate::pos::Position;
use std::simd::u64x4;

pub trait MoveGenCallback {
    fn gen_attacks(&mut self, bb: Bitboard, src: Square, piece: PieceType, flag: MoveFlags);
    fn gen_single(&mut self, src: Square, dest: Square, piece: PieceType, flag: MoveFlags);
    unsafe fn gen_pawns(&mut self, dests: Bitboard, offset: i8, flag: MoveFlags);
    unsafe fn gen_promos(&mut self, dests: Bitboard, offset: i8) {
        for flag in MoveFlags::promos() {
            unsafe {
                self.gen_pawns(dests, offset, flag);
            }
        }
    }
}

pub struct MoveCallback<F: FnMut(Move)> {
    pub f: F,
}

impl<F: FnMut(Move)> MoveGenCallback for MoveCallback<F> {
    fn gen_attacks(&mut self, bb: Bitboard, src: Square, piece: PieceType, flag: MoveFlags) {
        for dest in bb {
            (self.f)(Move::new(src, dest, piece, flag))
        }
    }

    fn gen_single(&mut self, src: Square, dest: Square, piece: PieceType, flag: MoveFlags) {
        (self.f)(Move::new(src, dest, piece, flag))
    }

    unsafe fn gen_pawns(&mut self, dests: Bitboard, offset: i8, flag: MoveFlags) {
        for dest in dests {
            let src = unsafe { dest.add(offset) };
            (self.f)(Move::new(src, dest, Pawn, flag));
        }
    }
}

struct CountMovesCallback<'a> {
    ctr: &'a mut usize,
}

impl MoveGenCallback for CountMovesCallback<'_> {
    fn gen_attacks(&mut self, bb: Bitboard, _src: Square, _piece: PieceType, _flag: MoveFlags) {
        *self.ctr += bb.count_ones();
    }

    fn gen_single(&mut self, _src: Square, _dest: Square, _piece: PieceType, _flag: MoveFlags) {
        *self.ctr += 1;
    }

    unsafe fn gen_pawns(&mut self, dests: Bitboard, _offset: i8, _flag: MoveFlags) {
        *self.ctr += dests.count_ones();
    }
}

impl Position {
    pub fn castling_rook(
        &self,
        us: Color,
        side: usize,
        king: Square,
        blockers: Bitboard,
        threats: Bitboard,
        pinned: Bitboard,
    ) -> Option<Square> {
        let rook = self.castling_rook[us][side]?;
        let blockers = blockers ^ king.bb() ^ rook.bb();
        if !(blockers | threats).intersects(RAYS_INCLUSIVE[king][Self::CASTLE_KING_DESTS[us][side]])
            && !blockers.intersects(RAYS_INCLUSIVE[Self::CASTLE_ROOK_DESTS[us][side]][rook])
            && !pinned.has(rook)
        {
            Some(rook)
        } else {
            None
        }
    }

    pub fn legal_moves(&self) -> MoveList {
        let mut res = MoveList::new();
        let f = |m: Move| res.push(m);
        let callback = MoveCallback { f };
        self.legal_moves_impl(callback);
        res
    }

    pub fn num_moves(&self) -> usize {
        let us = self.stm;
        let king = self.king_sq(us);
        let (checkers, pinned) = self.calc_checkers_and_pinned_to(king, us);
        let their_attacks = self.all_attacks_of(!us);
        self.num_moves_impl(us, checkers, pinned, their_attacks)
    }

    pub fn num_moves_impl(
        &self,
        us: Color,
        checkers: Bitboard,
        pinned: Bitboard,
        their_attacks: Bitboard,
    ) -> usize {
        let mut res = 0;
        let callback = CountMovesCallback { ctr: &mut res };
        self.legal_moves_for(us, callback, checkers, pinned, their_attacks);
        res
    }

    pub fn legal_moves_impl<C: MoveGenCallback>(&self, callback: C) {
        let us = self.stm;
        let king = self.king_sq(us);
        let (checkers, pinned) = self.calc_checkers_and_pinned_to(king, us);
        let their_attacks = self.all_attacks_of(!us);
        self.legal_moves_for(us, callback, checkers, pinned, their_attacks)
    }

    pub fn legal_moves_for<C: MoveGenCallback>(
        &self,
        us: Color,
        mut callback: C,
        checkers: Bitboard,
        pinned: Bitboard,
        their_attacks: Bitboard,
    ) {
        let king = self.king_sq(us);
        let our_pieces = self.board.colors[us];
        callback.gen_attacks(
            KINGS[king] & !our_pieces & !their_attacks,
            king,
            King,
            MoveFlags::Normal,
        );
        let check_ray = match checkers.count_ones() {
            0 => Bitboard(!0),
            1 => RAYS_INCLUSIVE[king][checkers.sq()],
            _ => return,
        };
        let filter = check_ray & !our_pieces;
        for knight in self.col_piece_bb(Knight, us) & !pinned {
            callback.gen_attacks(KNIGHTS[knight] & filter, knight, Knight, MoveFlags::Normal);
        }
        let blockers = self.occupied_bb();
        let bishops = self.col_piece_bb(Bishop, us);
        Self::gen_sliders(
            bishops,
            pinned,
            blockers,
            filter,
            king,
            Bishop,
            bishop_attacks,
            &mut callback,
        );
        let rooks = self.col_piece_bb(Rook, us);
        Self::gen_sliders(
            rooks,
            pinned,
            blockers,
            filter,
            king,
            Rook,
            rook_attacks,
            &mut callback,
        );
        let queens = self.col_piece_bb(Queen, us);
        Self::gen_sliders(
            queens,
            pinned,
            blockers,
            filter,
            king,
            Queen,
            queen_attacks,
            &mut callback,
        );
        if us == White {
            self.gen_pawns::<true, C>(pinned, check_ray, &mut callback);
        } else {
            self.gen_pawns::<false, C>(pinned, check_ray, &mut callback);
        }
        for side in 0..2 {
            if let Some(rook) = self.castling_rook(us, side, king, blockers, their_attacks, pinned)
            {
                let flag = if side == 0 {
                    MoveFlags::CastleQueenside
                } else {
                    MoveFlags::CastleKingside
                };
                callback.gen_single(king, rook, King, flag);
            }
        }
    }

    fn gen_sliders<F>(
        sliders: Bitboard,
        pinned: Bitboard,
        blockers: Bitboard,
        filter: Bitboard,
        king: Square,
        slider: PieceType,
        f: F,
        callback: &mut impl MoveGenCallback,
    ) where
        F: Fn(Square, Bitboard) -> Bitboard,
    {
        for src in sliders & !pinned {
            let attacks = f(src, blockers) & filter;
            callback.gen_attacks(attacks, src, slider, MoveFlags::Normal);
        }
        for src in sliders & pinned {
            let attacks = f(src, blockers) & filter & RAYS_INFINITE[king][src];
            callback.gen_attacks(attacks, src, slider, MoveFlags::Normal);
        }
    }

    fn gen_pawns<const WHITE: bool, Callback>(
        &self,
        pinned: Bitboard,
        check_ray: Bitboard,
        callback: &mut impl MoveGenCallback,
    ) {
        let us = if WHITE { White } else { Black };
        let king = self.king_sq(us);
        let blockers = self.occupied_bb();
        let their_pieces = self.board.colors[!us];
        let quiets = !blockers & check_ray;
        let captures = their_pieces & check_ray;
        let pawns = self.col_piece_bb(Pawn, us);
        let pushable = pawns & (!pinned | Bitboard::file(king.file()));
        let push = |bb: Bitboard| {
            if WHITE { bb.north() } else { bb.south() }
        };
        let (w, e) = if WHITE {
            (ANTI_DIAGONALS[king], DIAGONALS[king])
        } else {
            (DIAGONALS[king], ANTI_DIAGONALS[king])
        };
        let captures_west = pawns & (!pinned | w);
        let captures_east = pawns & (!pinned | e);
        let captures_west = push(captures_west).west() & captures;
        let captures_east = push(captures_east).east() & captures;
        let double_push_rank = if WHITE { Rank::R4 } else { Rank::R5 };
        let promo_rank = if WHITE { Rank::R8 } else { Rank::R1 };
        let promo_rank = Bitboard::rank(promo_rank);
        let offsets = if WHITE {
            [-8, -16, -7, -9]
        } else {
            [8, 16, 9, 7]
        };
        unsafe {
            let pushed = push(pushable);
            callback.gen_pawns(pushed & quiets & !promo_rank, offsets[0], MoveFlags::Normal);
            let double = Bitboard::rank(double_push_rank) & push(pushed & !blockers) & quiets;
            callback.gen_pawns(double, offsets[1], MoveFlags::DoublePawnPush);
            callback.gen_pawns(captures_west & !promo_rank, offsets[2], MoveFlags::Normal);
            callback.gen_pawns(captures_east & !promo_rank, offsets[3], MoveFlags::Normal);

            callback.gen_promos(pushed & quiets & promo_rank, offsets[0]);
            callback.gen_promos(captures_west & promo_rank, offsets[2]);
            callback.gen_promos(captures_east & promo_rank, offsets[3]);
        }
        // if we're in check while the ep square is set, it must be from the capturable pawn
        if let Some(ep) = self.ep {
            let captured = unsafe { ep.add(if WHITE { -8 } else { 8 }) };
            if check_ray.intersects(captured.bb()) {
                let can_capture = (captured.bb().west() | captured.bb().east()) & pawns;
                if king.rank() == captured.rank() && can_capture.0 != 0 {
                    let sq_bb = Bitboard(can_capture.0.isolate_lowest_one());
                    let occ_bb = (self.occupied_bb() ^ sq_bb) & !captured.bb();
                    let possibly_pinning = self.rook_sliders(!us);
                    // horizontally "pinned" e.p. pawn: The capturing pawn and victim are blocking a check together.
                    if horizontal_attacks(king, occ_bb).intersects(possibly_pinning) {
                        // Only the moved pawn and the capturing pawn are between the king and a horizontal slider,
                        // so the pawn is effectively pinned for ep.
                        return;
                    }
                }
                for src in can_capture {
                    if !pinned.intersects(src.bb())
                        || RAYS_INFINITE[self.king_sq(us)][src].intersects(ep.bb())
                    {
                        callback.gen_single(src, ep, Pawn, MoveFlags::Normal)
                    }
                }
            }
        }
    }

    pub fn attacks_of_piece_at(&self, sq: Square) -> Bitboard {
        let piece = self.board.piece_type_on(sq).unwrap();
        Self::attacks_of(
            sq,
            piece,
            self.stm,
            self.occupied_bb(),
            self.col_bb(!self.stm) | self.ep.map(|sq| sq.bb()).unwrap_or(Bitboard(0)),
        )
    }

    pub fn attacks_of(
        sq: Square,
        piece: PieceType,
        us: Color,
        blockers: Bitboard,
        pawn_captures: Bitboard,
    ) -> Bitboard {
        match piece {
            Pawn => {
                let single_push = sq.bb().pawn_push(us);
                let captures = (single_push.west() | single_push.east()) & pawn_captures;
                let single_push = single_push & !blockers;
                let double_push_ranks = [Bitboard::rank(Rank::R3), Bitboard::rank(Rank::R6)];
                let double_pushable = single_push & double_push_ranks[us as usize];
                let double_push = double_pushable.pawn_push(us) & !blockers;
                captures | ((single_push | double_push) & !blockers)
            }
            Knight => KNIGHTS[sq],
            Bishop => bishop_attacks(sq, blockers),
            Rook => rook_attacks(sq, blockers),
            Queen => queen_attacks(sq, blockers),
            King => KINGS[sq],
        }
    }

    pub fn all_attacks_of(&self, us: Color) -> Bitboard {
        let mut res = KINGS[self.king_sq(us)];
        res |= pawn_attacks(self.col_piece_bb(Pawn, us), us);
        res |= all_knight_attacks(self.col_piece_bb(Knight, us));
        let blockers = self.occupied_bb() ^ self.col_piece_bb(King, !us);
        res |= all_slider_attacks(self.bishop_sliders(us), self.rook_sliders(us), blockers);
        res
    }

    // The resulting pinned bitboard can have bits set for the opponent's pieces, but they don't matter
    pub fn calc_checkers_and_pinned_to(&self, king: Square, us: Color) -> (Bitboard, Bitboard) {
        let blockers = self.occupied_bb();
        let mut checkers = ((PAWN_CAPTS[us][king] & self.piece_bb(Pawn))
            | (KNIGHTS[king] & self.piece_bb(Knight)))
            & self.col_bb(!us);
        let rook_sliders = self.piece_bb(Rook) | self.piece_bb(Queen);
        let bishop_sliders = self.piece_bb(Bishop) | self.piece_bb(Queen);
        let mut pinned = Bitboard(0);
        let sliders = (bishop_sliders & BISHOPS[king]) | (rook_sliders & ROOKS[king]);
        let sliders = sliders & self.col_bb(!us);
        for slider in sliders {
            let ray = RAYS_EXCLUSIVE[king][slider];
            match (ray & blockers).count_ones() {
                0 => checkers |= slider.bb(),
                1 => pinned |= ray & blockers,
                _ => {}
            }
        }
        pinned &= self.col_bb(us);
        (checkers, pinned)
    }

    // The result can have bits set for the opponent's pieces, but they don't matter
    pub fn calc_pinned(&self, king: Square, us: Color) -> Bitboard {
        let mut res = Bitboard(0);
        let blockers = self.occupied_bb();
        let rook_sliders = self.piece_bb(Rook) | self.piece_bb(Queen);
        let bishop_sliders = self.piece_bb(Bishop) | self.piece_bb(Queen);
        let sliders = (bishop_sliders & BISHOPS[king]) | (rook_sliders & ROOKS[king]);
        let sliders = sliders & self.col_bb(!us);
        for slider in sliders {
            let ray = RAYS_EXCLUSIVE[king][slider];
            if (ray & blockers).count_ones() == 1 {
                res |= ray & blockers
            }
        }
        res
    }

    pub fn all_attacking(&self, sq: Square, us: Color, blockers: Bitboard) -> Bitboard {
        let bb = (PAWN_CAPTS[!us][sq] & self.piece_bb(Pawn))
            | (KNIGHTS[sq] & self.piece_bb(Knight))
            | (bishop_attacks(sq, blockers) & (self.piece_bb(Bishop) | self.piece_bb(Queen)))
            | (rook_attacks(sq, blockers) & (self.piece_bb(Rook) | self.piece_bb(Queen)))
            | KINGS[sq] & self.piece_bb(King);
        bb & self.col_bb(us)
    }

    pub fn all_slider_moves(
        &self,
        king: Square,
        us: Color,
        blockers: Bitboard,
        pinned: Bitboard,
    ) -> (u64x4, u64x4) {
        let bishop_sliders = self.bishop_sliders(us);
        let rook_sliders = self.rook_sliders(us);
        let diag = bishop_sliders & (!pinned | DIAGONALS[king]);
        let anti_diag = bishop_sliders & (!pinned | ANTI_DIAGONALS[king]);
        let vertical = rook_sliders & (!pinned | Bitboard::file(king.file()));
        let horizontal = rook_sliders & (!pinned | Bitboard::rank(king.rank()));
        let sliders = u64x4::from_array([diag.0, anti_diag.0, vertical.0, horizontal.0]);
        setwise_sliders(sliders, blockers)
    }

    pub fn pawn_capts(
        pawns: Bitboard,
        us: Color,
        king: Square,
        our_pinned: Bitboard,
    ) -> (Bitboard, Bitboard) {
        let diags = if us == White {
            [DIAGONALS[king], ANTI_DIAGONALS[king]]
        } else {
            [ANTI_DIAGONALS[king], DIAGONALS[king]]
        };
        let pawn_capt_east = (pawns & (!our_pinned | diags[0])).pawn_push(us).east();
        let pawn_capt_west = (pawns & (!our_pinned | diags[1])).pawn_push(us).west();
        (pawn_capt_east, pawn_capt_west)
    }
}
