use std::{
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use reqwest::{Client, Url, redirect::Policy};
use rune::Waker;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::{Message, MockChat, Role};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderConfig {
    pub live: bool,
    pub base_url: String,
    pub model: String,
    pub chatgpt_client: Option<String>,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            live: false,
            base_url: "https://api.openai.com/v1".into(),
            model: String::new(),
            chatgpt_client: None,
        }
    }
}

pub enum Completion {
    Immediate(Message),
    Streaming(Stream),
}

pub enum Event {
    Delta(String),
    Done(Result<(), String>),
}

pub struct Stream {
    pub events: mpsc::Receiver<Event>,
    cancel: Option<oneshot::Sender<()>>,
    dispatch: Arc<AtomicU8>,
}

impl Stream {
    // 0 preflight, 1 send attempted (remote outcome uncertain), 2 explicit terminal failure.
    pub fn may_have_dispatched(&self) -> bool {
        self.dispatch.load(Ordering::Acquire) != 0
    }
    pub fn uncertain_failure(&self) -> bool {
        self.dispatch.load(Ordering::Acquire) == 1
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            let _ = cancel.send(());
        }
    }
}

impl ProviderConfig {
    pub fn label(&self) -> &'static str {
        if self.live && self.chatgpt_client.is_some() {
            "ChatGPT subscription"
        } else if self.live {
            "Live provider"
        } else {
            MockChat::LABEL
        }
    }

    pub fn endpoint(&self) -> Result<Url, String> {
        if self.model.trim().is_empty() {
            return Err("Enter a model ID in Settings.".into());
        }
        let mut url =
            Url::parse(self.base_url.trim()).map_err(|_| "Enter a valid provider base URL.")?;
        let loopback = url.host_str().is_some_and(|host| {
            host == "localhost"
                || host
                    .trim_matches(['[', ']'])
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback())
        });
        if (url.scheme() != "https" && !(url.scheme() == "http" && loopback))
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err("Use an HTTPS base URL, or HTTP on loopback, without credentials, query, or fragment.".into());
        }
        // These reserved gateway identities cannot bypass their specific
        // admission policy through the generic provider configuration.
        if url.host_str() == Some("api.groq.com")
            && (url.scheme() != "https"
                || url.port().is_some()
                || !matches!(url.path(), "/openai/v1" | "/openai/v1/")
                || self.model.trim() != "openai/gpt-oss-20b")
        {
            return Err("Groq Free route requires exact model openai/gpt-oss-20b at https://api.groq.com/openai/v1; no fallback.".into());
        }
        if url.port() == Some(20128) || self.model.trim().eq_ignore_ascii_case("auto:free") {
            return Err("OmniRoute Free Auto is unavailable until exact free-catalog and privacy review are verified.".into());
        }
        if url.port() == Some(18094) || self.model.trim() == "qwen4-35b-a3b-compact" {
            if url.scheme() != "http"
                || url.host_str() != Some("127.0.0.1")
                || url.port() != Some(18094)
                || !matches!(url.path(), "/v1" | "/v1/")
                || self.model.trim() != "qwen4-35b-a3b-compact"
            {
                return Err("Strata requires its exact reviewed local endpoint and model.".into());
            }
        }
        url.path_segments_mut()
            .map_err(|_| "Enter a valid provider base URL.")?
            .pop_if_empty()
            .extend(["chat", "completions"]);
        Ok(url)
    }

    pub(crate) fn request_body(&self, history: &[Message], instructions: &str) -> Value {
        let mut messages = Vec::with_capacity(history.len() + 1);
        if !instructions.trim().is_empty() {
            messages.push(json!({"role": "system", "content": instructions.trim()}));
        }
        messages.extend(history.iter().map(|message| {
            json!({
                "role": match message.role { Role::User => "user", Role::Assistant => "assistant" },
                "content": message.body,
            })
        }));
        if self.base_url.trim().trim_end_matches('/') == "https://api.groq.com/openai/v1" {
            return json!({ "model": self.model.trim(), "messages": messages, "stream": false,
                "reasoning_effort": "low", "max_completion_tokens": 128, "temperature": 0 });
        }
        json!({ "model": self.model.trim(), "messages": messages, "stream": true })
    }

    pub fn start(
        &self,
        history: &[Message],
        instructions: &str,
        wake: Option<Waker>,
    ) -> Result<Completion, String> {
        if !self.live {
            return Ok(Completion::Immediate(MockChat.reply(history)));
        }
        if let Some(client_id) = &self.chatgpt_client {
            let body = super::chatgpt::responses_body(&self.model, history, instructions)
                .ok_or("Choose a ChatGPT model in Settings.")?;
            return Ok(Completion::Streaming(spawn_chatgpt(
                client_id.clone(),
                body,
                wake,
            )?));
        }
        let endpoint = self.endpoint()?;
        let bound_url = match std::env::var("STILLROOM_API_BASE_URL") {
            Ok(value) => Some(value),
            Err(std::env::VarError::NotPresent) => None,
            Err(_) => return Err("Invalid STILLROOM_API_BASE_URL.".into()),
        };
        verify_key_destination(&endpoint, bound_url.as_deref(), &self.model)?;
        if endpoint.port() == Some(18094) {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            crate::i1_trust_root::production_strata_gate(now)
                .map_err(|e| format!("I1 trust-root gate denied Strata run: {e}"))?;
        }
        let key = std::env::var("STILLROOM_API_KEY")
            .ok()
            .filter(|key| !key.trim().is_empty())
            .or_else(|| {
                (endpoint.host_str() == Some("api.groq.com")).then(groq_key_file).flatten()
            })
            .ok_or("Set STILLROOM_API_KEY (or mode-0600 ~/.config/tara/groq.env for Groq) and relaunch to use a live provider.")?;
        let body = self.request_body(history, instructions);
        Ok(Completion::Streaming(spawn(
            endpoint,
            key,
            body,
            wake,
            Duration::from_secs(90),
        )?))
    }
}

