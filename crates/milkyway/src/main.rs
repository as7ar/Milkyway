use std::env;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::process::ExitCode;

use milkyway::{PluginConfig, ServerConfig, ServerError, ServerRuntime};
use tokio::sync::watch;

struct Arguments {
    bind_address: SocketAddr,
    udp_bind_address: SocketAddr,
    public_ips: Vec<IpAddr>,
    identity_path: PathBuf,
    allow_unauthenticated: bool,
    include_loopback_candidates: bool,
    plugin_directory: Option<PathBuf>,
    plugin_runtime_directory: PathBuf,
}

fn parse_arguments(args: impl IntoIterator<Item = String>) -> Result<Option<Arguments>, String> {
    let mut bind_address: SocketAddr = "0.0.0.0:19132"
        .parse::<SocketAddr>()
        .expect("the default bind address is valid");
    let mut udp_bind_address: Option<SocketAddr> = None;
    let mut public_ips = Vec::new();
    let mut identity_path = PathBuf::from("data/nethernet/server_identity_key.pem");
    let mut allow_unauthenticated = false;
    let mut include_loopback_candidates = false;
    let mut plugin_directory = None;
    let mut plugin_runtime_directory = PathBuf::from("modules/milkyway-runtime/build/runtime");
    let mut args = args.into_iter();

    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--help" | "-h" => return Ok(None),
            "--bind" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--bind requires an IP:PORT value".to_owned())?;
                bind_address = value
                    .parse()
                    .map_err(|_| format!("invalid bind address: {value}"))?;
            }
            "--udp-bind" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--udp-bind requires an IP:PORT value".to_owned())?;
                udp_bind_address = Some(
                    value
                        .parse()
                        .map_err(|_| format!("invalid UDP bind address: {value}"))?,
                );
            }
            "--public-ip" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--public-ip requires an IP address".to_owned())?;
                public_ips.push(
                    value
                        .parse()
                        .map_err(|_| format!("invalid public IP address: {value}"))?,
                );
            }
            "--identity" => {
                identity_path = PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--identity requires a file path".to_owned())?,
                );
            }
            "--plugins" => {
                plugin_directory = Some(PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--plugins requires a directory".to_owned())?,
                ));
            }
            "--plugin-runtime" => {
                plugin_runtime_directory = PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--plugin-runtime requires a directory".to_owned())?,
                );
            }
            "--allow-unauthenticated" => allow_unauthenticated = true,
            "--include-loopback-candidates" => include_loopback_candidates = true,
            _ => return Err(format!("unknown argument: {argument}")),
        }
    }

    let udp_bind_address = udp_bind_address.unwrap_or(bind_address);

    Ok(Some(Arguments {
        bind_address,
        udp_bind_address,
        public_ips,
        identity_path,
        allow_unauthenticated,
        include_loopback_candidates,
        plugin_directory,
        plugin_runtime_directory,
    }))
}

fn print_help() {
    println!(
        "MilkyWay Bedrock server

Usage: milkyway [OPTIONS]

Options:
  --bind <IP:PORT>   HTTP signaling bind address [default: 0.0.0.0:19132]
  --udp-bind <IP:PORT>
                     WebRTC UDP bind address [default: same IP and port as --bind]
  --public-ip <IP>   Public IP advertised in WebRTC ICE candidates (repeatable)
  --identity <PATH>  Server identity PEM path
                     [default: data/nethernet/server_identity_key.pem]
  --allow-unauthenticated
                     Disable transport identity verification (local testing only)
  --include-loopback-candidates
                     Advertise loopback ICE candidates (same-PC testing only)
  --plugins <DIR>    Start the JVM and load Kotlin/Java plugins from DIR
  --plugin-runtime <DIR>
                     Plugin runtime jars [default: modules/milkyway-runtime/build/runtime]
  -h, --help         Print this help"
    );
}

