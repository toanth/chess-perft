use crate::attacks::{
    ANTI_DIAGONALS, BISHOPS, DIAGONALS, KINGS, KNIGHTS, RAYS_INCLUSIVE, RAYS_INFINITE, ROOKS,
    all_knight_attacks, bishop_attacks, pawn_attacks, rook_attacks, setwise_attacks_of,
    setwise_sliders,
};
use crate::core::Color::*;
use crate::core::PieceType::{King, Knight, Pawn};
use crate::core::{Bitboard, Color, NUM_PIECES, PieceType, Rank, Square};
use crate::movegen::MoveCallback;
use crate::moves::{Move, MoveFlags};
use crate::pos::Position;
use std::simd::prelude::SimdUint;
use std::simd::u64x4;

impl Position {
    pub fn num_grand_grandchildren(&self) -> usize {
        let mut res = 0;
        let f = |m| {
            let mut child = *self;
            child.make_move(m);
            res += child.num_grandchildren();
        };
        self.legal_moves_impl(MoveCallback { f });
        res
    }

    pub fn num_grandchildren(&self) -> usize {
        match self.stm {
            White => self.num_granchildren_impl::<{ White }>(),
            Black => self.num_granchildren_impl::<{ Black }>(),
        }
    }
    fn num_granchildren_impl<const STM: Color>(&self) -> usize {
        let mut res = 0;
        let us = STM;
        assert_eq!(us, STM);
        let king = self.king_sq(!us);
        let our_king = self.king_sq(us);

        let (checking_us, our_pinned) = self.calc_checkers_and_pinned_to(our_king, us);
        if checking_us != Bitboard(0) {
            // TODO: Better implementation
            let f = |m: Move| {
                let mut child = *self;
                child.make_move(m);
                res += child.num_moves();
            };
            let their_threats = self.all_attacks_of(!us);
            self.legal_moves_for(
                us,
                MoveCallback { f },
                checking_us,
                our_pinned,
                their_threats,
            );
            return res;
        }

        let count_move = |src: Square, dest: Square, flag: MoveFlags, piece: PieceType| {
            let m = Move::new(src, dest, piece, flag);
            let mut child = *self;
            child.make_move(m);
            child.num_moves()
        };

        let null = self.null_move_info();
        let blockers = self.occupied_bb();

        let kingzone = KINGS[king] & !self.col_bb(!us);
        let kingzone_attacks = null.our_threats & kingzone;

        let handle_check_pin =
        // currently, without `#[inline(always)]` and with `#[inline(always)]` on `handle_kingzone_attacks`,
        // this doesn't get inlined, which results in a ~5% performance penalty of the entire program.
        #[inline(always)]
        |src: Square, dest: Square, flag: MoveFlags, piece: PieceType, ignore: &mut [Bitboard; 6]| {
            // TODO: Faster implementation?
            let mut delta = 0;
            let mut child = *self;
            child.make_move(Move::new(src, dest, piece, flag));
            let (new_checkers, new_pinned) = child.calc_checkers_and_pinned_to(king, !us);
            // attacks of pinned pieces must be handled here entirely, because later code
            // is unable to see the new pins, so a move that (un)blocks a slider/pawn move, but also
            // (un)pins that slider/pawn, would otherwise not be handled correctly
            if new_checkers != Bitboard(0) || new_pinned != null.pinned {
                // TODO: Better implementation
                delta -= null.num_moves as isize;
                delta += child.num_moves() as isize;
                ignore[5.min(flag as usize)] |= dest.bb();
            }
            delta
        };

        let handle_capture = |src: Square, dest: Square| {
            let mut delta = 0;
            let captured = self.board.piece_type_on(dest).unwrap();
            let blockers = blockers ^ src.bb();
            let captured_moves =
                Self::attacks_of(dest, captured, !us, blockers, self.col_bb(us) ^ src.bb())
                    & !self.col_bb(!us);
            let lost_moves = if null.pinned.has(dest) {
                captured_moves & RAYS_INFINITE[king][dest]
            } else {
                captured_moves
            };
            delta -= lost_moves.count_ones() as isize;
            if captured == Pawn {
                delta -= (lost_moves & Bitboard::BACKRANKS).count_ones() as isize * 3;
            }
            // moves that change pins or castling have already been dealt with alongside non-capture moves
            // pawn recaptures are handled alongside other pawn captures later, just like slider blocks are handled later.
            let recaptures = self.all_attacking(dest, !us, blockers)
                & (!null.pinned | RAYS_INFINITE[king][dest])
                & !self.piece_bb(Pawn);
            if recaptures.has(king) {
                if self
                    .all_attacking(dest, us, blockers)
                    .has_more_than_one_bit()
                {
                    delta -= 1;
                }
            }
            delta += recaptures.count_ones() as isize;
            delta
        };

        let update_castling =
            |this: &Self, attacks: Bitboard, new_blockers: Bitboard, dest: Square| {
                let mut delta = 0;
                for side in 0..2 {
                    let can_castle = || {
                        let Some(rook) = this.castling_rook[!us][side] else {
                            return false;
                        };
                        let king_move = RAYS_INCLUSIVE[king][Self::CASTLE_KING_DESTS[!us][side]];
                        let rook_move = RAYS_INCLUSIVE[Self::CASTLE_ROOK_DESTS[!us][side]][rook];
                        let blockers = new_blockers ^ king.bb() ^ rook.bb();
                        if (blockers | attacks).intersects(king_move)
                            || blockers.intersects(rook_move)
                            || rook_move.has(dest)
                        {
                            return false;
                        }
                        let pin_sq_bb = Bitboard::A_FILE & Bitboard::BACKRANK[!us];
                        !(this.rook_sliders(us).intersects(pin_sq_bb)
                            && rook_attacks(rook, blockers).intersects(pin_sq_bb))
                    };
                    let can_castle = can_castle();
                    delta -= null.can_castle[side] as isize;
                    delta += can_castle as isize;
                }
                delta
            };

        let handle_kingzone_attack =
        // currently, without `#[inline(always)]` this doesn't get inlined, which results in a ~7% performance penalty of the entire program.
        #[inline(always)]
        |src: Square, dest: Square, flag: MoveFlags, piece: PieceType| {
            let mut child = *self;
            child.make_move(Move::new(src, dest, piece, flag));
            // TODO: Don't need to recalculate all attacks, only sliders and the moved piece
            let new_attacks = child.all_attacks_of(us);
            let new_kingzone_attacks = new_attacks & kingzone;
            let delta = kingzone_attacks.count_ones() as isize
                - new_kingzone_attacks.count_ones() as isize;
            delta + update_castling(&child, new_attacks, child.occupied_bb(), dest)
        };

        let handle_sliders = |src: Square, dest: Square| {
            let blockers = blockers ^ src.bb() | dest.bb();
            let (new_fwd, new_bwd) = self.all_slider_moves(king, !us, blockers, null.pinned);
            let not_them = u64x4::splat(!self.col_bb(!us).0);
            let lost_attacks = (null.fwd_sliders & !new_fwd) | (null.bwd_sliders & !new_bwd);
            let gained_attacks = (new_fwd & !null.fwd_sliders) | (new_bwd & !null.bwd_sliders);
            let lost = (lost_attacks & not_them).count_ones().reduce_sum() as isize;
            let gained = (gained_attacks & not_them).count_ones().reduce_sum() as isize;
            gained - lost
        };

        let pawns = self.col_piece_bb(Pawn, us);
        if pawns != Bitboard(0) {
            let our_promo = Bitboard::BACKRANK[!us];
            let mut ignore_move = [Bitboard(0); 6];
            let pushable = pawns & (!our_pinned | Bitboard::file(our_king.file()));
            let pushes = pushable.pawn_push(us) & !blockers;
            let mut non_promo_pushes = pushes & !our_promo;
            let promo_pushes = pushes & our_promo;
            let double_push_ranks = [Bitboard::rank(Rank::R3), Bitboard::rank(Rank::R6)];
            let mut double_pushes = (pushes & double_push_ranks[us]).pawn_push(us) & !blockers;
            res += (non_promo_pushes | double_pushes).count_ones() * null.num_moves;
            res += promo_pushes.count_ones() * 4 * null.num_moves;
            let (pawn_capt_east, pawn_capt_west) =
                Self::pawn_capts(pawns, us, our_king, our_pinned);
            let mut capturable = self.col_bb(!us);
            if let Some(ep) = self.ep {
                capturable |= ep.bb();
                let victim = unsafe { ep.push(!us) };
                if our_king.rank() == victim.rank() {
                    let can_capture = (victim.bb().east() | victim.bb().west()) & pawns;
                    let blockers = blockers & !can_capture ^ victim.bb();
                    if can_capture.is_single_bit()
                        && rook_attacks(our_king, blockers).intersects(self.rook_sliders(!us))
                    {
                        capturable &= !ep.bb();
                    }
                }
            }
            let deltas = [[-9, -7], [7, 9]];
            for dest in pawn_capt_east & capturable & !our_promo {
                // TODO: Better impl
                let src = unsafe { dest.add(deltas[us][0]) };
                res += count_move(src, dest, MoveFlags::Normal, Pawn);
            }
            for dest in pawn_capt_west & capturable & !our_promo {
                // TODO: Better impl
                let src = unsafe { dest.add(deltas[us][1]) };
                res += count_move(src, dest, MoveFlags::Normal, Pawn);
            }
            for dest in pawn_capt_east & capturable & our_promo {
                for flag in MoveFlags::promos() {
                    let src = unsafe { dest.add(deltas[us][0]) };
                    res += count_move(src, dest, flag, Pawn);
                }
            }
            for dest in pawn_capt_west & capturable & our_promo {
                for flag in MoveFlags::promos() {
                    let src = unsafe { dest.add(deltas[us][1]) };
                    res += count_move(src, dest, flag, Pawn);
                }
            }

            let pawn_can_check_pin =
                null.can_check_pin[Pawn] | null.can_check_pin[Pawn].pawn_push(us);
            for dest in pawn_can_check_pin & non_promo_pushes {
                unsafe {
                    res = res.wrapping_add_signed(handle_check_pin(
                        dest.push(!us),
                        dest,
                        MoveFlags::Normal,
                        Pawn,
                        &mut ignore_move,
                    ))
                };
            }
            let pawn_double_check_pin = double_pushes
                & (null.can_check_pin[Pawn] | null.can_check_pin[Pawn].pawn_push(us).pawn_push(us));
            for dest in pawn_double_check_pin {
                unsafe {
                    res = res.wrapping_add_signed(handle_check_pin(
                        dest.push(!us).push(!us),
                        dest,
                        MoveFlags::DoublePawnPush,
                        Pawn,
                        &mut ignore_move,
                    ));
                };
            }
            for dest in pawn_can_check_pin & promo_pushes {
                for flag in MoveFlags::promos() {
                    res = unsafe {
                        res.wrapping_add_signed(handle_check_pin(
                            dest.push(!us),
                            dest,
                            flag,
                            Pawn,
                            &mut ignore_move,
                        ))
                    };
                }
            }
            non_promo_pushes &= !ignore_move[MoveFlags::Normal as usize];
            double_pushes &= !ignore_move[MoveFlags::Normal as usize];
            // TODO: Optimize
            let kingzone_attack_single = null.can_attack_kingzone[Pawn].pawn_push(us)
                | null.can_attack_kingzone[Pawn]
                | null.block_kingzone_attack
                | null.block_kingzone_attack.pawn_push(us);
            for dest in kingzone_attack_single & non_promo_pushes {
                res = unsafe {
                    res.wrapping_add_signed(handle_kingzone_attack(
                        dest.push(!us),
                        dest,
                        MoveFlags::Normal,
                        Pawn,
                    ))
                };
            }
            let kingzone_attack_double =
                (null.can_attack_kingzone[Pawn].pawn_push(us).pawn_push(us)
                    | null.can_attack_kingzone[Pawn]
                    | null.block_kingzone_attack
                    | null.block_kingzone_attack.pawn_push(us).pawn_push(us))
                    & double_pushes;
            for dest in kingzone_attack_double {
                res = unsafe {
                    res.wrapping_add_signed(handle_kingzone_attack(
                        dest.push(!us).push(!us),
                        dest,
                        MoveFlags::DoublePawnPush,
                        Pawn,
                    ))
                };
            }

            for flag in MoveFlags::promos() {
                for dest in kingzone_attack_single & promo_pushes & !ignore_move[flag as usize] {
                    res = unsafe {
                        res.wrapping_add_signed(handle_kingzone_attack(
                            dest.push(!us),
                            dest,
                            flag,
                            Pawn,
                        ))
                    };
                }
            }

            res -= (non_promo_pushes & null.pawn_push_block).count_ones();
            res += (non_promo_pushes & null.pawn_capt_west).count_ones();
            res += (non_promo_pushes & null.pawn_capt_east).count_ones();
            res -= (non_promo_pushes & null.pawn_capt_west.pawn_push(us)).count_ones();
            res -= (non_promo_pushes & null.pawn_capt_east.pawn_push(us)).count_ones();

            res -= (double_pushes & null.pawn_push_block).count_ones();
            res += (double_pushes & null.pawn_capt_west).count_ones();
            res += (double_pushes & null.pawn_capt_east).count_ones();
            res -= (double_pushes & null.pawn_capt_west.pawn_push(us).pawn_push(us)).count_ones();
            res -= (double_pushes & null.pawn_capt_east.pawn_push(us).pawn_push(us)).count_ones();

            let ep_capturable = double_pushes.pawn_push(!us);
            res += (null.pawn_capt_west & ep_capturable).count_ones();
            res += (null.pawn_capt_east & ep_capturable).count_ones();

            let unblocks_slider = null.relevant_slider_attacks.pawn_push(us);
            for dest in (null.relevant_slider_attacks | unblocks_slider) & non_promo_pushes {
                res = unsafe { res.wrapping_add_signed(handle_sliders(dest.push(!us), dest)) };
            }
            for dest in
                (null.relevant_slider_attacks | unblocks_slider.pawn_push(us)) & double_pushes
            {
                res = unsafe {
                    res.wrapping_add_signed(handle_sliders(dest.push(!us).push(!us), dest))
                };
            }
            for flag in MoveFlags::promos() {
                for dest in (null.relevant_slider_attacks | unblocks_slider)
                    & promo_pushes
                    & !ignore_move[flag as usize]
                {
                    // TODO: Don't need to call handle_slider each time
                    res = unsafe { res.wrapping_add_signed(handle_sliders(dest.push(!us), dest)) };
                }
            }
        }

        for piece in PieceType::non_pawns() {
            let piece_bb = self.col_piece_bb(piece, us);
            for src in piece_bb {
                let mut attacks = Self::attacks_of(src, piece, us, blockers, self.col_bb(!us));
                if piece == King {
                    attacks &= !null.threats;
                }
                if our_pinned.has(src) {
                    attacks &= RAYS_INFINITE[our_king][src];
                }
                let mut moves = attacks & !self.col_bb(us);
                res += moves.count_ones() * null.num_moves;
                let mut ignore_move = [Bitboard(0); 6];
                let check_pin_moves = if null.can_check_pin[piece].has(src) {
                    // TODO: Better approximation
                    moves
                } else {
                    moves & null.can_check_pin[piece]
                };
                for dest in check_pin_moves {
                    res = res.wrapping_add_signed(handle_check_pin(
                        src,
                        dest,
                        MoveFlags::Normal,
                        piece,
                        &mut ignore_move,
                    ));
                }
                moves &= !ignore_move[MoveFlags::Normal as usize];

                let kingzone_moves = null.can_attack_kingzone[piece]
                    | null.block_kingzone_attack
                    | null.block_castle_zone;
                let recompute_sliders = if null.block_castle_zone.has(src) {
                    moves
                } else if kingzone_moves.has(src) {
                    if piece == King {
                        moves
                    } else {
                        let blockers = blockers ^ src.bb();
                        let attacks = setwise_attacks_of(piece, !us, null.kingzone, blockers)
                            | null.can_attack_kingzone[piece];
                        // TODO: Can still apply this idea if the src square is in the kingzone
                        let move_away = moves
                            & !attacks
                            & !kingzone_moves
                            & !ignore_move[MoveFlags::Normal as usize];
                        if let Some(sq) = move_away.clone().next() {
                            let delta = handle_kingzone_attack(src, sq, MoveFlags::Normal, piece);
                            res = res.wrapping_add_signed(delta * move_away.count_ones() as isize);
                        }
                        moves & !move_away
                    }
                } else {
                    // TODO: Also do this for pawns; also include discovered attacks and attacks where the piece was attacking the king zone
                    // fast path for dealing with moves that only add direct attacks to the kingzone
                    for dest in moves & kingzone_moves & !null.block_kingzone_attack {
                        let new_attacks =
                            Self::attacks_of(dest, piece, us, blockers, self.col_bb(!us));
                        res -= (new_attacks & kingzone & !kingzone_attacks).count_ones();
                        let castling_delta = update_castling(
                            self,
                            new_attacks | null.our_threats,
                            blockers ^ src.bb() | dest.bb(),
                            dest,
                        );
                        res = res.wrapping_add_signed(castling_delta);
                    }
                    moves & kingzone_moves & null.block_kingzone_attack
                };
                for dest in recompute_sliders & !ignore_move[MoveFlags::Normal as usize] {
                    res = res.wrapping_add_signed(handle_kingzone_attack(
                        src,
                        dest,
                        MoveFlags::Normal,
                        piece,
                    ));
                }

                for dest in moves & self.col_bb(!us) {
                    // TODO: Also handle pawn captures like this
                    res = res.wrapping_add_signed(handle_capture(src, dest));
                }

                if self.col_piece_bb(Pawn, !us) != Bitboard(0) {
                    let their_promo = Bitboard::BACKRANK[us];
                    let pawn_double_dest_free = null.pawn_push_block_double.pawn_push(!us)
                        & !(self.occupied_bb() ^ src.bb());
                    let pawn_push_block_double = pawn_double_dest_free.pawn_push(us);
                    res -= (moves & pawn_push_block_double).count_ones();
                    res -= (moves & null.pawn_push_block).count_ones();
                    res += (moves & null.pawn_capt_west).count_ones();
                    res += (moves & null.pawn_capt_east).count_ones();
                    res -= (moves & null.pawn_push_block & their_promo).count_ones() * 3;
                    res += (moves & null.pawn_capt_west & their_promo).count_ones() * 3;
                    res += (moves & null.pawn_capt_east & their_promo).count_ones() * 3;
                    if null.pawn_push_block_double.has(src)
                        && !blockers.intersects(src.bb().pawn_push(!us))
                    {
                        res += (moves & !src.bb().pawn_push(!us)).count_ones();
                    }
                    res += null.pawn_push_block.has(src) as usize * moves.count_ones();
                    res -= null.pawn_capt_west.has(src) as usize * moves.count_ones();
                    res -= null.pawn_capt_east.has(src) as usize * moves.count_ones();
                    res += (null.pawn_push_block & their_promo).has(src) as usize
                        * 3
                        * moves.count_ones();
                    res -= (null.pawn_capt_west & their_promo).has(src) as usize
                        * 3
                        * moves.count_ones();
                    res -= (null.pawn_capt_east & their_promo).has(src) as usize
                        * 3
                        * moves.count_ones();
                }

                let affects_sliders = if !null.relevant_slider_attacks.has(src) {
                    moves & (null.relevant_slider_attacks | self.sliders(!us))
                } else {
                    // count number of moves gained when our piece moves away from the slider ray
                    let blockers = blockers ^ src.bb();
                    let (new_fwd, new_bwd) =
                        self.all_slider_moves(king, !us, blockers, null.pinned);
                    let (relevant_fwd, relevant_bwd) = Self::relevant_slider_mask();
                    let gained_attacks =
                        (new_fwd & !null.fwd_sliders) | (new_bwd & !null.bwd_sliders);
                    let not_them = u64x4::splat(!self.col_bb(!us).0);
                    let num_gained = (gained_attacks & not_them).reduce_or().count_ones() as usize;
                    let new_relevant =
                        Bitboard(((new_fwd & relevant_fwd) | (new_bwd & relevant_bwd)).reduce_or());
                    debug_assert_eq!(null.relevant_slider_attacks & !new_relevant, Bitboard(0));
                    res += (moves & !new_relevant).count_ones() * num_gained;
                    moves & new_relevant
                };

                for dest in affects_sliders {
                    res = res.wrapping_add_signed(handle_sliders(src, dest));
                }
                // handle castling
                if piece == King {
                    for side in 0..2 {
                        if let Some(rook) = self.castling_rook(
                            us,
                            side,
                            our_king,
                            blockers,
                            null.threats,
                            our_pinned,
                        ) {
                            let mut child = *self;
                            let flag = if side == 0 {
                                MoveFlags::CastleQueenside
                            } else {
                                MoveFlags::CastleKingside
                            };
                            child.make_move(Move::new(our_king, rook, King, flag));
                            res += child.num_moves();
                        }
                    }
                }
            }
        }
        res
    }