/// Groq key custody: mode-0600 file only (TARA_GROQ_ENV_FILE override),
/// single GROQ_API_KEY entry; never logged or returned in a receipt.
fn groq_key_file() -> Option<String> {
    let path = std::env::var_os("TARA_GROQ_ENV_FILE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .unwrap_or_default()
                .join(".config/tara/groq.env")
        });
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > 8192 {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return None;
        }
    }
    let text = std::fs::read_to_string(path).ok()?;
    let mut found = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (name, value) = line.split_once('=')?;
        if name.trim() != "GROQ_API_KEY" || found.is_some() {
            return None;
        }
        found = Some(value.trim().to_owned());
    }
    found.filter(|k| {
        k.len() >= 8 && k.len() <= 512 && !k.chars().any(|c| c.is_whitespace() || c.is_control())
    })
}
fn write_i2_receipt(packet: &Value, content: &str, status: u16) {
    let Some(path) = std::env::var_os("TARA_I2_RECEIPT_FILE") else {
        return;
    };
    let receipt = json!({
        "provider": "groq", "route": "in_app_shared_queue_reason",
        "http_status": status,
        "model": packet["model"], "request_id": packet["id"],
        "usage": packet["usage"],
        "content_digest": crate::library::digest(content.as_bytes()),
        "content_len": content.len(),
        "executed_at_unix": crate::runs::unix_now(),
        "cost_microunits": 0, "billing_plan": "free",
        "fallback": "none", "auto_retry": false
    });
    let _ = std::fs::write(path, receipt.to_string());
}
// Credentials are bound to the entire canonical endpoint (scheme, host,
// port and path), not merely to a mutable Settings value.
fn verify_key_destination(
    endpoint: &Url,
    bound_base: Option<&str>,
    reviewed_model: &str,
) -> Result<(), String> {
    let approved = ProviderConfig {
        live: true,
        // Keep the selected model admission policy when validating the bound base.
        model: reviewed_model.into(),
        base_url: bound_base.unwrap_or("https://api.openai.com/v1").into(),
        chatgpt_client: None,
    }
    .endpoint()
    .map_err(|_| "Invalid STILLROOM_API_BASE_URL.".to_owned())?;
    if &approved != endpoint {
        return Err("The API key is not bound to this provider. Set STILLROOM_API_BASE_URL to the approved base URL with its matching key and relaunch.".into());
    }
    Ok(())
}

