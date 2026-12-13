//! Prefer using [`crate::parse_str`]. You shouldn't need to manipulate the lexer.

use crate::{error::ParseError, hex_float};
use itertools::Itertools;
use lexical_parse_float::{FromLexicalWithOptions as _, NumberFormatBuilder};
use lexical_parse_integer::FromLexicalWithOptions as _;
use logos::{Logos, SpannedIter};
use std::{fmt::Display, num::NonZeroU8};
use wgsl_types::idents::RESERVED_WORDS;

type Span = std::ops::Range<usize>;

fn maybe_template_end(
    lex: &mut logos::Lexer<Token>,
    current: Token,
    lookahead: Option<Token>,
) -> Token {
    if let Some(depth) = lex.extras.template_depths.last() {
        // if found a ">" on the same nesting level as the opening "<", it is a template end.
        if lex.extras.depth == *depth {
            lex.extras.template_depths.pop();
            // if lookahead is GreaterThan, we may have a second closing template.
            // note that >>= can never be (TemplateEnd, TemplateEnd, Equal).
            if let Some(depth) = lex.extras.template_depths.last() {
                if lex.extras.depth == *depth && lookahead == Some(Token::SymGreaterThan) {
                    lex.extras.template_depths.pop();
                    lex.extras.lookahead = Some(Token::TemplateArgsEnd);
                } else {
                    lex.extras.lookahead = lookahead;
                }
            } else {
                lex.extras.lookahead = lookahead;
            }
            return Token::TemplateArgsEnd;
        }
    }

    current
}

// operators && and || have lower precedence than < and >.
// therefore, this is not a template: a < b || c > d
fn maybe_fail_template(lex: &mut logos::Lexer<Token>) -> bool {
    if let Some(depth) = lex.extras.template_depths.last()
        && lex.extras.depth == *depth
    {
        return false;
    }
    true
}

fn incr_depth(lex: &mut logos::Lexer<Token>) {
    lex.extras.depth += 1;
}

fn decr_depth(lex: &mut logos::Lexer<Token>) {
    lex.extras.depth -= 1;
}

// don't have to be super strict, the lexer regex already did the heavy lifting
const DEC_FORMAT: u128 = NumberFormatBuilder::new().build_unchecked();

// don't have to be super strict, the lexer regex already did the heavy lifting
const HEX_FORMAT: u128 = NumberFormatBuilder::new()
    .mantissa_radix(16)
    .base_prefix(NonZeroU8::new(b'x'))
    .build_unchecked();

fn parse_dec_abstract_int(lex: &mut logos::Lexer<Token>) -> Option<i64> {
    let options = &lexical_parse_integer::options::STANDARD;
    let str = lex.slice();
    i64::from_lexical_with_options::<DEC_FORMAT>(str.as_bytes(), options).ok()
}

fn parse_hex_abstract_int(lex: &mut logos::Lexer<Token>) -> Option<i64> {
    let options = &lexical_parse_integer::options::STANDARD;
    let str = lex.slice();
    i64::from_lexical_with_options::<HEX_FORMAT>(str.as_bytes(), options).ok()
}

fn parse_dec_i32(lex: &mut logos::Lexer<Token>) -> Option<i32> {
    let options = &lexical_parse_integer::options::STANDARD;
    let str = lex.slice();
    let str = &str[..str.len() - 1];
    i32::from_lexical_with_options::<DEC_FORMAT>(str.as_bytes(), options).ok()
}

fn parse_hex_i32(lex: &mut logos::Lexer<Token>) -> Option<i32> {
    let options = &lexical_parse_integer::options::STANDARD;
    let str = lex.slice();
    let str = &str[..str.len() - 1];
    i32::from_lexical_with_options::<HEX_FORMAT>(str.as_bytes(), options).ok()
}

fn parse_dec_u32(lex: &mut logos::Lexer<Token>) -> Option<u32> {
    let options = &lexical_parse_integer::options::STANDARD;
    let str = lex.slice();
    let str = &str[..str.len() - 1];
    u32::from_lexical_with_options::<DEC_FORMAT>(str.as_bytes(), options).ok()
}

fn parse_hex_u32(lex: &mut logos::Lexer<Token>) -> Option<u32> {
    let options = &lexical_parse_integer::options::STANDARD;
    let str = lex.slice();
    let str = &str[..str.len() - 1];
    u32::from_lexical_with_options::<HEX_FORMAT>(str.as_bytes(), options).ok()
}

fn parse_dec_abs_float(lex: &mut logos::Lexer<Token>) -> Option<f64> {
    let options = &lexical_parse_float::options::STANDARD;
    let str = lex.slice();
    f64::from_lexical_with_options::<DEC_FORMAT>(str.as_bytes(), options).ok()
}

