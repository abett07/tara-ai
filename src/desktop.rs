//! Explicit user-only handoff to the shared local fixture desktop.
//! This is not an agent-owned remote desktop or a grant of browser control.
use std::process::{Command, Stdio};
pub const NOVNC: &str = "http://127.0.0.1:6080/vnc.html";
pub fn open_fixture() -> Result<(), String> {
    let endpoint = std::net::SocketAddr::from(([127, 0, 0, 1], 6080));
    std::net::TcpStream::connect_timeout(&endpoint, std::time::Duration::from_millis(300))
        .map_err(
            |_| "Local desktop proxy is unavailable. Start the reviewed fixture desktop first.",
        )?;
    let mut child = Command::new("/usr/bin/xdg-open")
        .env_clear()
        .envs(crate::services::chatgpt::runtime::desktop_environment(
            std::env::vars_os(),
        ))
        .arg(NOVNC)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Could not launch the system browser for the local desktop.")?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
/// Reviewed, synthetic-only automation through a separately started local MCP bridge.
pub fn fixture_proposal() -> String {
    let definition: serde_json::Value = serde_json::from_str(include_str!(
        "../assets/tools/browser-fixture-definition.json"
    ))
    .expect("bundled fixture definition");
    serde_json::json!({"endpoint":"http://127.0.0.1:8767/mcp","name":"exercise_fixture_form","arguments":{"fixture":"job-application-v1"},"definition":definition}).to_string()
}
pub fn preview_proposal() -> String {
    let definition: serde_json::Value = serde_json::from_str(include_str!(
        "../assets/tools/browser-preview-definition.json"
    ))
    .expect("bundled preview definition");
    serde_json::json!({"endpoint":"http://127.0.0.1:8767/mcp","name":"preview_fixture_page","arguments":{"fixture":"job-application-v1"},"definition":definition}).to_string()
}
pub fn is_preview(run: &crate::runs::Run) -> bool {
    run.operation == crate::runs::Operation::McpCall
        && serde_json::from_str::<serde_json::Value>(&run.payload).ok()
            == serde_json::from_str::<serde_json::Value>(&preview_proposal()).ok()
}
pub fn preview_pixels(run: &crate::runs::Run) -> Option<rune::Pixels> {
    use base64::Engine;
    if !is_preview(run) || run.status != crate::runs::Status::Completed {
        return None;
    }
    let result = run.result.as_deref()?;
    if result.len() > 140 * 1024 {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(result).ok()?;
    let d = &value["structuredContent"];
    if d["fixture"] != "job-application-v1"
        || d["kind"] != "fixture-still"
        || d["external_submission"] != false
    {
        return None;
    }
    let raw = base64::engine::general_purpose::STANDARD
        .decode(d["png"].as_str()?)
        .ok()?;
    if raw.len() > 96 * 1024 {
        return None;
    }
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(raw), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(640);
    limits.max_image_height = Some(360);
    limits.max_alloc = Some(4 * 1024 * 1024);
    reader.limits(limits);
    let pixels = reader.decode().ok()?.to_rgba8();
    if pixels.dimensions() != (640, 360) {
        return None;
    }
    Some(rune::Pixels::from_rgba(640, 360, pixels.into_raw()))
}
#[cfg(test)]
mod tests {
    #[test]
    fn desktop_handoff_has_fixed_loopback_destination() {
        let url = reqwest::Url::parse(super::NOVNC).unwrap();
        assert_eq!(url.host_str(), Some("127.0.0.1"));
        assert_eq!(url.port(), Some(6080));
        assert_eq!(url.path(), "/vnc.html");
        assert!(crate::tools::valid(
            crate::runs::Operation::McpCall,
            &super::fixture_proposal()
        ));
        assert!(
            url.query().is_none()
                && url.fragment().is_none()
                && url.username().is_empty()
                && url.password().is_none()
        );
    }

    #[test]
    fn preview_accepts_only_exact_bounded_fixture_still() {
        use crate::runs::{Operation, Run, Status};
        use base64::Engine;
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(640, 360, image::Rgba([255, 255, 255, 255]))
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let png = base64::engine::general_purpose::STANDARD.encode(bytes.into_inner());
        let result=serde_json::json!({"structuredContent":{"fixture":"job-application-v1","kind":"fixture-still","external_submission":false,"png":png}}).to_string();
        let mut run = Run {
            id: 1,
            bot: 0,
            chat: 1,
            operation: Operation::McpCall,
            payload: super::preview_proposal(),
            status: Status::Completed,
            result: Some(result),
            context: None,
            error: None,
            lease_until: None,
        };
        assert!(super::preview_pixels(&run).is_some());
        run.status = Status::AwaitingApproval;
        assert!(super::preview_pixels(&run).is_none());
        run.status = Status::Completed;
        run.payload = super::fixture_proposal();
        assert!(super::preview_pixels(&run).is_none());
    }
}
