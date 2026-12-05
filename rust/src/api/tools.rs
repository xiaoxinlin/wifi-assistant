//! Network tools entry points. Every long-running tool reports through a
//! stream and is stopped by its `…_stop` function; as with the LAN scan, a
//! tool that fails reports that through its stream, because the return
//! value of a stream function never reaches the Dart caller.

use std::sync::LazyLock;
use std::time::Duration;

use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::api::model::{
    DiagnoseEvent, DnsResult, PingReply, PortEvent, SpeedEvent, SpeedNode, TraceHop,
};
use crate::frb_generated::StreamSink;
use crate::tools::{self, dnsx, portscan, speed};

/// Starts a run: cancels the previous one on the same token slot and
/// returns the token of the new run.
async fn begin(slot: &'static Mutex<Option<CancellationToken>>) -> CancellationToken {
    let token = CancellationToken::new();
    if let Some(previous) = slot.lock().await.replace(token.clone()) {
        previous.cancel();
    }
    token
}

/// Cancels the run that owns the slot, if any.
fn end(slot: &'static Mutex<Option<CancellationToken>>) {
    if let Some(token) = slot.try_lock().ok().and_then(|guard| guard.clone()) {
        token.cancel();
    }
}

static PING: LazyLock<Mutex<Option<CancellationToken>>> = LazyLock::new(|| Mutex::new(None));
static TRACE: LazyLock<Mutex<Option<CancellationToken>>> = LazyLock::new(|| Mutex::new(None));
static PORTS: LazyLock<Mutex<Option<CancellationToken>>> = LazyLock::new(|| Mutex::new(None));
static SPEED: LazyLock<Mutex<Option<CancellationToken>>> = LazyLock::new(|| Mutex::new(None));

/// Sends ICMP echo requests to `host`, one a second, `count` times.
pub async fn tools_ping(host: String, count: u32, sink: StreamSink<PingReply>) {
    let token = begin(&PING).await;
    let outcome = tools::ping::run(host, count, Duration::from_secs(1), token, |reply| {
        let _ = sink.add(reply);
    })
    .await;
    if let Err(error) = outcome {
        let _ = sink.add_error(error);
    }
}

pub fn tools_ping_stop() {
    end(&PING);
}

/// Traces the route to `host`, up to `max_hops` routers.
pub async fn tools_traceroute(host: String, max_hops: u8, sink: StreamSink<TraceHop>) {
    let token = begin(&TRACE).await;
    let address = match tokio::task::spawn_blocking(move || tools::resolve_ipv4(&host))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r)
    {
        Ok(address) => address,
        Err(error) => {
            let _ = sink.add_error(error);
            return;
        }
    };
    let hops = sink.clone();
    if let Err(error) = tools::trace::run(address, max_hops.clamp(1, 64), token, move |hop| {
        let _ = hops.add(hop);
    })
    .await
    {
        let _ = sink.add_error(error);
    }
}

pub fn tools_trace_stop() {
    end(&TRACE);
}

/// Connects to every port of `host` named in `ports` (`80`, `22-1024`,
/// `top`), reporting the open ones.
pub async fn tools_port_scan(host: String, ports: String, sink: StreamSink<PortEvent>) {
    let token = begin(&PORTS).await;
    let setup = tokio::task::spawn_blocking(move || {
        tools::resolve_ip(&host)
            .and_then(|ip| portscan::parse_ports(&ports).map(|ports| (ip, ports)))
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    let (ip, ports) = match setup {
        Ok(setup) => setup,
        Err(error) => {
            let _ = sink.add_error(error);
            return;
        }
    };
    if let Err(error) = portscan::run(ip, &ports, 256, 400, token, |event| {
        let _ = sink.add(event);
    })
    .await
    {
        let _ = sink.add_error(error);
    }
}

pub fn tools_port_scan_stop() {
    end(&PORTS);
}

/// Asks several DNS servers for the records of `name` at once. Each entry
/// of `servers` is "system", an IP address, or an `https://` URL.
pub async fn tools_dns_query(
    name: String,
    rtype: String,
    servers: Vec<String>,
) -> Result<Vec<DnsResult>, String> {
    let (_, qtype) = dnsx::record_type(&rtype)?;
    if name.trim().is_empty() {
        return Err("请输入要查询的域名".to_owned());
    }
    let targets: Vec<dnsx::Target> = servers
        .iter()
        .filter_map(|server| dnsx::Target::parse(server))
        .collect();
    let targets = if targets.is_empty() {
        vec![dnsx::Target::System]
    } else {
        targets
    };
    Ok(dnsx::query(&targets, name.trim(), qtype).await)
}

/// The speed-test endpoints, by name.
pub fn tools_speed_nodes() -> Vec<SpeedNode> {
    speed::nodes()
}

/// Downloads and uploads against endpoint `node_index` for ten seconds each.
pub async fn tools_speed_test(node_index: u32, sink: StreamSink<SpeedEvent>) {
    let token = begin(&SPEED).await;
    let node = speed::nodes().into_iter().nth(node_index as usize);
    let Some(node) = node else {
        let _ = sink.add_error("没有这个测速节点".to_owned());
        return;
    };
    let client = match tools::httpx::client() {
        Ok(client) => client,
        Err(error) => {
            let _ = sink.add_error(error);
            return;
        }
    };
    // A stop is the user's decision, not a failure; nothing to report then.
    let outcome = speed::measure(
        &client,
        &node,
        speed::PHASE,
        speed::CONNECTIONS,
        token.clone(),
        |event| {
            let _ = sink.add(event);
        },
    )
    .await;
    if let Err(error) = outcome {
        // A stop is the user's decision, not a failure: nothing to report then.
        if !token.is_cancelled() {
            let _ = sink.add_error(error);
        }
    }
}

pub fn tools_speed_stop() {
    end(&SPEED);
}

/// Runs the diagnosis checks in order, reporting each one as it finishes.
pub async fn tools_diagnose(sink: StreamSink<DiagnoseEvent>) {
    let client = match tools::httpx::client() {
        Ok(client) => client,
        Err(error) => {
            let _ = sink.add_error(error);
            return;
        }
    };
    if let Err(error) = tools::diagnose::run(&client, CancellationToken::new(), |event| {
        let _ = sink.add(event);
    })
    .await
    {
        let _ = sink.add_error(error);
    }
}