fn report_runtime_result(
    result: Result<Result<(), ServerError>, tokio::task::JoinError>,
) -> ExitCode {
    match result {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(error)) => {
            eprintln!("MilkyWay server stopped with an error: {error}");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("MilkyWay server task failed: {error}");
            ExitCode::FAILURE
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let arguments = match parse_arguments(env::args().skip(1)) {
        Ok(Some(arguments)) => arguments,
        Ok(None) => {
            print_help();
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("{error}");
            print_help();
            return ExitCode::FAILURE;
        }
    };

    if arguments.allow_unauthenticated {
        eprintln!("WARNING: transport identity verification is disabled for local testing.");
    }

    let mut config = ServerConfig::from_bind_address(
        arguments.bind_address,
        arguments.identity_path,
        arguments.allow_unauthenticated,
    );
    config.network.transport.udp_bind_addrs = vec![arguments.udp_bind_address];
    config.network.transport.public_ips = arguments.public_ips;
    config.network.transport.include_loopback_candidates = arguments.include_loopback_candidates;
    config.plugins = arguments.plugin_directory.map(|plugin_directory| PluginConfig {
        runtime_directory: arguments.plugin_runtime_directory,
        plugin_directory,
    });
    let server = match ServerRuntime::bind(config).await {
        Ok(server) => server,
        Err(error) => {
            eprintln!("Failed to start MilkyWay server: {error}");
            return ExitCode::FAILURE;
        }
    };

    println!("MilkyWay signaling listening on {}", server.local_addr());
    println!("MilkyWay WebRTC UDP bound to {}", arguments.udp_bind_address);

    let (shutdown, shutdown_receiver) = watch::channel(false);
    let mut server_task = tokio::spawn(server.run(shutdown_receiver));

    tokio::select! {
        result = &mut server_task => report_runtime_result(result),
        signal = tokio::signal::ctrl_c() => {
            if let Err(error) = signal {
                eprintln!("Failed to listen for Ctrl+C: {error}");
                let _ = shutdown.send(true);
                return report_runtime_result(server_task.await);
            }

            let _ = shutdown.send(true);
            report_runtime_result(server_task.await)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_production_safe_server_configuration() {
        let arguments = parse_arguments(Vec::<String>::new()).unwrap().unwrap();

        assert_eq!(arguments.bind_address, "0.0.0.0:19132".parse::<SocketAddr>().unwrap());
        assert_eq!(arguments.udp_bind_address, "0.0.0.0:19132".parse::<SocketAddr>().unwrap());
        assert!(arguments.public_ips.is_empty());
        assert_eq!(
            arguments.identity_path,
            PathBuf::from("data/nethernet/server_identity_key.pem")
        );
        assert!(!arguments.allow_unauthenticated);
        assert!(!arguments.include_loopback_candidates);
    }

    #[test]
    fn defaults_udp_bind_to_the_signaling_port_when_overridden() {
        let arguments = parse_arguments([
            "--bind".to_owned(),
            "0.0.0.0:25565".to_owned(),
        ])
        .unwrap()
        .unwrap();

        assert_eq!(arguments.udp_bind_address, "0.0.0.0:25565".parse::<SocketAddr>().unwrap());
    }

    #[test]
    fn parses_explicit_local_testing_configuration() {
        let arguments = parse_arguments([
            "--bind".to_owned(),
            "127.0.0.1:19132".to_owned(),
            "--udp-bind".to_owned(),
            "0.0.0.0:19133".to_owned(),
            "--public-ip".to_owned(),
            "203.0.113.10".to_owned(),
            "--identity".to_owned(),
            "test/server.pem".to_owned(),
            "--allow-unauthenticated".to_owned(),
            "--include-loopback-candidates".to_owned(),
        ])
        .unwrap()
        .unwrap();

        assert_eq!(arguments.bind_address, "127.0.0.1:19132".parse::<SocketAddr>().unwrap());
        assert_eq!(arguments.udp_bind_address, "0.0.0.0:19133".parse::<SocketAddr>().unwrap());
        assert_eq!(arguments.public_ips, vec!["203.0.113.10".parse::<IpAddr>().unwrap()]);
        assert_eq!(arguments.identity_path, PathBuf::from("test/server.pem"));
        assert!(arguments.allow_unauthenticated);
        assert!(arguments.include_loopback_candidates);
    }

    #[test]
    fn rejects_invalid_or_incomplete_arguments() {
        assert!(parse_arguments(["--bind".to_owned()]).is_err());
        assert!(parse_arguments(["--bind".to_owned(), "invalid".to_owned()]).is_err());
        assert!(parse_arguments(["--udp-bind".to_owned()]).is_err());
        assert!(parse_arguments(["--udp-bind".to_owned(), "invalid".to_owned()]).is_err());
        assert!(parse_arguments(["--public-ip".to_owned()]).is_err());
        assert!(parse_arguments(["--public-ip".to_owned(), "invalid".to_owned()]).is_err());
        assert!(parse_arguments(["--unknown".to_owned()]).is_err());
    }

    #[test]
    fn supports_help_without_starting_the_server() {
        assert!(parse_arguments(["--help".to_owned()]).unwrap().is_none());
    }
}
