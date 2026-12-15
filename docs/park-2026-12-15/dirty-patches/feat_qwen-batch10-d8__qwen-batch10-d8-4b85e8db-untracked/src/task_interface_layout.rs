pub struct Group {
    pub heading: String,
    pub cells: Vec<String>,
}

pub fn validate_layout(inputs: &[String], groups: &[Group]) -> Result<Vec<String>, &'static str> {
    if groups.is_empty() || groups.len() > 8 {
        return Err("group count must be 1..=8");
    }
    if inputs.is_empty() || inputs.len() > 32 {
        return Err("input count must be 1..=32");
    }
    let mut input_counts = std::collections::HashMap::new();
    for s in inputs {
        *input_counts.entry(s.clone()).or_insert(0usize) += 1;
    }
    for (_, c) in &input_counts {
        if *c != 1 {
            return Err("inputs must be unique");
        }
    }
    let mut heading_counts = std::collections::HashMap::new();
    for g in groups {
        let raw = &g.heading;
        if raw.len() > 60 {
            return Err("heading raw length exceeds 60 bytes");
        }
        if raw.chars().any(char::is_control) {
            return Err("heading contains control characters");
        }
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("heading must be nonempty after trim");
        }
        if trimmed.len() > 60 {
            return Err("heading trimmed length exceeds 60 bytes");
        }
        let folded = trimmed.to_ascii_lowercase();
        *heading_counts.entry(folded).or_insert(0usize) += 1;
    }
    for (_, c) in &heading_counts {
        if *c != 1 {
            return Err("headings must be unique after trim and case fold");
        }
    }
    let mut used = std::collections::HashMap::new();
    let mut result = Vec::new();
    for g in groups {
        if g.cells.is_empty() {
            return Err("every group must be nonempty");
        }
        for cell in &g.cells {
            match input_counts.get(cell) {
                Some(_) => {}
                None => return Err("cell is foreign (not a supplied input)"),
            }
            *used.entry(cell.clone()).or_insert(0usize) += 1;
            result.push(cell.clone());
        }
    }
    for s in inputs {
        match used.get(s) {
            Some(_) => {}
            None => return Err("input missing from layout"),
        }
    }
    for (_, c) in &used {
        if *c != 1 {
            return Err("duplicate input in layout");
        }
    }
    Ok(result)
}
