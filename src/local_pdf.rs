//! Fixed local Pango/Cairo renderer, no unsafe Rust or external services.
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
};
const SCRIPT: &str = include_str!("../scripts/render-local-pdf.py");
fn render_bytes(input: &[u8]) -> Result<Vec<u8>, String> {
    if input.len() > 4 * 1024 * 1024 {
        return Err("PDF input exceeds 4 MiB.".into());
    }
    // Fixed executable/arguments, clean environment, no shell, no user paths.
    let mut child = Command::new("/usr/bin/timeout")
        .args([
            "--kill-after=1s",
            "18s",
            "/usr/bin/python3",
            "-I",
            "-B",
            "-c",
            SCRIPT,
        ])
        .env_clear()
        .env("LANG", "C.UTF-8")
        .env("PATH", "/usr/bin:/bin")
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Local PDF renderer unavailable.")?;
    let result = (|| {
        child
            .stdin
            .take()
            .ok_or("PDF input unavailable.")?
            .write_all(input)
            .map_err(|_| "PDF input failed.")?;
        let mut bytes = Vec::new();
        child
            .stdout
            .take()
            .ok_or("PDF output unavailable.")?
            .take(2 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "PDF output failed.")?;
        if bytes.len() > 2 * 1024 * 1024 {
            return Err("PDF output exceeds 2 MiB.");
        }
        if !child
            .wait()
            .map_err(|_| "PDF renderer wait failed.")?
            .success()
            || !bytes.starts_with(b"%PDF-")
            || !bytes.ends_with(b"%%EOF\n")
        {
            return Err(
                "PDF rendering failed: check installed fonts, dependencies or page capacity.",
            );
        }
        Ok(bytes)
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result.map_err(str::to_owned)
}
pub fn render(c: &crate::structured_store::Content) -> Result<Vec<u8>, String> {
    c.validate()?;
    render_bytes(&serde_json::to_vec(c).map_err(|_| "PDF encoding failed.")?)
}
pub fn table(t: &crate::table_store::Table) -> Result<Vec<u8>, String> {
    t.data.validate()?;
    render_bytes(&serde_json::to_vec(&serde_json::json!({"type":"Table","content":{"title":t.title,"revision":t.revision,"columns":t.data.columns,"rows":t.data.rows}})).map_err(|_|"PDF table encoding failed.")?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multilingual_report_and_table_with_installed_renderer() {
        let Some(dir) = std::env::var_os("TARA_PDF_FIXTURES") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        let c=crate::structured_store::Content::parse(&serde_json::json!({"type":"Document","content":{"title":"Résumé 日本語","blocks":[{"id":1,"kind":"Paragraph","text":"Greek Ελληνικά · العربية · 日本語"},{"id":2,"kind":"Paragraph","text":"Long text ".repeat(1000)}]}}).to_string()).unwrap();
        std::fs::write(dir.join("unicode-report.pdf"), render(&c).unwrap()).unwrap();
        let t = crate::table_store::Table {
            id: 1,
            bot: 0,
            revision: 2,
            title: "Résumé 日本語".into(),
            data: crate::artifact_table::ArtifactTable::new(
                vec!["Name".into(), "Value".into()],
                (0..60)
                    .map(|i| vec![format!("日本語 {i}"), "العربية".into()])
                    .collect(),
            )
            .unwrap(),
            formulas: None,
        };
        std::fs::write(dir.join("unicode-table.pdf"), table(&t).unwrap()).unwrap();
        let bad = crate::structured_store::Content::parse(
            r#"{"type":"Document","content":{"title":"Missing 􏿿","blocks":[]}}"#,
        )
        .unwrap();
        assert!(render(&bad).is_err());
    }
}