pub fn start_tool(
    operation: crate::runs::Operation,
    payload: String,
    wake: Option<Waker>,
) -> Result<Stream, String> {
    let (events, receiver) = mpsc::channel();
    let (cancel, canceled) = oneshot::channel();
    let dispatch = Arc::new(AtomicU8::new(0));
    let worker = dispatch.clone();
    thread::Builder::new().name("tara-approved-tool".into()).spawn(move||{
        let publish=|event|{let _=events.send(event);if let Some(wake)=&wake{wake();}};
        let result=tokio::runtime::Builder::new_current_thread().enable_all().build()
            .map_err(|_|"Could not start tool worker.".to_owned()).and_then(|rt|rt.block_on(async{
                tokio::select!{biased;_ = canceled=>Err("Tool stopped; external outcome may be unknown.".into()),
                result=crate::tools::invoke(operation,&payload,&worker)=>result}
            }));
        match result{Ok(value)=>{publish(Event::Delta(value));publish(Event::Done(Ok(())));},Err(e)=>publish(Event::Done(Err(e)))}
    }).map_err(|_|"Could not start tool worker.")?;
    Ok(Stream {
        events: receiver,
        cancel: Some(cancel),
        dispatch,
    })
}

fn spawn_chatgpt(client_id: String, body: Value, wake: Option<Waker>) -> Result<Stream, String> {
    let (events, receiver) = mpsc::channel();
    let (cancel, canceled) = oneshot::channel();
    let dispatch = Arc::new(AtomicU8::new(0));
    let worker_dispatch = dispatch.clone();
    thread::Builder::new()
        .name("tara-chatgpt-inference".into())
        .spawn(move || {
            let publish = |event| {
                let _ = events.send(event);
                if let Some(wake) = &wake {
                    wake();
                }
            };
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| "Could not start ChatGPT worker.".to_owned())
                .and_then(|runtime| {
                    runtime.block_on(super::chatgpt::runtime::inference(
                        &client_id,
                        &body,
                        canceled,
                        &worker_dispatch,
                        |part| publish(Event::Delta(part)),
                    ))
                });
            publish(Event::Done(result));
        })
        .map_err(|_| "Could not start ChatGPT worker.".to_owned())?;
    Ok(Stream {
        events: receiver,
        cancel: Some(cancel),
        dispatch,
    })
}

fn spawn(
    endpoint: Url,
    key: String,
    body: Value,
    wake: Option<Waker>,
    timeout: Duration,
) -> Result<Stream, String> {
    let (events, receiver) = mpsc::channel();
    let (cancel, canceled) = oneshot::channel();
    let dispatch = Arc::new(AtomicU8::new(0));
    let worker_dispatch = dispatch.clone();
    thread::Builder::new().name("stillroom-provider".into()).spawn(move || {
        let trace = cfg!(debug_assertions)
            && endpoint.host_str() == Some("127.0.0.1")
            && std::env::var_os("STILLROOM_QA_EVENT_TRACE").as_deref()==Some(std::ffi::OsStr::new("1"));
        let publish = |event| {
            if trace {
                match &event {
                    Event::Delta(t) => eprintln!("qa-provider: delta bytes={}", t.len()),
                    Event::Done(r) => eprintln!("qa-provider: terminal ok={}",r.is_ok()),
                }
            }
            let _ = events.send(event);
            if let Some(wake) = &wake { wake(); }
        };
        match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(runtime) => {
                let result=runtime.block_on(async {
                    tokio::select! {
                        biased;
                        _ = canceled => Err("Response stopped.".into()),
                        result = stream_response(endpoint, &key, &body, timeout, &worker_dispatch, |part| publish(Event::Delta(part))) => result,
                    }
                });
                // Terminal delivery must not depend on reactor shutdown or a
                // provider's connection cleanup. A single explicit result.
                publish(Event::Done(result));
                runtime.shutdown_timeout(Duration::from_secs(1));
            }
            Err(_) => publish(Event::Done(Err("Could not start the AI worker.".into()))),
        }
    }).map_err(|_| "Could not start the AI worker.".to_owned())?;
    Ok(Stream {
        events: receiver,
        cancel: Some(cancel),
        dispatch,
    })
}

