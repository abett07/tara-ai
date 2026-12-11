//! Pinned, offline template library. Descriptions and instructions are inert data.
use std::sync::OnceLock;

pub const PAGE_SIZE: usize = 12;
pub const REVISION: &str = "dca2ec4dfad654e7e0b355786aa79566ecdeb7d1";
const SOURCE: &str = "https://github.com/msitarzewski/agency-agents";

#[derive(Debug)]
pub struct Template {
    pub id: String,
    pub division: String,
    pub name: String,
    pub description: String,
    pub instructions: String,
}

impl Template {
    pub fn imported_instructions(&self) -> String {
        format!(
            "Source: {SOURCE}\nRevision: {REVISION}\nTemplate: {}\n\n{}",
            self.id, self.instructions
        )
    }
}
pub struct Catalog {
    pub templates: Vec<Template>,
    pub divisions: Vec<(String, String)>,
}
impl Catalog {
    pub fn matching(&self, query: &str, division: Option<&str>) -> Vec<usize> {
        let terms: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
        self.templates
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                if division.is_some_and(|d| d != t.division) {
                    return false;
                }
                let haystack =
                    format!("{} {} {} {}", t.name, t.description, t.division, t.id).to_lowercase();
                terms.iter().all(|term| haystack.contains(term))
            })
            .map(|(i, _)| i)
            .collect()
    }
    pub fn division_label(&self, id: &str) -> &str {
        self.divisions
            .iter()
            .find(|(key, _)| key == id)
            .map(|(_, label)| label.as_str())
            .unwrap_or("Other")
    }
}
pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../assets/agency/catalog.json"))
                .expect("checked bundled catalog");
        assert_eq!(data["revision"], REVISION);
        assert_eq!(data["source"], SOURCE);
        let string = |v: &serde_json::Value, key: &str| {
            v[key].as_str().expect("checked catalog field").to_owned()
        };
        let divisions = data["divisions"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(id, meta)| (id.clone(), string(meta, "label")))
            .collect();
        let templates = data["templates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| {
                assert!(t["permissions"].as_array().is_some_and(Vec::is_empty));
                Template {
                    id: string(t, "id"),
                    division: string(t, "division"),
                    name: string(t, "name"),
                    description: string(t, "description"),
                    instructions: string(t, "instructions"),
                }
            })
            .collect();
        Catalog {
            templates,
            divisions,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pinned_library_is_complete_and_searchable() {
        let c = catalog();
        assert_eq!(c.templates.len(), 268);
        assert_eq!(c.divisions.len(), 18);
        let all = c.matching("", None);
        assert_eq!(all.len(), 268);
        let ids: std::collections::HashSet<_> = c.templates.iter().map(|t| &t.id).collect();
        assert_eq!(ids.len(), 268);
        assert!(c.templates.iter().all(|t| !t.instructions.trim().is_empty()
            && c.divisions.iter().any(|(id, _)| id == &t.division)));
        let result = c.matching("AI ENGINEER", Some("engineering"));
        assert!(!result.is_empty());
        assert!(
            result
                .iter()
                .all(|i| c.templates[*i].division == "engineering")
        );
        assert!(c.matching("zzzz-unfindable", None).is_empty());
        assert!(c.templates[0].imported_instructions().contains(REVISION));
    }
}
