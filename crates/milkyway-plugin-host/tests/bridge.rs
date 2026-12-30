use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use milkyway_plugin_host::{PluginAction, PluginHost};

#[tokio::test]
#[ignore = "requires a JVM and built jars"]
async fn runs_a_kotlin_plugin() {
    let runtime = PathBuf::from(std::env::var("MILKYWAY_RUNTIME").unwrap());
    let plugins = PathBuf::from(std::env::var("MILKYWAY_PLUGINS").unwrap());
    let sent = Arc::new(Mutex::new(Vec::new()));
    let sink = sent.clone();
    let host = PluginHost::start(
        &runtime,
        &plugins,
        Box::new(move |action| sink.lock().unwrap().push(action)),
    )
    .unwrap();

    host.join("1", "ASTAR").await;
    assert_eq!(host.chat("1", "!online").await, None);
    assert_eq!(host.chat("1", "안녕").await, Some("안녕".to_owned()));
    assert!(host.commands().iter().any(|(name, _)| name == "place"));
    assert!(host.execute("1", "/place 1 64 2 minecraft:glass").await);
    assert!(host.execute("1", "/leave").await);
    assert!(!host.execute("1", "/missing").await);
    host.quit("1").await;
    drop(host);

    assert_eq!(
        *sent.lock().unwrap(),
        vec![
            PluginAction::Message {
                target: None,
                text: "ASTAR joined the server".to_owned(),
            },
            PluginAction::Message {
                target: Some("1".to_owned()),
                text: "Online: ASTAR".to_owned(),
            },
            PluginAction::SetBlock {
                position: [1, 64, 2],
                block: "minecraft:glass".to_owned(),
            },
            PluginAction::Kick {
                xuid: "1".to_owned(),
                reason: "Bye".to_owned(),
            },
        ]
    );
}