fn finished_normally(reason: &Value) -> Result<bool, String> {
    if reason.is_null() {
        return Ok(false);
    }
    match reason.as_str() {
        Some("stop") => Ok(true),
        Some("length") => Err("The reply reached the output limit. Ask for a shorter answer."),
        Some("content_filter") => {
            Err("The provider filtered the reply. Try rephrasing your request.")
        }
        Some("tool_calls" | "function_call") => {
            Err("This chat cannot run tools. Ask for a text-only answer.")
        }
        _ => Err("The provider returned an unsupported finish reason. Try another model."),
    }
    .map_err(String::from)
}

async fn stream_response(
    endpoint: Url,
    key: &str,
    body: &Value,
    timeout: Duration,
    dispatch: &AtomicU8,
    mut emit: impl FnMut(String),
) -> Result<(), String> {
    const LIMIT: usize = 512 * 1024;
    let client = Client::builder()
        .redirect(Policy::none())
        .no_proxy()
        .connect_timeout(Duration::from_secs(10))
        .timeout(timeout)
        .build()
        .map_err(|_| "Could not initialize the HTTP client.")?;
    dispatch.store(1, Ordering::Release);
    let mut response = client
        .post(endpoint)
        .bearer_auth(key)
        .header(reqwest::header::CONNECTION, "close")
        .json(body)
        .send()
        .await
        .map_err(network_error)?;
    let http_status = response.status().as_u16();
    if !response.status().is_success() {
        dispatch.store(2, Ordering::Release);
        return Err(format!(
            "Provider returned HTTP {}.",
            response.status().as_u16()
        ));
    }
    let is_sse = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|mime| mime.starts_with("text/event-stream"));
    let mut buffer = Vec::new();
    let mut data = Vec::new();
    let mut total = 0;
    let mut finished = false;
    while let Some(chunk) = response.chunk().await.map_err(network_error)? {
        total += chunk.len();
        if total > LIMIT {
            return Err("The provider response exceeded the size limit.".into());
        }
        buffer.extend_from_slice(&chunk);
        if !is_sse {
            continue;
        }
        let mut consumed = 0;
        while let Some(end) = buffer[consumed..].iter().position(|b| *b == b'\n') {
            let end = consumed + end;
            let line = &buffer[consumed..end];
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            consumed = end + 1;
            if line.is_empty() && !data.is_empty() {
                data.pop();
                if data == b"[DONE]" {
                    return if finished {
                        Ok(())
                    } else {
                        Err("Provider ended without a successful finish reason.".into())
                    };
                }
                let packet: Value =
                    serde_json::from_slice(&data).map_err(|_| "Invalid provider stream event.")?;
                if packet.get("error").is_some() {
                    dispatch.store(2, Ordering::Release);
                    return Err("The provider reported a stream error.".into());
                }
                let choice = &packet["choices"][0];
                match finished_normally(&choice["finish_reason"]) {
                    Ok(done) => finished |= done,
                    Err(error) => {
                        dispatch.store(2, Ordering::Release);
                        return Err(error);
                    }
                }
                if let Some(part) = choice["delta"]["content"].as_str() {
                    emit(part.to_owned());
                }
                // An explicit successful terminal choice is authoritative.
                // Some compatible servers keep the socket open after this
                // fully framed event (usage/[DONE] may be delayed). Do not
                // hold an already terminal reply until transport timeout.
                // No missing/null/length/error terminal is accepted.
                if finished {
                    return Ok(());
                }
                data.clear();
            } else if let Some(value) = line.strip_prefix(b"data:") {
                data.extend_from_slice(value.strip_prefix(b" ").unwrap_or(value));
                data.push(b'\n');
            }
        }
        buffer.drain(..consumed);
    }
    if !is_sse {
        let packet: Value =
            serde_json::from_slice(&buffer).map_err(|_| "Invalid provider response.")?;
        let choice = &packet["choices"][0];
        match finished_normally(&choice["finish_reason"]) {
            Ok(true) => {}
            Ok(false) => return Err("Provider response has no successful finish reason.".into()),
            Err(error) => {
                dispatch.store(2, Ordering::Release);
                return Err(error);
            }
        }
        let part = choice["message"]["content"]
            .as_str()
            .ok_or("The provider returned no assistant message.")?;
        if packet["model"].as_str() == Some("openai/gpt-oss-20b") {
            write_i2_receipt(&packet, part, http_status);
        }
        emit(part.to_owned());
        return Ok(());
    }
    if finished {
        Ok(())
    } else {
        Err("The provider stream ended before completion.".into())
    }
}

