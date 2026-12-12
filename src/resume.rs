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
    required={'[Content_Types].xml','_rels/.rels','word/document.xml'}
    if len(set(names))!=len(names) or not required.issubset(names):
        raise ValueError('not a DOCX package')
    def xml_part(name,limit):
        info=z.getinfo(name)
        if info.is_dir() or info.file_size>limit or info.flag_bits&1:
            raise ValueError('invalid package part')
        with z.open(info) as f:
            raw=f.read(limit+1)
        if len(raw)>limit:
            raise ValueError('package part limit')
        text=raw.decode('utf-8-sig')
        if '<!DOCTYPE' in text.upper() or '<!ENTITY' in text.upper():
            raise ValueError('XML declarations forbidden')
        return ET.fromstring(text)
    ct='{http://schemas.openxmlformats.org/package/2006/content-types}'
    rel='{http://schemas.openxmlformats.org/package/2006/relationships}'
    types=xml_part('[Content_Types].xml',128*1024)
    if types.tag!=ct+'Types':
        raise ValueError('invalid content types root')
    overrides={}
    defaults={}
    for node in types:
        if node.tag==ct+'Override':
            key=node.get('PartName')
            target=overrides
        elif node.tag==ct+'Default':
            key=node.get('Extension')
            key=key.lower() if key else key
            target=defaults
        else:
            raise ValueError('unknown content type element')
        value=node.get('ContentType')
        if not key or not value or key in target or len(node):
            raise ValueError('invalid or duplicate content type')
        target[key]=value
    if overrides.get('/_rels/.rels',defaults.get('rels'))!='application/vnd.openxmlformats-package.relationships+xml':
        raise ValueError('missing or mismatched relationship content type')
    if overrides.get('/word/document.xml',defaults.get('xml'))!='application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml':
        raise ValueError('missing or mismatched document content type')
    # The supported layout has a single internal officeDocument relation
    # to the same canonical main part that is extracted. Never follow links.
    relationships=xml_part('_rels/.rels',128*1024)
    if relationships.tag!=rel+'Relationships':
        raise ValueError('invalid relationships root')
    ids=set()
    main=[]
    for node in relationships:
        ident=node.get('Id')
        typ=node.get('Type')
        target=node.get('Target')
        mode=node.get('TargetMode','Internal')
        if node.tag!=rel+'Relationship' or not ident or ident in ids or not typ or not target or mode not in ('Internal','External') or len(node):
            raise ValueError('invalid package relationship')
        ids.add(ident)
        if typ=='http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument':
            main.append((target,mode))
    if main not in [[('word/document.xml','Internal')],[('/word/document.xml','Internal')]]:
        raise ValueError('missing or mismatched main document relationship')
    root=xml_part('word/document.xml',1024*1024)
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

    #[test]
    fn docx_package_metadata_is_required_and_validated() {
        // Generate real compressed packages, not just malformed ZIP headers.
        let valid = include_bytes!("../assets/tools/resume-fixture.docx");
        let mut child=Command::new("/usr/bin/python3").args(["-I","-S","-c",r#"
import io,zipfile,sys,json
raw=sys.stdin.buffer.read()
with zipfile.ZipFile(io.BytesIO(raw)) as z:
    files={n:z.read(n) for n in z.namelist()}
variants=[
 {'[Content_Types].xml':b'<Types'},
 {'[Content_Types].xml':files['[Content_Types].xml'].replace(b'wordprocessingml.document.main+xml',b'wordprocessingml.template.main+xml')},
 {'[Content_Types].xml':files['[Content_Types].xml'].replace(b'package.relationships+xml',b'bad')},
 {'_rels/.rels':None},
 {'_rels/.rels':b'<Relationships'},
 {'_rels/.rels':files['_rels/.rels'].replace(b'Target="word/document.xml"',b'Target="word/other.xml"')},
 {'_rels/.rels':files['_rels/.rels'].replace(b'Target="word/document.xml"',b'Target="word/document.xml" TargetMode="External"')},
 {'[Content_Types].xml':b'<!DOCTYPE Types [<!ENTITY x "bad">]>'+files['[Content_Types].xml']},
]
out=[]
for changes in variants:
    copy=files.copy()
    for k,v in changes.items():
        if v is None:copy.pop(k)
        else:copy[k]=v
    buf=io.BytesIO()
    with zipfile.ZipFile(buf,'w',zipfile.ZIP_DEFLATED) as z:
        for k,v in copy.items():z.writestr(k,v)
    out.append(list(buf.getvalue()))
print(json.dumps(out))
"#]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(valid).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        let variants: Vec<Vec<u8>> = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(variants.len(), 8);
        for (i, raw) in variants.into_iter().enumerate() {
            assert!(
                extract("docx", raw).is_err(),
                "invalid variant {i} imported"
            );
        }
    }
}
