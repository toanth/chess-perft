use crate::core::CastlingRight::*;
use crate::core::Color::*;
use crate::core::PieceType::*;
use crate::core::{Bitboard, ColPiece, Color, File, NUM_PIECES, NUM_PLAYERS, PieceType, Square};
use crate::core::{Rank, Res};
use std::cmp::Ordering;
use std::fmt::{Display, Formatter};
use std::mem;

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
#[repr(align(64))]
#[repr(C)]
pub struct BoardPieces {
    pub pieces: [Bitboard; NUM_PIECES],
    pub colors: [Bitboard; NUM_PLAYERS],
    pub blockers: Bitboard,
}

// can't be derived because 64 is too large
impl Default for BoardPieces {
    fn default() -> Self {
        Self {
            colors: [Bitboard(0); NUM_PLAYERS],
            pieces: [Bitboard(0); NUM_PIECES],
            blockers: Bitboard(0),
        }
    }
}

impl BoardPieces {
    pub fn place(&mut self, sq: Square, piece_type: PieceType, color: Color) {
        let bb = sq.bb();
        self.colors[color] |= bb;
        self.pieces[piece_type] |= bb;
        self.blockers |= bb;
    }

    pub fn move_piece(&mut self, src: Square, dest: Square, piece: PieceType, color: Color) {
        let bb = src.bb() ^ dest.bb();
        self.colors[color] ^= bb;
        self.pieces[piece] ^= bb;
        self.blockers ^= bb;
    }

    pub fn piece_on(&self, sq: Square) -> Option<ColPiece> {
        let color = if self.colors[0].has(sq) { White } else { Black };
        self.piece_type_on(sq).map(|p| ColPiece::new(color, p))
    }

    pub fn piece_type_on(&self, sq: Square) -> Option<PieceType> {
        self.pieces.iter().enumerate().find_map(|(i, piece)| {
            if piece.has(sq) {
                let piece_type = unsafe { mem::transmute(i as u8) };
                Some(piece_type)
            } else {
                None
            }
        })
    }
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub struct Position {
    pub board: BoardPieces,
    pub castling_rook: [[Option<Square>; 2]; NUM_PLAYERS],
    // Can be incorrectly set in case the ep pawn is pinned; movegen checks for this
    pub ep: Option<Square>,
    pub stm: Color,
}

impl Position {
    pub const STARTPOS: &'static str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    pub fn new() -> Position {
        Self::from_fen(Self::STARTPOS).unwrap()
    }

