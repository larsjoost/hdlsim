//! SyntaxKind predicates shared by the lowerer submodules.

use super::*;

pub(super) fn is_expr_node(k: SyntaxKind) -> bool {
    matches!(
        k,
        SyntaxKind::Literal
            | SyntaxKind::Name
            | SyntaxKind::ParenExpr
            | SyntaxKind::BinExpr
            | SyntaxKind::UnaryExpr
            | SyntaxKind::CondExpr
            | SyntaxKind::Call
            | SyntaxKind::Concat
            | SyntaxKind::Replicate
            | SyntaxKind::StreamConcat
            | SyntaxKind::PartSelect
            | SyntaxKind::IndexedPartSelect
            | SyntaxKind::Index
            | SyntaxKind::Pattern
            | SyntaxKind::Allocator
            | SyntaxKind::Cast
    )
}

pub(super) fn is_module_item(k: SyntaxKind) -> bool {
    matches!(
        k,
        SyntaxKind::Port
            | SyntaxKind::Decl
            | SyntaxKind::ParamDecl
            | SyntaxKind::Assign
            | SyntaxKind::Always
            | SyntaxKind::Initial
            | SyntaxKind::Function
            | SyntaxKind::Generate
            | SyntaxKind::GenFor
            | SyntaxKind::GenIf
            | SyntaxKind::Inst
            | SyntaxKind::AssertProperty
            | SyntaxKind::AssumeProperty
            | SyntaxKind::CoverProperty
            | SyntaxKind::Typedef
            | SyntaxKind::Import
            | SyntaxKind::Class
            | SyntaxKind::Package
    )
}

pub(super) fn is_stmt_node(k: SyntaxKind) -> bool {
    matches!(
        k,
        SyntaxKind::Block
            | SyntaxKind::If
            | SyntaxKind::Case
            | SyntaxKind::StmtAssign
            | SyntaxKind::Delay
            | SyntaxKind::Wait
            | SyntaxKind::For
            | SyntaxKind::While
            | SyntaxKind::Repeat
            | SyntaxKind::Forever
            | SyntaxKind::DoWhile
            | SyntaxKind::BreakStmt
            | SyntaxKind::ContinueStmt
            | SyntaxKind::DeassignStmt
            | SyntaxKind::Assign
            | SyntaxKind::SysCall
            | SyntaxKind::SvaStmt
            | SyntaxKind::Foreach
            | SyntaxKind::ReturnStmt
            | SyntaxKind::Decl
    )
}