fn parse_hex_abs_float(lex: &mut logos::Lexer<Token>) -> Option<f64> {
    // The naga-adapted parser expects an explicit exponent marker, so add it if it is missing.
    // p0 is the WGSL default. See: https://www.w3.org/TR/WGSL/#hexadecimal-floating-point-literal:~:text=multiplied%20by%202%20to%20the%20power%20of%20the%20exponent.%20When%20no%20exponent%20is%20specified%2C%20an%20exponent%20of%200%20is%20assumed.
    let input = lex.slice();
    let bits = if input.contains(['p', 'P']) {
        hex_float::parse(input, hex_float::F64)?
    } else {
        hex_float::parse(&format!("{input}p0"), hex_float::F64)?
    };
    Some(f64::from_bits(bits))
}

fn parse_dec_f32(lex: &mut logos::Lexer<Token>) -> Option<f32> {
    let options = &lexical_parse_float::options::STANDARD;
    let str = lex.slice();
    let str = &str[..str.len() - 1];
    f32::from_lexical_with_options::<DEC_FORMAT>(str.as_bytes(), options).ok()
}

fn parse_hex_f32(lex: &mut logos::Lexer<Token>) -> Option<f32> {
    let bits = hex_float::parse(lex.slice().strip_suffix('f')?, hex_float::F32)?;
    Some(f32::from_bits(bits as u32))
}

fn parse_dec_f16(lex: &mut logos::Lexer<Token>) -> Option<f32> {
    let options = &lexical_parse_float::options::STANDARD;
    let str = lex.slice();
    let str = &str[..str.len() - 1];
    f32::from_lexical_with_options::<DEC_FORMAT>(str.as_bytes(), options).ok()
}

fn parse_hex_f16(lex: &mut logos::Lexer<Token>) -> Option<f32> {
    let bits = hex_float::parse(lex.slice().strip_suffix('h')?, hex_float::F16)?;
    Some(wgsl_types::f16::from_bits(bits as u16).to_f32())
}

// naga extension
fn parse_dec_i64(lex: &mut logos::Lexer<Token>) -> Option<i64> {
    let options = &lexical_parse_integer::options::STANDARD;
    let str = lex.slice();
    let str = &str[..str.len() - 2];
    i64::from_lexical_with_options::<DEC_FORMAT>(str.as_bytes(), options).ok()
}

// naga extension
fn parse_hex_i64(lex: &mut logos::Lexer<Token>) -> Option<i64> {
    let options = &lexical_parse_integer::options::STANDARD;
    let str = lex.slice();
    let str = &str[..str.len() - 2];
    i64::from_lexical_with_options::<HEX_FORMAT>(str.as_bytes(), options).ok()
}

// naga extension
fn parse_dec_u64(lex: &mut logos::Lexer<Token>) -> Option<u64> {
    let options = &lexical_parse_integer::options::STANDARD;
    let str = lex.slice();
    let str = &str[..str.len() - 2];
    u64::from_lexical_with_options::<DEC_FORMAT>(str.as_bytes(), options).ok()
}

// naga extension
fn parse_hex_u64(lex: &mut logos::Lexer<Token>) -> Option<u64> {
    let options = &lexical_parse_integer::options::STANDARD;
    let str = lex.slice();
    let str = &str[..str.len() - 2];
    u64::from_lexical_with_options::<HEX_FORMAT>(str.as_bytes(), options).ok()
}

// naga extension
fn parse_dec_f64(lex: &mut logos::Lexer<Token>) -> Option<f64> {
    let options = &lexical_parse_float::options::STANDARD;
    let str = lex.slice();
    let str = &str[..str.len() - 2];
    f64::from_lexical_with_options::<DEC_FORMAT>(str.as_bytes(), options).ok()
}

// naga extension
fn parse_hex_f64(lex: &mut logos::Lexer<Token>) -> Option<f64> {
    hex_float::parse(lex.slice().strip_suffix("lf")?, hex_float::F64).map(f64::from_bits)
}

fn parse_line_comment(lex: &mut logos::Lexer<Token>) {
    let rem = lex.remainder();
    // see blankspace and line breaks: https://www.w3.org/TR/WGSL/#blankspace-and-line-breaks
    let line_end = rem
        .char_indices()
        .find(|(_, c)| "\n\u{000B}\u{000C}\r\u{0085}\u{2028}\u{2029}".contains(*c))
        .map(|(i, _)| i)
        .unwrap_or(rem.len());
    lex.bump(line_end);
}

fn parse_block_comment(lex: &mut logos::Lexer<Token>) -> Option<()> {
    let mut depth = 1;
    while depth > 0 {
        let rem = lex.remainder();
        if rem.is_empty() {
            return None;
        } else if rem.starts_with("/*") {
            lex.bump(2);
            depth += 1;
        } else if rem.starts_with("*/") {
            lex.bump(2);
            depth -= 1;
        } else {
            let mut next_char = 1;
            while !rem.is_char_boundary(next_char) {
                next_char += 1;
            }
            lex.bump(next_char);
        }
    }
    Some(())
}

fn parse_ident(lex: &mut logos::Lexer<Token>) -> Token {
    let ident = lex.slice().to_string();
    if RESERVED_WORDS.iter().contains(&ident.as_str()) {
        Token::ReservedWord(ident)
    } else {
        Token::Ident(ident)
    }
}

