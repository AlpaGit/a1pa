//! `a1pa-relay`: the phone relay server (docs/MOBILE.md §8). Plain HTTP and WebSocket on one
//! port, TLS left to the proxy in front. Settings from flags or `A1PA_RELAY_*` variables.

mod args;
mod logs;
mod signal;

use std::process::ExitCode;

use alpaa_relay::server::Relay;

fn main() -> ExitCode {
    let parsed = args::parse(std::env::args().skip(1), |name| std::env::var(name).ok());
    let (config, level) = match parsed {
        Ok(args::Parsed::Run(config, level)) => (config, level),
        Ok(args::Parsed::Help) => {
            println!("{}", args::HELP);
            return ExitCode::SUCCESS;
        }
        Ok(args::Parsed::Version) => {
            println!("a1pa-relay {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("a1pa-relay: {e}\nTry --help.");
            return ExitCode::from(2);
        }
    };
    logs::install(level);
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("a1pa-relay: cannot start: {e}");
            return ExitCode::FAILURE;
        }
    };
    runtime.block_on(async move {
        let listen = config.listen;
        let proxy = config.client_ip_header.clone();
        let relay = match Relay::bind(*config).await {
            Ok(relay) => relay,
            Err(e) => {
                tracing::error!("cannot listen on {listen}: {e}");
                return ExitCode::FAILURE;
            }
        };
        let addr = relay.local_addr().map_or(listen, |a| a);
        match proxy {
            Some(header) => tracing::info!(
                "a1pa relay {} on {addr}, client address from {header}",
                env!("CARGO_PKG_VERSION")
            ),
            None => tracing::info!("a1pa relay {} on {addr}", env!("CARGO_PKG_VERSION")),
        }
        match relay.serve(signal::shutdown()).await {
            Ok(()) => {
                tracing::info!("stopped");
                ExitCode::SUCCESS
            }
            Err(e) => {
                tracing::error!("stopped: {e}");
                ExitCode::FAILURE
            }
        }
    })
}
