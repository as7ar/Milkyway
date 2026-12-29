use std::env;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use milkyway::{ServerConfig, ServerError, ServerRuntime};
use tokio::sync::watch;

struct Arguments {
    bind_address: SocketAddr,
    identity_path: PathBuf,
    allow_unauthenticated: bool,
}

fn parse_arguments(args: impl IntoIterator<Item = String>) -> Result<Option<Arguments>, String> {
    let mut bind_address = "0.0.0.0:19132"
        .parse()
        .expect("the default bind address is valid");
    let mut identity_path = PathBuf::from("data/nethernet/server_identity_key.pem");
    let mut allow_unauthenticated = false;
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
            "--identity" => {
                identity_path = PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--identity requires a file path".to_owned())?,
                );
            }
            "--allow-unauthenticated" => allow_unauthenticated = true,
            _ => return Err(format!("unknown argument: {argument}")),
        }
    }

    Ok(Some(Arguments {
        bind_address,
        identity_path,
        allow_unauthenticated,
    }))
}

fn print_help() {
    println!(
        "MilkyWay Bedrock server

Usage: milkyway [OPTIONS]

Options:
  --bind <IP:PORT>   Signaling bind address [default: 0.0.0.0:19132]
  --identity <PATH>  Server identity PEM path
                     [default: data/nethernet/server_identity_key.pem]
  --allow-unauthenticated
                     Disable transport identity verification (local testing only)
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

    let config = ServerConfig::from_bind_address(
        arguments.bind_address,
        arguments.identity_path,
        arguments.allow_unauthenticated,
    );
    let server = match ServerRuntime::bind(config).await {
        Ok(server) => server,
        Err(error) => {
            eprintln!("Failed to start MilkyWay server: {error}");
            return ExitCode::FAILURE;
        }
    };

    println!("MilkyWay server listening on {}", server.local_addr());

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
        assert_eq!(
            arguments.identity_path,
            PathBuf::from("data/nethernet/server_identity_key.pem")
        );
        assert!(!arguments.allow_unauthenticated);
    }

    #[test]
    fn parses_explicit_local_testing_configuration() {
        let arguments = parse_arguments([
            "--bind".to_owned(),
            "127.0.0.1:19132".to_owned(),
            "--identity".to_owned(),
            "test/server.pem".to_owned(),
            "--allow-unauthenticated".to_owned(),
        ])
        .unwrap()
        .unwrap();

        assert_eq!(arguments.bind_address, "127.0.0.1:19132".parse::<SocketAddr>().unwrap());
        assert_eq!(arguments.identity_path, PathBuf::from("test/server.pem"));
        assert!(arguments.allow_unauthenticated);
    }

    #[test]
    fn rejects_invalid_or_incomplete_arguments() {
        assert!(parse_arguments(["--bind".to_owned()]).is_err());
        assert!(parse_arguments(["--bind".to_owned(), "invalid".to_owned()]).is_err());
        assert!(parse_arguments(["--unknown".to_owned()]).is_err());
    }

    #[test]
    fn supports_help_without_starting_the_server() {
        assert!(parse_arguments(["--help".to_owned()]).unwrap().is_none());
    }
}