#[derive(Default, Clone, Debug, PartialEq)]
pub struct LexerState {
    depth: i32,
    template_depths: Vec<i32>,
    lookahead: Option<Token>,
}

// following the spec at this date: https://www.w3.org/TR/2024/WD-WGSL-20240731/
#[derive(Logos, Clone, Debug, PartialEq)]
#[logos(
    // see blankspace and line breaks: https://www.w3.org/TR/WGSL/#blankspace-and-line-breaks
    skip r"[\s\u0085\u200e\u200f\u2028\u2029]+", // blankspace
    extras = LexerState,
    error = ParseError)]
pub enum Token {
    // HACK: parsing entrypoints.
    // See: https://github.com/lalrpop/lalrpop/issues/65#issuecomment-516769995
    // The first token provided by the lexer to the parser must be one of these tokens.
    // They tell the parser which syntax node to parse. The parser returns a union type
    // containing the corresponding syntax node type.
    EntryPointTryTemplateList,
    EntryPointTranslationUnit,
    EntryPointGlobalDecl,
    EntryPointLiteral,
    EntryPointGlobalDirective,
    EntryPointExpression,
    EntryPointStatement,

    // wesl import extension
    EntryPointImportStatement,

    #[token("//", parse_line_comment)]
    LineComment,
    #[token("/*", parse_block_comment, priority = 2)]
    BlockComment,
    // the parse_ident function can return either Token::Ident or Token::ReservedWord.
    // Token::Ignored variant is never produced.
    // It serves as a placeholder for running parse_ident.
    #[regex(
        r#"([_\p{XID_Start}][\p{XID_Continue}]+)|([\p{XID_Start}])"#,
        parse_ident,
        priority = 1
    )]
    Ignored,
    // syntactic tokens
    // https://www.w3.org/TR/WGSL/#syntactic-tokens
    #[token("&")]
    SymAnd,
    #[token("&&", maybe_fail_template)]
    SymAndAnd,
    #[token("->")]
    SymArrow,
    #[token("@")]
    SymAttr,
    #[token("/")]
    SymForwardSlash,
    #[token("!")]
    SymBang,
    #[token("[", incr_depth)]
    SymBracketLeft,
    #[token("]", decr_depth)]
    SymBracketRight,
    #[token("{")]
    SymBraceLeft,
    #[token("}")]
    SymBraceRight,
    #[token(":")]
    SymColon,
    #[token(",")]
    SymComma,
    #[token("=")]
    SymEqual,
    #[token("==")]
    SymEqualEqual,
    #[token("!=")]
    SymNotEqual,
    #[token(">", |lex| maybe_template_end(lex, Token::SymGreaterThan, None))]
    SymGreaterThan,
    #[token(">=", |lex| maybe_template_end(lex, Token::SymGreaterThanEqual, Some(Token::SymEqual)))]
    SymGreaterThanEqual,
    #[token(">>", |lex| maybe_template_end(lex, Token::SymShiftRight, Some(Token::SymGreaterThan)))]
    SymShiftRight,
    #[token("<")]
    SymLessThan,
    #[token("<=")]
    SymLessThanEqual,
    #[token("<<")]
    SymShiftLeft,
    #[token("%")]
    SymModulo,
    #[token("-")]
    SymMinus,
    #[token("--")]
    SymMinusMinus,
    #[token(".")]
    SymPeriod,
    #[token("+")]
    SymPlus,
    #[token("++")]
    SymPlusPlus,
    #[token("|")]
    SymOr,
    #[token("||", maybe_fail_template)]
    SymOrOr,
    #[token("(", incr_depth)]
    SymParenLeft,
    #[token(")", decr_depth)]
    SymParenRight,
    #[token(";")]
    SymSemicolon,
    #[token("*")]
    SymStar,
    #[token("~")]
    SymTilde,
    #[token("_")]
    SymUnderscore,
    #[token("^")]
    SymXor,
    #[token("+=")]
    SymPlusEqual,
    #[token("-=")]
    SymMinusEqual,
    #[token("*=")]
    SymTimesEqual,
    #[token("/=")]
    SymDivisionEqual,
    #[token("%=")]
    SymModuloEqual,
    #[token("&=")]
    SymAndEqual,
    #[token("|=")]
    SymOrEqual,
    #[token("^=")]
    SymXorEqual,
    #[token(">>=", |lex| maybe_template_end(lex, Token::SymShiftRightAssign, Some(Token::SymGreaterThanEqual)))]
    SymShiftRightAssign,
    #[token("<<=")]
    SymShiftLeftAssign,

    // keywords
    // https://www.w3.org/TR/WGSL/#keyword-summary
    #[token("alias")]
    KwAlias,
    #[token("break")]
    KwBreak,
    #[token("case")]
    KwCase,
    #[token("const", priority = 2)]
    KwConst,
    #[token("const_assert")]
    KwConstAssert,
    #[token("continue")]
    KwContinue,
    #[token("continuing")]
    KwContinuing,
    #[token("default")]
    KwDefault,
    #[token("diagnostic")]
    KwDiagnostic,
    #[token("discard")]
    KwDiscard,
    #[token("else")]
    KwElse,
    #[token("enable")]
    KwEnable,
    #[token("false")]
    KwFalse,
    #[token("fn")]
    KwFn,
    #[token("for")]
    KwFor,
    #[token("if")]
    KwIf,
    #[token("let")]
    KwLet,
    #[token("loop")]
    KwLoop,
    #[token("override")]
    KwOverride,
    #[token("requires")]
    KwRequires,
    #[token("return")]
    KwReturn,
    #[token("struct")]
    KwStruct,
    #[token("switch")]
    KwSwitch,
    #[token("true")]
    KwTrue,
    #[token("var")]
    KwVar,
    #[token("while")]
    KwWhile,

    // Idents and ReservedWord tokens are parsed on the Ignored variant, because of a current
    // limitation of logos. See logos#295.
    Ident(String),
    // variant produced by parse_ident for reserved words.
    // Reserved words can be used in context-dependent words, e.g. attribute names and module names.
    ReservedWord(String),

    #[regex(r#"0|[1-9]\d*"#, parse_dec_abstract_int)]
    #[regex(r#"0[xX][\da-fA-F]+"#, parse_hex_abstract_int)]
    AbstractInt(i64),
    #[regex(r#"(\d+\.\d*|\.\d+)([eE][+-]?\d+)?"#, parse_dec_abs_float)]
    #[regex(r#"\d+[eE][+-]?\d+"#, parse_dec_abs_float)]
    #[regex(r#"0[xX][\da-fA-F]+\.[\da-fA-F]*([pP][+-]?\d+)?"#, parse_hex_abs_float)]
    #[regex(r#"0[xX]\.[\da-fA-F]+([pP][+-]?\d+)?"#, parse_hex_abs_float)]
    #[regex(r#"0[xX][\da-fA-F]+[pP][+-]?\d+"#, parse_hex_abs_float)]
    AbstractFloat(f64),
    #[regex(r#"(0|[1-9]\d*)i"#, parse_dec_i32)]
    #[regex(r#"0[xX][\da-fA-F]+i"#, parse_hex_i32)]
    I32(i32),
    #[regex(r#"(0|[1-9]\d*)u"#, parse_dec_u32)]
    #[regex(r#"0[xX][\da-fA-F]+u"#, parse_hex_u32)]
    U32(u32),
    #[regex(r#"(\d+\.\d*|\.\d+)([eE][+-]?\d+)?f"#, parse_dec_f32)]
    #[regex(r#"\d+([eE][+-]?\d+)?f"#, parse_dec_f32)]
    #[regex(r#"0[xX][\da-fA-F]+\.[\da-fA-F]*[pP][+-]?\d+f"#, parse_hex_f32)]
    #[regex(r#"0[xX]\.[\da-fA-F]+[pP][+-]?\d+f"#, parse_hex_f32)]
    #[regex(r#"0[xX][\da-fA-F]+[pP][+-]?\d+f"#, parse_hex_f32)]
    F32(f32),
    #[regex(r#"(\d+\.\d*|\.\d+)([eE][+-]?\d+)?h"#, parse_dec_f16)]
    #[regex(r#"\d+([eE][+-]?\d+)?h"#, parse_dec_f16)]
    #[regex(r#"0[xX][\da-fA-F]+\.[\da-fA-F]*[pP][+-]?\d+h"#, parse_hex_f16)]
    #[regex(r#"0[xX]\.[\da-fA-F]+[pP][+-]?\d+h"#, parse_hex_f16)]
    #[regex(r#"0[xX][\da-fA-F]+[pP][+-]?\d+h"#, parse_hex_f16)]
    F16(f32),
    TemplateArgsStart,
    TemplateArgsEnd,

    // naga extension
    #[regex(r#"(0|[1-9]\d*)li"#, parse_dec_i64)]
    #[regex(r#"0[xX][\da-fA-F]+li"#, parse_hex_i64)]
    I64(i64),
    #[regex(r#"(0|[1-9]\d*)lu"#, parse_dec_u64)]
    #[regex(r#"0[xX][\da-fA-F]+lu"#, parse_hex_u64)]
    U64(u64),
    #[regex(r#"(\d+\.\d*|\.\d+)([eE][+-]?\d+)?lf"#, parse_dec_f64)]
    #[regex(r#"\d+([eE][+-]?\d+)?lf"#, parse_dec_f64)]
    #[regex(r#"0[xX][\da-fA-F]+\.[\da-fA-F]*[pP][+-]?\d+lf"#, parse_hex_f64)]
    #[regex(r#"0[xX]\.[\da-fA-F]+[pP][+-]?\d+lf"#, parse_hex_f64)]
    #[regex(r#"0[xX][\da-fA-F]+[pP][+-]?\d+lf"#, parse_hex_f64)]
    F64(f64),

    // extension: wesl-visibility
    // https://github.com/webgpu-tools/wesl-spec/blob/main/visibility.md
    // date: 2026-09-06, hash: af8236a875332f672a0fc5bcc4f9a034aec4f1ee
    #[token("public")]
    KwPublic,
    #[token("private")]
    KwPrivate,

    // extension: wesl-imports
    // https://github.com/webgpu-tools/wesl-spec/blob/imports-update/Imports.md
    // date: 2025-01-18, hash: 2db8e7f681087db6bdcd4a254963deb5c0159775
    #[token("::")]
    SymColonColon,
    #[token("self")]
    KwSelf,
    #[token("super")]
    KwSuper,
    #[token("package")]
    KwPackage,
    #[token("as")]
    KwAs,
    #[token("import")]
    KwImport,
}

