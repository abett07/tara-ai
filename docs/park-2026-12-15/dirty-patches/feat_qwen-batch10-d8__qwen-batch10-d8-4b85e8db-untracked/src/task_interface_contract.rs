pub struct Field {
    pub cell: String,
    pub label: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

pub fn validate_fields(
    inputs: &[String],
    outputs: &[String],
    fields: &[Field],
) -> Result<(), &'static str> {
    if fields.len() < 1 || fields.len() > 32 {
        return Err("field count must be 1..=32");
    }
    if inputs.is_empty() || outputs.is_empty() {
        return Err("inputs/outputs must be non-empty");
    }
    // Duplicate inputs/outputs
    let mut seen_in = std::collections::HashSet::new();
    for s in inputs {
        if !seen_in.insert(s.clone()) {
            return Err("duplicate input");
        }
    }
    let mut seen_out = std::collections::HashSet::new();
    for s in outputs {
        if !seen_out.insert(s.clone()) {
            return Err("duplicate output");
        }
    }
    // Overlap between inputs and outputs
    for s in inputs {
        if seen_out.contains(s) {
            return Err("input/output overlap");
        }
    }
    // Unique cells, exact one field per input, no output fields
    let mut seen_cells = std::collections::HashSet::new();
    let mut input_cells = std::collections::HashSet::new();
    for f in fields {
        if !seen_cells.insert(f.cell.clone()) {
            return Err("duplicate cell");
        }
        if outputs.contains(&f.cell) {
            return Err("output field");
        }
        input_cells.insert(f.cell.clone());
        // Label checks
        let trimmed = f.label.trim();
        if trimmed.is_empty() {
            return Err("blank label");
        }
        if trimmed.len() > 80 {
            return Err("label exceeds 80 bytes");
        }
        for c in f.label.chars() {
            if c.is_control() {
                return Err("control char in label");
            }
        }
        // Bounds
        if let Some(m) = f.min {
            if !m.is_finite() {
                return Err("non-finite min");
            }
        }
        if let Some(m) = f.max {
            if !m.is_finite() {
                return Err("non-finite max");
            }
        }
        if let (Some(lo), Some(hi)) = (f.min, f.max) {
            if lo > hi {
                return Err("min > max");
            }
        }
    }
    // Exact one field per input
    if input_cells.len() != inputs.len() {
        return Err("field count must match input count");
    }
    for inp in inputs {
        if !input_cells.contains(inp) {
            return Err("missing field for input");
        }
    }
    Ok(())
}

pub fn validate_value(field: &Field, value: f64) -> Result<(), &'static str> {
    if !value.is_finite() {
        return Err("non-finite value");
    }
    if let Some(m) = field.min {
        if !m.is_finite() {
            return Err("invalid field min");
        }
    }
    if let Some(m) = field.max {
        if !m.is_finite() {
            return Err("invalid field max");
        }
    }
    if let (Some(lo), Some(hi)) = (field.min, field.max) {
        if lo > hi {
            return Err("invalid field bounds");
        }
    }
    if field.min.is_some_and(|lo| value < lo) || field.max.is_some_and(|hi| value > hi) {
        return Err("value outside bounds");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok() -> Result<(), &'static str> {
        Ok(())
    }

    #[test]
    fn valid_fields() {
        let inputs = vec!["a".to_string(), "b".to_string()];
        let outputs = vec!["c".to_string()];
        let fields = vec![
            Field {
                cell: "a".to_string(),
                label: "X".to_string(),
                min: Some(0.0),
                max: Some(10.0),
            },
            Field {
                cell: "b".to_string(),
                label: "Y".to_string(),
                min: None,
                max: None,
            },
        ];
        assert_eq!(validate_fields(&inputs, &outputs, &fields), ok());
    }

    #[test]
    fn duplicate_inputs() {
        let inputs = vec!["a".to_string(), "a".to_string()];
        let outputs = vec!["c".to_string()];
        let fields = vec![Field {
            cell: "a".to_string(),
            label: "X".to_string(),
            min: None,
            max: None,
        }];
        assert!(validate_fields(&inputs, &outputs, &fields).is_err());
    }
}
