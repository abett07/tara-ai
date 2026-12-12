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
}