impl Token {
    pub fn is_trivia(&self) -> bool {
        matches!(
            self,
            Token::LineComment | Token::BlockComment | Token::Ignored
        )
    }

    #[allow(unused)]
    pub fn is_symbol(&self) -> bool {
        matches!(
            self,
            Token::SymAnd
                | Token::SymAndAnd
                | Token::SymArrow
                | Token::SymAttr
                | Token::SymForwardSlash
                | Token::SymBang
                | Token::SymBracketLeft
                | Token::SymBracketRight
                | Token::SymBraceLeft
                | Token::SymBraceRight
                | Token::SymColon
                | Token::SymComma
                | Token::SymEqual
                | Token::SymEqualEqual
                | Token::SymNotEqual
                | Token::SymGreaterThan
                | Token::SymGreaterThanEqual
                | Token::SymShiftRight
                | Token::SymLessThan
                | Token::SymLessThanEqual
                | Token::SymShiftLeft
                | Token::SymModulo
                | Token::SymMinus
                | Token::SymMinusMinus
                | Token::SymPeriod
                | Token::SymPlus
                | Token::SymPlusPlus
                | Token::SymOr
                | Token::SymOrOr
                | Token::SymParenLeft
                | Token::SymParenRight
                | Token::SymSemicolon
                | Token::SymStar
                | Token::SymTilde
                | Token::SymUnderscore
                | Token::SymXor
                | Token::SymPlusEqual
                | Token::SymMinusEqual
                | Token::SymTimesEqual
                | Token::SymDivisionEqual
                | Token::SymModuloEqual
                | Token::SymAndEqual
                | Token::SymOrEqual
                | Token::SymXorEqual
                | Token::SymShiftRightAssign
                | Token::SymShiftLeftAssign
        )
    }

