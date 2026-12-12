//! Explicit finite floating-point arithmetic, not a spreadsheet formula engine.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Add,
    Subtract,
    Multiply,
    Divide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArithmeticError {
    NonfiniteOperand,
    DivisionByZero,
    NonfiniteResult,
}

pub fn calculate(op: Operation, left: f64, right: f64) -> Result<f64, ArithmeticError> {
    if !left.is_finite() || !right.is_finite() {
        return Err(ArithmeticError::NonfiniteOperand);
    }
    let result = match op {
        Operation::Add => left + right,
        Operation::Subtract => left - right,
        Operation::Multiply => left * right,
        Operation::Divide if right == 0.0 => return Err(ArithmeticError::DivisionByZero),
        Operation::Divide => left / right,
    };
    if !result.is_finite() {
        return Err(ArithmeticError::NonfiniteResult);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::{Operation::*, *};

    #[test]
    fn calculates_only_the_selected_operation() {
        assert_eq!(calculate(Add, 2.0, 4.0), Ok(6.0));
        assert_eq!(calculate(Subtract, 2.0, 4.0), Ok(-2.0));
        assert_eq!(calculate(Multiply, 2.0, -4.0), Ok(-8.0));
        assert_eq!(calculate(Divide, 2.0, 4.0), Ok(0.5));
    }

    #[test]
    fn rejects_both_signed_zeros_nonfinite_inputs_and_overflows() {
        for zero in [0.0, -0.0] {
            assert_eq!(
                calculate(Divide, 1.0, zero),
                Err(ArithmeticError::DivisionByZero)
            );
        }
        assert_eq!(
            calculate(Add, f64::NAN, 1.0),
            Err(ArithmeticError::NonfiniteOperand)
        );
        assert_eq!(
            calculate(Divide, 1.0, f64::INFINITY),
            Err(ArithmeticError::NonfiniteOperand)
        );
        for (op, a, b) in [
            (Add, f64::MAX, f64::MAX),
            (Multiply, f64::MAX, 2.0),
            (Divide, f64::MAX, 0.5),
        ] {
            assert_eq!(calculate(op, a, b), Err(ArithmeticError::NonfiniteResult));
        }
    }
}
