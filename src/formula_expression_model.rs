//! Parses only finite decimals/scientific literals, local A1 references,
//! unary +/- and binary + - * / with parentheses. No leading '=' or evaluation.

use crate::grid_cell_reference::{CellAddress, parse_cell_reference};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expression {
    Number(f64),
    Cell(CellAddress),
    Negate(Box<Expression>),
    Binary {
        op: Operator,
        left: Box<Expression>,
        right: Box<Expression>,
    },
}

#[derive(Clone, Copy)]
enum Token {
    Number(f64),
    Cell(CellAddress),
    Op(Operator),
    Open,
    Close,
}

pub fn parse_expression(text: &str) -> Result<Expression, &'static str> {
    if text.len() > 2048 || !text.is_ascii() {
        return Err("expression exceeds ASCII input bounds");
    }
    let mut tokens = Vec::new();
    let b = text.as_bytes();
    let mut pos = 0;
    while pos < b.len() {
        let first = b[pos];
        if matches!(first, b' ' | b'\t') {
            pos += 1;
            continue;
        }
        if tokens.len() == 128 {
            return Err("more than 128 tokens");
        }
        let token = match first {
            b'0'..=b'9' | b'.' => {
                let start = pos;
                digits(b, &mut pos);
                if b.get(pos) == Some(&b'.') {
                    pos += 1;
                    digits(b, &mut pos);
                }
                if matches!(b.get(pos), Some(b'e' | b'E')) {
                    pos += 1;
                    if matches!(b.get(pos), Some(b'+' | b'-')) {
                        pos += 1;
                    }
                    let exponent = pos;
                    digits(b, &mut pos);
                    if pos == exponent {
                        return Err("missing exponent digits");
                    }
                }
                let n = text[start..pos]
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .ok_or("invalid finite literal")?;
                tokens.push(Token::Number(n));
                continue;
            }
            b'A'..=b'Z' => {
                let start = pos;
                pos += 1;
                while b.get(pos).is_some_and(u8::is_ascii_alphanumeric) {
                    pos += 1;
                }
                let cell = parse_cell_reference(&text[start..pos])
                    .map_err(|_| "invalid local cell reference")?;
                tokens.push(Token::Cell(cell));
                continue;
            }
            b'+' => Token::Op(Operator::Add),
            b'-' => Token::Op(Operator::Subtract),
            b'*' => Token::Op(Operator::Multiply),
            b'/' => Token::Op(Operator::Divide),
            b'(' => Token::Open,
            b')' => Token::Close,
            _ => return Err("unsupported expression token"),
        };
        tokens.push(token);
        pos += 1;
    }
    let mut tokens = tokens.into_iter().peekable();
    let (expr, _) = parse(&mut tokens, 1, 0)?;
    if tokens.next().is_some() {
        return Err("unexpected trailing token");
    }
    Ok(expr)
}

fn digits(input: &[u8], pos: &mut usize) {
    while input.get(*pos).is_some_and(u8::is_ascii_digit) {
        *pos += 1;
    }
}

fn parse(
    tokens: &mut std::iter::Peekable<std::vec::IntoIter<Token>>,
    minimum: u8,
    nesting: u8,
) -> Result<(Expression, u8), &'static str> {
    use Operator::*;
    if nesting > 16 {
        return Err("expression nesting exceeds 16");
    }
    let (mut left, mut height) = match tokens.next().ok_or("expected operand")? {
        Token::Number(n) => (Expression::Number(n), 1),
        Token::Cell(c) => (Expression::Cell(c), 1),
        Token::Open => {
            let inner = parse(tokens, 1, nesting + 1)?;
            if !matches!(tokens.next(), Some(Token::Close)) {
                return Err("missing closing parenthesis");
            }
            inner
        }
        Token::Op(Add) => parse(tokens, 3, nesting + 1)?,
        Token::Op(Subtract) => {
            let (inner, h) = parse(tokens, 3, nesting + 1)?;
            (Expression::Negate(Box::new(inner)), h + 1)
        }
        _ => return Err("expected operand"),
    };
    while let Some(&Token::Op(op)) = tokens.peek() {
        let precedence = if matches!(op, Add | Subtract) { 1 } else { 2 };
        if precedence < minimum {
            break;
        }
        tokens.next();
        let (right, rhs_height) = parse(tokens, precedence + 1, nesting + 1)?;
        height = height.max(rhs_height) + 1;
        if height > 16 {
            return Err("expression tree exceeds depth 16");
        }
        left = Expression::Binary {
            op,
            left: Box::new(left),
            right: Box::new(right),
        };
    }
    if height > 16 {
        return Err("expression tree exceeds depth 16");
    }
    Ok((left, height))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn returns_typed_precedence_local_cells_and_grouping() {
        use Expression::*;
        use Operator::*;
        let expr = parse_expression("A1+.5e1*-P200").unwrap();
        let Binary {
            op: Add,
            left,
            right,
        } = expr
        else {
            panic!("expected addition");
        };
        assert_eq!(*left, Cell(CellAddress { row: 0, column: 0 }));
        assert_eq!(
            *right,
            Binary {
                op: Multiply,
                left: Box::new(Number(5.0)),
                right: Box::new(Negate(Box::new(Cell(CellAddress {
                    row: 199,
                    column: 15
                })))),
            }
        );
        assert!(matches!(
            parse_expression("(A1+2)*3"),
            Ok(Binary { op: Multiply, .. })
        ));
    }
    #[test]
    fn rejects_functions_external_refs_invalid_literals_and_trailing_syntax() {
        for s in [
            "",
            "=A1",
            "SUM(A1)",
            "Sheet!A1",
            "'external'!A1",
            "A1:B2",
            "A01",
            "Q1",
            "A201",
            "1e400",
            "NaN",
            "1e+",
            ".",
            "(1",
            "1 2",
            "A1;",
            "2**3",
            "🗂",
        ] {
            assert!(parse_expression(s).is_err(), "{s}");
        }
    }
    #[test]
    fn enforces_token_and_depth_limits() {
        assert!(parse_expression(&format!("{}1{}", "(".repeat(16), ")".repeat(16))).is_ok());
        assert!(parse_expression(&format!("{}1{}", "(".repeat(17), ")".repeat(17))).is_err());
        assert!(parse_expression(&format!("{}1", "1+".repeat(72))).is_err());
        assert!(parse_expression(&format!("{}1", "1+".repeat(16))).is_err());
    }
}