    #[allow(unused)]
    pub fn is_keyword(&self) -> bool {
        matches!(
            self,
            Token::KwAlias
                | Token::KwBreak
                | Token::KwCase
                | Token::KwConst
                | Token::KwConstAssert
                | Token::KwContinue
                | Token::KwContinuing
                | Token::KwDefault
                | Token::KwDiagnostic
                | Token::KwDiscard
                | Token::KwElse
                | Token::KwEnable
                | Token::KwFalse
                | Token::KwFn
                | Token::KwFor
                | Token::KwIf
                | Token::KwLet
                | Token::KwLoop
                | Token::KwOverride
                | Token::KwRequires
                | Token::KwReturn
                | Token::KwStruct
                | Token::KwSwitch
                | Token::KwTrue
                | Token::KwVar
                | Token::KwWhile
        )
    }

    #[allow(unused)]
    pub fn is_numeric_literal(&self) -> bool {
        matches!(
            self,
            Token::AbstractInt(_)
                | Token::AbstractFloat(_)
                | Token::I32(_)
                | Token::U32(_)
                | Token::F32(_)
                | Token::F16(_)
        )
    }
}

impl Display for Token {
    /// This display implementation is used for error messages.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Token::EntryPointTryTemplateList => f.write_str("EntryPointTryTemplateList"),
            Token::EntryPointTranslationUnit => f.write_str("EntryPointTranslationUnit"),
            Token::EntryPointGlobalDecl => f.write_str("EntryPointGlobalDecl"),
            Token::EntryPointLiteral => f.write_str("EntryPointLiteral"),
            Token::EntryPointGlobalDirective => f.write_str("EntryPointGlobalDirective"),
            Token::EntryPointExpression => f.write_str("EntryPointExpression"),
            Token::EntryPointStatement => f.write_str("EntryPointStatement"),

            // wesl extension
            Token::EntryPointImportStatement => f.write_str("EntryPointImportStatement"),

