//! Explicit local document extraction. The resulting text is separate from the
//! original upload and unverified until reviewed. This parser never calls a provider.
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
const MAX_INPUT: usize = 8 * 1024 * 1024;
const MAX_OUTPUT: usize = crate::library::MAX_TEXT;
const DOCX: &str = r#"
import io,sys,zipfile,xml.etree.ElementTree as ET
data=sys.stdin.buffer.read(8*1024*1024+1)
if len(data)>8*1024*1024: raise ValueError('input limit')
with zipfile.ZipFile(io.BytesIO(data)) as z:
    entries=z.infolist()
    if len(entries)>256: raise ValueError('archive limit')
    names=[e.filename for e in entries]
    if len(set(names))!=len(names) or '[Content_Types].xml' not in names or 'word/document.xml' not in names:
        raise ValueError('not a DOCX document')
    info=z.getinfo('word/document.xml')
    if info.file_size>1024*1024 or info.flag_bits&1:
        raise ValueError('invalid document entry')
    with z.open(info) as f:
        xml=f.read(1024*1024+1)
    if len(xml)>1024*1024: raise ValueError('document limit')
text=xml.decode('utf-8-sig')
if '<!DOCTYPE' in text.upper() or '<!ENTITY' in text.upper():
    raise ValueError('XML declarations forbidden')
root=ET.fromstring(text)
ns='{http://schemas.openxmlformats.org/wordprocessingml/2006/main}'
if root.tag!=ns+'document': raise ValueError('not WordprocessingML')
body=root.find(ns+'body')
if body is None: raise ValueError('no document body')
lines=[]
for p in body.iter(ns+'p'):
    pieces=[]
    for node in p.iter():
        if node.tag==ns+'t': pieces.append(node.text or '')
        elif node.tag==ns+'tab': pieces.append(' ')
        elif node.tag==ns+'br': pieces.append('\n')
    if pieces: lines.append(''.join(pieces))
sys.stdout.buffer.write('\n'.join(lines).encode('utf-8'))
"#;
pub fn extract(ext: &str, input: Vec<u8>) -> Result<Vec<u8>, String> {
    if input.is_empty() || input.len() > MAX_INPUT {
        return Err("Resume document must be nonempty and at most 8 MiB.".into());
    }
    let args: Vec<&str> = match ext {
        "pdf" if input.starts_with(b"%PDF-") => vec![
            "/usr/bin/pdftotext",
            "-layout",
            "-enc",
            "UTF-8",
            "-nopgbrk",
            "-",
            "-",
        ],
        "docx" if input.starts_with(b"PK\x03\x04") => {
            vec!["/usr/bin/python3", "-I", "-S", "-c", DOCX]
        }
        _ => return Err("Choose a valid PDF or DOCX document.".into()),
    };
    // Fixed binaries only, no shell, no document filenames or environment
    // credentials passed to the parser. Process resource limits plus bounded
    // pipes and a wall deadline; this is not an OS-level untrusted-file sandbox.
    let mut child = Command::new("/usr/bin/prlimit")
        .args(["--as=402653184", "--cpu=3", "--nofile=32", "--"])
        .args(args)
        .env_clear()
        .env("LANG", "C.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(
            |_| "Local document parser unavailable (Linux prlimit, pdftotext or Python required).",
        )?;
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let reader = std::thread::spawn(move || {
        let mut output = Vec::new();
        stdout
            .take((MAX_OUTPUT + 1) as u64)
            .read_to_end(&mut output)
            .map(|_| output)
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let wrote = writer.join().ok().is_some_and(|v| v.is_ok());
    let output = reader
        .join()
        .ok()
        .and_then(Result::ok)
        .ok_or("Could not read extracted document.")?;
    if !wrote || !status.is_some_and(|s| s.success()) || output.len() > MAX_OUTPUT {
        return Err(
            "Document extraction failed, timed out or exceeded the 64 KiB text limit.".into(),
        );
    }
    let text =
        std::str::from_utf8(&output).map_err(|_| "Document parser returned invalid text.")?;
    if text.trim().is_empty() || text.contains('\0') {
        return Err("No usable text extracted. Scanned PDFs need separate OCR; encrypted files are not supported.".into());
    }
    Ok(text.trim().as_bytes().to_vec())
}
pub const MAX_DOCUMENT: usize = MAX_INPUT;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_documents_and_size_limits_fail_closed() {
        assert!(extract("pdf", b"not pdf".to_vec()).is_err());
        assert!(extract("docx", b"PK\x03\x04broken".to_vec()).is_err());
        assert!(extract("pdf", b"%PDF-1.5\ninvalid".to_vec()).is_err());
        assert!(extract("pdf", vec![0; MAX_INPUT + 1]).is_err());
    }
    #[test]
    fn synthetic_pdf_and_docx_extract_without_claiming_verified_facts() {
        let pdf = include_bytes!("../assets/tools/resume-fixture.pdf");
        let text = String::from_utf8(extract("pdf", pdf.to_vec()).unwrap()).unwrap();
        assert!(text.contains("Synthetic Candidate") && text.contains("Rust"));
        let docx = include_bytes!("../assets/tools/resume-fixture.docx");
        let text = String::from_utf8(extract("docx", docx.to_vec()).unwrap()).unwrap();
        assert_eq!(text, "Synthetic Candidate\nRust & SQLite");
    }
}
