#![forbid(unsafe_code)]
use rmcp::{ClientLifecycleMode,ClientServiceExt,model::{ClientConfig,ProtocolVersion,CallToolRequestParams,CallToolResponse},transport::{StreamableHttpClientTransport,streamable_http_client::StreamableHttpClientTransportConfig,common::client_side_sse::NeverRetry}};
use std::{sync::Arc,time::Duration};
#[tokio::main]
async fn main()->Result<(),Box<dyn std::error::Error>>{
    let mut args=std::env::args().skip(1);
    let port=args.next().unwrap().parse::<u16>()?;
    let mode=args.next().unwrap();
    let mut config=StreamableHttpClientTransportConfig::with_uri(format!("http://127.0.0.1:{port}/mcp"))
        .max_concurrent_requests(1).max_json_response_size(256*1024).max_sse_event_size(256*1024)
        .max_error_response_size(0).reinit_on_expired_session(false);
    config.retry_config=Arc::new(NeverRetry::default());
    let client=reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(4)).build()?;
    let transport=StreamableHttpClientTransport::with_client(client,config);
    let service=tokio::time::timeout(Duration::from_secs(10),ClientConfig::default().with_protocol_version(ProtocolVersion::V_2025_11_25).serve_with_lifecycle(transport,ClientLifecycleMode::Initialize)).await??;
    let list=service.list_tools(None).await?;
    assert_eq!(list.tools.len(),1);
    assert_eq!(list.tools[0].name,"fixture_read");
    assert_eq!(list.tools[0].input_schema.get("type"),Some(&serde_json::json!("object")));
    // A typed projection is not a substitute for exact raw wire-definition review.
    let raw=serde_json::json!({"name":"fixture_read","inputSchema":{"type":"object"},"futureExtension":"must retain"});
    let typed:rmcp::model::Tool=serde_json::from_value(raw.clone())?;
    assert_ne!(serde_json::to_value(&typed)?,raw);
    let result=service.call_tool_once(CallToolRequestParams::new("fixture_read")).await;
    if mode=="success"{
        let CallToolResponse::Complete(r)=result? else{panic!("Not complete");};
        assert_eq!(r.is_error,Some(false));assert_eq!(r.content.len(),1);
    }else{assert!(result.is_err(),"Unexpected accepted failing result");}
    let _=service.cancel().await;
    println!("{mode}: expected outcome, one-shot call, no automatic recovery configured");
    Ok(())
}