            Token::LineComment => f.write_str("// line comment"),
            Token::BlockComment => f.write_str("/* block comment */"),
            Token::Ignored => unreachable!(),
            Token::SymAnd => f.write_str("&"),
            Token::SymAndAnd => f.write_str("&&"),
            Token::SymArrow => f.write_str("->"),
            Token::SymAttr => f.write_str("@"),
            Token::SymForwardSlash => f.write_str("/"),
            Token::SymBang => f.write_str("!"),
            Token::SymBracketLeft => f.write_str("["),
            Token::SymBracketRight => f.write_str("]"),
            Token::SymBraceLeft => f.write_str("{"),
            Token::SymBraceRight => f.write_str("}"),
            Token::SymColon => f.write_str(":"),
            Token::SymComma => f.write_str(","),
            Token::SymEqual => f.write_str("="),
            Token::SymEqualEqual => f.write_str("=="),
            Token::SymNotEqual => f.write_str("!="),
            Token::SymGreaterThan => f.write_str(">"),
            Token::SymGreaterThanEqual => f.write_str(">="),
            Token::SymShiftRight => f.write_str(">>"),
            Token::SymLessThan => f.write_str("<"),
            Token::SymLessThanEqual => f.write_str("<="),
            Token::SymShiftLeft => f.write_str("<<"),
            Token::SymModulo => f.write_str("%"),
            Token::SymMinus => f.write_str("-"),
            Token::SymMinusMinus => f.write_str("--"),
            Token::SymPeriod => f.write_str("."),
            Token::SymPlus => f.write_str("+"),
            Token::SymPlusPlus => f.write_str("++"),
            Token::SymOr => f.write_str("|"),
            Token::SymOrOr => f.write_str("||"),
            Token::SymParenLeft => f.write_str("("),
            Token::SymParenRight => f.write_str(")"),
            Token::SymSemicolon => f.write_str(";"),
            Token::SymStar => f.write_str("*"),
            Token::SymTilde => f.write_str("~"),
            Token::SymUnderscore => f.write_str("_"),
            Token::SymXor => f.write_str("^"),
            Token::SymPlusEqual => f.write_str("+="),
            Token::SymMinusEqual => f.write_str("-="),
            Token::SymTimesEqual => f.write_str("*="),
            Token::SymDivisionEqual => f.write_str("/="),
            Token::SymModuloEqual => f.write_str("%="),
            Token::SymAndEqual => f.write_str("&="),
            Token::SymOrEqual => f.write_str("|="),
            Token::SymXorEqual => f.write_str("^="),
            Token::SymShiftRightAssign => f.write_str(">>="),
            Token::SymShiftLeftAssign => f.write_str("<<="),
            Token::KwAlias => f.write_str("alias"),
            Token::KwBreak => f.write_str("break"),
            Token::KwCase => f.write_str("case"),
            Token::KwConst => f.write_str("const"),
            Token::KwConstAssert => f.write_str("const_assert"),
            Token::KwContinue => f.write_str("continue"),
            Token::KwContinuing => f.write_str("continuing"),
            Token::KwDefault => f.write_str("default"),
            Token::KwDiagnostic => f.write_str("diagnostic"),
            Token::KwDiscard => f.write_str("discard"),
            Token::KwElse => f.write_str("else"),
            Token::KwEnable => f.write_str("enable"),
            Token::KwFalse => f.write_str("false"),
            Token::KwFn => f.write_str("fn"),
            Token::KwFor => f.write_str("for"),
            Token::KwIf => f.write_str("if"),
            Token::KwLet => f.write_str("let"),
            Token::KwLoop => f.write_str("loop"),
            Token::KwOverride => f.write_str("override"),
            Token::KwRequires => f.write_str("requires"),
            Token::KwReturn => f.write_str("return"),
            Token::KwStruct => f.write_str("struct"),
            Token::KwSwitch => f.write_str("switch"),
            Token::KwTrue => f.write_str("true"),
            Token::KwVar => f.write_str("var"),
            Token::KwWhile => f.write_str("while"),
            Token::Ident(s) => write!(f, "identifier `{s}`"),
            Token::ReservedWord(s) => write!(f, "reserved word `{s}`"),
            Token::AbstractInt(n) => write!(f, "{n}"),
            Token::AbstractFloat(n) => write!(f, "{n}"),
            Token::I32(n) => write!(f, "{n}i"),
            Token::U32(n) => write!(f, "{n}u"),
            Token::F32(n) => write!(f, "{n}f"),
            Token::F16(n) => write!(f, "{n}h"),
            Token::TemplateArgsStart => f.write_str("start of template"),
            Token::TemplateArgsEnd => f.write_str("end of template"),

            // naga extension
            Token::I64(n) => write!(f, "{n}li"),
            Token::U64(n) => write!(f, "{n}lu"),
            Token::F64(n) => write!(f, "{n}lf"),

            Token::KwPublic => f.write_str("public"),
            Token::KwPrivate => f.write_str("private"),

            // wesl import extension
            Token::SymColonColon => f.write_str("::"),
            Token::KwSelf => f.write_str("self"),
            Token::KwSuper => f.write_str("super"),
            Token::KwPackage => f.write_str("package"),
            Token::KwAs => f.write_str("as"),
            Token::KwImport => f.write_str("import"),
        }
    }
}

type Spanned<Tok, Loc, ParseError> = Result<(Loc, Tok, Loc), (Loc, ParseError, Loc)>;
type NextToken = Option<(Result<Token, ParseError>, Span)>;

#[derive(Clone)]
pub struct Lexer<'s> {
    source: &'s str,
    token_stream: SpannedIter<'s, Token>,
    next_token: NextToken,
    recognizing_template: bool,
    opened_templates: u32,
}