    pub fn from_fen(fen: &str) -> Res<Position> {
        if !fen.is_ascii() {
            return Err(format!("FEN '{fen}' contains a non-ASCII character"));
        }
        let mut fen = fen.split_ascii_whitespace();
        let board_str = fen.next().ok_or("Empty FEN")?;
        if board_str == "startpos" {
            return Self::from_fen(Self::STARTPOS);
        } else if board_str == "kiwipete" {
            return Self::from_fen(
                "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            );
        }
        let mut board = BoardPieces::default();
        let mut rank: u8 = 7;
        let mut file = 0;
        for c in board_str.chars() {
            if c == '/' {
                if file != 8 {
                    return Err(format!(
                        "Invalid row length '{}' in first FEN part",
                        file + 1
                    ));
                }
                if rank == 0 {
                    return Err("Too many rows in first FEN part".into());
                }
                rank = rank.wrapping_sub(1);
                file = 0;
            } else if c.is_digit(9) && c != '0' {
                file += c as u8 - '0' as u8;
            } else {
                let sq = Square::try_from(rank * 8 + file)?;
                let color = if c.is_ascii_uppercase() { White } else { Black };
                match c.to_ascii_lowercase() {
                    'p' => board.place(sq, Pawn, color),
                    'n' => board.place(sq, Knight, color),
                    'b' => board.place(sq, Bishop, color),
                    'r' => board.place(sq, Rook, color),
                    'q' => board.place(sq, Queen, color),
                    'k' => board.place(sq, King, color),
                    _ => return Err(format!("Invalid character '{c}' in first FEN part")),
                }
                file += 1;
            }
        }
        if file != 8 || rank != 0 {
            return Err("Invalid board size in first FEN part".to_string());
        }
        let stm = match fen.next() {
            Some("w") => White,
            Some("b") => Black,
            Some(x) => return Err(format!("Invalid stm '{x}' in FEN")),
            None => return Err("FEN ends after first part, missing side to move".into()),
        };

        let castling_str = fen.next().ok_or("Missing castling part in FEN")?;
        let mut castling = [[None; 2]; NUM_PLAYERS];
        if castling_str != "-" {
            for c in castling_str.chars() {
                let color = if c.is_ascii_uppercase() { White } else { Black };
                let rank = if color == White { Rank::R1 } else { Rank::R8 };
                let king = (board.pieces[King] & board.colors[color]).sq();
                let king_file = king.file() as usize;
                let rook = ColPiece::new(color, Rook);
                match c.to_ascii_lowercase() {
                    'q' => {
                        let Some(rook) = (0..king_file).find(|i| {
                            board.piece_on(Square::new(i + 8 * rank as usize)) == Some(rook)
                        }) else {
                            return Err(format!("Missing {color} rook to castle with queenside"));
                        };
                        castling[color][Queenside as usize] =
                            Some(Square::try_from((rook + 8 * rank as usize) as u8)?);
                    }
                    'k' => {
                        let Some(rook) = (king_file + 1..8).rev().find(|i| {
                            board.piece_on(Square::new(i + 8 * rank as usize)) == Some(rook)
                        }) else {
                            return Err(format!("Missing {color} rook to castle with kingside"));
                        };
                        castling[color][Kingside as usize] =
                            Some(Square::try_from((rook + 8 * rank as usize) as u8)?);
                    }
                    f @ 'a'..='h' => {
                        let file = File::try_from(f)?;
                        let side = (file > king.file()) as usize;
                        let sq = Square::from_rank_file(rank, file);
                        castling[color][side] = Some(sq);
                    }
                    _ => return Err(format!("Invalid castling right '{c}' in FEN")),
                }
            }
        }
        let ep_str = fen.next().ok_or("Missing ep part in FEN")?;
        let ep = if ep_str == "-" {
            None
        } else {
            Some(ep_str.parse()?)
        };
        let res = Self {
            board,
            castling_rook: castling,
            ep,
            stm,
        };
        res.check_valid()
    }

    pub fn check_valid(self) -> Res<Self> {
        if self.board.colors[0] & self.board.colors[1] != Bitboard(0) {
            return Err("Color bitboards overlap".into());
        }
        if self.board.colors[0] | self.board.colors[1] != self.board.blockers {
            return Err("Blocker bitboard and color bitboards differ".into());
        }
        let mut acc = Bitboard(0);
        for bb in self.board.pieces {
            if bb.intersects(acc) {
                return Err("Piece bitboards overlap".into());
            }
            acc |= bb;
        }
        if acc != self.occupied_bb() {
            return Err("Piece bitboards and color bitboards differ".into());
        }
        if let Some(ep) = self.ep {
            let expected_rank = match self.stm {
                White => Rank::R6,
                Black => Rank::R3,
            };
            if ep.rank() != expected_rank {
                return Err(format!("En passant square must be on rank {expected_rank}"));
            }
            if !self
                .col_bb(!self.stm)
                .intersects(ep.bb().pawn_push(!self.stm))
            {
                return Err(format!("Invalid ep square {ep}, missing double-push pawn"));
            }
        }
        if self.board.pieces[Pawn].intersects(Bitboard::BACKRANKS) {
            return Err("There is a pawn on a backrank".into());
        }
        if self.col_piece_bb(King, White).count_ones() != 1
            || self.col_piece_bb(King, Black).count_ones() != 1
        {
            return Err("Both sides must have exactly one king".into());
        }
        for c in Color::iter() {
            for (i, &side) in self.castling_rook[c].iter().enumerate() {
                if let Some(sq) = side {
                    if self.board.piece_on(sq) != Some(ColPiece::new(c, Rook))
                        || sq.rank() != Rank::try_from(7 * c as usize).unwrap()
                        || sq.file().cmp(&self.king_sq(c).file())
                            != if i == 0 {
                                Ordering::Less
                            } else {
                                Ordering::Greater
                            }
                    {
                        return Err("Incorrect castling flag".into());
                    }
                }
            }
        }
        if self
            .calc_checkers_and_pinned_to(self.king_sq(!self.stm), !self.stm)
            .0
            != Bitboard(0)
        {
            return Err("The inactive player is in check".into());
        }
        Ok(self)
    }

    pub fn king_sq(&self, color: Color) -> Square {
        self.col_piece_bb(King, color).sq()
    }

    pub fn col_piece_bb(&self, piece: PieceType, color: Color) -> Bitboard {
        self.board.pieces[piece] & self.board.colors[color]
    }

    pub fn piece_bb(&self, piece: PieceType) -> Bitboard {
        self.board.pieces[piece]
    }

    pub fn col_bb(&self, color: Color) -> Bitboard {
        self.board.colors[color]
    }

    pub fn occupied_bb(&self) -> Bitboard {
        self.board.blockers
    }

    pub fn bishop_sliders(&self, color: Color) -> Bitboard {
        self.col_bb(color) & (self.piece_bb(Bishop) | self.piece_bb(Queen))
    }

    pub fn rook_sliders(&self, color: Color) -> Bitboard {
        self.col_bb(color) & (self.piece_bb(Rook) | self.piece_bb(Queen))
    }

    pub fn sliders(&self, color: Color) -> Bitboard {
        self.col_bb(color) & (self.piece_bb(Bishop) | self.piece_bb(Rook) | self.piece_bb(Queen))
    }

    pub const CASTLE_ROOK_DESTS: [[Square; 2]; NUM_PLAYERS] =
        [[Square::D1, Square::F1], [Square::D8, Square::F8]];

    pub const CASTLE_KING_DESTS: [[Square; 2]; NUM_PLAYERS] =
        [[Square::C1, Square::G1], [Square::C8, Square::G8]];
}

impl Display for Position {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        for rank in (0..8).rev() {
            let mut skip = 0;
            for file in 0..8 {
                let sq = Square::new(rank * 8 + file);
                let Some(p) = self.board.piece_on(sq) else {
                    skip += 1;
                    continue;
                };
                let mut c = p.piece_type().letter();
                if p.color() == White {
                    c = c.to_ascii_uppercase();
                }
                if skip > 0 {
                    write!(f, "{skip}")?;
                }
                write!(f, "{c}")?;
                skip = 0;
            }
            if skip > 0 {
                write!(f, "{skip}")?;
            }
            if rank != 0 {
                write!(f, "/")?;
            }
        }
        match self.stm {
            White => write!(f, " w ")?,
            Black => write!(f, " b ")?,
        }
        if self.castling_rook.iter().flatten().all(|e| e.is_none()) {
            write!(f, "-")?;
        } else {
            for (i, col) in self.castling_rook.iter().enumerate() {
                for side in col.iter() {
                    if let Some(sq) = side {
                        let mut s = sq.file().to_string();
                        if i == White as usize {
                            s = s.to_ascii_uppercase();
                        }
                        write!(f, "{s}")?;
                    }
                }
            }
        }
        if let Some(ep) = self.ep {
            write!(f, " {ep}")?
        } else {
            write!(f, " -")?
        }
        // we don't keep track of a half-move counter or a fullmove number, as they are unnecessary for perft
        write!(f, " 0 1")
    }
}
