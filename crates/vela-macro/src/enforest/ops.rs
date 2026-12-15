//! Token-to-operator precedence tables as methods on `TokenKind`.

use vela_ast::{AssignOp, BinOp};
use vela_lexer::TokenKind;

pub(super) trait TokenKindExt {
    fn assign_op(self) -> Option<(AssignOp, u8)>;
    fn bin_op(self) -> Option<(BinOp, u8)>;
    fn infix(self) -> bool;
}

impl TokenKindExt for TokenKind {
    fn assign_op(self) -> Option<(AssignOp, u8)> {
        match self {
            Self::Eq => Some((AssignOp::Assign, 1)),
            Self::PlusEq => Some((AssignOp::AddAssign, 1)),
            Self::MinusEq => Some((AssignOp::SubAssign, 1)),
            Self::StarEq => Some((AssignOp::MulAssign, 1)),
            Self::SlashEq => Some((AssignOp::DivAssign, 1)),
            Self::PercentEq => Some((AssignOp::RemAssign, 1)),
            _ => None,
        }
    }

    fn bin_op(self) -> Option<(BinOp, u8)> {
        match self {
            Self::PipeGt => Some((BinOp::Pipe, 2)),
            Self::OrOr => Some((BinOp::Or, 3)),
            Self::AndAnd => Some((BinOp::And, 4)),
            Self::EqEq => Some((BinOp::Eq, 5)),
            Self::BangEq => Some((BinOp::Ne, 5)),
            Self::Lt => Some((BinOp::Lt, 5)),
            Self::LtEq => Some((BinOp::Le, 5)),
            Self::Gt => Some((BinOp::Gt, 5)),
            Self::GtEq => Some((BinOp::Ge, 5)),
            Self::Plus => Some((BinOp::Add, 6)),
            Self::Minus => Some((BinOp::Sub, 6)),
            Self::Star => Some((BinOp::Mul, 7)),
            Self::Slash => Some((BinOp::Div, 7)),
            Self::Percent => Some((BinOp::Rem, 7)),
            _ => None,
        }
    }

    fn infix(self) -> bool {
        self.bin_op().is_some() || self.assign_op().is_some()
    }
}