impl<'s> Lexer<'s> {
    pub fn new(source: &'s str) -> Self {
        let mut token_stream = Token::lexer_with_extras(source, LexerState::default()).spanned();
        let next_token =
            token_stream.find(|(tok, _)| !tok.as_ref().is_ok_and(|tok| tok.is_trivia()));

        Self {
            source,
            token_stream,
            next_token,
            recognizing_template: false,
            opened_templates: 0,
        }
    }

    fn take_two_tokens(&mut self) -> (NextToken, NextToken) {
        let mut tok1 = self.next_token.take();

        let lookahead = self.token_stream.extras.lookahead.take();
        let tok2 = match lookahead {
            Some(tok) => {
                let (_, span1) = tok1.as_mut().unwrap(); // safety: lookahead implies lexer looked at a `<` token
                let span2 = span1.start + 1..span1.end;
                Some((Ok(tok), span2))
            }
            None => self
                .token_stream
                .find(|(tok, _)| !tok.as_ref().is_ok_and(|tok| tok.is_trivia())),
        };

        (tok1, tok2)
    }

    fn next_token(&mut self) -> NextToken {
        let (cur, mut next) = self.take_two_tokens();

        let (cur_tok, cur_span) = match cur {
            Some((Ok(tok), span)) => (tok, span),
            Some((Err(e), span)) => return Some((Err(e), span)),
            None => return None,
        };

        if let Some((Ok(next_tok), next_span)) = &mut next
            && (matches!(cur_tok, Token::Ident(_)) || cur_tok.is_keyword())
            && *next_tok == Token::SymLessThan
        {
            let source = &self.source[next_span.start..];
            if recognize_template_list(source) {
                *next_tok = Token::TemplateArgsStart;
                let cur_depth = self.token_stream.extras.depth;
                self.token_stream.extras.template_depths.push(cur_depth);
                self.opened_templates += 1;
            }
        }

        // if we finished recognition of a template
        if self.recognizing_template && cur_tok == Token::TemplateArgsEnd {
            self.opened_templates -= 1;
            if self.opened_templates == 0 {
                next = None; // push eof after end of template
            }
        }

        self.next_token = next;
        Some((Ok(cur_tok), cur_span))
    }
}

/// Returns `true` if the source starts with a valid template list.
///
/// ## Specification
///
/// [3.9. Template Lists](https://www.w3.org/TR/WGSL/#template-lists-sec)
///
/// Contrary to the specification [template list discovery algorithm], this function also
/// checks that the template is syntactically valid (syntax: [*template_list*]).
///
/// [template list discovery algorigthm]: https://www.w3.org/TR/WGSL/#template-list-discovery
/// [*template_list*]: https://www.w3.org/TR/WGSL/#syntax-template_list
pub fn recognize_template_list(source: &str) -> bool {
    let mut lexer = Lexer::new(source);
    match lexer.next_token {
        Some((Ok(ref mut t), _)) if *t == Token::SymLessThan => *t = Token::TemplateArgsStart,
        _ => return false,
    };
    lexer.recognizing_template = true;
    lexer.opened_templates = 1;
    lexer.token_stream.extras.template_depths.push(0);
    crate::parser::recognize_template_list(lexer).is_ok()
}

#[test]
fn test_recognize_template() {
    // cases from the WGSL spec
    assert!(recognize_template_list("<i32,select(2,3,a>b)>"));
    assert!(!recognize_template_list("<d]>"));
    assert!(recognize_template_list("<B<<C>"));
    assert!(recognize_template_list("<B<=C>"));
    assert!(recognize_template_list("<(B>=C)>"));
    assert!(recognize_template_list("<(B!=C)>"));
    assert!(recognize_template_list("<(B==C)>"));
    // more cases
    assert!(recognize_template_list("<X>"));
    assert!(recognize_template_list("<X<Y>>"));
    assert!(recognize_template_list("<X<Y<Z>>>"));
    assert!(!recognize_template_list(""));
    assert!(!recognize_template_list(""));
    assert!(!recognize_template_list("<>"));
    assert!(!recognize_template_list("<b || c>d"));
}

pub trait TokenIterator: IntoIterator<Item = Spanned<Token, usize, ParseError>> {}

impl Iterator for Lexer<'_> {
    type Item = Spanned<Token, usize, ParseError>;

    fn next(&mut self) -> Option<Self::Item> {
        let tok = self.next_token();
        tok.map(|(tok, span)| match tok {
            Ok(tok) => Ok((span.start, tok, span.end)),
            Err(err) => Err((span.start, err, span.end)),
        })
    }
}

impl TokenIterator for Lexer<'_> {}

#[test]
fn test_lexer_errors() {
    assert!(crate::parse_str("const value = 1 $ + 2;").is_err());
    assert!(crate::parse_str("/* outer /* inner */").is_err());
    assert!(crate::parse_str("/* outer /* inner */ */").is_ok());
}

