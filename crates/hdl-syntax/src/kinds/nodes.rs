//! Language-membership tables for node kinds: which [`SyntaxKind`]s are
//! verilog AST nodes and which are VHDL AST nodes (used by AST views and
//! golden dumps). Data tables rather than `matches!` arms, in declaration
//! order next to the kind vocabulary they index into.

use crate::kinds::SyntaxKind;

/// Every node kind of the verilog AST, in declaration order.
const VERILOG_NODES: &[SyntaxKind] = &[
    SyntaxKind::Module,
    SyntaxKind::PortList,
    SyntaxKind::Port,
    SyntaxKind::Decl,
    SyntaxKind::Range,
    SyntaxKind::ParamDecl,
    SyntaxKind::Assign,
    SyntaxKind::Always,
    SyntaxKind::SensList,
    SyntaxKind::Initial,
    SyntaxKind::Function,
    SyntaxKind::Generate,
    SyntaxKind::GenFor,
    SyntaxKind::GenIf,
    SyntaxKind::GenBlock,
    SyntaxKind::Inst,
    SyntaxKind::PortConn,
    SyntaxKind::ParamAssign,
    SyntaxKind::Task,
    SyntaxKind::EventDecl,
    SyntaxKind::Defparam,
    SyntaxKind::Final,
    SyntaxKind::Typedef,
    SyntaxKind::EnumType,
    SyntaxKind::StructType,
    SyntaxKind::Cast,
    SyntaxKind::SvaStmt,
    SyntaxKind::GenCase,
    SyntaxKind::While,
    SyntaxKind::Repeat,
    SyntaxKind::Forever,
    SyntaxKind::DoWhile,
    SyntaxKind::BreakStmt,
    SyntaxKind::ContinueStmt,
    SyntaxKind::Disable,
    SyntaxKind::ForkJoin,
    SyntaxKind::Trigger,
    SyntaxKind::ReturnStmt,
    SyntaxKind::Block,
    SyntaxKind::If,
    SyntaxKind::Case,
    SyntaxKind::CaseItem,
    SyntaxKind::StmtAssign,
    SyntaxKind::Delay,
    SyntaxKind::Wait,
    SyntaxKind::For,
    SyntaxKind::SysCall,
    SyntaxKind::BinExpr,
    SyntaxKind::UnaryExpr,
    SyntaxKind::CondExpr,
    SyntaxKind::Call,
    SyntaxKind::Concat,
    SyntaxKind::Replicate,
    SyntaxKind::PartSelect,
    SyntaxKind::IndexedPartSelect,
    SyntaxKind::Index,
    SyntaxKind::ParenExpr,
    SyntaxKind::Name,
    SyntaxKind::Literal,
    SyntaxKind::Class,
    SyntaxKind::Import,
    SyntaxKind::Foreach,
    SyntaxKind::Pattern,
    SyntaxKind::Constraint,
    SyntaxKind::Package,
    SyntaxKind::Allocator,
    SyntaxKind::Udp,
];

/// Every node kind of the VHDL AST, in declaration order.
const VHDL_NODES: &[SyntaxKind] = &[
    SyntaxKind::LibraryClause,
    SyntaxKind::UseClause,
    SyntaxKind::Entity,
    SyntaxKind::GenericClause,
    SyntaxKind::PortClause,
    SyntaxKind::PortDecl,
    SyntaxKind::GenericDecl,
    SyntaxKind::Architecture,
    SyntaxKind::Package,
    SyntaxKind::SignalDecl,
    SyntaxKind::ConstantDecl,
    SyntaxKind::VariableDecl,
    SyntaxKind::ComponentDecl,
    SyntaxKind::TypeDecl,
    SyntaxKind::SubtypeDecl,
    SyntaxKind::Process,
    SyntaxKind::ConcAssign,
    SyntaxKind::SeqAssign,
    SyntaxKind::VarAssign,
    SyntaxKind::AssertStmt,
    SyntaxKind::NullStmt,
    SyntaxKind::LoopStmt,
    SyntaxKind::ExitStmt,
    SyntaxKind::CallStmt,
    SyntaxKind::ReturnStmt,
    SyntaxKind::Aggregate,
    SyntaxKind::Attr,
    SyntaxKind::Qualified,
    SyntaxKind::Others,
    SyntaxKind::ConfigDecl,
    SyntaxKind::ContextClause,
    SyntaxKind::ContextDecl,
    SyntaxKind::PackageInst,
    SyntaxKind::AliasDecl,
    SyntaxKind::AttrDecl,
    SyntaxKind::AttrSpec,
    SyntaxKind::FileDecl,
    SyntaxKind::ForSpec,
    SyntaxKind::SelectedAssign,
    SyntaxKind::GenCase,
    SyntaxKind::ExtName,
    SyntaxKind::Allocator,
    SyntaxKind::CondExpr,
    SyntaxKind::Block,
    SyntaxKind::If,
    SyntaxKind::Case,
    SyntaxKind::CaseItem,
    SyntaxKind::Wait,
    SyntaxKind::For,
    SyntaxKind::SensList,
    SyntaxKind::Inst,
    SyntaxKind::AssertProperty,
    SyntaxKind::AssumeProperty,
    SyntaxKind::CoverProperty,
    SyntaxKind::Property,
    SyntaxKind::PortConn,
    SyntaxKind::BinExpr,
    SyntaxKind::UnaryExpr,
    SyntaxKind::Call,
    SyntaxKind::Index,
    SyntaxKind::PartSelect,
    SyntaxKind::IndexedPartSelect,
    SyntaxKind::ParenExpr,
    SyntaxKind::Name,
    SyntaxKind::Literal,
];

impl SyntaxKind {
    /// Whether this kind is a verilog node (used by AST views and golden dumps).
    pub fn is_verilog_node(self) -> bool {
        VERILOG_NODES.contains(&self)
    }

    /// Whether this kind is a VHDL node (used by AST views and golden dumps).
    pub fn is_vhdl_node(self) -> bool {
        VHDL_NODES.contains(&self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::ALL;

    #[test]
    fn node_tables_reference_declared_kinds_in_both_tables() {
        // Guard against a variant being dropped from a table during edits:
        // both tables must be subsets of ALL and contain no token kinds.
        for k in VERILOG_NODES.iter().chain(VHDL_NODES.iter()) {
            assert!(ALL.contains(k), "{:?} is not in ALL", k);
            assert!(!k.is_token(), "{:?} is a token, not a node", k);
        }
    }
}