fn network_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "The provider request timed out.".into()
    } else {
        "Could not connect to the provider or read its response.".into()
    }
}

#[cfg(test)]
pub(crate) fn fixture_stream(events: Vec<Event>) -> Stream {
    let (sender, receiver) = mpsc::channel();
    for event in events {
        sender.send(event).unwrap();
    }
    Stream {
        events: receiver,
        cancel: None,
        dispatch: Arc::new(AtomicU8::new(0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::{TcpListener, TcpStream},
    };

    fn fake(handler: impl FnOnce(TcpStream) + Send + 'static) -> (Url, thread::JoinHandle<()>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let endpoint = Url::parse(&format!(
            "http://{}/v1/chat/completions",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        listener.set_nonblocking(true).unwrap();
        let worker = thread::spawn(move || {
            let start = std::time::Instant::now();
            let mut connection = loop {
                match listener.accept() {
                    Ok((connection, _)) => break connection,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && start.elapsed() < Duration::from_secs(4) =>
                    {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(error) => panic!("fake server did not receive a connection: {error}"),
                }
            };
            connection
                .set_read_timeout(Some(Duration::from_secs(4)))
                .unwrap();
            let mut headers = String::new();
            let mut reader = BufReader::new(&mut connection);
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                headers.push_str(&line);
            }
            assert!(headers.starts_with("POST /v1/chat/completions HTTP/1.1"));
            assert!(
                headers
                    .to_ascii_lowercase()
                    .contains("authorization: bearer test-token")
            );
            let len = headers
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap();
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap()["stream"],
                true
            );
            handler(connection);
        });
        (endpoint, worker)
    }

    #[test]
    fn bot_instructions_are_system_context_without_tools_or_history_mutation() {
        let config = ProviderConfig {
            model: "fixture-model".into(),
            ..ProviderConfig::default()
        };
        let history = [
            Message::new(Role::User, "Hello"),
            Message::new(Role::Assistant, "Hi"),
        ];
        let payload = config.request_body(&history, "  Be concise  ");
        assert_eq!(
            payload,
            json!({"model":"fixture-model","stream":true,"messages":[
                {"role":"system","content":"Be concise"},{"role":"user","content":"Hello"},{"role":"assistant","content":"Hi"}
            ]})
        );
        assert!(payload.get("tools").is_none());
        assert_eq!(history.len(), 2);
        let blank = config.request_body(&history, "  ");
        assert_eq!(blank["messages"].as_array().unwrap().len(), 2);
        assert_eq!(blank["messages"][0]["role"], "user");
    }

    #[test]
    fn rejects_insecure_or_credentialed_endpoints() {
        for invalid in [
            "http://example.com/v1",
            "https://name:secret@example.com/v1",
            "https://example.com/v1?key=secret",
        ] {
            let config = ProviderConfig {
                live: true,
                model: "sample".into(),
                base_url: invalid.into(),
                chatgpt_client: None,
            };
            assert!(config.endpoint().is_err());
        }
        let config = ProviderConfig {
            live: true,
            model: "sample".into(),
            base_url: "http://[::1]:8000/v1/".into(),
            chatgpt_client: None,
        };
        assert_eq!(config.endpoint().unwrap().path(), "/v1/chat/completions");
    }

    #[test]
    fn reserved_inference_endpoints_fail_closed() {
        let mut config = ProviderConfig {
            live: true,
            base_url: "http://127.0.0.1:18094/v1".into(),
            model: "qwen4-35b-a3b-compact".into(),
            chatgpt_client: None,
        };
        assert_eq!(
            config.endpoint().unwrap().as_str(),
            "http://127.0.0.1:18094/v1/chat/completions"
        );
        for raw in [
            "http://fixture:fixture@127.0.0.1:18094/v1",
            "http://127.0.0.1:18094/v1?fixture=1",
            "http://127.0.0.1:18094/other",
            "http://localhost:18094/v1",
            "https://example.invalid/v1",
        ] {
            config.base_url = raw.into();
            assert!(config.endpoint().is_err(), "{raw}");
        }
        config.model = "unverified:free".into();
        config.base_url = "http://127.0.0.1:20128/v1".into();
        assert!(config.endpoint().is_err());
        config.model = "auto".into();
        assert!(config.endpoint().is_err());
    }

    #[test]
    fn receives_sse_deltas_and_done_from_local_provider() {
        let (url, worker) = fake(|mut socket| {
            write!(
                socket,
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n"
            )
            .unwrap();
            socket
                .write_all(b"data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\r\n\r\n")
                .unwrap();
            socket.write_all(b"data: {\"choices\":[{\"delta\":{\"content\":\"there\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n").unwrap();
        });
        let config = ProviderConfig {
            model: "fixture-model".into(),
            ..ProviderConfig::default()
        };
        let body = config.request_body(
            &[Message::new(Role::User, "Fixture prompt")],
            "Fixture specialist",
        );
        let stream = spawn(url, "Test-token".into(), body, None, Duration::from_secs(4)).unwrap();
        assert!(
            matches!(stream.events.recv_timeout(Duration::from_secs(5)).unwrap(), Event::Delta(text) if text == "Hello ")
        );
        assert!(
            matches!(stream.events.recv_timeout(Duration::from_secs(5)).unwrap(), Event::Delta(text) if text == "there")
        );
        assert!(matches!(
            stream.events.recv_timeout(Duration::from_secs(5)).unwrap(),
            Event::Done(Ok(()))
        ));
        worker.join().unwrap();
    }

    #[test]
    fn only_stop_is_an_explicit_success() {
        assert_eq!(finished_normally(&Value::Null), Ok(false));
        assert_eq!(finished_normally(&json!("stop")), Ok(true));
        for reason in [
            "length",
            "content_filter",
            "tool_calls",
            "function_call",
            "private-value",
        ] {
            let error = finished_normally(&json!(reason)).unwrap_err();
            assert!(!error.contains("private-value"));
        }
        assert!(finished_normally(&json!(42)).is_err());
    }

    fn fixture_reply(mime: &'static str, body: String) -> (String, Result<(), String>) {
        let (url, worker) = fake(move |mut socket| {
            write!(
                socket,
                "HTTP/1.1 200 OK\r\ncontent-type: {mime}\r\nconnection: close\r\n\r\n{body}"
            )
            .unwrap();
        });
        let stream = spawn(
            url,
            "Test-token".into(),
            json!({"stream":true}),
            None,
            Duration::from_secs(4),
        )
        .unwrap();
        let mut text = String::new();
        loop {
            match stream.events.recv_timeout(Duration::from_secs(5)).unwrap() {
                Event::Delta(part) => text.push_str(&part),
                Event::Done(result) => {
                    worker.join().unwrap();
                    return (text, result);
                }
            }
        }
    }

    #[test]
    fn sse_stop_completes_but_null_requires_done() {
        for (reason, success) in [(json!("stop"), true), (Value::Null, false)] {
            let packet = json!({"choices":[{"delta":{"content":"answer"},"finish_reason":reason}]});
            let (text, result) = fixture_reply("text/event-stream", format!("data: {packet}\n\n"));
            assert_eq!(text, "answer");
            assert_eq!(result.is_ok(), success);
        }
    }

    #[test]
    fn terminal_stop_commits_without_waiting_for_socket_eof_or_done() {
        let (url, worker) = fake(|mut socket| {
            socket.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"19\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n").unwrap();
            // Real socket stays open. Client must not need EOF or [DONE].
            thread::sleep(Duration::from_secs(2));
        });
        let stream = spawn(
            url,
            "Test-token".into(),
            json!({"stream":true}),
            None,
            Duration::from_secs(4),
        )
        .unwrap();
        assert!(
            matches!(stream.events.recv_timeout(Duration::from_secs(1)).unwrap(),Event::Delta(s) if s=="19")
        );
        assert!(matches!(
            stream.events.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Done(Ok(()))
        ));
        worker.join().unwrap();
    }
    #[test]
    fn strata_http10_fragmented_terminal_reaches_receiver() {
        let (url, worker) = fake(|mut socket| {
            socket.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\n\r\n").unwrap();
            for bytes in [
                &b"data: {\"choices\":[{\"delta\":{},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"1\"},\"finish_reason\":null}]}\n\n"[..],
                &b"data: {\"choices\":[{\"delta\":{\"content\":\"9\"},\"finish_reason\":null}]}\n\n"[..],
                &b"data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n"[..],
            ] {
                socket.write_all(bytes).unwrap();
                socket.flush().unwrap();
                thread::sleep(Duration::from_millis(35));
            }
        });
        let stream = spawn(
            url,
            "Test-token".into(),
            json!({"stream":true}),
            None,
            Duration::from_secs(4),
        )
        .unwrap();
        let mut text = String::new();
        loop {
            match stream.events.recv_timeout(Duration::from_secs(2)).unwrap() {
                Event::Delta(part) => text.push_str(&part),
                Event::Done(r) => {
                    r.unwrap();
                    break;
                }
            }
        }
        assert_eq!(text, "19");
        worker.join().unwrap();
    }
    #[test]
    fn incomplete_replies_fail_even_with_done_or_json_text() {
        for (reason, detail) in [
            ("length", "output limit"),
            ("content_filter", "filtered"),
            ("tool_calls", "tool"),
            ("function_call", "tool"),
            ("private-value", "unsupported"),
        ] {
            let delta = json!({"choices":[{"delta":{"content":"partial"},"finish_reason":null}]});
            let end = json!({"choices":[{"delta":{},"finish_reason":reason}]});
            let body = format!("data: {delta}\n\ndata: {end}\n\ndata: [DONE]\n\n");
            let (text, result) = fixture_reply("text/event-stream", body);
            assert_eq!(text, "partial");
            let error = result.unwrap_err();
            assert!(error.contains(detail) && !error.contains("private-value"));

            let packet =
                json!({"choices":[{"message":{"content":"partial"},"finish_reason":reason}]});
            assert_eq!(
                fixture_reply("application/json", packet.to_string()),
                (String::new(), Err(error))
            );
        }
    }

    #[test]
    fn json_and_sse_require_affirmative_success() {
        for reason in [None, Some(Value::Null), Some(json!("stop"))] {
            let success = reason == Some(json!("stop"));
            let mut packet = json!({"choices":[{"message":{"content":"answer"}}]});
            if let Some(value) = reason.clone() {
                packet["choices"][0]["finish_reason"] = value;
            }
            let (text, result) = fixture_reply("application/json", packet.to_string());
            assert_eq!(result.is_ok(), success);
            assert_eq!(text, if success { "answer" } else { "" });
            let mut packet = json!({"choices":[{"delta":{"content":"answer"}}]});
            if let Some(value) = reason {
                packet["choices"][0]["finish_reason"] = value;
            }
            let (text, result) = fixture_reply(
                "text/event-stream",
                format!("data: {packet}\n\ndata: [DONE]\n\n"),
            );
            assert_eq!(text, "answer");
            assert_eq!(result.is_ok(), success);
        }
    }

    #[test]
    fn reports_status_and_timeout_without_exposing_response_body() {
        let (url, worker) = fake(|mut socket| {
            socket
                .write_all(b"HTTP/1.1 429 Too Many Requests\r\ncontent-length: 6\r\n\r\nsecret")
                .unwrap();
        });
        let stream = spawn(
            url,
            "Test-token".into(),
            json!({"stream":true}),
            None,
            Duration::from_secs(4),
        )
        .unwrap();
        assert!(
            matches!(stream.events.recv_timeout(Duration::from_secs(5)).unwrap(), Event::Done(Err(error)) if error == "Provider returned HTTP 429.")
        );
        worker.join().unwrap();

        let (url, worker) = fake(|mut socket| {
            // No response; the worker should terminate the connection at the request deadline.
            let mut byte = [0];
            assert_eq!(socket.read(&mut byte).unwrap(), 0);
        });
        let stream = spawn(
            url,
            "Test-token".into(),
            json!({"stream":true}),
            None,
            Duration::from_millis(700),
        )
        .unwrap();
        assert!(
            matches!(stream.events.recv_timeout(Duration::from_secs(5)).unwrap(), Event::Done(Err(error)) if error.contains("timed out"))
        );
        worker.join().unwrap();
    }

    #[test]
    fn dropping_stream_closes_live_request() {
        let (url, worker) = fake(|mut socket| {
            socket.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n").unwrap();
            let mut byte = [0];
            assert_eq!(socket.read(&mut byte).unwrap(), 0);
        });
        let stream = spawn(
            url,
            "Test-token".into(),
            json!({"stream":true}),
            None,
            Duration::from_secs(15),
        )
        .unwrap();
        assert!(matches!(
            stream.events.recv_timeout(Duration::from_secs(5)).unwrap(),
            Event::Delta(_)
        ));
        drop(stream);
        worker.join().unwrap();
    }
    #[test]
    fn groq_free_route_requires_exact_model_and_body() {
        let ok = ProviderConfig {
            live: true,
            model: "openai/gpt-oss-20b".into(),
            base_url: "https://api.groq.com/openai/v1".into(),
            chatgpt_client: None,
        };
        assert_eq!(
            ok.endpoint().unwrap().as_str(),
            "https://api.groq.com/openai/v1/chat/completions"
        );
        let body = ok.request_body(&[Message::new(Role::User, "hi")], "");
        assert_eq!(body["model"], "openai/gpt-oss-20b");
        assert_eq!(body["stream"], false);
        assert_eq!(body["reasoning_effort"], "low");
        assert_eq!(body["max_completion_tokens"], 128);
        for model in [
            "auto:free",
            "llama-3.3-70b-versatile",
            "openai/gpt-oss-120b",
        ] {
            let bad = ProviderConfig {
                model: model.into(),
                ..ok.clone()
            };
            assert!(bad.endpoint().is_err(), "{model}");
        }
        let bad = ProviderConfig {
            base_url: "https://api.groq.com/openai/v2".into(),
            ..ok.clone()
        };
        assert!(bad.endpoint().is_err());
    }
    #[test]
    fn key_binding_blocks_destination_changes_before_transport() {
        fn endpoint(base: &str) -> Url {
            ProviderConfig {
                live: true,
                model: "fixture".into(),
                base_url: base.into(),
                chatgpt_client: None,
            }
            .endpoint()
            .unwrap()
        }
        let official = endpoint("https://api.openai.com/v1");
        assert!(verify_key_destination(&official, None, "fixture").is_ok());
        assert!(
            verify_key_destination(&endpoint("https://API.OPENAI.COM:443/v1/"), None, "fixture")
                .is_ok()
        );
        for base in [
            "https://example.invalid/v1",
            "https://api.openai.com:444/v1",
            "https://api.openai.com/other",
            "http://127.0.0.1:1234/v1",
        ] {
            assert!(verify_key_destination(&endpoint(base), None, "fixture").is_err());
        }
        let loopback = endpoint("http://127.0.0.1:1234/v1");
        assert!(
            verify_key_destination(&loopback, Some("http://127.0.0.1:1234/v1/"), "fixture").is_ok()
        );
        assert!(
            verify_key_destination(&loopback, Some("http://127.0.0.1:1235/v1"), "fixture").is_err()
        );
        assert!(verify_key_destination(&official, Some(""), "fixture").is_err());
        assert!(
            verify_key_destination(
                &official,
                Some("https://user:secret@api.openai.com/v1"),
                "fixture"
            )
            .is_err()
        );
    }
    #[test]
    fn exact_strata_key_binding_preserves_reserved_admission() {
        let model = "qwen4-35b-a3b-compact";
        let base = "http://127.0.0.1:18094/v1";
        let config = ProviderConfig {
            live: true,
            base_url: base.into(),
            model: model.into(),
            chatgpt_client: None,
        };
        let endpoint = config.endpoint().unwrap();
        assert!(verify_key_destination(&endpoint, Some(base), model).is_ok());
        assert!(
            verify_key_destination(&endpoint, Some("http://127.0.0.1:18094/v1/"), model).is_ok()
        );
        for wrong in [
            "http://127.0.0.1:18095/v1",
            "http://localhost:18094/v1",
            "http://127.0.0.1:18094/other",
            "http://127.0.0.1:18094/v1?x=1",
            "http://127.0.0.1:18094/v1#x",
            "http://user:secret@127.0.0.1:18094/v1",
            "https://127.0.0.1:18094/v1",
            "http://127.0.0.1:20128/v1",
            "https://api.openai.com/v1",
        ] {
            assert!(
                verify_key_destination(&endpoint, Some(wrong), model).is_err(),
                "{wrong}"
            );
        }
        assert!(verify_key_destination(&endpoint, None, model).is_err());
        assert!(verify_key_destination(&endpoint, Some(base), "binding").is_err());
        assert!(verify_key_destination(&endpoint, Some(base), "auto:free").is_err());
    }
}