// Adapted from Naga 30.0.2
// https://github.com/gfx-rs/wgpu/blob/v30.0.2/naga/src/front/wgsl/parse/lexer.rs#L721-L751
// Copyright (c) 2025 The gfx-rs developers. See the MIT license in hex_float.rs.
#[cfg(test)]
#[track_caller]
fn sub_test(source: &str, expected_tokens: &[Result<Token, ParseError>]) {
    let mut lex = Token::lexer(source);
    for token in expected_tokens {
        assert_eq!(lex.next().as_ref(), Some(token), "{source}");
    }
    assert_eq!(lex.next(), None);
}

// Adapted from Naga 30.0.2
// https://github.com/gfx-rs/wgpu/blob/v30.0.2/naga/src/front/wgsl/parse/lexer.rs#L753-L904
// Copyright (c) 2025 The gfx-rs developers. See the MIT license in hex_float.rs.
#[test]
fn test_numbers() {
    // WGSL spec examples //

    sub_test(
        "0.e+4f 01. .01 12.34 .0f 0h 1e-3 0xa.fp+2 0x1P+4f 0X.3 0x3p+2h 0X1.fp-4 0x3.2p+2h",
        &[
            Ok(Token::F32(0.)),
            Ok(Token::AbstractFloat(1.)),
            Ok(Token::AbstractFloat(0.01)),
            Ok(Token::AbstractFloat(12.34)),
            Ok(Token::F32(0.)),
            Ok(Token::F16(0.)),
            Ok(Token::AbstractFloat(0.001)),
            Ok(Token::AbstractFloat(43.75)),
            Ok(Token::F32(16.)),
            Ok(Token::AbstractFloat(0.1875)),
            // Unlike Naga 30.0.2, we support hexadecimal f16 literals.
            Ok(Token::F16(12.0)),
            Ok(Token::AbstractFloat(0.12109375)),
            Ok(Token::F16(12.5)),
        ],
    );

    /// ≈ 2^-126 * 2^−23 (= 2^−149)
    const SMALLEST_POSITIVE_SUBNORMAL_F32: f32 = 1e-45;
    /// ≈ 2^-126 * (1 − 2^−23)
    const LARGEST_SUBNORMAL_F32: f32 = 1.1754942e-38;
    /// ≈ 2^-126
    const SMALLEST_POSITIVE_NORMAL_F32: f32 = f32::MIN_POSITIVE;
    /// ≈ 1 − 2^−24
    const LARGEST_F32_LESS_THAN_ONE: f32 = 0.99999994;
    /// ≈ 1 + 2^−23
    const SMALLEST_F32_LARGER_THAN_ONE: f32 = 1.0000001;
    /// ≈ 2^127 * (2 − 2^−23)
    const LARGEST_NORMAL_F32: f32 = f32::MAX;

    // hexadecimal floating point
    sub_test(
        "0x1p-149f 0x7FFFFFp-149f 0x1p-126f 0xFFFFFFp-24f 0x800001p-23f 0xFFFFFFp+104f",
        &[
            Ok(Token::F32(SMALLEST_POSITIVE_SUBNORMAL_F32)),
            Ok(Token::F32(LARGEST_SUBNORMAL_F32)),
            Ok(Token::F32(SMALLEST_POSITIVE_NORMAL_F32)),
            Ok(Token::F32(LARGEST_F32_LESS_THAN_ONE)),
            Ok(Token::F32(SMALLEST_F32_LARGER_THAN_ONE)),
            Ok(Token::F32(LARGEST_NORMAL_F32)),
        ],
    );
    sub_test(
        "0x1p128f 0x1.000001p0f",
        &[
            Err(ParseError::LexerError), // = 2^128
            Err(ParseError::LexerError),
        ],
    );
}

// Adapted from Naga 30.0.2
// https://github.com/gfx-rs/wgpu/blob/v30.0.2/naga/src/front/wgsl/parse/lexer.rs#L906-L920
// Copyright (c) 2025 The gfx-rs developers. See the MIT license in hex_float.rs.
#[test]
fn double_floats() {
    sub_test(
        "0x1.2p4lf 0x1p8lf 0.0625lf 625e-4lf 10lf 10l",
        &[
            Ok(Token::F64(18.0)),
            Ok(Token::F64(256.0)),
            Ok(Token::F64(0.0625)),
            Ok(Token::F64(0.0625)),
            Ok(Token::F64(10.0)),
            Ok(Token::AbstractInt(10)),
            Ok(Token::Ident("l".into())),
        ],
    )
}

// Nibe's spatial::grid range tests exposed this bug when the lexer parsed
// the cell padding 0x1p-20f as 2^-80 instead of 2^-20.
// https://github.com/phayes/nibe/blob/master/shaders/spatial/grid_cell_range.test.wesl#L60-L70
#[test]
fn hex_float_regressions() {
    sub_test(
        "0x1p-20 0x1p-20f 0x1.fffffep+127f",
        &[
            Ok(Token::AbstractFloat(9.5367431640625e-7)),
            Ok(Token::F32(f32::from_bits(0x3580_0000))),
            Ok(Token::F32(f32::MAX)),
        ],
    );
}
