use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use milkyway_plugin_host::PluginHost;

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
        Box::new(move |target, message| sink.lock().unwrap().push((target, message))),
    )
    .unwrap();

    host.join("1", "ASTAR").await;
    assert_eq!(host.chat("1", "!online").await, None);
    assert_eq!(host.chat("1", "안녕").await, Some("안녕".to_owned()));
    host.quit("1").await;
    drop(host);

    assert_eq!(
        *sent.lock().unwrap(),
        vec![
            (None, "ASTAR joined the server".to_owned()),
            (Some("1".to_owned()), "Online: ASTAR".to_owned()),
        ]
    );
}