    fn relevant_slider_mask() -> (u64x4, u64x4) {
        let relevant_fwd = u64x4::from_array([
            !(Bitboard::H_FILE | Bitboard::RANK_8).0,
            !(Bitboard::A_FILE | Bitboard::RANK_8).0,
            !Bitboard::RANK_8.0,
            !Bitboard::H_FILE.0,
        ]);

        let relevant_bwd = u64x4::from_array([
            !(Bitboard::A_FILE | Bitboard::RANK_1).0,
            !(Bitboard::H_FILE | Bitboard::RANK_1).0,
            !Bitboard::RANK_1.0,
            !Bitboard::A_FILE.0,
        ]);
        (relevant_fwd, relevant_bwd)
    }

    fn null_move_info(&self) -> NullMoveInfo {
        let mut num_moves = 0;
        let us = self.stm;
        let king = self.king_sq(!us);
        let blockers = self.occupied_bb();
        let pinned = self.calc_pinned(king, !us);
        let our_bishop_sliders = self.bishop_sliders(us);
        let our_rook_sliders = self.rook_sliders(us);
        let our_sliders = u64x4::from_array([
            our_bishop_sliders.0,
            our_bishop_sliders.0,
            our_rook_sliders.0,
            our_rook_sliders.0,
        ]);
        let (our_fwd, our_bwd) = setwise_sliders(our_sliders, blockers);
        let [our_diag, our_anti_diag, our_vert, our_horiz] = (our_fwd | our_bwd).to_array();
        let our_bishop_attacks = Bitboard(our_diag | our_anti_diag);
        let our_rook_attacks = Bitboard(our_vert | our_horiz);
        let our_pawn_attacks = pawn_attacks(self.col_piece_bb(Pawn, us), us);
        let our_knight_attacks = all_knight_attacks(self.col_piece_bb(Knight, us));
        let our_king_attacks = KINGS[self.king_sq(us)];
        let our_threats = our_pawn_attacks
            | our_knight_attacks
            | our_bishop_attacks
            | our_rook_attacks
            | our_king_attacks;
        let block_castle_zone = |side: usize| {
            let Some(rook) = self.castling_rook[!us][side] else {
                return Bitboard(0);
            };
            let rook_move = RAYS_INCLUSIVE[Self::CASTLE_ROOK_DESTS[!us][side]][rook];
            let king_move = RAYS_INCLUSIVE[king][Self::CASTLE_KING_DESTS[!us][side]];
            rook_move | king_move
        };
        let block_castle_zone = block_castle_zone(0) | block_castle_zone(1);
        let can_castle = [
            self.castling_rook(!us, 0, king, blockers, our_threats, pinned)
                .is_some(),
            self.castling_rook(!us, 1, king, blockers, our_threats, pinned)
                .is_some(),
        ];
        // ** kingzone attacks **
        let mut kingzone = KINGS[king] & !self.col_bb(!us);
        let mut common = Bitboard(0);
        for side in 0..2 {
            // add castling to the kingzone if an opponent's move could make castling legal
            let Some(rook) = self.castling_rook[!us][side] else {
                continue;
            };
            let rook_move = RAYS_INCLUSIVE[Self::CASTLE_ROOK_DESTS[!us][side]][rook];
            let king_move = RAYS_INCLUSIVE[king][Self::CASTLE_KING_DESTS[!us][side]];
            let blockers = blockers ^ king.bb() ^ rook.bb();
            if !(rook_move | king_move).intersects(blockers) {
                kingzone |= king_move;
                if !king_move.intersects(our_threats) && !pinned.has(rook) {
                    num_moves += 1;
                }
            }
            common |= rook_move;
        }
        let (fwd, bwd) = setwise_sliders(u64x4::splat(kingzone.0), blockers);
        let slider_attacks = fwd | bwd;
        let discovered = Bitboard(((fwd & our_bwd) | (bwd & our_fwd)).reduce_or());
        // let [disc_diag, disc_anti_diag, disc_vert, disc_horiz] = discovered.to_array();
        // let disc_bishop = Bitboard(disc_diag | disc_anti_diag);
        // let disc_rook = Bitboard(disc_vert | disc_horiz);
        // let discovered = disc_bishop | disc_rook;
        // common |= discovered;
        let [diag, anti_diag, vert, horiz] = slider_attacks.to_array();
        let bishop_attack = Bitboard(diag | anti_diag);
        // can be non-zero outside the kingzone because the castling zone is part of the kingzone, so it's not convex
        let rook_attack = Bitboard(vert | horiz);
        // let both_bishop = Bitboard(diag & anti_diag);
        // let both_rook = Bitboard(vert & horiz);
        let slider_attacks = bishop_attack | rook_attack;
        let knight_attacks = all_knight_attacks(kingzone);
        let kingzone_pawn_attacks = pawn_attacks(kingzone, !us) | kingzone.pawn_push(!us);
        let promo = (slider_attacks | knight_attacks)
            & (Bitboard::rank(Rank::pawn_rank_for(!us)) | Bitboard::BACKRANKS);
        let can_attack_kingzone = [
            kingzone_pawn_attacks | promo,
            knight_attacks,
            bishop_attack,
            rook_attack,
            slider_attacks,
            kingzone.moore_neighbors(),
        ];
        // let bishop_can_attack = (common | bishop_attack) & (!disc_bishop | disc_rook | both_bishop);
        // let rook_can_attack = (common | rook_attack) & (!disc_rook | disc_bishop | both_rook);
        // let can_attack_kingzone = [
        //     common | kingzone_pawn_attacks | promo,
        //     common | knight_attacks,
        //     bishop_can_attack,
        //     rook_can_attack,
        //     bishop_can_attack | rook_can_attack,
        //     common | kingzone.moore_neighbors(),
        // ];
        // ** end of kingzone attacks **

        let bishop_check = bishop_attacks(king, blockers);
        let rook_check = rook_attacks(king, blockers);
        let queen_check = bishop_check | rook_check;
        let possible_pinned = queen_check & self.col_bb(!us);
        let bishop_pins = bishop_attacks(king, blockers ^ possible_pinned);
        let rook_pins = rook_attacks(king, blockers ^ possible_pinned);
        let mut maybe_discovered = Bitboard(0);
        if ROOKS[king].intersects(our_rook_sliders) {
            maybe_discovered |= rook_pins;
        }
        if BISHOPS[king].intersects(our_bishop_sliders) {
            maybe_discovered |= bishop_pins;
        }
        let can_check_pin = [
            maybe_discovered
                | pawn_attacks(king.bb(), !us)
                | (Bitboard::BACKRANKS & (KNIGHTS[king] | ROOKS[king] | BISHOPS[king])),
            maybe_discovered | KNIGHTS[king],
            maybe_discovered | bishop_pins,
            maybe_discovered | rook_pins,
            bishop_pins | rook_pins,
            maybe_discovered,
        ];

        let pawns = self.col_piece_bb(Pawn, !us);
        let diags = if !us == White {
            [DIAGONALS[king], ANTI_DIAGONALS[king]]
        } else {
            [ANTI_DIAGONALS[king], DIAGONALS[king]]
        };
        let pawn_capt_east = (pawns & (!pinned | diags[0])).pawn_push(!us).east();
        let pawn_capt_west = (pawns & (!pinned | diags[1])).pawn_push(!us).west();
        let push =
            (pawns & (!pinned | Bitboard::file(king.file()))).pawn_push(!us) & !self.col_bb(!us);
        let double_push_rank = if !us == White { Rank::R3 } else { Rank::R6 };
        let pawn_push_block_double = push & Bitboard::rank(double_push_rank);
        let double_push = (pawn_push_block_double & !blockers).pawn_push(!us) & !self.col_bb(!us);
        let pawn_push_block = push | double_push;
        let (mut fwd_sliders, mut bwd_sliders) = self.all_slider_moves(king, !us, blockers, pinned);
        fwd_sliders &= u64x4::splat(!self.col_bb(!us).0);
        bwd_sliders &= u64x4::splat(!self.col_bb(!us).0);
        let (relevant_fwd, relevant_bwd) = Self::relevant_slider_mask();
        let relevant_slider_attacks = (fwd_sliders & relevant_fwd) | (bwd_sliders & relevant_bwd);
        let relevant_slider_attacks = Bitboard(relevant_slider_attacks.reduce_or());
        let threats = self.all_attacks_of(!us);
        num_moves += (fwd_sliders.count_ones() + bwd_sliders.count_ones()).reduce_sum() as usize;
        num_moves += (pawn_push_block & !blockers).count_ones();
        // no need to handle ep because of the null move
        num_moves += (pawn_capt_east & self.col_bb(us)).count_ones();
        num_moves += (pawn_capt_west & self.col_bb(us)).count_ones();
        num_moves += (pawn_push_block & !blockers & Bitboard::BACKRANKS).count_ones() * 3;
        num_moves += (pawn_capt_east & self.col_bb(us) & Bitboard::BACKRANKS).count_ones() * 3;
        num_moves += (pawn_capt_west & self.col_bb(us) & Bitboard::BACKRANKS).count_ones() * 3;
        num_moves += (KINGS[king] & !our_threats & !self.col_bb(!us)).count_ones();
        for knight in self.col_piece_bb(Knight, !us) & !pinned {
            num_moves += (KNIGHTS[knight] & !self.col_bb(!us)).count_ones();
        }

        NullMoveInfo {
            num_moves,
            threats,
            our_threats,
            fwd_sliders,
            bwd_sliders,
            relevant_slider_attacks,
            pawn_push_block_double,
            pawn_push_block,
            pawn_capt_east,
            pawn_capt_west,
            pinned,
            can_castle,
            block_castle_zone,
            can_check_pin,
            block_kingzone_attack: discovered,
            can_attack_kingzone,
            kingzone,
        }
    }
}

struct NullMoveInfo {
    num_moves: usize,
    threats: Bitboard,
    our_threats: Bitboard,
    fwd_sliders: u64x4,
    bwd_sliders: u64x4,
    relevant_slider_attacks: Bitboard,
    pawn_push_block_double: Bitboard,
    pawn_push_block: Bitboard,
    pawn_capt_east: Bitboard,
    pawn_capt_west: Bitboard,
    pinned: Bitboard,
    can_castle: [bool; 2],
    // includes the castling zone if castling is (or could become) legal
    kingzone: Bitboard,
    // squares that block a castling move
    block_castle_zone: Bitboard,
    // Squares where a piece would attack the kingzone
    can_attack_kingzone: [Bitboard; NUM_PIECES],
    // squares where a slider attack on the kingzone is/would be blocked
    block_kingzone_attack: Bitboard,
    // if the `src.bb() | dest.bb()` bitboard of a move intersects this, we need to recompute checkers and pinned pieces.
    can_check_pin: [Bitboard; NUM_PIECES],
}
